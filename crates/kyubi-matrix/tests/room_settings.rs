// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 test of an account's sealed room settings (D146) through a started
//! actor: it gives the store what its file holds before it asks for any
//! room's settings, a change is on disk before the store takes it, one the
//! store refuses writes nothing, and discarded settings are set aside.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_matrix::account::actor::{self, AccountEvent, AccountHandle, Command, Options};
use kyubi_matrix::account::room_settings::{
    RoomChange, RoomRequest, RoomSettingsError, RoomSettingsLookups,
};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::rooms::{self, RoomsRead};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use serde_json::json;
use tokio::sync::oneshot;
use zeroize::Zeroizing;

use crate::actor_timelines::{Syncs, client_and_writer};

/// How long one awaited step may take before the test fails.
const STEP: Duration = Duration::from_secs(60);

const ROOM: &str = "!sealed:hs.test";

fn text(of: &str) -> RoomsRead {
    RoomsRead::Text(Zeroizing::new(of.to_owned()))
}

/// What the store was asked, in order: `None` for a lookup, else what it was
/// given.
type Asked = Arc<Mutex<Vec<Option<RoomsRead>>>>;

/// A store whose text after an edit is the first change's key, and which
/// refuses the key `refused`.
fn store() -> (RoomSettingsLookups, Asked) {
    let (route, mut requests) = RoomSettingsLookups::channel();
    let asked = Asked::default();
    let log = Arc::clone(&asked);
    tokio::spawn(async move {
        while let Some(request) = requests.recv().await {
            match request {
                RoomRequest::Lookup(lookup) => {
                    log.lock().expect("the log").push(None);
                    let _gone = lookup.reply.send(vec![None; lookup.keys.len()]);
                }
                RoomRequest::Given(given) => {
                    log.lock().expect("the log").push(Some(given.rooms));
                    let _gone = given.taken.send(());
                }
                RoomRequest::Edit(edit) => {
                    assert_eq!(edit.room_id.as_str(), ROOM);
                    assert!(!edit.space);
                    let key = edit.changes[0].key.clone();
                    let answer = if key == "refused" {
                        Err("a reason".to_owned())
                    } else {
                        Ok(Zeroizing::new(key))
                    };
                    let _gone = edit.reply.send(answer);
                }
            }
        }
    });
    (route, asked)
}

async fn change(
    handle: &dyn AccountHandle,
    room: RoomKey,
    key: &str,
) -> Result<(), RoomSettingsError> {
    let (done, answer) = oneshot::channel();
    handle
        .command(Command::ChangeRoomSettings {
            room,
            changes: vec![RoomChange {
                key: key.to_owned(),
                value: Some(json!(true)),
            }],
            done,
        })
        .expect("the actor runs");
    tokio::time::timeout(STEP, answer)
        .await
        .expect("an answer in time")
        .expect("the actor answers")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rooms_settings_are_given_first_and_changed_on_disk() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    server
        .mock_sliding_sync()
        .respond_with(Syncs {
            first: Mutex::new(Some(json!({
                "pos": "1",
                "lists": { "all_rooms": { "count": 1 } },
                "rooms": { ROOM: { "name": "Sealed", "initial": true, "required_state": [],
                    "timeline": [], "bump_stamp": 1, "joined_count": 1 } },
            }))),
        })
        .mount()
        .await;
    let (client, dir, writer) = client_and_writer(&server, "room-settings").await;
    let (data, acct, key) = (writer.data.clone(), writer.acct, Arc::clone(&writer.key));
    rooms::write(&data, acct, &key, "at the start").expect("written");
    let (route, asked) = store();
    let options = Options {
        room_settings: Some(route),
        ..Options::default()
    };
    let (handle, mut events) = actor::start_with(acct, client, writer, options)
        .await
        .expect("the actor starts");
    assert_eq!(
        asked.lock().expect("the log").first(),
        Some(&Some(text("at the start"))),
        "given before any lookup, and before the actor is handed out"
    );
    let room = tokio::time::timeout(STEP, async {
        let mut listed = eyeball_im::Vector::new();
        loop {
            if let AccountEvent::Rooms(diffs) = events.recv().await.expect("the actor runs") {
                for diff in diffs {
                    diff.apply(&mut listed);
                }
                if let Some(entry) = listed.front() {
                    return entry.room;
                }
            }
        }
    })
    .await
    .expect("the room is listed");
    let drained = tokio::spawn(async move { while events.recv().await.is_some() {} });

    let given = || {
        let asked = asked.lock().expect("the log");
        asked.iter().flatten().last().cloned()
    };
    change(&handle, room, "first").await.expect("changed");
    assert_eq!(rooms::read(&data, acct, &key), text("first"));
    assert_eq!(given(), Some(text("first")));

    let refused = change(&handle, room, "refused").await;
    assert!(matches!(refused, Err(RoomSettingsError::Refused(why)) if why == "a reason"));
    let unknown = change(&handle, RoomKey(u64::MAX), "second").await;
    assert!(matches!(unknown, Err(RoomSettingsError::UnknownRoom)));
    assert_eq!(rooms::read(&data, acct, &key), text("first"));

    let (done, answer) = oneshot::channel();
    handle
        .command(Command::DiscardRoomSettings { done })
        .expect("the actor runs");
    tokio::time::timeout(STEP, answer)
        .await
        .expect("an answer in time")
        .expect("the actor answers")
        .expect("discarded");
    assert_eq!(rooms::read(&data, acct, &key), RoomsRead::Missing);
    assert_eq!(given(), Some(RoomsRead::Missing));

    let (done, stopped) = oneshot::channel();
    handle
        .command(Command::Stop { done })
        .expect("the actor runs");
    tokio::time::timeout(STEP, stopped)
        .await
        .expect("the actor stops in time")
        .expect("the actor stopped");
    drained.abort();
    let _removed = std::fs::remove_dir_all(&dir);
}
