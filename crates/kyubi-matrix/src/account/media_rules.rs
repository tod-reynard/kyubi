// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether one media item of the account loads without a click
//! ([privacy-and-security.md, Matrix leak controls](../../../../docs/privacy-and-security.md#matrix-leak-controls)):
//! what the core's `media_loads` reads, gathered from the settings, the
//! homeserver's `m.media_preview_config` and the room. The avatars
//! (`avatars.rs`) and the image previews (`previews.rs`) both ask here.

use kyubi_core::egress::{MediaItem, MediaKind, media_loads, own_media_server};
use kyubi_core::media_limits::{self, MediaLimits, MediaNumbers};
use kyubi_core::notify::Read;
use kyubi_core::room_list::Membership;
use kyubi_core::settings::{
    Autoload, InviteAvatars, JoinRule, MediaPreviews, RawSetting, homeserver_invite_avatars,
    homeserver_previews,
};
use matrix_sdk::media::MediaRequestParameters;
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::events::{GlobalAccountDataEventType, RoomAccountDataEventType};
use matrix_sdk::ruma::{MxcUri, RoomId};
use matrix_sdk::{Client, Room};
use serde_json::{Map, Value};

use super::actor::membership;
use super::lending::{self, Loan};
use super::previews::uri;
use super::room_settings::{self, RoomInputs, RoomSettingsLookups};
use super::rows::{Keys, RoomKey};
use crate::key_pool::Seat;
use crate::storage::AcctId;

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

/// How large a file may be to be shown (D1202), in the order of
/// [`MediaNumbers`], with what counts where a lookup gives no number.
const LIMITS: [(&str, u32); 6] = [
    ("messages.media_limits.auto_mb", media_limits::AUTO_MB),
    ("messages.media_limits.largest_mb", media_limits::LARGEST_MB),
    ("messages.media_limits.svg_mb", media_limits::SVG_MB),
    (
        "messages.media_limits.svg_seconds",
        media_limits::SVG_SECONDS,
    ),
    (
        "messages.media_limits.text_preview_kb",
        media_limits::TEXT_PREVIEW_KB,
    ),
    ("messages.media_limits.text_mb", media_limits::TEXT_MB),
];

/// What decides whether a place's media loads, but for whose server each
/// is on.
pub(super) struct Rules {
    autoload: Read<Autoload>,
    other_servers: Read<bool>,
    /// How large what loads may be.
    pub(super) limits: MediaLimits,
    previews: MediaPreviews,
    invite_avatars: InviteAvatars,
    join_rule: JoinRule,
    membership: Option<Membership>,
}

/// Reads the rules of the account's media, and asks the core.
#[derive(Clone)]
pub(super) struct MediaGate {
    client: Client,
    acct: AcctId,
    keys: Keys,
    settings: Option<RoomSettingsLookups>,
    /// The account's place beside the others of its profile (D1205).
    seat: Option<Seat>,
}

impl MediaGate {
    /// The gate of the account `acct`, whose client is `client`, with its
    /// room-scope settings route.
    pub(super) const fn new(
        client: Client,
        acct: AcctId,
        keys: Keys,
        settings: Option<RoomSettingsLookups>,
    ) -> Self {
        Self {
            client,
            acct,
            keys,
            settings,
            seat: None,
        }
    }

    /// The same for an account that has `seat` beside the others of its
    /// profile.
    pub(super) fn with_seat(self, seat: Option<Seat>) -> Self {
        Self { seat, ..self }
    }

    /// The file `request` names, where another account of the profile has it
    /// and the profile shares what its accounts downloaded (D1205). To ask in
    /// the place of a request that the rules of `room` allow, and of no
    /// other. Where others were asked in vain the rules are read once more,
    /// for the user may have changed them meanwhile.
    pub(super) async fn lent(
        &self,
        request: &MediaRequestParameters,
        room: RoomKey,
        clicked: bool,
    ) -> Loan {
        if !matches!(request.source, MediaSource::Encrypted(_)) || !self.shares(room).await {
            return Loan::Nobody;
        }
        let Some(seat) = &self.seat else {
            return Loan::Nobody;
        };
        if let Some(bytes) = lending::borrowed(seat, request).await {
            return Loan::File(bytes);
        }
        match self.rules(Some(room)).await {
            Some(rules) if self.allows(MediaKind::Media, uri(&request.source), &rules, clicked) => {
                Loan::Nobody
            }
            _ => Loan::Held,
        }
    }

    /// Whether the profile's accounts share what they downloaded, and there
    /// is another one to ask.
    async fn shares(&self, room: RoomKey) -> bool {
        let (Some(seat), Some(lookups)) = (&self.seat, &self.settings) else {
            return false;
        };
        let Some(id) = self.keys.room_id(room) else {
            return false;
        };
        if seat.lender(&[]).is_none() {
            return false;
        }
        let inputs = self.inputs(&id).await;
        let keys = [lending::SHARE.to_owned()];
        let acct = self.acct.to_string();
        lending::shares(lookups.ask(&acct, &inputs, &keys).await)
    }

    /// What the settings of the room `id` are read by.
    async fn inputs(&self, id: &RoomId) -> RoomInputs {
        match self.client.get_room(id) {
            Some(room) => room_settings::read_inputs(&self.client, &room).await,
            None => room_settings::stranger_inputs(&self.client, id).await,
        }
    }

    /// The account.
    pub(super) const fn acct(&self) -> AcctId {
        self.acct
    }

    /// The account's keys.
    pub(super) const fn keys(&self) -> &Keys {
        &self.keys
    }

    /// Whether a drawing in a message's own text is drawn under `rules`: the
    /// core's answer for a file of the account's own server, since no server
    /// is asked for it (D932). `clicked` says that the user asked for it.
    pub(super) fn allows_drawing(rules: &Rules, clicked: bool) -> bool {
        media_loads(&item(rules, MediaKind::Media, true, clicked))
    }

    /// Whether the `kind` of item at `uri` loads under `rules`: the core's
    /// answer. `clicked` says that the user asked for this item.
    pub(super) fn allows(
        &self,
        kind: MediaKind,
        uri: &MxcUri,
        rules: &Rules,
        clicked: bool,
    ) -> bool {
        let own_server = self
            .client
            .user_id()
            .map_or_default(|user| user.server_name().as_bytes().to_vec());
        let own_server = own_media_server(item_server(uri), &own_server);
        media_loads(&item(rules, kind, own_server, clicked))
    }

    /// The rules of `room`, or of the account's own avatar; `None` for a key
    /// that names no room. A room the client does not know is one the
    /// account reads without being in it (D730).
    pub(super) async fn rules(&self, room: Option<RoomKey>) -> Option<Rules> {
        let Some(key) = room else {
            return Some(self.own_rules().await);
        };
        let id = self.keys.room_id(key)?;
        Some(match self.client.get_room(&id) {
            Some(room) => self.room_rules(&room).await,
            None => self.stranger_rules(&id).await,
        })
    }

    /// How large a file shown in `room` may be (D1202); `None` for a key that
    /// names no room.
    pub(super) async fn limits(&self, room: RoomKey) -> Option<MediaLimits> {
        let id = self.keys.room_id(room)?;
        let Some(lookups) = &self.settings else {
            return Some(MediaLimits::defaults());
        };
        let inputs = self.inputs(&id).await;
        Some(self.read(lookups, &inputs).await.2)
    }

    /// The rules of a room the client does not know. The user's settings are
    /// read as of any room: its own table, its spaces' and the conditions
    /// that hold in it. The account has no media setting on the homeserver
    /// for it, only the global one. Its join rule and a membership are not
    /// known, so a homeserver's `private` holds its media back, and under
    /// `joined` they wait for a click (EG-24).
    async fn stranger_rules(&self, room: &RoomId) -> Rules {
        let (autoload, other_servers, limits) = match &self.settings {
            None => unset(),
            Some(lookups) => {
                let inputs = room_settings::stranger_inputs(&self.client, room).await;
                self.read(lookups, &inputs).await
            }
        };
        Rules {
            autoload,
            other_servers,
            limits,
            previews: self.account_previews().await,
            invite_avatars: InviteAvatars::On,
            join_rule: JoinRule::Other,
            membership: None,
        }
    }

    /// The settings in the room that `inputs` describe.
    async fn read(&self, lookups: &RoomSettingsLookups, inputs: &RoomInputs) -> Settings {
        let acct = self.acct.to_string();
        reads(lookups.ask(&acct, inputs, &wanted()).await)
    }

    /// The rules of a room the client knows.
    async fn room_rules(&self, room: &Room) -> Rules {
        let (autoload, other_servers, limits) = match &self.settings {
            None => unset(),
            Some(lookups) => {
                let inputs = room_settings::read_inputs(&self.client, room).await;
                self.read(lookups, &inputs).await
            }
        };
        let [name, unstable] = PREVIEW_CONFIG;
        let here = room_config(room, name).await;
        let here_unstable = room_config(room, unstable).await;
        let (global, global_unstable) = self.global_config().await;
        Rules {
            autoload,
            other_servers,
            limits,
            previews: homeserver_previews(
                here.field("media_previews"),
                here_unstable.field("media_previews"),
                global.field("media_previews"),
                global_unstable.field("media_previews"),
            ),
            invite_avatars: homeserver_invite_avatars(
                here.field("invite_avatars"),
                here_unstable.field("invite_avatars"),
                global.field("invite_avatars"),
                global_unstable.field("invite_avatars"),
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
        let (autoload, other_servers, limits) = match &self.settings {
            None => unset(),
            Some(lookups) => reads(lookups.ask_account(&self.acct.to_string(), &wanted()).await),
        };
        Rules {
            autoload,
            other_servers,
            limits,
            previews: self.account_previews().await,
            invite_avatars: InviteAvatars::On,
            join_rule: JoinRule::Invite,
            membership: Some(Membership::Joined),
        }
    }

    /// What the homeserver's media setting says of previews where no room's
    /// own is.
    async fn account_previews(&self) -> MediaPreviews {
        let (global, global_unstable) = self.global_config().await;
        homeserver_previews(
            RawSetting::Unset,
            RawSetting::Unset,
            global.field("media_previews"),
            global_unstable.field("media_previews"),
        )
    }

    /// What the account's own media setting on the homeserver holds, under
    /// its two names, from the store.
    async fn global_config(&self) -> (PreviewConfig, PreviewConfig) {
        let account = self.client.account();
        let read = async |name: &str| match account
            .account_data_raw(GlobalAccountDataEventType::from(name))
            .await
        {
            Ok(None) => PreviewConfig::Absent,
            Ok(Some(content)) => {
                PreviewConfig::of(content.deserialize_as_unchecked::<Value>().ok())
            }
            Err(_) => PreviewConfig::Unread,
        };
        let [name, unstable] = PREVIEW_CONFIG;
        (read(name).await, read(unstable).await)
    }
}

/// The core's form of an item under `rules`.
fn item(rules: &Rules, kind: MediaKind, own_server: bool, clicked: bool) -> MediaItem {
    MediaItem {
        autoload: copied(&rules.autoload),
        previews: rules.previews,
        invite_avatars: rules.invite_avatars,
        join_rule: rules.join_rule,
        membership: rules.membership,
        kind,
        own_server,
        other_servers: copied(&rules.other_servers),
        clicked,
    }
}

/// What a lookup reads: [`AUTOLOAD`], [`AUTOLOAD_OTHER_SERVERS`] and
/// [`LIMITS`].
type Settings = (Read<Autoload>, Read<bool>, MediaLimits);

/// The settings where there is nothing to read them from.
fn unset() -> Settings {
    (Read::Absent, Read::Absent, MediaLimits::defaults())
}

/// The settings a lookup asks for.
fn wanted() -> Vec<String> {
    let limits = LIMITS.iter().map(|(key, _)| *key);
    [AUTOLOAD, AUTOLOAD_OTHER_SERVERS]
        .into_iter()
        .chain(limits)
        .map(str::to_owned)
        .collect()
}

/// What reading one `m.media_preview_config` event gave. The three are kept
/// apart for the core (SR-19): only an event that is not there passes to the
/// next one.
enum PreviewConfig {
    /// There is no such event.
    Absent,
    /// The store did not answer, or the content is no JSON object.
    Unread,
    /// The event's content.
    Content(Map<String, Value>),
}

impl PreviewConfig {
    /// An event that is there, with its content where that parsed.
    fn of(content: Option<Value>) -> Self {
        match content {
            Some(Value::Object(content)) => Self::Content(content),
            _ => Self::Unread,
        }
    }

    /// What the event sets the property `name` to.
    fn field(&self, name: &str) -> RawSetting<'_> {
        match self {
            Self::Absent => RawSetting::Unset,
            Self::Unread => RawSetting::Unread,
            Self::Content(content) => match content.get(name) {
                None => RawSetting::Unset,
                Some(Value::String(text)) => RawSetting::Text(text),
                Some(_) => RawSetting::NotText,
            },
        }
    }
}

/// What a room's media setting under `name` holds, from the store.
async fn room_config(room: &Room, name: &str) -> PreviewConfig {
    match room
        .account_data(RoomAccountDataEventType::from(name))
        .await
    {
        Ok(None) => PreviewConfig::Absent,
        Ok(Some(event)) => PreviewConfig::of(event.get_field::<Value>("content").ok().flatten()),
        Err(_) => PreviewConfig::Unread,
    }
}

/// What a lookup's answer read. A lookup that gave none is as one that gave
/// nothing readable. A limit that gave no number is as one that nobody set.
fn reads(values: Option<Vec<Option<Value>>>) -> Settings {
    let mut values = values.unwrap_or_default().into_iter();
    let autoload = values.next().flatten();
    let other = values.next().flatten();
    let [
        auto_mb,
        largest_mb,
        svg_mb,
        svg_seconds,
        text_preview_kb,
        text_mb,
    ] = LIMITS.map(|(_, usual)| {
        let number = values.next().flatten().and_then(|value| value.as_u64());
        number.map_or(usual, |number| u32::try_from(number).unwrap_or(u32::MAX))
    });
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
        MediaLimits::of(MediaNumbers {
            auto_mb,
            largest_mb,
            svg_mb,
            svg_seconds,
            text_preview_kb,
            text_mb,
        }),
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

/// The server name of an `mxc://` URI, as bytes; empty for a URI that names
/// none.
fn item_server(uri: &MxcUri) -> &[u8] {
    uri.server_name()
        .map_or(&[], |server| server.as_str().as_bytes())
}

#[cfg(test)]
#[path = "media_rules_apart.rs"]
mod media_rules_apart;

#[cfg(test)]
mod tests {
    use kyubi_core::notify::Read;
    use kyubi_core::settings::{
        self, Autoload, InviteAvatars, MediaPreviews, homeserver_invite_avatars,
        homeserver_previews,
    };
    use matrix_sdk::ruma::{MxcUri, RoomId, mxc_uri, room_id};
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use serde_json::{Value, json};

    use super::{JoinRule, MediaGate, MediaKind, MediaLimits, PreviewConfig, item_server, reads};
    use crate::account::room_settings::{RoomRequest, RoomSettingsLookups};
    use crate::account::rows::Keys;
    use crate::storage::AcctId;

    #[test]
    fn a_lookup_that_answers_nothing_reads_as_failed() {
        assert!(matches!(reads(None), (Read::Failed, Read::Failed, _)));
        assert_eq!(reads(None).2, MediaLimits::defaults());
        assert!(matches!(
            reads(Some(vec![Some(json!("joined")), Some(json!(true))])),
            (Read::Value(Autoload::Joined), Read::Value(true), _)
        ));
        assert!(matches!(
            reads(Some(vec![Some(json!("sometimes")), Some(json!("yes"))])),
            (Read::Failed, Read::Failed, _)
        ));
    }

    /// Each limit has the number of its own setting, and one that gave none
    /// its default (D1202).
    #[test]
    fn a_limit_is_read_from_its_own_setting() {
        let read = |limits: [Value; 6]| {
            let media = [json!("joined"), json!(true)];
            let limits = reads(Some(media.into_iter().chain(limits).map(Some).collect())).2;
            [
                limits.auto_bytes(),
                limits.largest_bytes(),
                limits.svg_bytes(),
                limits.svg_ms(),
                limits.text_preview_bytes(),
                limits.text_bytes(),
            ]
        };
        let mib = 1024 * 1024;
        assert_eq!(
            read([3, 90, 5, 7, 300, 9].map(Value::from)),
            [3 * mib, 90 * mib, 5 * mib, 7_000, 300 * 1024, 9 * mib]
        );
        assert_eq!(
            read([
                json!(-3),
                json!(u64::MAX),
                json!("5"),
                json!(7),
                json!(null),
                json!(9)
            ]),
            [8 * mib, 256 * mib, mib, 7_000, 256 * 1024, 9 * mib]
        );
    }

    /// Bug B61, by the rule of the Matrix specification: an event's property
    /// that is there and is no recognised text is `off`, for the room and
    /// for the account; only one that is not there passes to the next event,
    /// and to `on` after the last. An event that could not be read is `off`
    /// (Q630).
    #[test]
    fn a_media_setting_that_is_not_text_is_off_and_not_unset() {
        use MediaPreviews::{Off, On, Private};
        let set = |value: Value| PreviewConfig::of(Some(json!({ "media_previews": value })));
        let previews = |room: &PreviewConfig, global: &PreviewConfig| {
            homeserver_previews(
                room.field("media_previews"),
                PreviewConfig::Absent.field("media_previews"),
                global.field("media_previews"),
                PreviewConfig::Absent.field("media_previews"),
            )
        };
        let absent = PreviewConfig::Absent;
        let empty = PreviewConfig::of(Some(json!({})));
        for value in [
            json!(false),
            json!(null),
            json!(1),
            json!(["on"]),
            json!("ON"),
        ] {
            for (room, global) in [
                (set(value.clone()), set(json!("on"))),
                (absent_again(), set(value.clone())),
            ] {
                assert!(matches!(previews(&room, &global), Off), "{value}");
            }
        }
        assert!(matches!(previews(&absent, &absent), On));
        assert!(matches!(previews(&empty, &set(json!("private"))), Private));
        assert!(matches!(
            previews(&set(json!("on")), &set(json!("off"))),
            On
        ));
        for unread in [
            PreviewConfig::Unread,
            PreviewConfig::of(None),
            PreviewConfig::of(Some(json!("on"))),
        ] {
            assert!(matches!(previews(&unread, &set(json!("on"))), Off));
            assert!(matches!(previews(&absent, &unread), Off));
        }
        let invites = PreviewConfig::of(Some(json!({ "invite_avatars": 0 })));
        assert!(matches!(
            homeserver_invite_avatars(
                absent.field("invite_avatars"),
                absent.field("invite_avatars"),
                invites.field("invite_avatars"),
                absent.field("invite_avatars"),
            ),
            InviteAvatars::Off
        ));
    }

    /// An event that is not there; the type is not `Clone`.
    fn absent_again() -> PreviewConfig {
        PreviewConfig::Absent
    }

    #[test]
    fn a_media_uri_names_its_server() {
        assert_eq!(
            item_server(mxc_uri!("mxc://media.example.org/abc")),
            b"media.example.org"
        );
        assert_eq!(item_server(<&MxcUri>::from("https://example.org/abc")), b"");
    }

    /// The media of a room the account only reads (D730) goes by the
    /// settings that hold in that room, as a public one, and by the
    /// homeserver's setting for an account that has said nothing of the room.
    #[tokio::test]
    async fn a_room_only_read_goes_by_its_own_settings() {
        let id: &RoomId = room_id!("!open:hs.test");
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let keys = Keys::default();
        let room = keys.room(id);
        let (route, mut asked) = RoomSettingsLookups::channel();
        let (told, mut lookups) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(lookup) = asked.recv().await.and_then(RoomRequest::into_lookup) {
                let _told = told.send((lookup.room_id, lookup.facts, lookup.graph.rooms.len()));
                let _answered = lookup
                    .reply
                    .send(vec![Some(json!("all")), Some(json!(true))]);
            }
        });
        let gate = MediaGate::new(client.clone(), AcctId::new_random(), keys, Some(route));
        let there = mxc_uri!("mxc://hs.test/item");

        let rules = gate.rules(Some(room)).await.expect("a room");
        let (asked_of, facts, nodes) = lookups.recv().await.expect("the settings are asked");
        assert!(asked_of.as_deref() == Some(id), "of the room itself");
        assert_eq!(nodes, 1);
        assert!(matches!(facts.join_rule, JoinRule::Other));
        assert!(matches!(facts.membership, settings::Membership::Other));
        assert!(gate.allows(MediaKind::Media, there, &rules, false));

        server
            .mock_sync()
            .ok_and_run(&client, |sync| {
                sync.add_custom_global_account_data(json!({
                    "type": "m.media_preview_config",
                    "content": { "media_previews": "private" },
                }));
            })
            .await;
        let rules = gate.rules(Some(room)).await.expect("a room");
        assert!(!gate.allows(MediaKind::Media, there, &rules, false));
        assert!(gate.allows(MediaKind::Media, there, &rules, true));
    }
}
