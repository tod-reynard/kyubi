// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests that no link names a server of the user's other accounts, whatever
//! it is for, and that `privacy.links.own_server` is read and kept (D1320, B1680). The
//! account that is asked is the mock client's, on `localhost`; the user has
//! another on `second.test`, in another profile. What a copied link names
//! without either is tested in `tests/permalink.rs`.

use matrix_sdk::ruma::events::AnySyncStateEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::JoinedRoomBuilder;
use serde_json::json;

use super::super::mentions::{self, DraftMention, DraftText, MentionTo};
use super::super::own_users::OwnUsers;
use super::super::rows::Keys;
use super::*;

const ROOM: &str = "!tea:hs.test";

fn state(kind: &str, key: &str, content: &serde_json::Value) -> Raw<AnySyncStateEvent> {
    let event = json!({
        "type": kind,
        "event_id": format!("$state-{kind}-{}:hs.test", key.len()),
        "sender": "@example:localhost",
        "state_key": key,
        "origin_server_ts": 1_700_000_000_000_u64,
        "content": content,
    });
    Raw::new(&event).expect("JSON").cast_unchecked()
}

/// A room of the mock client with `members` besides itself and the main
/// address `alias`, and the keys of an account with `privacy.links.own_server` at
/// `own`. The homeserver does not say who is in the room.
async fn room(
    members: &[&str],
    alias: Option<&str>,
    own: Option<&'static str>,
) -> (MatrixMockServer, Room, Keys) {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let joined = json!({ "membership": "join" });
    let members = ["@example:localhost"].iter().chain(members);
    let mut builder = JoinedRoomBuilder::new(room_id!("!tea:hs.test"));
    for member in members {
        builder = builder.add_state_event(state("m.room.member", member, &joined));
    }
    if let Some(alias) = alias {
        let content = json!({ "alias": alias });
        builder = builder.add_state_event(state("m.room.canonical_alias", "", &content));
    }
    let room = server.sync_room(&client, builder).await;

    let users = OwnUsers::new();
    let [first, second] = [(); 2].map(|()| AcctId::new_random());
    users.record(first, "home", user_id!("@example:localhost"));
    users.record(second, "work", user_id!("@other:second.test"));
    let (settings, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            if let Some(lookup) = request.into_lookup() {
                let keys = lookup.keys.iter();
                let value =
                    |key: &String| (key == "privacy.links.own_server").then(|| own.map(Into::into));
                let answer = keys.map(|key| value(key).flatten()).collect();
                let _answered = lookup.reply.send(answer);
            }
        }
    });
    let keys = Keys::default();
    let link_servers = keys.link_servers();
    link_servers.tell(first, Some(settings), Some(users.profile("home")));
    (server, room, keys)
}

/// The servers and whether the user is asked.
async fn named_for(room: &Room, keys: &Keys, purpose: Purpose) -> (Vec<String>, bool) {
    let named = keys.link_servers().of_room(room, purpose).await;
    let named = named.expect("the store answers");
    let servers = named.servers.iter().map(ToString::to_string).collect();
    (servers, named.asks)
}

fn servers(names: &[&str]) -> Vec<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

const PURPOSES: [Purpose; 4] = [
    Purpose::Copied,
    Purpose::Sent,
    Purpose::SentByAny,
    Purpose::Listed,
];

/// The server of an account in another profile is the user's own too, for
/// whatever the link is.
#[tokio::test(flavor = "multi_thread")]
async fn no_link_names_the_server_of_another_of_the_users_accounts() {
    let members = ["@other:second.test", "@b:second.test", "@a:one.test"];
    let (_server, room, keys) = room(&members, None, None).await;
    for purpose in PURPOSES {
        let named = named_for(&room, &keys, purpose).await;
        assert_eq!(named, (servers(&["one.test"]), false), "{purpose:?}");
    }
}

/// Where nobody else is known, and the homeserver does not say who is there, a
/// copied link asks first, and names the asking account's server alone. So do
/// a message of that account and a space's entry without a question, since both
/// name their sender. A message that another account may send names none.
#[tokio::test(flavor = "multi_thread")]
async fn with_the_users_own_servers_alone_it_depends_on_who_is_named_anyway() {
    let (_server, room, keys) = room(&["@other:second.test"], None, Some("ask")).await;
    let own = || servers(&["localhost"]);
    for (purpose, named) in [
        (Purpose::Copied, (own(), true)),
        (Purpose::Sent, (own(), false)),
        (Purpose::SentByAny, (Vec::new(), false)),
        (Purpose::Listed, (own(), true)),
    ] {
        assert_eq!(named_for(&room, &keys, purpose).await, named, "{purpose:?}");
    }
}

/// `privacy.links.own_server` is the setting that is read, and each value does what it
/// says. A space's entry has a server whatever it says.
#[tokio::test(flavor = "multi_thread")]
async fn the_setting_says_whether_the_own_server_may_be_named() {
    let (_server, room_never, keys) = room(&[], None, Some("never")).await;
    for purpose in [Purpose::Copied, Purpose::Sent, Purpose::SentByAny] {
        let named = named_for(&room_never, &keys, purpose).await;
        assert_eq!(named, (Vec::new(), false), "{purpose:?}");
    }
    let listed = named_for(&room_never, &keys, Purpose::Listed).await;
    assert_eq!(listed.0, servers(&["localhost"]));

    let (_server, room, keys) = room(&["@other:second.test"], None, Some("allow")).await;
    let named = named_for(&room, &keys, Purpose::Copied).await;
    assert_eq!(named, (servers(&["localhost", "second.test"]), false));
}

/// The link that a mention of the room is sent as: by this account, and by any.
async fn mentioned(room: &Room, keys: &Keys) -> (Option<String>, MentionTo) {
    let key = keys.room(room.room_id());
    let draft = DraftText {
        text: "Tea".to_owned(),
        mentions: vec![DraftMention {
            range: 0..3,
            to: MentionTo::Room(key),
        }],
        ..DraftText::default()
    };
    let client = room.client();
    let sent = mentions::resolve(&client, keys, &draft).await;
    let carried = mentions::carried(&client, keys, draft).await;
    let to = carried.mentions.into_iter().next().expect("the mention").to;
    (
        sent.named.into_iter().next().and_then(|named| named.href),
        to,
    )
}

/// A message to several rooms may be sent by another account, which a server in
/// it would tie to this one. And under `never` a room is not named by an
/// address on the user's own server either.
#[tokio::test(flavor = "multi_thread")]
async fn a_mentioned_room_names_no_server_that_its_sender_does_not() {
    let bare = format!("https://matrix.to/#/{ROOM}");
    let (_server, unknown, keys) = room(&[], None, None).await;
    let (sent, carried) = mentioned(&unknown, &keys).await;
    assert_eq!(sent, Some(format!("{bare}?via=localhost")));
    assert_eq!(carried, MentionTo::Link(bare.clone()));

    let alias = Some("#tea:second.test");
    let by_alias = "https://matrix.to/#/%23tea:second.test".to_owned();
    for (own, link) in [
        ("ask", by_alias.clone()),
        ("allow", by_alias),
        ("never", bare),
    ] {
        let (_server, room, keys) = room(&[], alias, Some(own)).await;
        let (sent, carried) = mentioned(&room, &keys).await;
        assert_eq!(sent, Some(link.clone()), "{own}");
        assert_eq!(carried, MentionTo::Link(link), "{own}");
    }
}
