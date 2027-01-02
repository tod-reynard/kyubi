// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The own read of the key pool against matrix-sdk's `MatrixMockServer`
//! (KS-30, KS-44, KS-45; D114): a requesting account whose client is the
//! mock's, with its own crypto machine and room-key stream, reports the
//! rows of an event-focused timeline through its seat, and a second
//! account of the profile holds a seat whose requests the test reads, so
//! "asked for" is a request arriving there. The seat API is the crate's
//! own, so these run inside the crate. Expected values come from the
//! design's text (accounts-and-crypto.md, "Asking once and asking
//! again"), not from the core's spec functions. Every identifier is
//! synthetic.
//!
//! The forwarders of the account's other timelines are tested with the
//! live room timeline [`undecryptable`] builds.
//!
//! Origin: the Megolm message, sender key and device ID of the encrypted
//! event are test data of matrix-sdk-ui 0.20.0
//! (`tests/integration/timeline/pinned_event.rs`, which carries no notice
//! of its own; the crate is Apache-2.0, The Matrix.org Foundation C.I.C.).

use std::sync::Arc;
use std::time::Duration;

use eyeball_im::Vector;
use kyubi_core::key_pool as policy;
use matrix_sdk::ruma::{OwnedEventId, event_id, owned_event_id, room_id, user_id};
use matrix_sdk::test_utils::mocks::{MatrixMockServer, RoomContextResponseTemplate};
use matrix_sdk::{Client, Room};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_ui::timeline::{
    Timeline, TimelineBuilder, TimelineFocus, TimelineItem, TimelineReadReceiptTracking,
};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use super::{
    Answer, Ask, Fetches, KeyPool, Request, Seat, SeatTasks, asker, spawn, take_seat, watch_keys,
};
use crate::account::actor::AccountEvent;
use crate::account::focused::Focused;
use crate::account::rows::Keys;
use crate::account::{BackupDownload, ReceiveFrom};
use crate::storage::AcctId;

/// How long one awaited step may take before the test fails.
pub(crate) const STEP: Duration = Duration::from_secs(30);

/// How long nothing must arrive for "nothing was asked" to count.
pub(crate) const QUIET: Duration = Duration::from_millis(750);

const PROFILE: &str = "p";

/// A well-formed Megolm message and the Curve25519 key of the device that
/// sent it, so the SDK reads the event and fails for want of its session
/// alone (a malformed one is refused before the session is looked up).
/// Test data of matrix-sdk-ui 0.20.0 (origin in the module notes); the
/// session is one no client here holds.
const CIPHERTEXT: &str = concat!(
    "AwgAEpABhetEzzZzyYrxtEVUtlJnZtJcURBlQUQJ9irVeklCTs06LwgTMQj61PMUS4Vy",
    "YOX+PD67+hhU40/8olOww+Ud0m2afjMjC3wFX+4fFfSkoWPVHEmRVucfcdSF1RSB4EmK",
    "PIP4eo1X6x8kCIMewBvxl2sI9j4VNvDvAN7M3zkLJfFLOFHbBviI4FN7hSFHFeM739Zg",
    "iwxEs3hIkUXEiAfrobzaMEM/zY7SDrTdyffZndgJo7CZOVhoV6vuaOhmAy4X2t4UnbuV",
    "JGJjKfV57NAhp8W+9oT7ugwO",
);
const SENDER_KEY: &str = "LvryVyoCjdONdBCi2vvoSbI34yTOx7YrCFACUEKoXnc";
const SESSION: &str = "64H7XKokIx0ASkYDHZKlT5zd/Zccz/cQspPNdvnNULA";

/// A synthetic account.
fn acct(n: u8) -> AcctId {
    AcctId::parse(&format!("acct-00000000-0000-4000-8000-0000000000{n:02x}"))
        .expect("a synthetic acct-id")
}

/// Who takes A's asks: A's asker, as the actor runs it, or the test.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asker {
    Runs,
    ReadByTest,
}

/// The requesting account, A, with the event-focused panel open on an old
/// event of a Megolm session A's client lacks, and B's seat, whose
/// requests the test reads.
struct Scene {
    pool: KeyPool,
    a: AcctId,
    b: AcctId,
    client: Client,
    /// A's seat, as its actor holds it.
    seat: Seat,
    /// A's asks, when the test reads them in place of A's asker.
    asks: Option<mpsc::UnboundedReceiver<Ask>>,
    focused: Focused,
    tasks: Vec<tokio::task::JoinHandle<()>>,
    b_tasks: SeatTasks,
    event: OwnedEventId,
    /// What the panel's forwarder sends the UI, kept open and unread.
    _rows: mpsc::UnboundedReceiver<AccountEvent>,
    _server: MatrixMockServer,
}

impl Scene {
    /// Registers A and B in one profile, reads `security.key_pool.enabled` as
    /// `enabled`, gives B a seat (registered only when `b_registered`;
    /// with a seat when `b_running`), takes A's seat with A's own client,
    /// and opens A's event-focused panel on the old event.
    async fn start(enabled: bool, b_registered: bool, b_running: bool) -> Self {
        Self::start_as(enabled, b_registered, b_running, Asker::Runs).await
    }

    /// [`Scene::start`], with A's asker running or A's asks read by the
    /// test.
    async fn start_as(enabled: bool, b_registered: bool, b_running: bool, asker: Asker) -> Self {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let room = room_id!("!pooled:hs.test");
        let event = owned_event_id!("$old:hs.test");
        let factory = EventFactory::new()
            .sender(user_id!("@sender:hs.test"))
            .room(room);
        // An encrypted room, so nothing asks the server for its state.
        let _room = server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room)
                    .add_state_event(factory.room_encryption().into_raw_sync_state()),
            )
            .await;
        // An old encrypted event, which no sync gave and only `/context`
        // serves, of a session A's client never received.
        server
            .mock_room_event_context()
            .room(room)
            .match_event_id()
            .ok(RoomContextResponseTemplate::new(
                factory
                    .encrypted(CIPHERTEXT, SENDER_KEY, "KIUVQQSDTM", SESSION)
                    .event_id(event_id!("$old:hs.test"))
                    .into_event(),
            ))
            .mock_once()
            .mount()
            .await;

        let pool = KeyPool::new();
        let (a, b) = (acct(1), acct(2));
        pool.register(a, PROFILE, 0);
        if b_registered {
            pool.register(b, PROFILE, 1);
        }
        pool.set_enabled(PROFILE, policy::EnabledRead::Value(enabled));
        let b_tasks = if b_running {
            // Dropping a seat does nothing: B stays in the pool.
            let (_b_seat, b_tasks) = pool
                .attach(b, ReceiveFrom::CrossSignedOrLegacy, false)
                .expect("B's seat");
            b_tasks
        } else {
            // B holds no seat: these routes are closed, and the test
            // replaces them once B takes one.
            let (_, requests) = mpsc::unbounded_channel();
            let (_, asks) = mpsc::unbounded_channel();
            let (_, files) = mpsc::unbounded_channel();
            SeatTasks {
                asks,
                requests,
                files,
                keys: None,
            }
        };
        let (seat, a_tasks) = take_seat(&pool, a, ReceiveFrom::CrossSignedOrLegacy, &client, None)
            .await
            .expect("A's seat");
        let keys = Keys::default();
        let (tasks, asks) = if asker == Asker::Runs {
            (
                spawn(&seat, a_tasks, a, &client, BackupDownload::Once, &keys),
                None,
            )
        } else {
            let SeatTasks {
                asks,
                requests,
                files: _,
                keys: stream,
            } = a_tasks;
            let tasks = vec![
                tokio::spawn(watch_keys(seat.clone(), stream)),
                tokio::spawn(super::server(a, client.clone(), keys.clone(), requests)),
            ];
            (tasks, Some(asks))
        };
        let room_key = keys.room(room);
        let (tx, rows) = mpsc::unbounded_channel();
        let mut focused = Focused::new(client.clone(), keys, tx).with_seat(Some(seat.clone()));
        focused.open(room_key, 1, Some(event.clone())).await;
        Self {
            pool,
            a,
            b,
            client,
            seat,
            asks,
            focused,
            tasks,
            b_tasks,
            event,
            _rows: rows,
            _server: server,
        }
    }

    /// What A's own client last answered for the row, once the pool has
    /// taken it; `None` while it has not.
    fn own(&self) -> Option<policy::OwnDecryption> {
        self.pool
            .lock()
            .row(self.a, &self.event)
            .map(|row| row.record.own())
    }

    /// Waits until the pool has taken the row.
    async fn taken(&self) {
        tokio::time::timeout(STEP, async {
            while self.own().is_none() {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("the row is taken up");
    }

    /// The next request that reaches B's seat.
    async fn asked(&mut self) -> Request {
        tokio::time::timeout(STEP, self.b_tasks.requests.recv())
            .await
            .expect("B is asked in time")
            .expect("B's seat is open")
    }

    /// Whether no request reached B's seat for [`QUIET`].
    async fn not_asked(&mut self) -> bool {
        tokio::time::timeout(QUIET, self.b_tasks.requests.recv())
            .await
            .is_err()
    }

    fn stop(mut self) {
        self.focused.stop();
        for task in &self.tasks {
            task.abort();
        }
        drop(self.client);
    }
}

/// (a) A row first reported from an event-focused panel, an old event
/// opened by permalink, is taken up at that sight and asked for: with the
/// pool on, another account of the profile and A's room-key stream live,
/// A's own client is read, lacks the key, and B is asked.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_first_seen_in_an_event_focused_panel_is_taken_and_asked_for() {
    let mut scene = Scene::start(true, true, true).await;
    let request = scene.asked().await;
    assert_eq!(request.session, SESSION, "the row's session");
    assert_eq!(
        request.permit.room().as_str(),
        "!pooled:hs.test",
        "the row's room"
    );
    scene.taken().await;
    assert_eq!(
        scene.own(),
        Some(policy::OwnDecryption::Failed(
            policy::UtdReason::MissingSession
        )),
        "A's own client, read again after the take, lacks the key"
    );
    scene.stop();
}

/// (e) With `security.key_pool.enabled` off, A's own client is not read: the row is
/// taken up from what A's client already holds, keeps no known answer,
/// and nobody is asked. Turning the pool on reads the row shown before
/// and asks for it.
#[tokio::test(flavor = "multi_thread")]
async fn with_the_pool_off_nothing_is_read_and_turning_it_on_reads_and_asks() {
    let mut scene = Scene::start(false, true, true).await;
    scene.taken().await;
    assert_eq!(
        scene.own(),
        Some(policy::OwnDecryption::Unknown),
        "no permit: the row taken keeps no known answer"
    );
    assert!(scene.not_asked().await, "nothing is asked while off");

    scene
        .pool
        .set_enabled(PROFILE, policy::EnabledRead::Value(true));
    let request = scene.asked().await;
    assert_eq!(request.session, SESSION);
    assert_eq!(
        scene.own(),
        Some(policy::OwnDecryption::Failed(
            policy::UtdReason::MissingSession
        )),
        "turned on: A's own client is read about the row"
    );
    scene.stop();
}

/// (e) An account alone in its profile is not read either. The first
/// other account registered, signed in or not, lets it be read; once that
/// account takes its seat it is asked for the row.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_alone_is_not_read_until_another_joins_its_profile() {
    let mut scene = Scene::start(true, false, false).await;
    scene.taken().await;
    assert_eq!(scene.own(), Some(policy::OwnDecryption::Unknown));

    scene.pool.register(scene.b, PROFILE, 1);
    tokio::time::timeout(STEP, async {
        while scene.own() == Some(policy::OwnDecryption::Unknown) {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("A's own client is read");
    assert_eq!(
        scene.own(),
        Some(policy::OwnDecryption::Failed(
            policy::UtdReason::MissingSession
        ))
    );

    let (_b_seat, b_tasks) = scene
        .pool
        .attach(scene.b, ReceiveFrom::CrossSignedOrLegacy, false)
        .expect("B's seat");
    scene.b_tasks = b_tasks;
    let request = scene.asked().await;
    assert_eq!(request.session, SESSION, "B, once running, is asked");
    scene.stop();
}

/// The sights of `event` that reach an account's asks until none has come
/// for `wait`.
pub(crate) async fn sights(
    asks: &mut mpsc::UnboundedReceiver<Ask>,
    event: &OwnedEventId,
    wait: Duration,
) -> usize {
    let mut count = 0;
    while let Ok(Some(ask)) = tokio::time::timeout(wait, asks.recv()).await {
        if matches!(&ask, Ask::Seen { event: seen, .. } if seen == event) {
            count += 1;
        }
    }
    count
}

/// KS-45 (review answer): when the pool asks the account's open timelines
/// to report every undecryptable item again, the event-focused panel's
/// forwarder reports its row again. A's asks are read in place of its
/// asker.
#[tokio::test(flavor = "multi_thread")]
async fn an_event_focused_panel_reports_its_rows_again_when_asked() {
    let mut scene = Scene::start_as(false, false, false, Asker::ReadByTest).await;
    let mut asks = scene.asks.take().expect("A's asks");
    let event = scene.event.clone();
    first_sight(&mut asks, &event).await;

    scene.seat.report_again_now();
    assert!(
        sights(&mut asks, &event, QUIET).await >= 1,
        "reported again when asked"
    );
    scene.stop();
}

/// D46: an account asked for a pooled decryption fetches nothing from its
/// own backup, also when its own rows would fetch there
/// (`once-and-per-message`, D391). B has a backup and its key, is in the
/// room, and lacks the session.
#[tokio::test(flavor = "multi_thread")]
async fn a_pooled_attempt_asks_no_backup() {
    let mut scene = Scene::start(true, true, true).await;
    let request = scene.asked().await;
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    server.mock_add_room_keys_version().ok().mount().await;
    client
        .encryption()
        .backups()
        .create()
        .await
        .expect("B's backup is made");
    let _room = server
        .sync_room(&client, JoinedRoomBuilder::new(room_id!("!pooled:hs.test")))
        .await;
    let (requests, served) = mpsc::unbounded_channel();
    let (_asks, asks) = mpsc::unbounded_channel();
    let (seat, _tasks) = scene
        .pool
        .attach(scene.b, ReceiveFrom::CrossSignedOrLegacy, false)
        .expect("B's seat");
    let (_, files) = mpsc::unbounded_channel();
    let b_tasks = SeatTasks {
        asks,
        requests: served,
        files,
        keys: None,
    };
    let tasks = spawn(
        &seat,
        b_tasks,
        scene.b,
        &client,
        BackupDownload::OnceAndPerMessage,
        &Keys::default(),
    );
    let (reply, answer) = oneshot::channel();
    requests
        .send(Request { reply, ..request })
        .map_err(|_closed| "B's requests closed")
        .expect("B's requests are open");
    let answer = tokio::time::timeout(STEP, answer)
        .await
        .expect("B answers in time")
        .expect("B answers");
    assert!(matches!(answer, Answer::NotHeld), "B lacks the session");
    tokio::time::sleep(QUIET).await;
    let asked = server
        .received_requests()
        .await
        .expect("the mock records requests")
        .iter()
        .filter(|request| request.url.path().contains("/room_keys/keys"))
        .count();
    assert_eq!(asked, 0, "B's backup is not asked");
    for task in &tasks {
        task.abort();
    }
    scene.stop();
}

/// D11 (review answer): a read of the own client due later waits for its
/// turn, counted from when it was sent and not from when the asker took
/// it, and the timelines are then asked to report again; nothing before.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_due_later_waits_for_its_turn_then_has_the_timelines_report_again() {
    let mock = MatrixMockServer::new().await;
    let client = mock.client_builder().build().await;
    let pool = KeyPool::new();
    let a = acct(1);
    pool.register(a, PROFILE, 0);
    let (seat, tasks) = pool
        .attach(a, ReceiveFrom::CrossSignedOrLegacy, false)
        .expect("A's seat");
    let mut reports = seat.reports();
    let due = Instant::now() + Duration::from_millis(1_500);
    seat.asks
        .send(Ask::Read {
            events: Vec::new(),
            due,
            again: true,
        })
        .map_err(|_closed| "A's asks closed")
        .expect("A's asks are open");
    let (fetches, _ends) = Fetches::new(BackupDownload::Once.plan());
    let task = tokio::spawn(asker(seat.clone(), client, fetches, tasks.asks));

    assert!(
        tokio::time::timeout(Duration::from_millis(1_000), reports.recv())
            .await
            .is_err(),
        "nothing before the turn"
    );
    tokio::time::timeout(STEP, reports.recv())
        .await
        .expect("the timelines report again at the turn")
        .expect("the seat is open");
    assert!(Instant::now() >= due, "not before it was due");
    task.abort();
}

/// Waits until `event` has been reported at least once and nothing more
/// has come for [`QUIET`].
pub(crate) async fn first_sight(asks: &mut mpsc::UnboundedReceiver<Ask>, event: &OwnedEventId) {
    tokio::time::timeout(STEP, async {
        while sights(asks, event, QUIET).await == 0 {}
    })
    .await
    .expect("the row is reported when its timeline opens");
}

/// A client of the mock and its encrypted room, whose live timeline,
/// built as the actor builds it, holds one undecryptable item: an event of
/// a Megolm session no client here holds, synced after the timeline was
/// built.
pub(crate) struct Undecryptable {
    pub(crate) _server: MatrixMockServer,
    pub(crate) client: Client,
    pub(crate) room: Room,
    pub(crate) timeline: Arc<Timeline>,
    /// The timeline's items once the event's is among them.
    pub(crate) items: Vector<Arc<TimelineItem>>,
    pub(crate) event: OwnedEventId,
}

/// Builds [`Undecryptable`].
pub(crate) async fn undecryptable() -> Undecryptable {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!pooled:hs.test");
    let event = owned_event_id!("$new:hs.test");
    let factory = EventFactory::new()
        .sender(user_id!("@sender:hs.test"))
        .room(room_id);
    let room = server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .add_state_event(factory.room_encryption().into_raw_sync_state()),
        )
        .await;
    let timeline = TimelineBuilder::new(&room)
        .with_focus(TimelineFocus::Live {
            hide_threaded_events: false,
        })
        .track_read_marker_and_receipts(TimelineReadReceiptTracking::Disabled)
        .build()
        .await
        .expect("a live timeline");
    let timeline = Arc::new(timeline);
    let _room = server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id).add_timeline_event(
                factory
                    .encrypted(CIPHERTEXT, SENDER_KEY, "KIUVQQSDTM", SESSION)
                    .event_id(event.clone()),
            ),
        )
        .await;
    let items = tokio::time::timeout(STEP, async {
        loop {
            let items = timeline.items().await;
            let holds = items.iter().any(|item| {
                item.as_event().is_some_and(|e| {
                    e.event_id() == Some(&*event) && e.content().as_unable_to_decrypt().is_some()
                })
            });
            if holds {
                return items;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the event reaches the live timeline, undecryptable");
    Undecryptable {
        _server: server,
        client,
        room,
        timeline,
        items,
        event,
    }
}
