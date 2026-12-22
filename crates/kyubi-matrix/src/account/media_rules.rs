// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether one media item of the account loads without a click
//! ([privacy-and-security.md, Matrix leak controls](../../../../docs/privacy-and-security.md#matrix-leak-controls)):
//! what the core's `media_loads` reads, gathered from the settings, the
//! homeserver's `m.media_preview_config` and the room. The avatars
//! (`avatars.rs`) and the image previews (`previews.rs`) both ask here.

use kyubi_core::egress::{MediaItem, MediaKind, media_loads, own_media_server};
use kyubi_core::notify::Read;
use kyubi_core::room_list::Membership;
use kyubi_core::settings::{
    Autoload, InviteAvatars, JoinRule, MediaPreviews, homeserver_invite_avatars,
    homeserver_previews,
};
use matrix_sdk::ruma::MxcUri;
use matrix_sdk::ruma::events::{GlobalAccountDataEventType, RoomAccountDataEventType};
use matrix_sdk::{Client, Room};
use serde_json::Value;

use super::actor::membership;
use super::room_settings::{self, LookupFor, RoomSettingsLookups};
use super::rows::{Keys, RoomKey};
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

/// What decides whether a place's media loads, but for whose server each
/// is on.
pub(super) struct Rules {
    autoload: Read<Autoload>,
    other_servers: Read<bool>,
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
        }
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
        media_loads(&MediaItem {
            autoload: copied(&rules.autoload),
            previews: rules.previews,
            invite_avatars: rules.invite_avatars,
            join_rule: rules.join_rule,
            membership: rules.membership,
            kind,
            own_server: own_media_server(item_server(uri), &own_server),
            other_servers: copied(&rules.other_servers),
            clicked,
        })
    }

    /// The rules of `room`, or of the account's own avatar; `None` for a
    /// room the client does not know.
    pub(super) async fn rules(&self, room: Option<RoomKey>) -> Option<Rules> {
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
                let inputs = room_settings::read_inputs(&self.client, room, LookupFor::Room).await;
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

    use super::{item_server, reads};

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
