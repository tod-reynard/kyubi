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
    Discarded, OwnPlace, RoomChange, RoomEditKind, RoomRefusal, RoomRequest, RoomSettingsError,
    RoomSettingsLookups, SpaceSetting, TypedText,
};
use kyubi_matrix::account::rows::{RoomKey, SpaceTab};
use kyubi_matrix::storage::account_settings::{self, Locked};
use kyubi_matrix::storage::rooms::{self, RoomsRead};
use kyubi_matrix::storage::{AcctId, StoreKey};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::{Request, Respond, ResponseTemplate};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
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
/// account's file does not hold yet. The text it was last given is every
/// space's own value of any setting. Given `folding`, it asks for `folded`
/// in its place.
fn store(data: PathBuf, acct: AcctId, key: Arc<StoreKey>) -> (RoomSettingsLookups, Asked) {
    let (route, mut requests) = RoomSettingsLookups::channel();
    let asked = Asked::default();
    let log = Arc::clone(&asked);
    tokio::spawn(async move {
        while let Some(request) = requests.recv().await {
            match request {
                // The levels are asked for in a lookup of their own.
                RoomRequest::Lookup(lookup) if lookup.room_id.is_none() => {
                    let _gone = lookup.reply.send(vec![None; lookup.keys.len()]);
                }
                RoomRequest::Rooms(lookup) => {
                    assert!(lookup.rooms.iter().all(|(id, _)| id == ROOM));
                    let _gone = lookup.reply.send(vec![None; lookup.rooms.len()]);
                }
                RoomRequest::Lookup(lookup) => {
                    log.lock().expect("the log").push(None);
                    let _gone = lookup.reply.send(vec![None; lookup.keys.len()]);
                }
                RoomRequest::Given(given) => {
                    assert_eq!(rooms::read(&data, acct, &key), given.rooms);
                    let folding = given.rooms == text("folding");
                    log.lock().expect("the log").push(Some(given.rooms));
                    let more = folding.then(|| Zeroizing::new("folded".to_owned()));
                    let _gone = given.taken.send(more);
                }
                RoomRequest::Edit(edit) => {
                    assert_eq!(edit.space, edit.room_id.as_str() == SPACE);
                    assert!(edit.space || edit.room_id.as_str() == ROOM);
                    let text = match &edit.kind {
                        RoomEditKind::Change(changes) => changes[0].key.as_str(),
                        RoomEditKind::Clear if edit.space => "space cleared",
                        RoomEditKind::Clear => "cleared",
                        RoomEditKind::Text(text) => text.typed.as_str(),
                    };
                    let answer = match text {
                        "refused" => Err(RoomRefusal::Because("a reason".to_owned())),
                        "changed" => Err(RoomRefusal::Changed),
                        text => Ok(Zeroizing::new(text.to_owned())),
                    };
                    let _gone = edit.reply.send(answer);
                }
                // The rail is not arranged here.
                RoomRequest::EditSpaces(_) => {}
                RoomRequest::Spaces(lookup) => {
                    assert!(lookup.spaces.iter().all(|(id, _)| id == SPACE));
                    let own = log
                        .lock()
                        .expect("the log")
                        .iter()
                        .flatten()
                        .last()
                        .and_then(|given| match given {
                            RoomsRead::Text(text) => Some(json!(**text)),
                            _ => None,
                        });
                    let applies = own.clone();
                    let value = SpaceSetting {
                        own,
                        applies,
                        beside: Vec::new(),
                    };
                    let _gone = lookup.reply.send(vec![value; lookup.spaces.len()]);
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

async fn wait_for(done: impl Fn() -> bool) {
    let looking = async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(STEP, looking).await.expect("in time");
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

    // What another program wrote is found when asked for, and before a
    // change.
    let count = || asked.lock().expect("the log").iter().flatten().count();
    let before = count();
    rooms::write(&data, acct, &key, "theirs").expect("written");
    handle
        .command(Command::ReloadRoomSettings)
        .expect("the actor runs");
    handle
        .command(Command::ReloadRoomSettings)
        .expect("the actor runs");
    wait_for(|| given() == Some(text("theirs"))).await;

    // Another program that keeps the file for itself stops a discard.
    let held = account_settings::lock(&data, acct, Locked::Rooms).expect("the lock");
    let (done, answer) = oneshot::channel();
    handle
        .command(Command::DiscardRoomSettings { done })
        .expect("the actor runs");
    let refused = tokio::time::timeout(STEP, answer).await.expect("in time");
    assert!(matches!(refused, Ok(Err(RoomSettingsError::InUse))));
    drop(held);

    assert_eq!(count(), before + 1, "given once, as it changed once");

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
    rooms::write(&data, acct, &key, "folding").expect("written");
    let (route, asked) = store(data.clone(), acct, Arc::clone(&key));
    let options = Options {
        room_settings: Some(route),
        ..Options::default()
    };
    let (handle, mut events) = actor::start_with(acct, client, writer, options)
        .await
        .expect("the actor starts");
    assert_eq!(
        asked.lock().expect("the log").get(..2),
        Some(&[Some(text("folding")), Some(text("folded"))][..]),
        "given before any lookup, and before the actor is handed out"
    );
    assert_eq!(rooms::read(&data, acct, &key), text("folded"));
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
    // A change starts from what the file holds, not from what was given.
    rooms::write(&data, acct, &key, "theirs").expect("written");
    change(&handle, room, "first").await.expect("changed");
    assert!(
        asked
            .lock()
            .expect("the log")
            .contains(&Some(text("theirs")))
    );
    assert_eq!(rooms::read(&data, acct, &key), text("first"));
    assert_eq!(given(), Some(text("first")));

    let refused = change(&handle, room, "refused").await;
    assert!(matches!(refused, Err(RoomSettingsError::Refused(why)) if why == "a reason"));
    let changed = change(&handle, room, "changed").await;
    assert!(matches!(changed, Err(RoomSettingsError::Changed)));
    let unknown = change(&handle, RoomKey(u64::MAX), "second").await;
    assert!(matches!(unknown, Err(RoomSettingsError::UnknownRoom)));
    assert_eq!(rooms::read(&data, acct, &key), text("first"));

    // A file that cannot be read any more counts as unread before a change
    // is refused: a directory that is not empty stands in its place.
    let file = data
        .join("accounts")
        .join(acct.to_string())
        .join(rooms::ROOMS_FILE);
    let good = std::fs::read(&file).expect("the file");
    std::fs::remove_file(&file).expect("removed");
    std::fs::create_dir_all(file.join("in the way")).expect("a directory");
    let failed = change(&handle, room, "second").await;
    assert!(matches!(failed, Err(RoomSettingsError::NotSaved)));
    assert_eq!(given(), Some(RoomsRead::Unread));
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
    told(&handle, |done| Command::TypeRoomSettings {
        room,
        typed: TypedText {
            typed: Zeroizing::new("typed".to_owned()),
            base: None,
        },
        done,
    })
    .await
    .expect("taken");
    assert_eq!(rooms::read(&data, acct, &key), text("typed"));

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

    // One setting is taken out of several places by their IDs. What cannot
    // be one, and what the store refuses, keeps the others from nothing.
    let restore = async |key: &str| {
        let place = |id: &str, space| OwnPlace {
            id: id.to_owned(),
            space,
        };
        let rooms = vec![
            place("no ID", false),
            place(ROOM, false),
            place(SPACE, true),
        ];
        let (done, answer) = oneshot::channel();
        let key = key.to_owned();
        handle
            .command(Command::RestoreRoomSetting { key, rooms, done })
            .expect("the actor runs");
        let answer = tokio::time::timeout(STEP, answer).await;
        answer.expect("in time").expect("the actor answers")
    };
    assert_eq!(restore("taken out").await, 2);
    assert_eq!(rooms::read(&data, acct, &key), text("taken out"));
    assert_eq!(given(), Some(text("taken out")));
    assert_eq!(restore("refused").await, 0);
    assert_eq!(given(), Some(text("taken out")));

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

/// The next report of the watched setting.
async fn next_report(
    events: &mut mpsc::UnboundedReceiver<AccountEvent>,
) -> Vec<(RoomKey, SpaceSetting)> {
    tokio::time::timeout(STEP, async {
        loop {
            let event = events.recv().await.expect("the actor runs");
            if let AccountEvent::SpaceSettings { key, values } = event {
                assert_eq!(key, "interface.navigator.sort");
                return values;
            }
        }
    })
    .await
    .expect("a report in time")
}

/// Answers the room list's sync with what the test puts here, once each.
struct Later(Arc<Mutex<Option<Value>>>);

impl Respond for Later {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let room_list = serde_json::from_slice::<Value>(&request.body)
            .is_ok_and(|body| body["conn_id"] == "room-list");
        let next = room_list
            .then(|| self.0.lock().ok().and_then(|mut next| next.take()))
            .flatten();
        match next {
            Some(body) => ResponseTemplate::new(200).set_body_json(body),
            None => ResponseTemplate::new(200)
                .set_body_json(json!({ "pos": "2" }))
                .set_delay(Duration::from_millis(50)),
        }
    }
}

/// D450: a watched setting is reported for each joined space, and for no
/// room, once a sync brings the space; and a change of a space's settings
/// is reported before it is answered. A change of the settings elsewhere is
/// reported, and so is that the account left the space.
#[tokio::test(flavor = "multi_thread")]
async fn a_space_s_settings_are_reported_before_a_change_is_answered() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    let create = json!({
        "type": "m.room.create", "state_key": "", "event_id": "$create:hs.test",
        "sender": "@admin:hs.test", "origin_server_ts": 0,
        "content": { "room_version": "11", "type": "m.space" },
    });
    let later = Arc::new(Mutex::new(Some(json!({
                "pos": "1",
                "lists": { "all_rooms": { "count": 2 } },
                "rooms": {
                    ROOM: { "name": "Sealed", "initial": true, "required_state": [],
                        "timeline": [], "bump_stamp": 1, "joined_count": 1 },
                    SPACE: { "name": "Space", "initial": true, "required_state": [create],
                        "timeline": [], "bump_stamp": 2, "joined_count": 1 },
                },
    }))));
    server
        .mock_sliding_sync()
        .respond_with(Later(Arc::clone(&later)))
        .mount()
        .await;
    let (client, dir, writer) = client_and_writer(&server, "space-settings").await;
    let (data, acct, key) = (writer.data.clone(), writer.acct, Arc::clone(&writer.key));
    let (route, _asked) = store(data.clone(), acct, Arc::clone(&key));
    let options = Options {
        room_settings: Some(route),
        ..Options::default()
    };
    let (handle, mut events) = actor::start_with(acct, client, writer, options)
        .await
        .expect("the actor starts");
    let watch = Command::WatchSpaceSetting {
        key: "interface.navigator.sort".to_owned(),
    };
    handle.command(watch).expect("the actor runs");
    let (space, before) = loop {
        let values = next_report(&mut events).await;
        assert!(values.len() <= 1, "the space, and not the room");
        if let Some(found) = values.into_iter().next() {
            break found;
        }
    };
    assert_eq!(before, SpaceSetting::default());

    change(&handle, space, "first").await.expect("changed");
    let mut last = None;
    while let Ok(event) = events.try_recv() {
        if let AccountEvent::SpaceSettings { values, .. } = event {
            last = values.into_iter().next();
        }
    }
    let (named, now) = last.expect("reported before the answer");
    assert_eq!(named, space);
    assert_eq!(now.own, Some(json!("first")));

    // Settings that changed elsewhere are reported too, and once: nothing
    // the change above left over is reported again.
    handle
        .command(Command::RefreshRoomSettings)
        .expect("the actor runs");
    let again = next_report(&mut events).await;
    assert_eq!(again, [(space, now)]);

    // A space the account leaves is named no more.
    let left = json!({
        "type": "m.room.member", "state_key": "@alice:hs.test",
        "event_id": "$left:hs.test", "sender": "@alice:hs.test",
        "origin_server_ts": 1, "content": { "membership": "leave" },
    });
    *later.lock().expect("the answer") = Some(json!({
        "pos": "3",
        "lists": { "all_rooms": { "count": 1 } },
        "rooms": { SPACE: { "membership": "leave", "required_state": [left], "timeline": [] } },
    }));
    assert_eq!(next_report(&mut events).await.len(), 0);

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
