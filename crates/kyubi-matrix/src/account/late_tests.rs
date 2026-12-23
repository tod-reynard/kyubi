// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a room remembers of the keys that came and of what a reading
//! brought (D395), on events made by hand.

use std::sync::Arc;

use matrix_sdk::deserialized_responses::{
    AlgorithmInfo, DecryptedRoomEvent, EncryptionInfo, UnableToDecryptInfo, UnableToDecryptReason,
    VerificationState,
};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{event_id, owned_user_id, user_id};
use serde_json::{Value, json};

use super::*;

const PEER: &str = "@peer:example.org";

fn body(id: &str, sender: &str, kind: &str, content: &Value) -> Value {
    json!({
        "event_id": id,
        "sender": sender,
        "type": kind,
        "origin_server_ts": 1_000,
        "content": content,
        "room_id": "!room:example.org",
    })
}

/// A message of `session` that is not decrypted.
fn locked(id: &str, session: &str) -> TimelineEvent {
    let content = json!({
        "algorithm": "m.megolm.v1.aes-sha2",
        "ciphertext": "",
        "session_id": session,
    });
    TimelineEvent::from_utd(
        Raw::new(&body(id, PEER, "m.room.encrypted", &content))
            .unwrap()
            .cast_unchecked(),
        UnableToDecryptInfo {
            session_id: Some(session.to_owned()),
            reason: UnableToDecryptReason::MissingMegolmSession {
                withheld_code: None,
            },
        },
    )
}

/// A decrypted message of `session`: a step of the flow `$flow`.
fn step(id: &str, sender: &str, session: &str, kind: &str) -> TimelineEvent {
    let content = json!({
        "from_device": "PEER",
        "methods": ["m.sas.v1"],
        "code": "m.user",
        "reason": "",
        "m.relates_to": { "rel_type": "m.reference", "event_id": "$flow" },
    });
    TimelineEvent::from_decrypted(
        DecryptedRoomEvent {
            event: Raw::new(&body(id, sender, kind, &content))
                .unwrap()
                .cast_unchecked(),
            encryption_info: Arc::new(EncryptionInfo {
                sender: owned_user_id!("@peer:example.org"),
                sender_device: None,
                forwarder: None,
                algorithm_info: AlgorithmInfo::MegolmV1AesSha2 {
                    curve25519_key: String::new(),
                    sender_claimed_keys: std::collections::BTreeMap::new(),
                    session_id: Some(session.to_owned()),
                },
                verification_state: VerificationState::Verified,
            }),
            unsigned_encryption_info: None,
        },
        None,
    )
}

fn ready(id: &str, session: &str) -> TimelineEvent {
    step(id, PEER, session, "m.key.verification.ready")
}

fn room_with(session: &str, at: Instant) -> Room {
    let mut room = Room::default();
    room.keys_came(Some(vec![session.to_owned()]), at);
    room
}

fn is_late(room: &Room, id: &str) -> bool {
    room.late.iter().any(|late| late == id)
}

fn was_brought(room: &Room, id: &str) -> bool {
    room.brought.iter().any(|brought| brought == id)
}

/// A message that shows as its key comes was there before it; one the same
/// key opens later came in time, and is not worth a reading.
#[test]
fn a_message_after_its_key_is_not_late() {
    let at = Instant::now();
    let mut room = room_with("one", at);
    room.note_late(&[ready("$before", "one"), ready("$other", "two")], at);
    let later = at + Duration::from_secs(5);
    room.note_late(&[ready("$before", "one"), ready("$after", "one")], later);
    assert!(is_late(&room, "$before"));
    assert!(!is_late(&room, "$after"));
    assert!(!is_late(&room, "$other"), "its key has not come");
}

/// A message that is still not decrypted though its key is here was there
/// before it, however long ago that came, and the room is looked at on.
#[test]
fn a_message_the_sdk_has_not_decrypted_yet_is_late_and_waited_for() {
    let at = Instant::now();
    let mut room = room_with("one", at);
    let later = at + Duration::from_secs(60);
    assert!(room.note_late(&[locked("$slow", "one")], later));
    assert!(is_late(&room, "$slow"));
    assert!(
        !room.note_late(&[locked("$hopeless", "two")], later),
        "nothing says that this key will come"
    );
}

/// When keys were missed, any message there may be one they open.
#[test]
fn missed_keys_may_open_any_message() {
    let at = Instant::now();
    let mut room = Room::default();
    room.keys_came(None, at);
    room.note_late(&[ready("$one", "one")], at);
    assert!(is_late(&room, "$one"));
}

/// A reading counts for a message only if the account had its key when it
/// asked: another key that comes later has it read again.
#[test]
fn a_reading_does_not_count_for_a_message_without_its_key() {
    let at = Instant::now();
    let mut room = room_with("one", at);
    let before = [ready("$a", "one"), locked("$x", "two")];
    room.note_late(&before, at);
    // The second key comes while the reading is out.
    let after = [ready("$a", "one"), ready("$x", "two")];
    room.note_brought(&before, &after, 2);
    assert!(was_brought(&room, "$a"));
    assert!(!was_brought(&room, "$x"));
    room.keys_came(Some(vec!["two".to_owned()]), at);
    room.note_late(&after, at);
    assert!(is_late(&room, "$x"));
}

/// A message that comes between the asking and the answer pushes the first
/// one out of it, which then still waits.
#[test]
fn a_message_pushed_out_of_the_answer_still_waits() {
    let at = Instant::now();
    let mut room = room_with("one", at);
    let before = [ready("$a", "one"), ready("$b", "one")];
    let after = [ready("$a", "one"), ready("$b", "one"), ready("$new", "one")];
    room.note_brought(&before, &after, 2);
    assert!(!was_brought(&room, "$a"));
    assert!(was_brought(&room, "$b"));
}

/// Looks end after two when nothing waits, and come nine times otherwise,
/// within the ten minutes a request lives.
#[test]
fn looks_end() {
    let count = |allowed: usize| {
        let mut room = room_with("one", Instant::now());
        let mut looks = 0;
        while room.at.is_some() {
            looks += 1;
            room.looked(allowed);
        }
        looks
    };
    assert_eq!(count(LOOKS_IN_VAIN), 2);
    assert_eq!(count(LOOKS.len()), 9);
    assert_eq!(LOOKS.iter().sum::<Duration>(), Duration::from_secs(600));
    assert!(LOOKS[1] < BEFORE_KEY && BEFORE_KEY < LOOKS[1] + LOOKS[2]);
}

/// What the room itself says of a flow that the account has not seen: the
/// other side's "ready" leaves it open, and its end, or a step by another of
/// the user's devices, does not.
#[test]
fn the_room_shows_which_flows_are_over() {
    let own = user_id!("@me:example.org");
    let flow = event_id!("$flow");
    let over = |event: TimelineEvent| ended_here(&[event], Some(own)).contains(flow);
    assert!(!over(ready("$1", "one")));
    assert!(over(step("$2", PEER, "one", "m.key.verification.cancel")));
    assert!(over(step(
        "$3",
        own.as_str(),
        "one",
        "m.key.verification.ready"
    )));
}
