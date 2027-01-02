// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the fetching task gives way to, and what it lets go of where nothing
//! is kept. Its requests and what comes of them are tested by a started actor
//! in `tests/fetching.rs`. Every identifier is synthetic.

use eyeball::SharedObservable;
use kyubi_core::message_search::Stretch;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, RoomId, event_id, room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_test::{JoinedRoomBuilder, LeftRoomBuilder};
use serde_json::json;

use super::super::message_index::Following;
use super::super::message_index::table::{Asks, Query};
use super::super::room_settings::{RoomRequest, RoomsOwn, SpaceSetting};
use super::super::shared_rooms::Boards;
use super::*;
use crate::storage::FileStore;

/// How many times faster than the time the waits pass.
const TIMES: u32 = 100;

/// Longer than any wait of the task's takes then.
const LONG: Duration = Duration::from_millis(900);

fn tea() -> &'static RoomId {
    room_id!("!tea:hs.test")
}

/// An account with one room, of which a sync left something out.
struct Account {
    server: MatrixMockServer,
    client: Client,
    index: MessageIndex,
    _following: Following,
    chosen: watch::Sender<&'static str>,
    state: SharedObservable<State>,
    /// What the room list says of the sync's answers.
    answers: SharedObservable<ListState>,
    turns: Turns,
    loads: Loads,
    history: History,
    events: mpsc::UnboundedReceiver<AccountEvent>,
    dir: PathBuf,
}

impl Drop for Account {
    fn drop(&mut self) {
        let _gone = std::fs::remove_dir_all(&self.dir);
    }
}

/// Answers every question for how far back with what is chosen. Messages are
/// deleted after 30 days.
fn settings(chosen: watch::Receiver<&'static str>) -> RoomSettingsLookups {
    settings_beside(chosen, true)
}

/// The same; `of_space` for whether some space sets something.
fn settings_beside(chosen: watch::Receiver<&'static str>, of_space: bool) -> RoomSettingsLookups {
    let (route, mut requests) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = requests.recv().await {
            let value = json!(*chosen.borrow());
            match request {
                RoomRequest::Lookup(lookup) => {
                    let values = lookup.keys.iter().map(|key| {
                        Some(match &**key {
                            HISTORY => value.clone(),
                            DELETE_AFTER => json!("30-days"),
                            _ => json!(1_000),
                        })
                    });
                    let _gone = lookup.reply.send(values.collect());
                }
                RoomRequest::Rooms(lookup) => {
                    let value = if lookup.key == HISTORY {
                        value
                    } else {
                        json!("30-days")
                    };
                    let values = lookup.rooms.iter().map(|_room| {
                        Some(RoomsOwn {
                            value: value.clone(),
                            own: false,
                            locked: false,
                            certain: true,
                        })
                    });
                    let _gone = lookup.reply.send(values.collect());
                }
                RoomRequest::Spaces(lookup) => {
                    let value = of_space.then(|| json!("90-days"));
                    let says = lookup.spaces.iter().map(|_space| SpaceSetting {
                        own: value.clone(),
                        applies: value.clone(),
                        beside: Vec::new(),
                    });
                    let _gone = lookup.reply.send(says.collect());
                }
                other => {
                    let _others = other.into_lookup();
                }
            }
        }
    });
    route
}

impl Account {
    async fn new(state: State) -> Self {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let dir = std::env::temp_dir().join(format!("kyubi-history-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).expect("made");
        let index = MessageIndex::open(&dir).await;
        let following = index.follow(&client).await;
        index.attend(client.clone());
        let f = EventFactory::new()
            .room(tea())
            .sender(user_id!("@hana:hs.test"));
        let message = f
            .text_msg("tea")
            .event_id(event_id!("$1:hs.test"))
            .server_ts(1_600_000_000_000);
        let room = JoinedRoomBuilder::new(tea())
            .add_timeline_event(message)
            .set_timeline_limited()
            .set_timeline_prev_batch("t1");
        server.sync_room(&client, room).await;
        let (events, heard) = mpsc::unbounded_channel();
        let state = SharedObservable::new(state);
        let answers = SharedObservable::new(ListState::Init);
        let (chosen, choice) = watch::channel("everything");
        let turns = Turns::default();
        let loads = Loads::at(&turns, &SlowWaits::default());
        let history = History::start(Parts {
            client: client.clone(),
            acct: AcctId::new_random(),
            keys: Keys::default(),
            events,
            index: index.clone(),
            lookups: Some(settings(choice)),
            indexes: None,
            turns: turns.behind(),
            loads: loads.clone(),
            sync: state.subscribe(),
            answers: answers.subscribe(),
            times: Some(TIMES),
        });
        Self {
            server,
            client,
            index,
            _following: following,
            chosen,
            state,
            answers,
            turns,
            loads,
            history,
            events: heard,
            dir,
        }
    }

    /// Waits until the fetching stands so.
    async fn until(&mut self, stands: HistoryStands) {
        let heard = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                if let Some(AccountEvent::History(now)) = self.events.recv().await
                    && now.stands == stands
                {
                    return;
                }
            }
        });
        heard.await.expect("in time");
    }

    /// How many pages were asked for.
    async fn asked(&self) -> usize {
        let requests = self.server.server().received_requests().await;
        let requests = requests.expect("they are recorded");
        let pages = requests
            .iter()
            .filter(|request| request.url.path().ends_with("/messages"));
        pages.count()
    }
}

/// Nothing is asked for without a connection, nor while the user loads
/// messages.
#[tokio::test]
async fn it_gives_way_to_the_user_and_waits_for_a_connection() {
    let mut account = Account::new(State::Offline).await;
    account.until(HistoryStands::Offline).await;
    tokio::time::sleep(LONG).await;
    assert_eq!(account.asked().await, 0);
    let load = account.loads.begin(WaitsFor::Messages, RoomKey(1));
    account.state.set(State::Running);
    account.until(HistoryStands::Fetches).await;
    tokio::time::sleep(LONG).await;
    assert_eq!(account.asked().await, 0, "the user loads");
    drop(load);
    tokio::time::sleep(LONG).await;
    assert!(account.asked().await > 0);
    account.history.stop().await;
}

/// Where it stood in line for the account's turn, what was to be asked for is
/// looked at once more: the user may have begun to load messages.
#[tokio::test]
async fn it_looks_again_after_it_stood_in_line() {
    let account = Account::new(State::Running).await;
    let (_stopper, stop) = stopper();
    let mut other = stop.at(&account.turns);
    let (turn, _paused) = other.turn().await.expect("the turn is free");
    tokio::time::sleep(LONG).await;
    let load = account.loads.begin(WaitsFor::Messages, RoomKey(1));
    drop(turn);
    tokio::time::sleep(LONG).await;
    assert_eq!(account.asked().await, 0);
    drop(load);
    tokio::time::sleep(LONG).await;
    assert!(account.asked().await > 0);
}

fn home() -> &'static RoomId {
    room_id!("!home:hs.test")
}

fn milk() -> &'static RoomId {
    room_id!("!milk:hs.test")
}

/// An account with two rooms and a space, and its task, which has not begun;
/// what the task says goes to the receiver.
async fn with_a_space() -> (Account, Fetcher, mpsc::UnboundedReceiver<AccountEvent>) {
    let mut account = Account::new(State::Running).await;
    account.history.stop().await;
    let create = json!({
        "type": "m.room.create",
        "state_key": "",
        "event_id": "$create:hs.test",
        "sender": "@hana:hs.test",
        "origin_server_ts": 1,
        "content": { "room_version": "11", "type": "m.space" },
    });
    let space = JoinedRoomBuilder::new(home())
        .add_state_event(Raw::new(&create).expect("JSON").cast_unchecked());
    account.server.sync_room(&account.client, space).await;
    let other = JoinedRoomBuilder::new(milk());
    account.server.sync_room(&account.client, other).await;
    let (events, heard) = mpsc::unbounded_channel();
    let (fetcher, controls) = Fetcher::new(Parts {
        client: account.client.clone(),
        acct: AcctId::new_random(),
        keys: Keys::default(),
        events,
        index: account.index.clone(),
        lookups: Some(settings(account.chosen.subscribe())),
        indexes: None,
        turns: Turns::default(),
        loads: Loads::default(),
        sync: account.state.subscribe(),
        answers: account.answers.subscribe(),
        times: Some(TIMES),
    });
    // The task of the account is over, so its controls are free.
    account.history.controls = controls;
    (account, fetcher, heard)
}

/// The rooms of an account whose store did not give the lists of `lost`.
async fn lists_without(client: &Client, lost: &RoomId) -> ManyInputs {
    let mut inputs = ManyInputs::read(client).await;
    assert!(inputs.whole());
    inputs.lose_lists(lost);
    assert!(!inputs.whole());
    inputs
}

/// A space that the store did not name may be the one whose setting keeps a
/// room's messages: of a room that may be in it nothing is deleted or fetched,
/// while everything else goes by its settings.
#[tokio::test]
async fn nothing_goes_by_settings_asked_without_every_space() {
    let (account, mut fetcher, _heard) = with_a_space().await;
    let cut = async || {
        let (rooms, _space) = account.index.cuts().await.expect("read");
        let mut rooms = rooms.into_iter();
        let (_, cut_ms) = rooms.find(|(room, _)| room == tea()).expect("followed");
        cut_ms
    };
    for (lost, other) in [(home(), false), (tea(), true)] {
        fetcher.inputs = Some(lists_without(&account.client, lost).await);
        fetcher.stale = true;
        fetcher.read_settings().await;
        assert!(!fetcher.stale && fetcher.unread.is_some());
        assert_eq!(fetcher.account, Some(Depth::Everything));
        assert_eq!(fetcher.limit, Some(1_000_000_000));
        assert_eq!(fetcher.depths[tea()], None);
        assert!(!fetcher.days.contains_key(tea()));
        assert_eq!(fetcher.depths[milk()].is_some(), other);
        assert_eq!(fetcher.days.contains_key(milk()), other);
        fetcher.look(true).await.expect("looked");
        assert_eq!(cut().await, 0, "nothing is to be deleted");
    }
    fetcher.look_anew();
    fetcher.read_settings().await;
    assert!(!fetcher.stale && fetcher.unread.is_none());
    assert_eq!(fetcher.depths[tea()], Some(Depth::Everything));
    fetcher.look(true).await.expect("looked");
    assert!(cut().await > 0, "what is older than 30 days");
}

/// Where no space sets anything, no list that is missing changes an answer.
#[tokio::test]
async fn a_lost_list_is_nothing_where_no_space_sets_anything() {
    let (account, mut fetcher, _heard) = with_a_space().await;
    fetcher.parts.lookups = Some(settings_beside(account.chosen.subscribe(), false));
    fetcher.inputs = Some(lists_without(&account.client, home()).await);
    fetcher.read_settings().await;
    assert!(fetcher.unread.is_some(), "it is read again all the same");
    assert!(fetcher.unsure.is_empty());
    assert_eq!(fetcher.depths[tea()], Some(Depth::Everything));
    assert!(fetcher.days.contains_key(tea()));
}

/// A room whose setting is not known is not taken for one that was never
/// chosen, of which a cancel leaves what arrives. The other accounts go by
/// what was known of it, until the store fails a second time.
#[tokio::test]
async fn a_room_without_an_answer_waits() {
    let (account, mut fetcher, _heard) = with_a_space().await;
    let store = FileStore::new(&account.dir.join("secrets")).expect("fixture store");
    let data = account.dir.join("data");
    std::fs::create_dir_all(&data).expect("a directory");
    let book = Arc::new(AccountBook::open(&store, &data).expect("a new book"));
    let board = Boards::default().profile("main");
    let cache = account.dir.join("cache");
    fetcher.parts.indexes = Some(ProfileIndexes::new(
        book,
        cache,
        "main".to_owned(),
        board.clone(),
    ));
    account.chosen.send_replace("arriving");
    fetcher.wanted.cancelled_ms = 1;
    fetcher.read_settings().await;
    assert_eq!(fetcher.depth_of(&tea().to_owned()), Some(Depth::Arriving));
    for says in [true, true, false] {
        let missing = fetcher.parts.index.missing().await.expect("read");
        fetcher.keepers(&missing, 0).await;
        assert_eq!(
            board.cut_ms(fetcher.parts.acct, tea(), u64::MAX).is_some(),
            says
        );
        fetcher.inputs = Some(lists_without(&account.client, home()).await);
        fetcher.read_settings().await;
        assert_eq!(fetcher.depth_of(&tea().to_owned()), None);
    }
}

/// What a room, or a policy, sets itself holds whatever its spaces say.
#[tokio::test]
async fn a_rooms_own_setting_needs_no_space() {
    let (account, _fetcher, _heard) = with_a_space().await;
    let answer = |own, locked| {
        Some(RoomsOwn {
            value: json!("off"),
            own,
            locked,
            certain: true,
        })
    };
    for lost in [home(), milk()] {
        let inputs = lists_without(&account.client, lost).await;
        let first = inputs.rooms().next().map(|(room, _)| room.to_owned());
        assert_eq!(first.as_deref(), Some(milk()));
        for (own, locked) in [(true, false), (false, true), (false, false)] {
            let sure = inputs.sure(vec![answer(own, locked), None]);
            assert_eq!(sure, [answer(own, locked).filter(|_| own || locked), None]);
        }
    }
}

/// What the store could not give is read again by itself.
#[tokio::test]
async fn lists_that_were_lost_are_read_again() {
    let (account, mut fetcher, mut heard) = with_a_space().await;
    fetcher.inputs = Some(lists_without(&account.client, home()).await);
    let before = account.asked().await;
    let task = tokio::spawn(fetcher.run());
    let mut stood = Vec::new();
    let fetches = async {
        while stood.last() != Some(&HistoryStands::Fetches) {
            if let Some(AccountEvent::History(now)) = heard.recv().await {
                stood.push(now.stands);
            }
        }
        while account.asked().await == before {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let fetched = tokio::time::timeout(Duration::from_secs(20), fetches).await;
    fetched.expect("in time");
    assert_eq!(stood, [HistoryStands::Done, HistoryStands::Fetches]);
    task.abort();
}

/// While it stands in line behind a command it still hears what goes on, such
/// as that the connection is gone.
#[tokio::test]
async fn it_hears_what_changes_while_it_stands_in_line() {
    let mut account = Account::new(State::Running).await;
    let (_stopper, stop) = stopper();
    let mut other = stop.at(&account.turns);
    let _turn = other.turn().await.expect("the turn is free");
    account.until(HistoryStands::Fetches).await;
    tokio::time::sleep(LONG).await;
    account.state.set(State::Offline);
    account.until(HistoryStands::Offline).await;
    assert_eq!(account.asked().await, 0);
}

/// Where nothing is kept for the whole account, nothing stays of a room that
/// it left.
#[tokio::test]
async fn nothing_stays_of_a_room_that_was_left() {
    let account = Account::new(State::Offline).await;
    account.index.settle().await;
    let held = async || account.index.held().await.expect("read");
    assert_eq!(held().await, BTreeSet::from([tea().to_owned()]));
    let left = LeftRoomBuilder::new(tea());
    account
        .server
        .mock_sync()
        .ok_and_run(&account.client, |builder| {
            builder.add_left_room(left);
        })
        .await;
    account.chosen.send_replace("arriving");
    account.history.settings_changed();
    tokio::time::sleep(LONG).await;
    assert_eq!(held().await.len(), 1);
    account.chosen.send_replace("off");
    account.history.settings_changed();
    tokio::time::sleep(LONG).await;
    assert_eq!(held().await, BTreeSet::new());
}

/// Sync counts as running before the homeserver has answered at all. Until it
/// has, the clock may be wrong by years, and nothing is deleted by it.
#[tokio::test]
async fn nothing_is_deleted_before_the_homeserver_answered() {
    let account = Account::new(State::Running).await;
    account.index.settle().await;
    let messages = async || {
        let days = account.index.days(u64::MAX).await.expect("read");
        days.iter().map(|day| day.messages).sum::<u64>()
    };
    tokio::time::sleep(LONG).await;
    assert_eq!(messages().await, 1, "it is years old, but by which clock");
    account.answers.set(ListState::Error {
        from: Box::new(ListState::Init),
    });
    tokio::time::sleep(LONG).await;
    assert_eq!(messages().await, 1, "an error is no answer");
    account.answers.set(ListState::SettingUp);
    tokio::time::sleep(LONG).await;
    assert_eq!(messages().await, 0);
}

/// An error alone does not make the next answer vouch for the clock anew, and
/// the clock of before stays good. After a sleep or a change of the network it
/// takes an answer over a new connection.
#[tokio::test]
async fn after_a_wake_nothing_is_deleted_before_a_new_answer() {
    let account = Account::new(State::Running).await;
    account.index.settle().await;
    let messages = async || {
        let days = account.index.days(u64::MAX).await.expect("read");
        days.iter().map(|day| day.messages).sum::<u64>()
    };
    let arrives = async |id: &str| {
        let message = EventFactory::new()
            .room(tea())
            .sender(user_id!("@hana:hs.test"))
            .text_msg("tea")
            .event_id(EventId::parse(id).expect("an event ID"))
            .server_ts(1_600_000_000_000);
        let room = JoinedRoomBuilder::new(tea()).add_timeline_event(message);
        account.server.sync_room(&account.client, room).await;
        account.index.settle().await;
        account.history.settings_changed();
        tokio::time::sleep(LONG).await;
    };
    let error = || ListState::Error {
        from: Box::new(ListState::Running),
    };
    account.answers.set(ListState::Running);
    tokio::time::sleep(LONG).await;
    assert_eq!(messages().await, 0);
    account.answers.set(error());
    arrives("$2:hs.test").await;
    assert_eq!(messages().await, 0, "the clock is as good as it was");
    account.history.wake();
    arrives("$3:hs.test").await;
    assert_eq!(messages().await, 1, "nobody looked at a certificate since");
    account.answers.set(ListState::Running);
    arrives("$4:hs.test").await;
    assert_eq!(messages().await, 0);
}

/// A clock that was years ahead when the account started, and is set right
/// before the homeserver answers, is right from then on.
#[test]
fn a_clock_that_is_set_right_is_right() {
    const YEAR: u64 = 365 * 86_400_000;
    for times in [1, 50] {
        let clock = Clock {
            began_ms: 10 * YEAR,
            times,
        };
        assert_eq!(clock.reads(8 * YEAR), 8 * YEAR);
        assert_eq!(clock.reads(10 * YEAR), 10 * YEAR);
        assert_eq!(clock.reads(10 * YEAR + 7), 10 * YEAR + 7 * u64::from(times));
    }
}

/// Up to when the room list has heard of every room is the moment of the
/// answer before the latest: 20 rooms are asked for first, and then 100 more
/// each time. After an interruption it begins anew.
#[test]
fn the_room_list_has_heard_of_a_room_an_answer_later() {
    let mut list = List::default();
    let hears = |list: &mut List, rooms, times: std::ops::Range<u64>| -> Vec<u64> {
        times.map(|at| list.answered(true, rooms, at)).collect()
    };
    assert_eq!(hears(&mut list, 150, 1..7), [0, 0, 0, 3, 4, 5]);
    assert_eq!(list.answered(false, 150, 7), 0);
    assert_eq!(hears(&mut list, 0, 8..11), [0, 8, 9]);
    // Rooms that were joined since are asked for in the next one.
    assert_eq!(hears(&mut list, 400, 11..15), [10, 0, 12, 13]);
}

/// The index hears from the room list by itself up to when every room was
/// heard of. An interruption between two answers is not missed.
#[tokio::test]
async fn an_interruption_of_the_room_list_is_not_missed() {
    let it = Account::new(State::Running).await;
    let board = Boards::default().profile("main").hurried(TIMES);
    let answers = SharedObservable::new(ListState::Init);
    let list = tokio::spawn(follow_list(
        answers.subscribe(),
        it.client.clone(),
        AcctId::new_random(),
        it.index.clone(),
        board,
    ));
    let heard = async || {
        it.index.settle().await;
        let query = Query {
            rooms: Vec::new(),
            asks: Asks::Own(HashMap::new()),
            words: Vec::new(),
            narrows: false,
            stretch: Stretch {
                from: None,
                until: None,
            },
            senders: HashMap::new(),
            ignored: Vec::new(),
        };
        let looked = it.index.look(query, Arc::default()).await.expect("read");
        looked.expect("nobody stops it").heard_ms
    };
    let says = async |state: ListState| {
        let _before = answers.set(state);
        // The task takes each before the next one.
        tokio::time::sleep(Duration::from_millis(20)).await;
        heard().await
    };
    assert_eq!(says(ListState::Running).await, 0);
    assert_eq!(says(ListState::Running).await, 0);
    let first = says(ListState::Running).await;
    assert!(first > 0 && first < now_ms());
    let error = || ListState::Error {
        from: Box::new(ListState::Running),
    };
    assert_eq!(says(error()).await, first);
    // The two answers after it say nothing of what came between.
    assert_eq!(says(ListState::Running).await, first);
    assert_eq!(says(ListState::Running).await, first);
    assert!(says(ListState::Running).await > first);
    list.abort();
}

/// Who takes a room over waits first, whether another account kept it or none
/// had said yet who does. A room that was its own from the start, or is gone,
/// makes it wait for nothing.
#[test]
fn a_room_that_was_waited_for_is_taken_over_like_any_other() {
    let mut left = None;
    let mut now = |keeper: Option<Keeper>| {
        let keepers = keeper.map(|keeper| (tea().to_owned(), keeper));
        takes_over(&mut left, &keepers.into_iter().collect())
    };
    let other = Some(Keeper::Other(7));
    assert!(!now(Some(Keeper::Own)));
    assert!(!now(Some(Keeper::Own)));
    assert!(!now(Some(Keeper::Unknown)));
    assert!(now(Some(Keeper::Own)));
    assert!(!now(Some(Keeper::Own)));
    assert!(!now(other));
    assert!(now(Some(Keeper::Own)));
    assert!(!now(other));
    assert!(!now(None));
    assert!(!now(Some(Keeper::Own)));
}
