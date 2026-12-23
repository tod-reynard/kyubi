// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Naming an account's rooms, threads and people for a saved layout, and
//! finding them again when it is restored (D110;
//! [ui-and-keyboard.md, Persistence](../../../../docs/ui-and-keyboard.md#persistence)).
//! The UI names a room by its per-process [`RoomKey`] and a thread by its
//! [`ThreadKey`]; a saved layout outlives both, so it names them by room
//! ID and root event ID, and the person of a person view (D440) by user ID, inside the sealed `session/windows.enc` only. The
//! IDs travel to the UI and back as [`SavedId`]s, whose `Debug` prints
//! none, and no log line here carries one.

use matrix_sdk::ruma::{OwnedEventId, OwnedRoomId, OwnedUserId};
use matrix_sdk::{Client, RoomState};
use matrix_sdk_ui::room_list_service::{RoomListLoadingState, State};
use tokio::sync::oneshot;

use super::rows::{Keys, RoomKey, UserKey};
use super::threads::{ThreadKey, ThreadKeys};

/// A room ID, event ID or user ID as a saved layout holds it. It goes nowhere but
/// the sealed file; its `Debug` prints none.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SavedId(String);

impl SavedId {
    /// The ID a saved file holds, as it was read. Nothing checks it here:
    /// an ID that does not parse is found nowhere.
    #[must_use]
    pub fn new(id: String) -> Self {
        Self(id)
    }

    /// The ID, for the sealed file.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for SavedId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SavedId(..)")
    }
}

/// What the account names its rooms, threads and people by, in the order asked;
/// `None` for a key its interner never made.
#[derive(Debug, Default)]
pub struct Names {
    /// Each room's ID.
    pub rooms: Vec<Option<SavedId>>,
    /// Each thread's room ID and root event ID.
    pub threads: Vec<Option<(SavedId, SavedId)>>,
    /// Each person's user ID.
    pub people: Vec<Option<SavedId>>,
}

/// The rooms and threads of a saved layout the account still has, in the
/// order asked; `None` for one it does not have.
#[derive(Debug, Default)]
pub struct Found {
    /// Each room's key.
    pub rooms: Vec<Option<RoomKey>>,
    /// Each thread's room key and thread key.
    pub threads: Vec<Option<(RoomKey, ThreadKey)>>,
    /// Each person's key; `None` for an ID that does not parse. Whether
    /// the account still sees them is for the person view to say.
    pub people: Vec<Option<UserKey>>,
}

/// A saved-layout command from the UI.
#[derive(Debug)]
pub enum SavedCommand {
    /// Name rooms, threads and people for a save.
    Name {
        /// The rooms.
        rooms: Vec<RoomKey>,
        /// The threads.
        threads: Vec<ThreadKey>,
        /// The people.
        people: Vec<UserKey>,
        /// Answered with their names.
        done: oneshot::Sender<Names>,
    },
    /// Find the rooms, threads and people a saved layout names.
    Find {
        /// The rooms' IDs.
        rooms: Vec<SavedId>,
        /// The threads' room IDs and root event IDs.
        threads: Vec<(SavedId, SavedId)>,
        /// The people's user IDs.
        people: Vec<SavedId>,
        /// Answered with their keys.
        done: oneshot::Sender<Found>,
    },
}

/// Names `rooms`, `threads` and `people` through the account's interners.
pub(crate) fn name(
    keys: &Keys,
    ids: &ThreadKeys,
    rooms: &[RoomKey],
    threads: &[ThreadKey],
    people: &[UserKey],
) -> Names {
    Names {
        rooms: rooms
            .iter()
            .map(|room| keys.room_id(*room).map(|id| SavedId(id.to_string())))
            .collect(),
        threads: threads
            .iter()
            .map(|thread| {
                ids.root(*thread)
                    .map(|(room, root)| (SavedId(room.to_string()), SavedId(root.to_string())))
            })
            .collect(),
        people: people
            .iter()
            .map(|user| keys.user_id(*user).map(|id| SavedId(id.to_string())))
            .collect(),
    }
}

/// Whether the account's room list is complete for this run, so that its
/// store can say that a saved room is gone (D110): the room list service
/// runs, and the store holds at least as many rooms as the server counts
/// in its list of every room (`rooms`, every room the store holds), or the
/// server gave no count. In matrix-sdk-ui 0.20.0 the service reports
/// `Running` after each response once that list syncs in growing mode,
/// and every response's rooms are in the store before it does; the
/// list's own `FullyLoaded` state is not public (`RoomListService`'s
/// `sliding_sync` is test-only). Before then a store may lack a room the
/// account has: a cold store holds none, and the first response holds a
/// small range of them. A store that held rooms before this run may reach
/// the count sooner; the rooms a saved layout names were in it then.
pub(crate) fn list_complete(service: &State, list: &RoomListLoadingState, rooms: usize) -> bool {
    matches!(service, State::Running)
        && match list {
            RoomListLoadingState::NotLoaded => false,
            RoomListLoadingState::Loaded {
                maximum_number_of_rooms: None,
            } => true,
            RoomListLoadingState::Loaded {
                maximum_number_of_rooms: Some(count),
            } => usize::try_from(*count).is_ok_and(|count| rooms >= count),
        }
}

/// The rooms, the threads and the people one restore asks about.
#[derive(Default)]
pub(crate) struct Asked {
    pub(crate) rooms: Vec<SavedId>,
    pub(crate) threads: Vec<(SavedId, SavedId)>,
    pub(crate) people: Vec<SavedId>,
}

/// One restore's question, held until the room list is complete.
struct Held {
    asked: Asked,
    done: oneshot::Sender<Found>,
}

/// A restore's questions to the account: answered from its store once its
/// room list is complete for this run ([`list_complete`]), and held until
/// then, so that a room not yet loaded is never answered gone.
#[derive(Default)]
pub(crate) struct Finds {
    complete: bool,
    held: Vec<Held>,
}

impl Finds {
    /// Takes a question: answered now when the room list is complete,
    /// held otherwise.
    pub(crate) fn ask(
        &mut self,
        client: &Client,
        keys: &Keys,
        ids: &ThreadKeys,
        asked: Asked,
        done: oneshot::Sender<Found>,
    ) {
        if self.complete {
            let _answered = done.send(find(client, keys, ids, &asked));
        } else {
            self.held.push(Held { asked, done });
        }
    }

    /// The room list is complete: every held question is answered, once,
    /// and every later one at once.
    pub(crate) fn completed(&mut self, client: &Client, keys: &Keys, ids: &ThreadKeys) {
        self.complete = true;
        for held in self.held.drain(..) {
            let found = find(client, keys, ids, &held.asked);
            let _answered = held.done.send(found);
        }
    }

    /// How many questions are held.
    #[cfg(test)]
    fn held(&self) -> usize {
        self.held.len()
    }
}

/// Finds the saved rooms and threads of `asked` among what the account has, from
/// its local state alone (no request, D11): a room it knows and has not
/// left or been banned from. A thread is found when its room is; its root
/// is not looked for, as a thread panel opened on a root not loaded shows
/// that itself.
pub(crate) fn find(client: &Client, keys: &Keys, ids: &ThreadKeys, asked: &Asked) -> Found {
    let had = |id: &SavedId| -> Option<OwnedRoomId> {
        let room = OwnedRoomId::try_from(id.as_str()).ok()?;
        let state = client.get_room(&room)?.state();
        matches!(
            state,
            RoomState::Joined | RoomState::Invited | RoomState::Knocked
        )
        .then_some(room)
    };
    Found {
        rooms: asked
            .rooms
            .iter()
            .map(|id| had(id).map(|room| keys.room(&room)))
            .collect(),
        threads: asked
            .threads
            .iter()
            .map(|(room, root)| {
                let room = had(room)?;
                let root = OwnedEventId::try_from(root.as_str()).ok()?;
                Some((keys.room(&room), ids.key(&room, &root)))
            })
            .collect(),
        people: asked
            .people
            .iter()
            .map(|id| {
                let user = OwnedUserId::try_from(id.as_str()).ok()?;
                Some(keys.user(&user))
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::room_id;
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk_test::{JoinedRoomBuilder, LeftRoomBuilder};
    use matrix_sdk_ui::room_list_service::{RoomListLoadingState as List, State};
    use tokio::sync::oneshot;

    use super::{Asked, Finds, SavedId, find, list_complete, name};
    use crate::account::rows::{Keys, RoomKey, UserKey};
    use crate::account::threads::{ThreadKey, ThreadKeys};

    fn id(s: &str) -> SavedId {
        SavedId::new(s.to_owned())
    }

    /// A joined room is found, and named back to the same ID; a room the
    /// account left, one it never knew and an ID that does not parse are
    /// not; a thread is found with its room, and its key names its room
    /// and root again. Every identifier is synthetic.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_saved_room_is_found_only_while_the_account_has_it() {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        server
            .sync_room(&client, JoinedRoomBuilder::new(room_id!("!kept:hs.test")))
            .await;
        server
            .sync_room(&client, LeftRoomBuilder::new(room_id!("!left:hs.test")))
            .await;
        let keys = Keys::default();
        let ids = ThreadKeys::default();
        let asked = Asked {
            rooms: vec![
                id("!kept:hs.test"),
                id("!left:hs.test"),
                id("!never:hs.test"),
                id("not a room"),
            ],
            threads: vec![
                (id("!kept:hs.test"), id("$root:hs.test")),
                (id("!left:hs.test"), id("$root:hs.test")),
                (id("!kept:hs.test"), id("not an event")),
            ],
            people: vec![id("@bob:hs.test"), id("not a person")],
        };
        let found = find(&client, &keys, &ids, &asked);
        let kept = found.rooms.first().copied().flatten().expect("found");
        assert_eq!(found.rooms.get(1..), Some(&[None, None, None][..]));
        let (room, thread) = found.threads.first().copied().flatten().expect("found");
        assert_eq!(room, kept);
        assert_eq!(found.threads.get(1..), Some(&[None, None][..]));
        let person = found.people.first().copied().flatten().expect("found");
        assert_eq!(found.people.get(1..), Some(&[None][..]));

        let names = name(
            &keys,
            &ids,
            &[kept, RoomKey(999)],
            &[thread, ThreadKey(999)],
            &[person, UserKey(999)],
        );
        let named: Vec<Option<&str>> = names
            .rooms
            .iter()
            .map(|n| n.as_ref().map(SavedId::as_str))
            .collect();
        assert_eq!(named, [Some("!kept:hs.test"), None]);
        let threads: Vec<Option<(&str, &str)>> = names
            .threads
            .iter()
            .map(|n| n.as_ref().map(|(r, t)| (r.as_str(), t.as_str())))
            .collect();
        assert_eq!(threads, [Some(("!kept:hs.test", "$root:hs.test")), None]);
        let people: Vec<Option<&str>> = names
            .people
            .iter()
            .map(|n| n.as_ref().map(SavedId::as_str))
            .collect();
        assert_eq!(people, [Some("@bob:hs.test"), None]);
        assert_eq!(format!("{:?}", id("!kept:hs.test")), "SavedId(..)");
    }

    /// The room list is complete only while the service runs and the store
    /// holds the server's count of rooms: not at start, not after the first
    /// response, not while the list grows, not while the service recovers
    /// from an error or has stopped; and while it runs with no count from
    /// the server.
    #[test]
    fn the_room_list_is_complete_only_when_running_with_every_room() {
        let loaded = |count| List::Loaded {
            maximum_number_of_rooms: Some(count),
        };
        let not_yet = [
            (State::Init, List::NotLoaded, 0),
            (State::SettingUp, loaded(2), 2),
            (State::Running, List::NotLoaded, 5),
            (State::Running, loaded(2), 1),
            (State::Running, loaded(1000), 100),
            (State::Recovering, loaded(2), 2),
            (
                State::Error {
                    from: Box::new(State::Running),
                },
                loaded(2),
                2,
            ),
            (
                State::Terminated {
                    from: Box::new(State::Running),
                },
                loaded(2),
                2,
            ),
        ];
        for (service, list, rooms) in &not_yet {
            assert!(
                !list_complete(service, list, *rooms),
                "{service:?} {list:?} {rooms}"
            );
        }
        assert!(list_complete(&State::Running, &loaded(2), 2));
        assert!(list_complete(&State::Running, &loaded(2), 3));
        assert!(list_complete(&State::Running, &loaded(0), 0));
        let uncounted = List::Loaded {
            maximum_number_of_rooms: None,
        };
        assert!(list_complete(&State::Running, &uncounted, 0));
    }

    /// A question asked before the room list is complete is held, so a
    /// store that has not synced, or holds part of the rooms, never calls
    /// a room gone; once complete, each held question is answered once,
    /// with the rooms the store holds by then, and a later one at once.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_question_waits_for_the_complete_room_list() {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let (keys, ids) = (Keys::default(), ThreadKeys::default());
        let mut finds = Finds::default();
        let (done, mut answer) = oneshot::channel();
        finds.ask(
            &client,
            &keys,
            &ids,
            Asked {
                rooms: vec![id("!kept:hs.test")],
                ..Asked::default()
            },
            done,
        );
        // A cold store: nothing is answered.
        assert_eq!(finds.held(), 1);
        let _held = answer.try_recv().unwrap_err();
        // Part of the rooms synced: still nothing.
        server
            .sync_room(&client, JoinedRoomBuilder::new(room_id!("!other:hs.test")))
            .await;
        let _held = answer.try_recv().unwrap_err();
        server
            .sync_room(&client, JoinedRoomBuilder::new(room_id!("!kept:hs.test")))
            .await;
        finds.completed(&client, &keys, &ids);
        assert_eq!(finds.held(), 0);
        let found = answer.try_recv().expect("answered once complete");
        assert!(found.rooms.first().copied().flatten().is_some());

        let (done, mut answer) = oneshot::channel();
        finds.ask(
            &client,
            &keys,
            &ids,
            Asked {
                rooms: vec![id("!never:hs.test")],
                ..Asked::default()
            },
            done,
        );
        assert_eq!(finds.held(), 0);
        let found = answer.try_recv().expect("answered at once");
        assert_eq!(found.rooms.len(), 1);
        assert!(found.rooms.iter().all(Option::is_none));
    }
}
