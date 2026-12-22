// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 test of an account's sealed room settings (D146) through a started
//! actor: it gives the store what its file holds before it asks for any
//! room's settings, a change is on disk before the store takes it, one the
//! store refuses writes nothing, and discarded settings are set aside.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_matrix::account::actor::{self, AccountEvent, AccountHandle, Command, Options};
use kyubi_matrix::account::room_settings::{
    Discarded, RoomChange, RoomEditKind, RoomRequest, RoomSettingsError, RoomSettingsLookups,
};
use kyubi_matrix::account::rows::{RoomKey, SpaceTab};
use kyubi_matrix::storage::rooms::{self, RoomsRead};
use kyubi_matrix::storage::{AcctId, StoreKey};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use serde_json::json;
use tokio::sync::oneshot;
use zeroize::Zeroizing;

use crate::actor_timelines::{Syncs, client_and_writer};

/// How long one awaited step may take before the test fails.
const STEP: Duration = Duration::from_secs(60);

const ROOM: &str = "!sealed:hs.test";
const SPACE: &str = "!space:hs.test";

fn text(of: &str) -> RoomsRead {
    RoomsRead::Text(Zeroizing::new(of.to_owned()))
}

/// What the store was asked, in order: `None` for a lookup, else what it was
/// given.
type Asked = Arc<Mutex<Vec<Option<RoomsRead>>>>;

/// A store whose text after an edit is the first change's key, and which
/// refuses the key `refused`. It fails when it is given a text that the
/// account's file does not hold yet.
fn store(data: PathBuf, acct: AcctId, key: Arc<StoreKey>) -> (RoomSettingsLookups, Asked) {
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
                    assert_eq!(rooms::read(&data, acct, &key), given.rooms);
                    log.lock().expect("the log").push(Some(given.rooms));
                    let _gone = given.taken.send(());
                }
                RoomRequest::Edit(edit) => {
                    assert_eq!(edit.space, edit.room_id.as_str() == SPACE);
                    assert!(edit.space || edit.room_id.as_str() == ROOM);
                    let text = match &edit.kind {
                        RoomEditKind::Change(changes) => changes[0].key.as_str(),
                        RoomEditKind::Clear if edit.space => "space cleared",
                        RoomEditKind::Clear => "cleared",
                    };
                    let answer = match text {
                        "refused" => Err("a reason".to_owned()),
                        text => Ok(Zeroizing::new(text.to_owned())),
                    };
                    let _gone = edit.reply.send(answer);
                }
                RoomRequest::Report(request) => {
                    assert_eq!(request.account, acct.to_string());
                    assert_eq!(request.space, request.room_id.as_str() == SPACE);
                    assert!(request.space || request.room_id.as_str() == ROOM);
                    let _gone = request.reported.send(());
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
    let changes = vec![RoomChange {
        key: key.to_owned(),
        value: Some(json!(true)),
    }];
    told(handle, |done| Command::ChangeRoomSettings {
        room,
        changes,
        done,
    })
    .await
}

/// What the actor answers to the command `with` makes.
async fn told(
    handle: &dyn AccountHandle,
    with: impl FnOnce(oneshot::Sender<Result<(), RoomSettingsError>>) -> Command,
) -> Result<(), RoomSettingsError> {
    let (done, answer) = oneshot::channel();
    handle.command(with(done)).expect("the actor runs");
    tokio::time::timeout(STEP, answer)
        .await
        .expect("an answer in time")
        .expect("the actor answers")
}

async fn discard(handle: &dyn AccountHandle) -> Discarded {
    let (done, answer) = oneshot::channel();
    handle
        .command(Command::DiscardRoomSettings { done })
        .expect("the actor runs");
    tokio::time::timeout(STEP, answer)
        .await
        .expect("an answer in time")
        .expect("the actor answers")
        .expect("discarded")
}

/// A file that does not open is given as unread and stays where it is. One
/// that opens when the user discards it comes back into force instead.
#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_file_is_unread_until_it_opens_or_is_discarded() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    server
        .mock_sliding_sync()
        .ok_json(json!({ "pos": "0" }))
        .mount()
        .await;
    let (client, dir, writer) = client_and_writer(&server, "damaged-rooms").await;
    let (data, acct, key) = (writer.data.clone(), writer.acct, Arc::clone(&writer.key));
    rooms::write(&data, acct, &key, "good").expect("written");
    let file = data
        .join("accounts")
        .join(acct.to_string())
        .join(rooms::ROOMS_FILE);
    let good = std::fs::read(&file).expect("the file");
    std::fs::write(&file, b"damaged").expect("damaged");
    let (route, asked) = store(data.clone(), acct, Arc::clone(&key));
    let options = Options {
        room_settings: Some(route),
        ..Options::default()
    };
    let (handle, _events) = actor::start_with(acct, client, writer, options)
        .await
        .expect("the actor starts");
    let given = || {
        let asked = asked.lock().expect("the log");
        asked.iter().flatten().last().cloned()
    };
    assert_eq!(given(), Some(RoomsRead::Unread));
    assert_eq!(std::fs::read(&file).expect("still there"), b"damaged");

    std::fs::write(&file, good).expect("repaired");
    assert_eq!(discard(&handle).await, Discarded::ReadAgain);
    assert_eq!(given(), Some(text("good")));
    // Now that it was read, discarding is what the user asks for.
    assert_eq!(discard(&handle).await, Discarded::SetAside);
    assert_eq!(given(), Some(RoomsRead::Missing));

    let (done, stopped) = oneshot::channel();
    handle
        .command(Command::Stop { done })
        .expect("the actor runs");
    tokio::time::timeout(STEP, stopped)
        .await
        .expect("the actor stops in time")
        .expect("the actor stopped");
    let _removed = std::fs::remove_dir_all(&dir);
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
                "lists": { "all_rooms": { "count": 2 } },
                "rooms": {
                    ROOM: { "name": "Sealed", "initial": true, "required_state": [],
                        "timeline": [], "bump_stamp": 1, "joined_count": 1 },
                    SPACE: { "name": "Space", "initial": true, "required_state": [{
                            "type": "m.room.create", "state_key": "", "event_id": "$create",
                            "sender": "@carol:hs.test", "origin_server_ts": 1,
                            "content": { "room_version": "11", "type": "m.space" },
                        }],
                        "timeline": [], "bump_stamp": 2, "joined_count": 1 },
                },
            }))),
        })
        .mount()
        .await;
    let (client, dir, writer) = client_and_writer(&server, "room-settings").await;
    let (data, acct, key) = (writer.data.clone(), writer.acct, Arc::clone(&writer.key));
    rooms::write(&data, acct, &key, "at the start").expect("written");
    let (route, asked) = store(data.clone(), acct, Arc::clone(&key));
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
    let (room, space) = tokio::time::timeout(STEP, async {
        let mut listed = eyeball_im::Vector::new();
        let mut tabs = eyeball_im::Vector::<SpaceTab>::new();
        loop {
            match events.recv().await.expect("the actor runs") {
                AccountEvent::Rooms(diffs) => {
                    for diff in diffs {
                        diff.apply(&mut listed);
                    }
                }
                AccountEvent::Spaces(diffs) => {
                    for diff in diffs {
                        diff.apply(&mut tabs);
                    }
                }
                _ => {}
            }
            if let Some(tab) = tabs.front()
                && let Some(entry) = listed.iter().find(|e| e.room != tab.space)
            {
                return (entry.room, tab.space);
            }
        }
    })
    .await
    .expect("the room and the space are listed");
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

    // A write that fails leaves the settings in force: a directory that is
    // not empty stands in the file's place.
    let file = data
        .join("accounts")
        .join(acct.to_string())
        .join(rooms::ROOMS_FILE);
    let good = std::fs::read(&file).expect("the file");
    std::fs::remove_file(&file).expect("removed");
    std::fs::create_dir_all(file.join("in the way")).expect("a directory");
    let failed = change(&handle, room, "second").await;
    assert!(matches!(failed, Err(RoomSettingsError::NotSaved)));
    assert_eq!(given(), Some(text("first")));
    std::fs::remove_dir_all(&file).expect("removed");
    std::fs::write(&file, good).expect("put back");

    let report = |room| {
        told(&handle, move |done| Command::ReportRoomSettings {
            room,
            done,
        })
    };
    report(room).await.expect("reported");
    let unknown = report(RoomKey(u64::MAX)).await;
    assert!(matches!(unknown, Err(RoomSettingsError::UnknownRoom)));
    told(&handle, |done| Command::ResetRoomSettings { room, done })
        .await
        .expect("reset");
    assert_eq!(rooms::read(&data, acct, &key), text("cleared"));
    assert_eq!(given(), Some(text("cleared")));

    // A space's are asked for as a space's.
    report(space).await.expect("reported");
    change(&handle, space, "of a space").await.expect("changed");
    assert_eq!(given(), Some(text("of a space")));
    told(&handle, |done| Command::ResetRoomSettings {
        room: space,
        done,
    })
    .await
    .expect("reset");
    assert_eq!(given(), Some(text("space cleared")));

    assert_eq!(discard(&handle).await, Discarded::SetAside);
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
