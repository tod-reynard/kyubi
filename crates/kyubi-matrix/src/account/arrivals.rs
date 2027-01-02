// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When each message came in
//! ([D709](../../../../docs/architecture.md#decision-records);
//! [verification.md §140](../../../../docs/verification.md#140-message-times)).
//!
//! Matrix says only when a message was sent. So a task of the account hears
//! every answer of the server and keeps a record for each room of its newest
//! events and when each came in. `kyubi_core::message_arrivals` decides all
//! of it: which events have a time, and which times may say that a message is
//! late. This file reads the answers and the clock, keeps the records and
//! tells the UI the times of the rows it shows.
//!
//! A time of arrival says when this computer was on and connected. So a
//! record is sealed under the account's store key before the SDK's store gets
//! it, names the room and its events by keyed hashes, and is in no log.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use kyubi_core::message_arrivals::{Came, Event, Known, Link, answered, arrived};
use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::ruma::{EventId, OwnedEventId, RoomId, UInt};
use matrix_sdk::sync::RoomUpdates;
use matrix_sdk::{Client, RoomState};
use tokio::sync::{broadcast, mpsc};

use super::actor::AccountEvent;
use super::rows::{Keys, RoomKey, RowKey};
use crate::fault::Fault;
use crate::log_events;
use crate::storage::keys::StoreKey;
use crate::storage::sealed::{Purpose, open, seal};

/// What the names of rooms and events in a record are hashed for.
const NAMES: &str = "kyubi 2026-12-25 names in the record of arrivals";

/// How long an entry of a stored record is: the event, how it came, and when.
const ENTRY: usize = 17;

/// A row that shows an event.
struct ShownRow {
    room: RoomKey,
    event: OwnedEventId,
    row: RowKey,
}

/// Tells the account's task of each row that shows an event, once.
#[derive(Clone, Default)]
pub(super) struct Rows(Arc<Mutex<RowsInner>>);

#[derive(Default)]
struct RowsInner {
    /// The rows told of.
    told: HashSet<RowKey>,
    /// The task, while one runs.
    task: Option<mpsc::UnboundedSender<ShownRow>>,
}

impl Rows {
    /// `row` of `room` shows `event`.
    pub(super) fn shown(&self, room: RoomKey, event: &EventId, row: RowKey) {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let RowsInner { told, task } = &mut *inner;
        if let Some(task) = task
            && told.insert(row)
        {
            let event = event.to_owned();
            let _told = task.send(ShownRow { room, event, row });
        }
    }

    /// The rows from now on, for a task that starts.
    fn listen(&self) -> mpsc::UnboundedReceiver<ShownRow> {
        let (task, rows) = mpsc::unbounded_channel();
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = RowsInner {
            told: HashSet::new(),
            task: Some(task),
        };
        rows
    }
}

/// How often the account's sync was started, which breaks the connection the
/// times are judged by: another sync's answers go on while the room list's
/// waits for its next start.
#[derive(Clone, Default)]
pub(super) struct Starts(Arc<AtomicU64>);

impl Starts {
    /// The sync starts.
    pub(super) fn add(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }

    fn count(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

/// Names rooms and events by hashes that nobody without the account's store
/// key can aim at, the same in every run.
struct Names([u8; 32]);

impl Names {
    fn new(key: &StoreKey) -> Self {
        Self(blake3::derive_key(NAMES, key.as_bytes()))
    }

    fn event(&self, event: &EventId) -> u64 {
        let mut first = [0_u8; 8];
        first.copy_from_slice(&blake3::keyed_hash(&self.0, event.as_bytes()).as_bytes()[..8]);
        u64::from_le_bytes(first)
    }

    fn room(&self, room: &RoomId) -> [u8; 32] {
        *blake3::keyed_hash(&self.0, room.as_bytes()).as_bytes()
    }
}

/// A record as it is stored.
fn written(record: &[Known]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(record.len() * ENTRY);
    for Known { event, came } in record {
        let (how, at) = match came {
            None => (0, 0),
            Some(Came { at, live: false }) => (1, *at),
            Some(Came { at, live: true }) => (2, *at),
        };
        bytes.extend(event.to_le_bytes());
        bytes.push(how);
        bytes.extend(at.to_le_bytes());
    }
    bytes
}

/// The record that [`written`] gave `bytes` for; `None` for any others.
fn read(bytes: &[u8]) -> Option<Vec<Known>> {
    let (entries, rest) = bytes.as_chunks::<ENTRY>();
    let number = |bytes: &[u8]| bytes.try_into().ok().map(u64::from_le_bytes);
    let entry = |entry: &[u8; ENTRY]| {
        let at = number(&entry[9..])?;
        Some(Known {
            event: number(&entry[..8])?,
            came: match entry[8] {
                0 => None,
                1 => Some(Came { at, live: false }),
                2 => Some(Came { at, live: true }),
                _ => return None,
            },
        })
    };
    rest.is_empty()
        .then(|| entries.iter().map(entry).collect())
        .flatten()
}

/// What is held of a room.
#[derive(Default)]
struct Held {
    /// Its record; none while the store has not given it.
    record: Option<Vec<Known>>,
    /// How many times answers had been lost when its last one came.
    losses: u64,
    /// The rows that show each event.
    rows: HashMap<u64, Vec<RowKey>>,
}

impl Held {
    /// When the event came in, where that is known.
    fn came(&self, event: u64) -> Option<Came> {
        let mut record = self.record.iter().flatten();
        record.find(|known| known.event == event)?.came
    }
}

/// When `event` says it was sent. Not `TimelineEvent::timestamp_raw`, which
/// matrix-sdk caps at its own clock: an event of a sender whose clock runs
/// ahead was then sent before the connection it came by, and the core is
/// told that it may have waited for this device.
fn sent(event: &TimelineEvent) -> Option<u64> {
    let at: Option<UInt> = event.raw().get_field("origin_server_ts").ok()?;
    at.map(Into::into)
}

/// What the task needs.
pub(super) struct Parts {
    pub(super) client: Client,
    pub(super) keys: Keys,
    pub(super) events: mpsc::UnboundedSender<AccountEvent>,
    /// The account's store key.
    pub(super) key: Arc<StoreKey>,
    pub(super) starts: Starts,
    /// The wall clock, in milliseconds since the epoch.
    pub(super) clock: fn() -> Option<u64>,
}

/// The task's state.
struct Arrivals {
    parts: Parts,
    names: Names,
    /// The connection, and the start of the sync it belongs to.
    link: Option<(u64, Link)>,
    /// How many times answers were lost, since this task was too slow.
    losses: u64,
    rooms: HashMap<RoomKey, Held>,
}

/// Keeps when the events of the account's rooms came in, from now on, and
/// tells the UI the times of the rows it shows. Called before the sync
/// starts, so that no answer is missed.
pub(super) fn watch(parts: Parts) -> impl Future<Output = ()> + Send + 'static {
    let mut updates = parts.client.subscribe_to_all_room_updates();
    let mut rows = parts.keys.arrivals().listen();
    let mut arrivals = Arrivals::new(parts);
    async move {
        arrivals.sweep().await;
        loop {
            tokio::select! {
                // An answer first: its rows are then looked up in the new
                // record.
                biased;
                update = updates.recv() => match update {
                    Ok(update) => arrivals.answer(update).await,
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        arrivals.losses += 1;
                        // One of them may have said that a room was left.
                        arrivals.sweep().await;
                    }
                    Err(broadcast::error::RecvError::Closed) => return,
                },
                Some(row) = rows.recv() => arrivals.row(row).await,
            }
        }
    }
}

impl Arrivals {
    fn new(parts: Parts) -> Self {
        Self {
            names: Names::new(&parts.key),
            parts,
            link: None,
            losses: 0,
            rooms: HashMap::new(),
        }
    }

    /// Takes in one answer of the server.
    async fn answer(&mut self, update: RoomUpdates) {
        // A room that is back at an invite or a knock was left meanwhile.
        let gone = update.left.keys().chain(update.invited.keys());
        for id in gone.chain(update.knocked.keys()) {
            self.forget(id).await;
        }
        let Some(now) = (self.parts.clock)() else {
            self.link = None;
            self.losses += 1;
            return;
        };
        let start = self.parts.starts.count();
        let before = self.link.filter(|(of, _)| *of == start);
        let link = answered(before.map(|(_, link)| link), now);
        self.link = Some((start, link));
        for (id, joined) in update.joined {
            let timeline = joined.timeline;
            if timeline.events.is_empty() {
                continue;
            }
            let events: Vec<Event> = timeline
                .events
                .iter()
                .filter_map(|event| {
                    Some(Event {
                        event: self.names.event(event.event_id()?),
                        sent: sent(event),
                    })
                })
                .collect();
            let losses = self.losses;
            let held = self.held(&id).await;
            let Some(before) = &held.record else {
                // The store may give it next time. This answer is lost to
                // it then.
                self.losses += 1;
                continue;
            };
            // What was lost may have been this room's.
            let limited = timeline.limited || held.losses != losses;
            held.losses = losses;
            let record = arrived(before, link, limited, &events);
            if record == *before {
                continue;
            }
            let bytes = written(&record);
            held.record = Some(record);
            let came: BTreeSet<u64> = events.iter().map(|event| event.event).collect();
            let told = came
                .into_iter()
                .filter_map(|event| Some((held.rows.get(&event)?, held.came(event)?)))
                .flat_map(|(rows, came)| rows.iter().map(move |row| (*row, came)))
                .collect();
            self.tell(told);
            self.keep(&id, &bytes).await;
        }
    }

    /// Takes in a row the UI is given.
    async fn row(&mut self, shown: ShownRow) {
        let Some(id) = self.parts.keys.room_id(shown.room) else {
            return;
        };
        let event = self.names.event(&shown.event);
        let held = self.held(&id).await;
        held.rows.entry(event).or_default().push(shown.row);
        let came = held.came(event);
        self.tell(came.map(|came| (shown.row, came)).into_iter().collect());
    }

    fn tell(&self, times: Vec<(RowKey, Came)>) {
        if !times.is_empty() {
            let _told = self.parts.events.send(AccountEvent::Arrived(times));
        }
    }

    /// What is held of room `id`, with its record from the store once that
    /// gives it. A value that does not open or is no record is an empty one:
    /// nothing in it is guessed at.
    async fn held(&mut self, id: &RoomId) -> &mut Held {
        let room = self.parts.keys.room(id);
        let mut from_store = None;
        if self
            .rooms
            .get(&room)
            .is_none_or(|held| held.record.is_none())
        {
            let (place, purpose) = self.place(id);
            let store = self.parts.client.state_store();
            from_store = store.get_custom_value(&place).await.ok().map(|stored| {
                stored
                    .and_then(|bytes| open(self.parts.key.as_bytes(), purpose, &bytes).ok())
                    .and_then(|bytes| read(&bytes))
                    .unwrap_or_default()
            });
        }
        let held = self.rooms.entry(room).or_default();
        if from_store.is_some() {
            held.record = from_store;
        }
        held
    }

    /// Where the record of room `id` is stored, and what it is sealed for.
    fn place(&self, id: &RoomId) -> (Vec<u8>, Purpose) {
        let name = self.names.room(id);
        let place = format!("rooms.arrivals.v1.{}", blake3::Hash::from(name));
        (place.into_bytes(), Purpose::Arrivals(name))
    }

    async fn keep(&self, id: &RoomId, record: &[u8]) {
        let (place, purpose) = self.place(id);
        let why = match seal(self.parts.key.as_bytes(), purpose, record) {
            Ok(sealed) => {
                let store = self.parts.client.state_store();
                let written = store.set_custom_value(&place, sealed).await;
                written.err().map(|error| Fault::of(&error).why)
            }
            Err(_) => Some("not_sealed"),
        };
        if let Some(why) = why {
            tracing::warn!(name: log_events::ACCOUNT_ARRIVALS_NOT_KEPT, written = false, why);
        }
    }

    /// Drops the records of the rooms the account is not in, for what no
    /// answer said to this task.
    async fn sweep(&mut self) {
        for room in self.parts.client.rooms() {
            if room.state() != RoomState::Joined {
                self.forget(room.room_id()).await;
            }
        }
    }

    /// Drops the record of a room the account has left.
    async fn forget(&mut self, id: &RoomId) {
        let room = self.parts.keys.room(id);
        if let Some(held) = self.rooms.get_mut(&room) {
            held.record = Some(Vec::new());
        }
        let (place, _) = self.place(id);
        let store = self.parts.client.state_store();
        // Most rooms that were left have none, and a removal writes.
        if matches!(store.get_custom_value(&place).await, Ok(None)) {
            return;
        }
        if let Err(error) = store.remove_custom_value(&place).await {
            let why = Fault::of(&error).why;
            tracing::warn!(name: log_events::ACCOUNT_ARRIVALS_NOT_KEPT, written = false, why);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use matrix_sdk::ruma::{room_id, user_id};
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk_test::event_factory::EventFactory;
    use matrix_sdk_test::{InvitedRoomBuilder, JoinedRoomBuilder, LeftRoomBuilder};
    use proptest::prelude::*;

    use super::*;
    use crate::storage::{AcctId, FileStore};

    thread_local! {
        static NOW: Cell<u64> = const { Cell::new(0) };
    }

    /// A minute, in milliseconds.
    const MINUTE: u64 = 60_000;
    /// Some moment.
    const NINE: u64 = 1_766_000_000_000;

    /// An account whose server's answers the test gives, one at a time.
    struct Bench {
        server: MatrixMockServer,
        client: Client,
        key: Arc<StoreKey>,
        updates: broadcast::Receiver<RoomUpdates>,
        arrivals: Arrivals,
        told: mpsc::UnboundedReceiver<AccountEvent>,
        rows: mpsc::UnboundedReceiver<ShownRow>,
        dir: std::path::PathBuf,
    }

    fn arrivals(
        client: &Client,
        key: &Arc<StoreKey>,
        keys: &Keys,
    ) -> (
        Arrivals,
        mpsc::UnboundedReceiver<AccountEvent>,
        mpsc::UnboundedReceiver<ShownRow>,
    ) {
        let (parts, told) = parts(client, key, keys);
        let rows = keys.arrivals().listen();
        (Arrivals::new(parts), told, rows)
    }

    fn parts(
        client: &Client,
        key: &Arc<StoreKey>,
        keys: &Keys,
    ) -> (Parts, mpsc::UnboundedReceiver<AccountEvent>) {
        let (events, told) = mpsc::unbounded_channel();
        let parts = Parts {
            client: client.clone(),
            keys: keys.clone(),
            events,
            key: Arc::clone(key),
            starts: Starts::default(),
            // Before the epoch where the test says nothing.
            clock: || Some(NOW.get()).filter(|now| *now > 0),
        };
        (parts, told)
    }

    impl Bench {
        async fn new() -> Self {
            let server = MatrixMockServer::new().await;
            let client = server.client_builder().build().await;
            let dir = std::env::temp_dir().join(format!("kyubi-arrivals-{}", AcctId::new_random()));
            let store = FileStore::new(&dir).expect("a fixture store");
            let key = StoreKey::create(&store, AcctId::new_random()).expect("a store key");
            let key = Arc::new(key);
            let (arrivals, told, rows) = arrivals(&client, &key, &Keys::default());
            let updates = client.subscribe_to_all_room_updates();
            Self {
                server,
                client,
                key,
                updates,
                arrivals,
                told,
                rows,
                dir,
            }
        }

        /// The account's next actor starts, in the same Kyubi or a new one:
        /// the keys of the rooms and rows go on.
        fn start_again(&mut self) {
            let keys = self.arrivals.parts.keys.clone();
            (self.arrivals, self.told, self.rows) = arrivals(&self.client, &self.key, &keys);
        }

        /// The server says that the account is in the room no more, or is
        /// invited to it again.
        async fn out_of_it(&mut self, invited: bool) -> RoomUpdates {
            let id = room_id!("!room:hs.test");
            let sync = self.server.mock_sync();
            sync.ok_and_run(&self.client, |answer| {
                if invited {
                    answer.add_invited_room(InvitedRoomBuilder::new(id));
                } else {
                    answer.add_left_room(LeftRoomBuilder::new(id));
                }
            })
            .await;
            self.updates.recv().await.expect("an answer")
        }

        /// Whether the store holds a record of the room.
        async fn stored(&self) -> bool {
            let (place, _) = self.arrivals.place(room_id!("!room:hs.test"));
            let store = self.client.state_store();
            let stored = store.get_custom_value(&place).await;
            stored.expect("it reads").is_some()
        }

        /// The server's answer at `now`, with messages by ID and the time
        /// they say they were sent; with a gap before them where `limited`.
        async fn answer(&mut self, now: u64, limited: bool, messages: &[(&str, u64)]) {
            let update = self.lost(limited, messages).await;
            NOW.set(now);
            self.arrivals.answer(update).await;
        }

        /// An answer that the task never sees.
        async fn lost(&mut self, limited: bool, messages: &[(&str, u64)]) -> RoomUpdates {
            let make = EventFactory::new().sender(user_id!("@ann:hs.test"));
            let mut room = JoinedRoomBuilder::new(room_id!("!room:hs.test"));
            if limited {
                room = room.set_timeline_limited();
            }
            for (id, sent) in messages {
                let id = EventId::parse(id).expect("an ID");
                let event = make.text_msg("hello").event_id(&id);
                room = room.add_timeline_event(event.server_ts(*sent));
            }
            self.server.sync_room(&self.client, room).await;
            self.updates.recv().await.expect("an answer")
        }

        /// The time the UI is told for a row that shows message `id`.
        async fn row(&mut self, id: &str) -> Option<Came> {
            let keys = &self.arrivals.parts.keys;
            let row = RowKey(keys.fresh());
            let room = keys.room(room_id!("!room:hs.test"));
            let id = EventId::parse(id).expect("an ID");
            keys.arrivals().shown(room, &id, row);
            // Told of once, however often it is drawn.
            keys.arrivals().shown(room, &id, row);
            let shown = self.rows.try_recv().expect("the row");
            assert!(self.rows.try_recv().is_err());
            self.arrivals.row(shown).await;
            self.times()
                .into_iter()
                .find_map(|(of, came)| (of == row).then_some(came))
        }

        /// What the UI was told since the last call.
        fn times(&mut self) -> Vec<(RowKey, Came)> {
            let mut all = Vec::new();
            while let Ok(event) = self.told.try_recv() {
                if let AccountEvent::Arrived(times) = event {
                    all.extend(times);
                }
            }
            all
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _removed = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// D709: a room's first messages have no time, and neither has one that
    /// stands after a gap or that stands before a known one; what comes as
    /// something new has the time of its answer.
    #[tokio::test]
    async fn only_what_comes_as_something_new_has_a_time() {
        let mut bench = Bench::new().await;
        bench.answer(NINE, false, &[("$a", NINE - MINUTE)]).await;
        assert_eq!(bench.row("$a").await, None);
        let at = NINE + MINUTE;
        bench.answer(at, false, &[("$b", at - 1_000)]).await;
        assert_eq!(bench.row("$b").await, Some(Came { at, live: true }));
        // Sent before the connection began: it may have waited for us.
        let at = at + MINUTE;
        bench.answer(at, false, &[("$c", NINE - 1)]).await;
        assert_eq!(bench.row("$c").await, Some(Came { at, live: false }));
        // Older ones, with a known one after them.
        let older = [("$0", NINE - 9 * MINUTE), ("$c", NINE - 1)];
        bench.answer(at, false, &older).await;
        assert_eq!(bench.row("$0").await, None);
        assert_eq!(bench.row("$c").await, Some(Came { at, live: false }));
        // Something was left out before it.
        bench.answer(at, true, &[("$d", at)]).await;
        assert_eq!(bench.row("$d").await, None);
    }

    /// A row that is drawn before the answer is taken in is told its time
    /// with it, and in every place that shows the message.
    #[tokio::test]
    async fn a_row_that_is_there_first_is_told() {
        let mut bench = Bench::new().await;
        bench.answer(NINE, false, &[("$a", NINE)]).await;
        assert_eq!(bench.row("$b").await, None);
        assert_eq!(bench.row("$b").await, None);
        bench.answer(NINE + 5, false, &[("$b", NINE + 1)]).await;
        let came = Came {
            at: NINE + 5,
            live: true,
        };
        let times = bench.times();
        assert_eq!(times.len(), 2);
        assert!(times.iter().all(|(_, at)| *at == came));
    }

    /// D709: the times are read back after a start, and what came while
    /// Kyubi was off has the time it came in then, which says nothing of a
    /// late message. A room that was left has no record any more.
    #[tokio::test]
    async fn the_record_outlives_a_start_and_not_the_room() {
        let mut bench = Bench::new().await;
        bench.answer(NINE, false, &[("$a", NINE)]).await;
        let at = NINE + MINUTE;
        bench.answer(at, false, &[("$b", at)]).await;
        bench.start_again();
        assert_eq!(bench.row("$a").await, None);
        assert_eq!(bench.row("$b").await, Some(Came { at, live: true }));
        let later = at + 600 * MINUTE;
        bench.answer(later, false, &[("$c", at + MINUTE)]).await;
        let came = Came {
            at: later,
            live: false,
        };
        assert_eq!(bench.row("$c").await, Some(came));
        let update = bench.out_of_it(false).await;
        bench.arrivals.answer(update).await;
        assert_eq!(bench.row("$b").await, None);
        assert!(!bench.stored().await);
        bench.start_again();
        assert_eq!(bench.row("$b").await, None);
    }

    /// A room that is back at an invite was left while nobody listened, and
    /// an answer that this task never saw, or saw without a clock, may say
    /// that a room was left.
    #[tokio::test]
    async fn a_room_left_unseen_leaves_no_record() {
        for (invited, seen) in [(true, true), (false, true), (false, false)] {
            let mut bench = Bench::new().await;
            bench.answer(NINE, false, &[("$a", NINE)]).await;
            assert!(bench.stored().await);
            let update = bench.out_of_it(invited).await;
            if seen {
                NOW.set(0);
                bench.arrivals.answer(update).await;
            } else {
                bench.start_again();
                bench.arrivals.sweep().await;
            }
            assert!(!bench.stored().await, "{invited} {seen}");
        }
    }

    /// The account's next actor tells the times again, since its rows may
    /// keep their keys (D541).
    #[tokio::test]
    async fn the_next_actor_tells_the_times_again() {
        let mut bench = Bench::new().await;
        bench.answer(NINE, false, &[("$a", NINE)]).await;
        let at = NINE + MINUTE;
        bench.answer(at, false, &[("$b", at)]).await;
        let keys = bench.arrivals.parts.keys.clone();
        let (room, row) = (keys.room(room_id!("!room:hs.test")), RowKey(keys.fresh()));
        let event = EventId::parse("$b").expect("an ID");
        for _ in 0..2 {
            keys.arrivals().shown(room, &event, row);
            let shown = bench.rows.try_recv().expect("the row");
            bench.arrivals.row(shown).await;
            assert_eq!(bench.times(), [(row, Came { at, live: true })]);
            bench.start_again();
        }
    }

    /// A message from a clock that runs ahead was not sent before the
    /// connection it came by, whatever matrix-sdk makes of its time.
    #[tokio::test]
    async fn a_time_in_the_future_stays_there() {
        let mut bench = Bench::new().await;
        // The SDK compares with the real clock.
        let now = super::super::notify::now_ms().expect("a clock");
        bench.answer(now, false, &[("$a", now)]).await;
        bench.start_again();
        let at = now + MINUTE;
        bench.answer(at, false, &[("$b", at + 9 * MINUTE)]).await;
        assert_eq!(bench.row("$b").await, Some(Came { at, live: true }));
    }

    /// The audit's first finding: a start of the sync breaks the connection,
    /// however short the pause.
    #[tokio::test]
    async fn a_start_of_the_sync_breaks_the_connection() {
        let mut bench = Bench::new().await;
        bench.answer(NINE, false, &[("$a", NINE)]).await;
        bench.arrivals.parts.starts.add();
        let at = NINE + 1_000;
        bench.answer(at, false, &[("$b", at - 1)]).await;
        assert_eq!(bench.row("$b").await, Some(Came { at, live: false }));
    }

    /// The audit's second finding: a message whose answer was lost, and that
    /// comes again with the whole room, is not taken for new. The next one
    /// is.
    #[tokio::test]
    async fn after_lost_answers_nothing_is_guessed() {
        let mut bench = Bench::new().await;
        bench.answer(NINE, false, &[("$a", NINE)]).await;
        // Without a clock nothing can be noted.
        bench.answer(0, false, &[("$b", NINE + 1)]).await;
        let at = NINE + MINUTE;
        let whole = [("$a", NINE), ("$b", NINE + 1)];
        bench.answer(at, false, &whole).await;
        assert_eq!(bench.row("$b").await, None);
        bench.answer(at, false, &[("$c", at)]).await;
        assert_eq!(bench.row("$c").await, Some(Came { at, live: true }));
    }

    /// The task counts the answers it was too slow for, takes away what
    /// they may have ended, and goes on.
    #[tokio::test]
    async fn the_task_goes_on_after_lost_answers() {
        let mut bench = Bench::new().await;
        let keys = bench.arrivals.parts.keys.clone();
        NOW.set(NINE);
        let (parts, mut told) = parts(&bench.client, &bench.key, &keys);
        let task = watch(parts);
        // More than the channel holds, and none is read yet.
        for n in 0..40_u64 {
            let _heard = bench.lost(false, &[(&format!("$e{n}"), NINE)]).await;
        }
        let row = |id: &str| {
            let row = RowKey(keys.fresh());
            let room = keys.room(room_id!("!room:hs.test"));
            let event = EventId::parse(id).expect("an ID");
            keys.arrivals().shown(room, &event, row);
            row
        };
        // The first that is left counts as after a gap, the others as new.
        let (_first, last) = (row("$e8"), row("$e39"));
        let came = Came {
            at: NINE,
            live: true,
        };
        let hears = async {
            while let Some(event) = told.recv().await {
                if let AccountEvent::Arrived(times) = event {
                    return times;
                }
            }
            Vec::new()
        };
        tokio::select! {
            () = task => panic!("the task ended"),
            times = hears => assert_eq!(times, [(last, came)]),
        }
    }

    /// What the store holds is sealed, for its room alone, and neither it
    /// nor its place names the room or a message.
    #[tokio::test]
    async fn the_stored_record_is_sealed_for_its_room() {
        let mut bench = Bench::new().await;
        bench.answer(NINE, false, &[("$a", NINE)]).await;
        let (place, purpose) = bench.arrivals.place(room_id!("!room:hs.test"));
        let store = bench.client.state_store();
        let stored = store.get_custom_value(&place).await.expect("it reads");
        let stored = stored.expect("a record");
        assert!(!String::from_utf8_lossy(&place).contains("room:"));
        let key = bench.key.as_bytes();
        let opened = open(key, purpose, &stored).expect("it opens");
        let event = bench
            .arrivals
            .names
            .event(&EventId::parse("$a").expect("an ID"));
        let known = Known { event, came: None };
        assert_eq!(read(&opened).map(|record| record == [known]), Some(true));
        let (_, other) = bench.arrivals.place(room_id!("!other:hs.test"));
        open(key, other, &stored).unwrap_err();
    }

    proptest! {
        /// A record is read as it was written, and nothing else is read.
        #[test]
        fn a_record_reads_back(
            entries in prop::collection::vec((any::<u64>(), any::<Option<(u64, bool)>>()), 0..40),
            cut in 1..ENTRY,
        ) {
            let record: Vec<Known> = entries
                .into_iter()
                .map(|(event, came)| Known {
                    event,
                    came: came.map(|(at, live)| Came { at, live }),
                })
                .collect();
            let bytes = written(&record);
            prop_assert!(read(&bytes) == Some(record));
            let mut more = bytes;
            more.extend(vec![0; cut]);
            prop_assert!(read(&more).is_none());
        }
    }

    #[test]
    fn an_unknown_way_to_come_is_no_record() {
        let mut bytes = written(&[Known {
            event: 1,
            came: None,
        }]);
        bytes[8] = 3;
        assert!(read(&bytes).is_none());
    }
}
