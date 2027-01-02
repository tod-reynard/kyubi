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
//! Which one is fetched next, and which no longer wait where too many do, is
//! `kyubi_core::avatar_queue`'s to say (D1155): what the last frame drew goes
//! first. Each load holds a `Place` in the account's `Line`. One whose
//! image is in the store takes a place in a second line to be decoded, so it
//! goes in the same order and never waits for the homeserver.
//!
//! No `mxc://` URI, user ID or room ID crosses to the UI or into a log.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read as _};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use eyeball::SharedObservable;
use futures_util::future::BoxFuture;
use kyubi_core::avatar_queue::{Ask, Queue, Run, Want};
use kyubi_core::egress::MediaKind;
use kyubi_core::timing::delay_in;
use kyubi_decoder::{Kind, NotDecoded};
use matrix_sdk::config::RequestConfig;
use matrix_sdk::media::{
    MediaFetcher, MediaFormat, MediaRequestParameters, MediaThumbnailSettings,
};
use matrix_sdk::ruma::api::Metadata as _;
use matrix_sdk::ruma::api::client::authenticated_media::{get_content, get_content_thumbnail};
use matrix_sdk::ruma::events::room::{EncryptedFile, MediaSource};
use matrix_sdk::ruma::{MxcUri, uint};
use matrix_sdk::{Client, TransmissionProgress};
use matrix_sdk_base::crypto::AttachmentDecryptor;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
use tracing::Instrument as _;

use super::actor::AccountEvent;
use super::linked::Linked;
use super::media_rules::{MediaGate, Rules};
use super::pictures::Pictures;
use super::received::{Body, is_place, keep, kept};
use super::room_settings::RoomSettingsLookups;
use super::rows::{Keys, RoomKey};
use crate::log_events;
use crate::storage::AcctId;
use crate::storage::keys::random_seed;

/// The shorter side of the PNG the UI gets, in pixels: the largest avatar
/// drawn is a sender's beside their message, 41 logical pixels, on a
/// display scaled to 200 %, and a little over.
const SIDE: u32 = 96;
/// The most bytes a thumbnail may have; a larger one is neither kept nor
/// decoded. The SDK reads an answer's whole body first, as it does every
/// answer's.
const MAX_BYTES: usize = 8 * 1024 * 1024;
/// How long one avatar's request may take. The SDK gives media none.
const TIMEOUT: Duration = Duration::from_secs(30);
/// How long fetching an encrypted file may take: an image's preview (D190),
/// or a bundle of room keys (MSC4268), which the SDK waits for while the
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
    /// Whether it is drawn with the outline of a person: for people, and for
    /// a room that is a direct chat with one (D1380).
    pub person: bool,
    /// The room's or the user's colour seed: the same for one ID in every
    /// account and every run.
    pub seed: u64,
}

impl std::fmt::Debug for Face {
    /// Without the seed, which is made from an identifier.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Face")
            .field("avatar", &self.avatar)
            .field("person", &self.person)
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
    /// Whether the homeserver may be asked for one that the account's media
    /// store lacks. Not for every link that names somebody (D713).
    pub asks: bool,
}

/// What the UI says of an avatar that a frame draws and that it has no image
/// of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarAsk {
    /// The avatar.
    pub want: AvatarWant,
    /// Whether it is asked for: for the first time, or again since a setting
    /// or the account's state changed. Otherwise an earlier frame asked, and
    /// this one draws it too.
    pub anew: bool,
}

impl AvatarWant {
    /// The want as the core knows it.
    const fn to_core(self) -> Want {
        Want {
            avatar: self.avatar.0,
            room: match self.room {
                Some(room) => Some(room.0),
                None => None,
            },
            asks: self.asks,
        }
    }

    /// The want the core names.
    fn from_core(want: Want) -> Self {
        Self {
            avatar: AvatarKey(want.avatar),
            room: want.room.map(RoomKey),
            asks: want.asks,
        }
    }
}

/// The loads of one account that wait or ask the homeserver.
#[derive(Clone, Default)]
struct Line(Arc<Mutex<Lined>>);

#[derive(Default)]
struct Lined {
    queue: Queue,
    /// What tells each load that waits that its turn has come. One that is
    /// dropped says that the load was put off.
    turns: HashMap<(AvatarWant, u64), oneshot::Sender<()>>,
}

impl Lined {
    /// Tells every load whose turn it is.
    fn go_on(&mut self) {
        while let Some(run) = self.queue.next() {
            if let Some(turn) = self.turns.remove(&key(run)) {
                // One that is ending gives its place up by itself.
                let _ending = turn.send(());
            }
        }
    }
}

/// What names a load among the turns.
fn key(run: Run) -> (AvatarWant, u64) {
    (AvatarWant::from_core(run.want), run.number)
}

impl Line {
    fn lined(&self) -> MutexGuard<'_, Lined> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes what one frame drew: the places of the loads to begin, and the
    /// wants that no longer wait.
    fn ask(&self, asks: &[AvatarAsk]) -> (Vec<Place>, Vec<AvatarWant>) {
        let asks: Vec<Ask> = asks
            .iter()
            .map(|ask| Ask {
                want: ask.want.to_core(),
                anew: ask.anew,
            })
            .collect();
        let mut lined = self.lined();
        let asked = lined.queue.ask(&asks);
        let put_off: Vec<AvatarWant> = asked
            .put_off
            .into_iter()
            .map(AvatarWant::from_core)
            .collect();
        if !put_off.is_empty() {
            // A want has one load at most in the queue, and this is before
            // the new ones are added.
            let gone: HashSet<AvatarWant> = put_off.iter().copied().collect();
            lined.turns.retain(|(want, _), _| !gone.contains(want));
        }
        let begin = asked
            .begin
            .into_iter()
            .map(|run| {
                let (tell, turn) = oneshot::channel();
                lined.turns.insert(key(run), tell);
                Place {
                    line: self.clone(),
                    run,
                    turn,
                    ended: None,
                }
            })
            .collect();
        (begin, put_off)
    }

    /// Takes `want` in, behind what the last frame drew, which is `screen`.
    /// None if it is here already. Names those that no longer wait.
    fn enter(&self, want: AvatarWant, screen: &[AvatarAsk]) -> (Option<Place>, Vec<AvatarWant>) {
        let (mut begin, put_off) = self.ask(&[AvatarAsk { want, anew: true }]);
        self.follow(screen);
        (begin.pop(), put_off)
    }

    /// Takes what one frame drew, and begins no load for it: what of it waits
    /// here goes first.
    fn follow(&self, screen: &[AvatarAsk]) {
        let still: Vec<AvatarAsk> = screen
            .iter()
            .map(|ask| AvatarAsk {
                anew: false,
                ..*ask
            })
            .collect();
        // One that is drawn still is never added, so none is put off.
        let _none = self.ask(&still);
    }

    /// Ends those of `wants` that wait here.
    fn give_up(&self, wants: &[AvatarWant]) {
        if wants.is_empty() {
            return;
        }
        let gone: HashSet<&AvatarWant> = wants.iter().collect();
        let mut lined = self.lined();
        let runs: Vec<(AvatarWant, u64)> = lined
            .turns
            .keys()
            .filter(|(want, _)| gone.contains(want))
            .copied()
            .collect();
        for (want, number) in runs {
            lined.turns.remove(&(want, number));
            let run = Run {
                want: want.to_core(),
                number,
            };
            lined.queue.ended(run, true);
        }
        lined.go_on();
    }

    fn ended(&self, run: Run, came: bool) -> bool {
        let mut lined = self.lined();
        lined.turns.remove(&key(run));
        let once_more = lined.queue.ended(run, came);
        lined.go_on();
        once_more
    }
}

/// One load's place in its account's line. It is given up when this is
/// dropped, so a load that is stopped or panics holds up no other.
struct Place {
    line: Line,
    run: Run,
    turn: oneshot::Receiver<()>,
    /// Whether to ask once more, once the place was given up.
    ended: Option<bool>,
}

impl Place {
    fn want(&self) -> AvatarWant {
        AvatarWant::from_core(self.run.want)
    }

    /// Waits until this load may ask the homeserver. It may not once it was
    /// put off.
    async fn turn(&mut self) -> bool {
        let waits = {
            let mut lined = self.line.lined();
            let waits = lined.queue.ready(self.run);
            lined.go_on();
            waits
        };
        waits && (&mut self.turn).await.is_ok()
    }

    /// Waits until this load was put off. Only for one that is not ready.
    async fn put_off(&mut self) {
        let _closed = (&mut self.turn).await;
    }

    /// Gives the place up; `came` says whether the image did. Says whether to
    /// ask for it once more if it does not come. Only the first call counts.
    fn end(&mut self, came: bool) -> bool {
        match self.ended {
            Some(once_more) => once_more,
            None => *self.ended.insert(self.line.ended(self.run, came)),
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        // Nobody is left to ask once more.
        let _unasked = self.end(true);
    }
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
    #[error("the file is not the one that was sent")]
    Altered,
    #[error("no server has the name in the file's address")]
    NoServer,
}

impl From<NotFetched> for matrix_sdk::Error {
    fn from(why: NotFetched) -> Self {
        Self::UnknownError(Box::new(why))
    }
}

/// Whether [`AuthenticatedMedia`] gave no media because a thumbnail was over
/// its limit.
pub(super) fn over_limit(error: &matrix_sdk::Error) -> bool {
    let matrix_sdk::Error::UnknownError(why) = error else {
        return false;
    };
    matches!(why.downcast_ref(), Some(NotFetched::TooLarge))
}

/// Whether [`AuthenticatedMedia`] gave no media because an encrypted file did
/// not have the hash its event gives.
pub(super) fn altered(error: &matrix_sdk::Error) -> bool {
    let matrix_sdk::Error::UnknownError(why) = error else {
        return false;
    };
    matches!(why.downcast_ref(), Some(NotFetched::Altered))
}

impl MediaFetcher for AuthenticatedMedia {
    fn fetch_media_content<'a>(
        &'a self,
        client: &'a Client,
        request: &'a MediaRequestParameters,
        progress: Option<SharedObservable<TransmissionProgress>>,
    ) -> BoxFuture<'a, matrix_sdk::Result<Vec<u8>>> {
        // No timeout on a request, as the SDK's own fetcher has none: the
        // avatars and `file_timeout` each bound the whole wait, the SDK's
        // retries included.
        let config = client.request_config().timeout(Some(Duration::MAX));
        self.fetch_media_content_with_config(client, request, config, progress)
    }

    fn fetch_media_content_with_config<'a>(
        &'a self,
        client: &'a Client,
        request: &'a MediaRequestParameters,
        config: RequestConfig,
        progress: Option<SharedObservable<TransmissionProgress>>,
    ) -> BoxFuture<'a, matrix_sdk::Result<Vec<u8>>> {
        Box::pin(async move {
            // Kyubi's own name for a place in the store, which no event has a
            // reason to give (B889).
            if is_place(request) {
                return Err(NotFetched::NoServer.into());
            }
            let versions = client.supported_versions().await?;
            if !get_content::v1::Request::PATH_BUILDER.is_supported(&versions) {
                return Err(NotFetched::Unauthenticated.into());
            }
            let uri = match &request.source {
                MediaSource::Plain(uri) => uri,
                MediaSource::Encrypted(file) => {
                    let request = get_content::v1::Request::from_uri(&file.url)?;
                    let sent = client
                        .send(request)
                        .with_request_config(config)
                        .with_recv_progress_observable_opt(progress);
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
                let file = client
                    .send(request)
                    .with_request_config(config)
                    .with_recv_progress_observable_opt(progress)
                    .await?
                    .file;
                if file.len() > MAX_BYTES {
                    return Err(NotFetched::TooLarge.into());
                }
                Ok(file)
            } else {
                let request = get_content::v1::Request::from_uri(uri)?;
                Ok(client
                    .send(request)
                    .with_request_config(config)
                    .with_recv_progress_observable_opt(progress)
                    .await?
                    .file)
            }
        })
    }
}

/// The plain bytes of an encrypted file's `content`, which must have the
/// hash the event gives.
fn decrypted(content: Vec<u8>, file: &EncryptedFile) -> matrix_sdk::Result<Vec<u8>> {
    let mut plain = Vec::with_capacity(content.len());
    let mut content = Cursor::new(content);
    // Bytes in memory are always read, so an error is the wrong hash.
    AttachmentDecryptor::new(&mut content, file.clone().into())?
        .read_to_end(&mut plain)
        .map_err(|_wrong_hash| NotFetched::Altered)?;
    Ok(plain)
}

/// Whether `plain` is the content of the encrypted `file`, by the hash the
/// event gives of it encrypted. The cipher is a stream, so to decrypt the
/// plain bytes is to encrypt them; that they then do not have the hash is
/// expected, and `read_to_end` keeps what it read.
pub(super) fn is_content_of(plain: &[u8], file: &EncryptedFile) -> bool {
    let mut encrypted = Vec::with_capacity(plain.len());
    let mut reader = Cursor::new(plain);
    let Ok(mut cipher) = AttachmentDecryptor::new(&mut reader, file.clone().into()) else {
        return false;
    };
    let _not_the_hash = cipher.read_to_end(&mut encrypted);
    decrypted(encrypted, file).is_ok()
}

/// How one avatar's load ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Loaded,
    Held,
    Failed,
    Refused,
    PutOff,
}

impl Outcome {
    const fn name(self) -> &'static str {
        match self {
            Self::Loaded => "loaded",
            Self::Held => "held",
            Self::Failed => "failed",
            Self::Refused => "refused",
            Self::PutOff => "put-off",
        }
    }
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
        pictures: Pictures,
    ) -> Self {
        Self {
            loader: Loader {
                gate: MediaGate::new(client.clone(), acct, keys.clone(), settings),
                acct,
                linked: None,
                client,
                keys,
                events,
                line: Line::default(),
                stored: Line::default(),
                screen: Arc::default(),
                own: Arc::default(),
                pictures,
            },
            tasks: JoinSet::new(),
        }
    }

    /// Records the account's own display name in `linked`, once it is known
    /// (D590).
    #[must_use]
    pub fn recording(mut self, linked: Option<Linked>) -> Self {
        self.loader.linked = linked;
        self
    }

    /// Takes what one frame drew and lacks, and starts the loads it asks for.
    /// The rules are read once for each room, and again before each request.
    pub fn load(&mut self, asks: &[AvatarAsk]) {
        while self.tasks.try_join_next().is_some() {}
        let (begin, put_off) = self.loader.line.ask(asks);
        self.loader.stored.give_up(&put_off);
        self.loader.stored.follow(asks);
        *self.loader.screen() = asks.into();
        self.loader.tell_put_off(put_off);
        let mut rooms: HashMap<(Option<RoomKey>, bool), Vec<Place>> = HashMap::new();
        for place in begin {
            let want = place.want();
            rooms.entry((want.room, want.asks)).or_default().push(place);
        }
        for ((room, _), places) in rooms {
            let loader = self.loader.clone();
            self.tasks.spawn(
                async move { loader.load_for(room, places).await }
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
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    gate: MediaGate,
    /// Every load, and whose turn it is to ask the homeserver.
    line: Line,
    /// Those whose image is in the store, and whose turn it is to be decoded.
    stored: Line,
    /// What the last frame drew and lacked.
    screen: Arc<Mutex<Arc<[AvatarAsk]>>>,
    /// The account's own avatar, the one that may be asked for without a
    /// room.
    own: Arc<Mutex<Option<AvatarKey>>>,
    pictures: Pictures,
    acct: AcctId,
    /// Where the account's own display name is recorded.
    linked: Option<Linked>,
}

impl Loader {
    /// Loads the avatars shown for one room, or the account's own.
    async fn load_for(&self, room: Option<RoomKey>, places: Vec<Place>) {
        let rules = self.gate.rules(room).await;
        let rules = rules.as_ref();
        futures_util::future::join_all(
            places
                .into_iter()
                .map(async |place| self.load_until_told(place, rules).await),
        )
        .await;
    }

    /// Loads one avatar, and once more where it was asked for anew after the
    /// rules were read and did not come.
    async fn load_until_told(&self, mut place: Place, rules: Option<&Rules>) {
        let want = place.want();
        let mut outcome = self.load_one(&mut place, rules).await;
        loop {
            tracing::debug!(name: log_events::ACCOUNT_AVATAR, outcome = outcome.name());
            let came = outcome == Outcome::Loaded;
            if !place.end(came) || came {
                return;
            }
            let (mut begin, put_off) = self.line.ask(&[AvatarAsk { want, anew: true }]);
            self.stored.give_up(&put_off);
            self.tell_put_off(put_off);
            let Some(next) = begin.pop() else {
                return;
            };
            place = next;
            let rules = self.gate.rules(want.room).await;
            outcome = self.load_one(&mut place, rules.as_ref()).await;
        }
    }

    /// Tells the UI which wants no longer wait.
    fn tell_put_off(&self, wants: Vec<AvatarWant>) {
        if !wants.is_empty() {
            let _gone = self.events.send(AccountEvent::AvatarsPutOff { wants });
        }
    }

    /// Loads one avatar and tells the UI: from the account's media cache,
    /// or else from its homeserver.
    ///
    /// A request waits first, for a time of its own and then for its turn.
    /// The time is drawn for each, so the accounts that show one room do not
    /// ask for the avatars on the screen together or in one order (D11). The
    /// rules are read again after the wait: a setting, the membership or the
    /// homeserver's setting may have changed meanwhile.
    async fn load_one(&self, place: &mut Place, rules: Option<&Rules>) -> Outcome {
        let AvatarWant { avatar, room, asks } = place.want();
        let Some(rules) = rules else {
            return Outcome::Held;
        };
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
        if kept(&self.client, &request).await.is_some() {
            let (stored, put_off) = self.stored.enter(place.want(), &self.screen().clone());
            self.tell_put_off(put_off);
            let Some(mut stored) = stored else {
                // It is being decoded.
                return Outcome::PutOff;
            };
            let may = tokio::select! {
                biased;
                () = place.put_off() => false,
                may = stored.turn() => may,
            };
            if !may {
                return Outcome::PutOff;
            }
            // Read only now, so that those that wait hold no images.
            if let Some(bytes) = kept(&self.client, &request).await {
                return self.show(avatar, Arc::new(bytes)).await;
            }
        }
        if !asks {
            return Outcome::Held;
        }
        let wait = random_seed().map_or(SPREAD_MS, |seed| delay_in(seed, 0, SPREAD_MS));
        tokio::time::sleep(Duration::from_millis(wait.into())).await;
        if !place.turn().await {
            return Outcome::PutOff;
        }
        let Some(rules) = self.gate.rules(room).await else {
            return Outcome::Held;
        };
        if !self.allows(room, avatar, &uri, &rules) {
            return Outcome::Held;
        }
        let media = self.client.media();
        // Not kept by the SDK: `keep` asks the core first (D841).
        let fetched = tokio::time::timeout(TIMEOUT, media.get_media_content(&request, false));
        let Ok(Ok(bytes)) = fetched.await else {
            return Outcome::Failed;
        };
        // Decoding may wait for another account's pictures, and no request
        // of this one may (D134). Whether the image comes is not known yet.
        place.end(false);
        let body = Body::fetched(self.acct, &request, Arc::new(bytes));
        keep(&self.client, &body).await;
        self.show(avatar, Arc::clone(body.bytes())).await
    }

    /// Makes the interface's PNG of `bytes` and sends it.
    async fn show(&self, avatar: AvatarKey, bytes: Arc<Vec<u8>>) -> Outcome {
        let made = self.pictures.picture(Kind::Avatar, SIDE, bytes).await;
        let small = match made {
            Ok(made) => made.image,
            Err(NotDecoded::Refused) => return Outcome::Refused,
            Err(NotDecoded::Unavailable) => return Outcome::Failed,
        };
        let Ok(png) = kyubi_media::avatar_png(small) else {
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
        self.gate.allows(MediaKind::Avatar, uri, rules, false)
    }

    fn screen(&self) -> MutexGuard<'_, Arc<[AvatarAsk]>> {
        self.screen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn own(&self) -> MutexGuard<'_, Option<AvatarKey>> {
        self.own.lock().unwrap_or_else(PoisonError::into_inner)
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
        let name = account.get_display_name().await;
        if let (Some(linked), Ok(name)) = (&self.linked, &name) {
            linked.record_name(self.acct, name.as_deref());
        }
        let name = name.ok().flatten();
        tell(name, avatar.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt as _;

    use super::{AvatarAsk, AvatarKey, AvatarWant, Line, Place, seed};

    fn asks(avatars: std::ops::Range<u64>) -> Vec<AvatarAsk> {
        avatars
            .map(|avatar| AvatarAsk {
                want: AvatarWant {
                    avatar: AvatarKey(avatar),
                    room: None,
                    asks: true,
                },
                anew: true,
            })
            .collect()
    }

    /// Whether it is this load's turn, for one that waits.
    fn has_turn(place: &mut Place) -> bool {
        (&mut place.turn).now_or_never().is_some_and(|t| t.is_ok())
    }

    /// Takes `places` to where each waits for its turn, and says how many
    /// have it.
    fn all_ready(places: &mut [Place]) -> usize {
        for place in &mut *places {
            let first = place.turn().now_or_never();
            assert_ne!(first, Some(false), "none is put off");
            if first == Some(true) {
                // Asked again below, where an answered turn says no more.
                place.turn = answered();
            }
        }
        places
            .iter_mut()
            .filter_map(|p| has_turn(p).then_some(()))
            .count()
    }

    fn answered() -> tokio::sync::oneshot::Receiver<()> {
        let (tell, turn) = tokio::sync::oneshot::channel();
        assert!(tell.send(()).is_ok());
        turn
    }

    /// A load that is stopped or panics gives its place to the next.
    #[test]
    fn a_dropped_load_lets_the_next_one_go() {
        let line = Line::default();
        let (mut places, put_off) = line.ask(&asks(0..6));
        assert_eq!(put_off, []);
        assert_eq!(all_ready(&mut places), 4);
        let mut waiting = places.split_off(4);
        assert!(!waiting.iter_mut().any(has_turn));
        let stopped = places.pop();
        drop(stopped);
        assert_eq!(
            waiting
                .iter_mut()
                .filter_map(|p| has_turn(p).then_some(()))
                .count(),
            1
        );
        let panicking = places.pop();
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _held = panicking;
            std::panic::resume_unwind(Box::new(()));
        }));
        assert!(caught.is_err());
        // The one that had its turn before says no more.
        let second = waiting.pop();
        assert!(second.is_some_and(|mut p| has_turn(&mut p)));
    }

    /// What is taken in late goes behind what the last frame drew, and what
    /// gives up is never told to go.
    #[test]
    fn what_enters_late_goes_behind_the_screen() {
        let line = Line::default();
        let screen = asks(0..4);
        let mut shown: Vec<Place> = Vec::new();
        for ask in &screen {
            shown.extend(line.enter(ask.want, &screen).0);
        }
        let mut passed: Vec<Place> = Vec::new();
        for ask in asks(10..20) {
            passed.extend(line.enter(ask.want, &screen).0);
        }
        assert_eq!((shown.len(), passed.len()), (4, 10));
        {
            let mut lined = line.lined();
            for place in passed.iter().chain(&shown) {
                lined.queue.ready(place.run);
            }
            lined.go_on();
        }
        assert!(shown.iter_mut().all(has_turn), "though ready last");
        let gone: Vec<AvatarWant> = passed.iter().skip(1).map(Place::want).collect();
        line.give_up(&gone);
        drop(shown);
        let turns: Vec<bool> = passed.iter_mut().map(has_turn).collect();
        assert_eq!(turns.iter().filter(|turn| **turn).count(), 1);
        assert_eq!(turns.first(), Some(&true));
        let again = gone
            .first()
            .map(|want| line.enter(*want, &screen).0.is_some());
        assert_eq!(again, Some(true), "it may come in again at once");
    }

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
}
