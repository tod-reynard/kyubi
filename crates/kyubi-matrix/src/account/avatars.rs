// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Avatars: the account's own, and those of its rooms, spaces and the
//! people in them
//! ([privacy-and-security.md, Matrix leak controls](../../../../docs/privacy-and-security.md#matrix-leak-controls);
//! egress inventory row 3).
//!
//! The UI asks for the avatars it draws, by [`AvatarKey`], naming the room
//! each is shown for, and only the account that shows one is asked. For
//! each, `kyubi_core::egress::media_loads` says whether it loads without a
//! click, from `privacy.media.autoload`, `autoload_other_servers`, the
//! homeserver's `m.media_preview_config` and the account's membership of
//! the room. An allowed one is fetched as a thumbnail through the account's
//! own `Client`, by [`AuthenticatedMedia`] and so never from an
//! unauthenticated endpoint, kept in the account's own media cache, and
//! made a small PNG here (`kyubi_media::avatar_png`), so the interface's
//! decoder never reads a server's bytes.
//!
//! No `mxc://` URI, user ID or room ID crosses to the UI or into a log.

use std::collections::HashMap;
use std::io::{Cursor, Read as _};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use kyubi_core::egress::{MediaItem, MediaKind, media_loads, own_media_server};
use kyubi_core::notify::Read;
use kyubi_core::room_list::Membership;
use kyubi_core::settings::{
    Autoload, InviteAvatars, JoinRule, MediaPreviews, homeserver_invite_avatars,
    homeserver_previews,
};
use kyubi_core::timing::delay_in;
use matrix_sdk::config::RequestConfig;
use matrix_sdk::media::{
    MediaFetcher, MediaFormat, MediaRequestParameters, MediaThumbnailSettings,
};
use matrix_sdk::ruma::api::Metadata as _;
use matrix_sdk::ruma::api::client::authenticated_media::{get_content, get_content_thumbnail};
use matrix_sdk::ruma::events::room::{EncryptedFile, MediaSource};
use matrix_sdk::ruma::events::{GlobalAccountDataEventType, RoomAccountDataEventType};
use matrix_sdk::ruma::{MxcUri, uint};
use matrix_sdk::{Client, Room};
use matrix_sdk_base::crypto::AttachmentDecryptor;
use serde_json::Value;
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinSet;
use tracing::Instrument as _;

use super::actor::{AccountEvent, membership};
use super::room_settings::{self, RoomSettingsLookups};
use super::rows::{Keys, RoomKey};
use crate::log_events;
use crate::storage::AcctId;
use crate::storage::keys::random_seed;

/// When media and avatars load without a click.
const AUTOLOAD: &str = "privacy.media.autoload";
/// Whether another server's media does too.
const AUTOLOAD_OTHER_SERVERS: &str = "privacy.media.autoload_other_servers";
/// The homeserver's media setting, and its name before it was specified
/// (MSC4278).
const PREVIEW_CONFIG: [&str; 2] = [
    "m.media_preview_config",
    "io.element.msc4278.media_preview_config",
];

/// The shorter side of the PNG the UI gets, in pixels: the largest avatar
/// drawn is a sender's beside their message, 41 logical pixels, on a
/// display scaled to 200 %, and a little over.
const SIDE: u32 = 96;
/// The most bytes a thumbnail may have; a larger one is neither kept nor
/// decoded. The SDK reads an answer's whole body first, as it does every
/// answer's.
const MAX_BYTES: usize = 8 * 1024 * 1024;
/// How many avatars one account fetches at a time.
const AT_A_TIME: usize = 4;
/// How long one avatar's request may take. The SDK gives media none.
const TIMEOUT: Duration = Duration::from_secs(30);
/// How long fetching an encrypted file may take. The one file fetched so is
/// a bundle of room keys (MSC4268), which the SDK waits for while the
/// account joins a room and takes no other command, and which the inviter
/// chose the server of. One given up on is asked for again later.
const FILE_TIMEOUT: Duration = Duration::from_secs(60);
/// The longest a request waits before it takes a slot, in milliseconds.
const SPREAD_MS: u32 = 1000;

/// An avatar, as the UI names it: an interned key, never the `mxc://` URI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AvatarKey(pub u64);

/// What stands for a room or a person where no image does.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Face {
    /// The avatar, if there is one.
    pub avatar: Option<AvatarKey>,
    /// The room's or the user's colour seed: the same for one ID in every
    /// account and every run.
    pub seed: u64,
}

impl std::fmt::Debug for Face {
    /// Without the seed, which is made from an identifier.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Face")
            .field("avatar", &self.avatar)
            .finish_non_exhaustive()
    }
}

/// The colour seed of a Matrix ID (UC-7): the hue, a whole degree of the
/// colour circle from the first eight bytes of the ID's BLAKE3 hash, as D106
/// made it, plus 360 times the hash's ninth byte, whose high and low four
/// bits are levels of relative lightness and chroma. The seed's width is no
/// privacy boundary (D120): it never leaves the process, going from the
/// account's actor to the interface and into no log, snapshot or file, and
/// all anyone outside sees of it is the colour drawn, one of the palette's
/// few dozen whatever the seed's width. Public for the interface, which
/// colours an @-mention's pill by the ID its link names (D116).
pub fn seed(id: &str) -> u64 {
    let hash = blake3::hash(id.as_bytes());
    let bytes = hash.as_bytes();
    let mut first = [0_u8; 8];
    first.copy_from_slice(&bytes[..8]);
    u64::from_le_bytes(first) % 360 + 360 * u64::from(bytes[8])
}

/// The account's own profile.
#[derive(Clone, PartialEq, Eq)]
pub struct Profile {
    /// Its display name, if it set one.
    pub display_name: Option<String>,
    /// Its user ID, as text to show in the account's own places only. It is
    /// in no snapshot, label or log.
    pub user_id: String,
    /// Its avatar and colour seed.
    pub face: Face,
}

impl std::fmt::Debug for Profile {
    /// Without the name and the user ID.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Profile").finish_non_exhaustive()
    }
}

/// An avatar's bytes: a PNG kyubi wrote.
#[derive(Clone, PartialEq, Eq)]
pub struct AvatarImage(pub Arc<[u8]>);

impl std::fmt::Debug for AvatarImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AvatarImage")
            .field("len", &self.0.len())
            .finish()
    }
}

/// One avatar the UI draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AvatarWant {
    /// The avatar.
    pub avatar: AvatarKey,
    /// The room it is shown for: the room itself, or the one whose member
    /// or sender it is. `None` for the account's own avatar, and only for
    /// that.
    pub room: Option<RoomKey>,
}

/// Fetches media from the authenticated endpoints and from no other: a
/// homeserver without them gives no media
/// ([privacy-and-security.md](../../../../docs/privacy-and-security.md#matrix-leak-controls);
/// Q73). The SDK's own fetcher falls back to the endpoints anyone may read.
/// An encrypted file is decrypted here, as that fetcher does: the SDK asks
/// for the room keys of shared history (MSC4268) this way.
#[derive(Clone, Copy, Debug)]
pub struct AuthenticatedMedia {
    /// How long an encrypted file may take.
    file_timeout: Duration,
}

impl AuthenticatedMedia {
    /// A fetcher that gives up on an encrypted file after `file_timeout`.
    pub const fn with_file_timeout(file_timeout: Duration) -> Self {
        Self { file_timeout }
    }
}

impl Default for AuthenticatedMedia {
    fn default() -> Self {
        Self::with_file_timeout(FILE_TIMEOUT)
    }
}

/// Why [`AuthenticatedMedia`] gives no media.
#[derive(Clone, Copy, Debug, thiserror::Error)]
enum NotFetched {
    #[error("the homeserver has no authenticated media endpoints")]
    Unauthenticated,
    #[error("the thumbnail is too large")]
    TooLarge,
    #[error("the encrypted file took too long")]
    TimedOut,
}

impl From<NotFetched> for matrix_sdk::Error {
    fn from(why: NotFetched) -> Self {
        Self::UnknownError(Box::new(why))
    }
}

impl MediaFetcher for AuthenticatedMedia {
    fn fetch_media_content<'a>(
        &'a self,
        client: &'a Client,
        request: &'a MediaRequestParameters,
    ) -> BoxFuture<'a, matrix_sdk::Result<Vec<u8>>> {
        // No timeout on a request, as the SDK's own fetcher has none: the
        // avatars and `file_timeout` each bound the whole wait, the SDK's
        // retries included.
        let config = client.request_config().timeout(Some(Duration::MAX));
        self.fetch_media_content_with_config(client, request, config)
    }

    fn fetch_media_content_with_config<'a>(
        &'a self,
        client: &'a Client,
        request: &'a MediaRequestParameters,
        config: RequestConfig,
    ) -> BoxFuture<'a, matrix_sdk::Result<Vec<u8>>> {
        Box::pin(async move {
            let versions = client.supported_versions().await?;
            if !get_content::v1::Request::PATH_BUILDER.is_supported(&versions) {
                return Err(NotFetched::Unauthenticated.into());
            }
            let uri = match &request.source {
                MediaSource::Plain(uri) => uri,
                MediaSource::Encrypted(file) => {
                    let request = get_content::v1::Request::from_uri(&file.url)?;
                    let sent = client.send(request).with_request_config(config);
                    let answer = tokio::time::timeout(self.file_timeout, sent)
                        .await
                        .map_err(|_elapsed| NotFetched::TimedOut)??;
                    return decrypted(answer.file, file);
                }
            };
            if let MediaFormat::Thumbnail(settings) = &request.format {
                let mut request = get_content_thumbnail::v1::Request::from_uri(
                    uri,
                    settings.width,
                    settings.height,
                )?;
                request.method = Some(settings.method.clone());
                request.animated = Some(settings.animated);
                let file = client.send(request).with_request_config(config).await?.file;
                if file.len() > MAX_BYTES {
                    return Err(NotFetched::TooLarge.into());
                }
                Ok(file)
            } else {
                let request = get_content::v1::Request::from_uri(uri)?;
                Ok(client.send(request).with_request_config(config).await?.file)
            }
        })
    }
}

/// The plain bytes of an encrypted file's `content`, which must have the
/// hash the event gives.
fn decrypted(content: Vec<u8>, file: &EncryptedFile) -> matrix_sdk::Result<Vec<u8>> {
    let mut plain = Vec::with_capacity(content.len());
    let mut content = Cursor::new(content);
    AttachmentDecryptor::new(&mut content, file.clone().into())?.read_to_end(&mut plain)?;
    Ok(plain)
}

/// How one avatar's load ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Loaded,
    Held,
    Failed,
    Refused,
}

impl Outcome {
    const fn name(self) -> &'static str {
        match self {
            Self::Loaded => "loaded",
            Self::Held => "held",
            Self::Failed => "failed",
            Self::Refused => "refused",
        }
    }
}

/// What decides whether a place's avatars load, but for whose server each
/// is on.
struct Rules {
    autoload: Read<Autoload>,
    other_servers: Read<bool>,
    previews: MediaPreviews,
    invite_avatars: InviteAvatars,
    join_rule: JoinRule,
    membership: Option<Membership>,
}

/// The account's avatar loads. They end when this is stopped or dropped:
/// none outlives the actor.
pub struct Avatars {
    loader: Loader,
    tasks: JoinSet<()>,
}

impl Avatars {
    /// The avatar loads of the account `acct`, whose client is `client`,
    /// with its room-scope settings route.
    #[must_use]
    pub fn new(
        client: Client,
        acct: AcctId,
        keys: Keys,
        events: mpsc::UnboundedSender<AccountEvent>,
        settings: Option<RoomSettingsLookups>,
    ) -> Self {
        Self {
            loader: Loader {
                client,
                acct,
                keys,
                events,
                settings,
                slots: Arc::new(Semaphore::new(AT_A_TIME)),
                own: Arc::default(),
            },
            tasks: JoinSet::new(),
        }
    }

    /// Starts loading `wants`. The rules are read once for each room, and
    /// again before each request.
    pub fn load(&mut self, wants: Vec<AvatarWant>) {
        while self.tasks.try_join_next().is_some() {}
        let mut places: HashMap<Option<RoomKey>, Vec<AvatarKey>> = HashMap::new();
        for want in wants {
            places.entry(want.room).or_default().push(want.avatar);
        }
        for (room, avatars) in places {
            let loader = self.loader.clone();
            self.tasks.spawn(
                async move { loader.load_for(room, avatars).await }
                    .instrument(tracing::Span::current()),
            );
        }
    }

    /// Ends every load, and returns once none holds the client any more.
    pub async fn stop(&mut self) {
        self.tasks.shutdown().await;
    }

    /// Reads the account's own profile, first as the store remembers its
    /// avatar and then from its homeserver, and tells the UI each time.
    pub fn own_profile(&self) -> impl Future<Output = ()> + Send + use<> {
        let loader = self.loader.clone();
        async move { loader.own_profile().await }
    }
}

/// What one load needs.
#[derive(Clone)]
struct Loader {
    client: Client,
    acct: AcctId,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    settings: Option<RoomSettingsLookups>,
    slots: Arc<Semaphore>,
    /// The account's own avatar, the one that may be asked for without a
    /// room.
    own: Arc<Mutex<Option<AvatarKey>>>,
}

impl Loader {
    /// Loads the avatars shown for one room, or the account's own.
    async fn load_for(&self, room: Option<RoomKey>, avatars: Vec<AvatarKey>) {
        let Some(rules) = self.rules(room).await else {
            return;
        };
        let rules = &rules;
        futures_util::future::join_all(avatars.into_iter().map(async |avatar| {
            let outcome = self.load_one(room, avatar, rules).await;
            tracing::debug!(name: log_events::ACCOUNT_AVATAR, outcome = outcome.name());
        }))
        .await;
    }

    /// Loads one avatar and tells the UI: from the account's media cache,
    /// or else from its homeserver.
    ///
    /// A request waits first, for a time of its own and then for a free
    /// slot. The time is drawn for each, so the accounts that show one room
    /// do not ask for its avatars together or in one order (D11). The rules
    /// are read again after the wait: a setting, the membership or the
    /// homeserver's setting may have changed meanwhile.
    async fn load_one(&self, room: Option<RoomKey>, avatar: AvatarKey, rules: &Rules) -> Outcome {
        let Some(uri) = self.keys.avatar_uri(avatar) else {
            return Outcome::Failed;
        };
        if !self.allows(room, avatar, &uri, rules) {
            return Outcome::Held;
        }
        let request = MediaRequestParameters {
            source: MediaSource::Plain(uri.clone()),
            format: MediaFormat::Thumbnail(MediaThumbnailSettings::new(uint!(96), uint!(96))),
        };
        if let Some(bytes) = self.cached(&request).await {
            return self.show(avatar, bytes).await;
        }
        let wait = random_seed().map_or(SPREAD_MS, |seed| delay_in(seed, 0, SPREAD_MS));
        tokio::time::sleep(Duration::from_millis(wait.into())).await;
        let Ok(_slot) = self.slots.acquire().await else {
            return Outcome::Failed;
        };
        let Some(rules) = self.rules(room).await else {
            return Outcome::Held;
        };
        if !self.allows(room, avatar, &uri, &rules) {
            return Outcome::Held;
        }
        let media = self.client.media();
        let fetched = tokio::time::timeout(TIMEOUT, media.get_media_content(&request, true));
        let Ok(Ok(bytes)) = fetched.await else {
            return Outcome::Failed;
        };
        self.show(avatar, bytes).await
    }

    /// The thumbnail in the account's own media cache, if it is there.
    async fn cached(&self, request: &MediaRequestParameters) -> Option<Vec<u8>> {
        let store = self.client.media_store().lock().await.ok()?;
        store.get_media_content(request).await.ok().flatten()
    }

    /// Makes the interface's PNG of `bytes` and sends it.
    async fn show(&self, avatar: AvatarKey, bytes: Vec<u8>) -> Outcome {
        let png = tokio::task::spawn_blocking(move || kyubi_media::avatar_png(&bytes, SIDE)).await;
        let Ok(Ok(png)) = png else {
            return Outcome::Refused;
        };
        let _gone = self.events.send(AccountEvent::Avatar {
            avatar,
            image: AvatarImage(Arc::from(png)),
        });
        Outcome::Loaded
    }

    /// Whether `avatar`, shown in `room`, loads under `rules`: the core's
    /// answer. Without a room it is the account's own avatar or nothing.
    fn allows(
        &self,
        room: Option<RoomKey>,
        avatar: AvatarKey,
        uri: &MxcUri,
        rules: &Rules,
    ) -> bool {
        if room.is_none() && *self.own() != Some(avatar) {
            return false;
        }
        let own_server = self
            .client
            .user_id()
            .map_or_default(|user| user.server_name().as_bytes().to_vec());
        media_loads(&MediaItem {
            autoload: copied(&rules.autoload),
            previews: rules.previews,
            invite_avatars: rules.invite_avatars,
            join_rule: rules.join_rule,
            membership: rules.membership,
            kind: MediaKind::Avatar,
            own_server: own_media_server(item_server(uri), &own_server),
            other_servers: copied(&rules.other_servers),
            clicked: false,
        })
    }

    fn own(&self) -> MutexGuard<'_, Option<AvatarKey>> {
        self.own.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The rules of `room`, or of the account's own avatar; `None` for a
    /// room the client does not know.
    async fn rules(&self, room: Option<RoomKey>) -> Option<Rules> {
        let Some(key) = room else {
            return Some(self.own_rules().await);
        };
        let room = self.client.get_room(&self.keys.room_id(key)?)?;
        Some(self.room_rules(&room).await)
    }

    /// The rules of a room the client knows.
    async fn room_rules(&self, room: &Room) -> Rules {
        let (autoload, other_servers) = match &self.settings {
            None => (Read::Absent, Read::Absent),
            Some(lookups) => {
                let inputs = room_settings::read_inputs(&self.client, room).await;
                reads(
                    lookups
                        .ask(&self.acct.to_string(), &inputs, &wanted())
                        .await,
                )
            }
        };
        let [name, unstable] = PREVIEW_CONFIG;
        let here = room_config(room, name).await;
        let here_unstable = room_config(room, unstable).await;
        let (global, global_unstable) = self.global_config().await;
        Rules {
            autoload,
            other_servers,
            previews: homeserver_previews(
                field(here.as_ref(), "media_previews"),
                field(here_unstable.as_ref(), "media_previews"),
                field(global.as_ref(), "media_previews"),
                field(global_unstable.as_ref(), "media_previews"),
            ),
            invite_avatars: homeserver_invite_avatars(
                field(here.as_ref(), "invite_avatars"),
                field(here_unstable.as_ref(), "invite_avatars"),
                field(global.as_ref(), "invite_avatars"),
                field(global_unstable.as_ref(), "invite_avatars"),
            ),
            join_rule: room_settings::join_rule(room.join_rule().as_ref()),
            membership: Some(membership(room.state())),
        }
    }

    /// The rules of the account's own avatar. It is in no room, and
    /// `media_loads` has no input for that but one that waits for a click.
    /// The owner asked for the accounts' avatars in the navigator
    /// (2026-12-16), so it is passed as an item of a private room the
    /// account has joined: `never` holds it back and `joined` does not.
    /// Q160 asks whether that is the rule, and then it is the core's to say.
    async fn own_rules(&self) -> Rules {
        let (autoload, other_servers) = match &self.settings {
            None => (Read::Absent, Read::Absent),
            Some(lookups) => reads(lookups.ask_account(&self.acct.to_string(), &wanted()).await),
        };
        let (global, global_unstable) = self.global_config().await;
        Rules {
            autoload,
            other_servers,
            previews: homeserver_previews(
                None,
                None,
                field(global.as_ref(), "media_previews"),
                field(global_unstable.as_ref(), "media_previews"),
            ),
            invite_avatars: InviteAvatars::On,
            join_rule: JoinRule::Invite,
            membership: Some(Membership::Joined),
        }
    }

    /// The contents of the account's own media setting on the homeserver,
    /// under its two names, from the store.
    async fn global_config(&self) -> (Option<Value>, Option<Value>) {
        let account = self.client.account();
        let read = async |name: &str| {
            let content = account
                .account_data_raw(GlobalAccountDataEventType::from(name))
                .await
                .ok()
                .flatten()?;
            content.deserialize_as_unchecked::<Value>().ok()
        };
        let [name, unstable] = PREVIEW_CONFIG;
        (read(name).await, read(unstable).await)
    }

    /// [`Avatars::own_profile`].
    async fn own_profile(&self) {
        let Some(user) = self.client.user_id().map(ToOwned::to_owned) else {
            return;
        };
        let account = self.client.account();
        let tell = |display_name: Option<String>, avatar: Option<&MxcUri>| {
            let face = self.keys.user_face(&user, avatar);
            *self.own() = face.avatar;
            let _gone = self.events.send(AccountEvent::Profile(Profile {
                display_name,
                user_id: user.to_string(),
                face,
            }));
        };
        let cached = account.get_cached_avatar_url().await.ok().flatten();
        tell(None, cached.as_deref());
        let Ok(avatar) = account.get_avatar_url().await else {
            return;
        };
        let name = account.get_display_name().await.ok().flatten();
        tell(name, avatar.as_deref());
    }
}

/// The two settings a lookup asks for.
fn wanted() -> [String; 2] {
    [AUTOLOAD.to_owned(), AUTOLOAD_OTHER_SERVERS.to_owned()]
}

/// The content of a room's media setting under `name`, from the store.
async fn room_config(room: &Room, name: &str) -> Option<Value> {
    let event = room
        .account_data(RoomAccountDataEventType::from(name))
        .await
        .ok()
        .flatten()?;
    event.get_field::<Value>("content").ok().flatten()
}

/// What a lookup's answer read. A lookup that gave none is as one that gave
/// nothing readable.
fn reads(values: Option<Vec<Option<Value>>>) -> (Read<Autoload>, Read<bool>) {
    let mut values = values.unwrap_or_default().into_iter();
    let autoload = values.next().flatten();
    let other = values.next().flatten();
    (
        match autoload.as_ref().and_then(Value::as_str) {
            Some("never") => Read::Value(Autoload::Never),
            Some("joined") => Read::Value(Autoload::Joined),
            Some("all") => Read::Value(Autoload::All),
            _ => Read::Failed,
        },
        other
            .as_ref()
            .and_then(Value::as_bool)
            .map_or(Read::Failed, Read::Value),
    )
}

/// The core's `Read` is not `Clone`.
fn copied<T: Copy>(read: &Read<T>) -> Read<T> {
    match read {
        Read::Value(value) => Read::Value(*value),
        Read::Failed => Read::Failed,
        Read::Absent => Read::Absent,
    }
}

/// A content's string field.
fn field<'a>(content: Option<&'a Value>, name: &str) -> Option<&'a str> {
    content?.get(name)?.as_str()
}

/// The server name of an `mxc://` URI, as bytes; empty for a URI that names
/// none.
fn item_server(uri: &MxcUri) -> &[u8] {
    uri.server_name()
        .map_or(&[], |server| server.as_str().as_bytes())
}

#[cfg(test)]
mod tests {
    use kyubi_core::notify::Read;
    use kyubi_core::settings::Autoload;
    use matrix_sdk::ruma::{MxcUri, mxc_uri};
    use serde_json::json;

    use super::{item_server, reads, seed};

    #[test]
    fn a_seed_is_the_same_for_one_id_and_not_for_another() {
        assert_eq!(seed("@ada:example.org"), seed("@ada:example.org"));
        assert_ne!(seed("@ada:example.org"), seed("@bob:example.org"));
        assert!(seed("@ada:example.org") < 92_160);
    }

    /// UC-7: the hue is D106's, from the first eight bytes, and the levels
    /// are the ninth byte, so a seed's remainder by 360 is the hue it had.
    #[test]
    fn a_seed_keeps_its_hue_and_takes_its_levels_from_the_ninth_byte() {
        for id in ["@ada:example.org", "!room:example.org", "@bob:example.org"] {
            let hash = blake3::hash(id.as_bytes());
            let bytes = hash.as_bytes();
            let mut first = [0_u8; 8];
            first.copy_from_slice(&bytes[..8]);
            assert_eq!(seed(id) % 360, u64::from_le_bytes(first) % 360);
            assert_eq!(seed(id) / 360, u64::from(bytes[8]));
        }
    }

    #[test]
    fn a_lookup_that_answers_nothing_reads_as_failed() {
        assert!(matches!(reads(None), (Read::Failed, Read::Failed)));
        assert!(matches!(
            reads(Some(vec![Some(json!("joined")), Some(json!(true))])),
            (Read::Value(Autoload::Joined), Read::Value(true))
        ));
        assert!(matches!(
            reads(Some(vec![Some(json!("sometimes")), Some(json!("yes"))])),
            (Read::Failed, Read::Failed)
        ));
    }

    #[test]
    fn a_media_uri_names_its_server() {
        assert_eq!(
            item_server(mxc_uri!("mxc://media.example.org/abc")),
            b"media.example.org"
        );
        assert_eq!(item_server(<&MxcUri>::from("https://example.org/abc")), b"");
    }
}
