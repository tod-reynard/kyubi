// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of how a direct chat is drawn (D1380), from a started actor
//! against matrix-sdk's `MatrixMockServer`: when a room's entry says that it
//! is drawn as a person, and whose picture it has. All of it comes from what
//! the syncs bring, and the server is asked for nobody's profile.
//! Every identifier is synthetic.

use kyubi_matrix::account::rows::RoomEntry;
use serde_json::{Value, json};

use crate::latest_names::{Running, member, sync, text};
use crate::room_list_whole::state;

const ROOM: &str = "!direct:hs.test";
const ME: &str = "@alice:hs.test";
const HANA: &str = "@hana:hs.test";
const KEN: &str = "@ken:hs.test";
const BOT: &str = "@bot:hs.test";

/// The pictures of the tests: Hana's, another of hers, and one that is
/// nobody's.
const FACE: &str = "mxc://hs.test/hana";
const NEW_FACE: &str = "mxc://hs.test/hana-again";
const PHOTO: &str = "mxc://hs.test/a-garden";

/// Whether a room is drawn as a person, and whether it has a picture.
fn drawn(room: &RoomEntry) -> (bool, bool) {
    (room.face.person, room.face.avatar.is_some())
}

/// `user`'s member event with the picture `avatar`, the `n`th of the test.
fn pictured(user: &str, avatar: &str, n: u64) -> Value {
    let mut event = member(ROOM, user, Some(user), "join", n);
    event["content"]["avatar_url"] = json!(avatar);
    event
}

fn room_picture(url: &str) -> Value {
    state(ROOM, "m.room.avatar", "", json!({ "url": url }))
}

/// The first answer of a test: the room with `members` people and `state`,
/// which `m.direct` names for `direct`.
fn first(members: u64, mut state_of_it: Vec<Value>, direct: &[&str]) -> Value {
    state_of_it.extend([
        state(ROOM, "m.room.create", "", json!({ "room_version": "11" })),
        member(ROOM, ME, Some("Alice"), "join", 1),
    ]);
    let mut answer = sync(ROOM, members, &state_of_it, &[text(ME, 1)], 1);
    let named: serde_json::Map<String, Value> = direct
        .iter()
        .map(|user| ((*user).to_owned(), json!([ROOM])))
        .collect();
    answer["extensions"] = json!({ "account_data": { "global": [
        { "type": "m.direct", "content": named },
    ] } });
    answer
}

/// `answer` with the members the homeserver names the room by.
fn by(mut answer: Value, heroes: &[(&str, Option<&str>)]) -> Value {
    let heroes: Vec<Value> = heroes
        .iter()
        .map(|(user, avatar)| json!({ "user_id": user, "avatar_url": avatar }))
        .collect();
    answer["rooms"][ROOM]["heroes"] = json!(heroes);
    answer
}

/// A chat without a name has its person's picture. It becomes a room once
/// somebody else joins, without the picture of either, and a person again
/// when they leave. When the other has left too, it stays the chat with them.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_with_one_person_is_drawn_as_them() {
    let mut running = Running::start("direct-one").await;
    let answer = by(first(2, vec![], &[HANA]), &[(HANA, Some(FACE))]);
    running.until(answer, drawn, &(true, true)).await;

    let joined = sync(ROOM, 3, &[member(ROOM, KEN, None, "join", 2)], &[], 2);
    let answer = by(joined, &[(HANA, Some(FACE)), (KEN, None)]);
    running.until(answer, drawn, &(false, false)).await;

    let left = sync(ROOM, 2, &[member(ROOM, KEN, None, "leave", 3)], &[], 3);
    let answer = by(left, &[(HANA, Some(FACE))]);
    running.until(answer, drawn, &(true, true)).await;

    // As somebody else, it would have no picture.
    let gone = sync(
        ROOM,
        1,
        &[member(ROOM, HANA, None, "leave", 4)],
        &[text(ME, 4)],
        4,
    );
    let answer = by(gone, &[(HANA, Some(FACE))]);
    let said = |room: &RoomEntry| (drawn(room), room.latest.as_ref().map(|l| l.body.clone()));
    let hello = Some("hello".to_owned());
    running.until(answer, said, &((true, true), hello)).await;
    running.stop().await;
}

/// A homeserver names nobody in a room that has a name, as bridges give
/// their chats. The person is whom `m.direct` names, with the picture of
/// their member event, and the same picture on the room changes nothing,
/// where another makes it a room. A bridge's bot is nobody.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_a_bridge_named_is_drawn_as_its_person() {
    let mut running = Running::start("direct-bridged").await;
    let start = vec![
        state(ROOM, "m.room.name", "", json!({ "name": "Hana (bridged)" })),
        state(
            ROOM,
            "io.element.functional_members",
            "",
            json!({ "service_members": [BOT] }),
        ),
        member(ROOM, BOT, Some("Bridge"), "join", 2),
        pictured(HANA, FACE, 3),
    ];
    running
        .until(first(3, start, &[HANA]), drawn, &(true, true))
        .await;
    let theirs = running.rooms[0].face.avatar;

    let picture = |room: &RoomEntry| (room.face.person, room.face.avatar);
    let answer = sync(ROOM, 3, &[room_picture(PHOTO)], &[], 2);
    running.until(answer, drawn, &(false, true)).await;
    assert_ne!(running.rooms[0].face.avatar, theirs, "the photo is shown");

    let answer = sync(ROOM, 3, &[room_picture(FACE)], &[], 3);
    running.until(answer, picture, &(true, theirs)).await;

    // The person changes theirs, and the bridge the room's after it.
    let answer = sync(ROOM, 3, &[pictured(HANA, NEW_FACE, 4)], &[], 4);
    running.until(answer, picture, &(false, theirs)).await;
    let answer = sync(ROOM, 3, &[room_picture(NEW_FACE)], &[], 5);
    running.until(answer, drawn, &(true, true)).await;
    assert_ne!(running.rooms[0].face.avatar, theirs, "the new picture");

    // An empty address takes the room's picture away.
    let now = running.rooms[0].face.avatar;
    let mut answer = sync(ROOM, 3, &[room_picture("")], &[text(HANA, 6)], 6);
    answer["rooms"][ROOM]["avatar"] = json!(null);
    let heard = |room: &RoomEntry| (picture(room), room.latest.as_ref().is_some_and(by_hana));
    running.until(answer, heard, &((true, now), true)).await;
    running.stop().await;
}

fn by_hana(latest: &kyubi_matrix::account::latest::Latest) -> bool {
    latest.by.as_ref().and_then(|by| by.display_name()) == Some(HANA)
}

/// Where the person `m.direct` names left and somebody else is there, whom
/// the homeserver does not name, the chat is a room and has nobody's
/// picture.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_is_never_drawn_as_somebody_who_was_replaced() {
    let mut running = Running::start("direct-replaced").await;
    let start = vec![
        state(ROOM, "m.room.name", "", json!({ "name": "Tea" })),
        pictured(HANA, FACE, 2),
    ];
    running
        .until(first(2, start, &[HANA]), drawn, &(true, true))
        .await;
    let gone = member(ROOM, HANA, None, "leave", 3);
    let answer = sync(ROOM, 2, &[gone], &[], 2);
    running.until(answer, drawn, &(false, false)).await;
    running.stop().await;
}

/// A bridge's bot that wrote nothing lately has no member event in the store,
/// and is nobody all the same. Once it is known to have left, whoever is there
/// counts.
#[tokio::test(flavor = "multi_thread")]
async fn a_bridges_bot_is_nobody_before_it_is_heard_of() {
    let mut running = Running::start("direct-bot").await;
    let start = vec![
        state(ROOM, "m.room.name", "", json!({ "name": "Hana (bridged)" })),
        state(
            ROOM,
            "io.element.functional_members",
            "",
            json!({ "service_members": [BOT] }),
        ),
        pictured(HANA, FACE, 2),
    ];
    running
        .until(first(3, start, &[HANA]), drawn, &(true, true))
        .await;
    let gone = member(ROOM, BOT, None, "leave", 3);
    let answer = sync(ROOM, 3, &[gone], &[], 2);
    running.until(answer, drawn, &(false, false)).await;
    running.stop().await;
}

/// A chat that `m.direct` names for the bridge's bot, or for the account
/// itself, is not drawn as either while somebody else is there.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_is_never_drawn_as_a_bot_or_the_account_beside_a_person() {
    for named in [BOT, ME] {
        let mut running = Running::start("direct-other").await;
        let start = || {
            vec![
                state(ROOM, "m.room.name", "", json!({ "name": "Tea" })),
                state(
                    ROOM,
                    "io.element.functional_members",
                    "",
                    json!({ "service_members": [BOT] }),
                ),
                pictured(BOT, PHOTO, 2),
            ]
        };
        let said = |room: &RoomEntry| (drawn(room), room.direct);
        let answer = first(3, start(), &[named]);
        running.until(answer, said, &((false, false), true)).await;
        running.stop().await;
    }
}

/// A chat that `m.direct` names for two people, or for an email address, and
/// a room of two that it does not name, are rooms. The same room becomes a
/// person once the account data names it for them, with no other news.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_chat_named_for_one_person_is_drawn_as_them() {
    for named in [&[HANA, KEN] as &[&str], &["hana@mail.test"], &[]] {
        let mut running = Running::start("direct-named").await;
        let answer = by(first(2, vec![], named), &[(HANA, Some(FACE))]);
        let said = |room: &RoomEntry| (drawn(room), room.direct);
        let expected = ((false, false), !named.is_empty());
        running.until(answer, said, &expected).await;

        let mut answer = first(2, vec![], &[HANA]);
        answer["pos"] = json!("p2");
        answer["rooms"] = json!({});
        running.until(answer, drawn, &(true, true)).await;
        running.stop().await;
    }
}
