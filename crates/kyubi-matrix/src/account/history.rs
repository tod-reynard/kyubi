// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fetching an account's old messages into its message index
//! ([D893](../../../docs/architecture.md#decision-records)).
//!
//! One task of the account's actor asks the account's own homeserver for one
//! page after another (`GET /rooms/{roomId}/messages`), where the index says
//! that events are missing, and puts each page straight into the index. It
//! does not go through matrix-sdk's event cache, which would show the page in
//! the room's open timeline and store it a second time.
//!
//! What is asked for next, how long the task waits before it, and what an
//! answer or a failure changes is `kyubi_core::history`'s to say (HF-1 to
//! HF-18); section 187 of verification.md lists what this file has to keep to
//! for that to hold, points 5 to 8. The requests take the account's turn as
//! its other bulk work does (D681), and the task gives way while the user
//! loads messages ([`Loads`]).
//!
//! No room ID, event ID, token or text is logged here.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use eyeball::Subscriber;
use kyubi_core::history::limits::{
    Limit, SpaceCut, Vouching, clock_holds, cut_by_age, cut_to_fit, floor_above, limit, may_keep,
    shrink_to, space_cut, vouching, wanted_cut,
};
use kyubi_core::history::shared::{
    HEARD_BY_MS, Keeper, all_heard, back, bottom, fetched_once, leaves,
};
use kyubi_core::history::{
    After, Answered, Asked, Cover, Depth, Failed, GapAt, Record, Trouble, Turn, User, Waits,
    after_cancel, floor, keeps, next_room, not_before, pace, space_left, trouble,
};
use kyubi_core::sync_restart::responded;
use kyubi_core::timing::delay_in;
use matrix_sdk::config::RequestConfig;
use matrix_sdk::deserialized_responses::{
    TimelineEvent, UnableToDecryptInfo, UnableToDecryptReason,
};
use matrix_sdk::event_handler::EventHandlerDropGuard;
use matrix_sdk::ruma::api::client::context::get_context;
use matrix_sdk::ruma::api::client::message::get_message_events;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::events::direct::DirectEvent;
use matrix_sdk::ruma::events::ignored_user_list::{
    IgnoredUserListEvent, IgnoredUserListEventContent,
};
use matrix_sdk::ruma::events::room::encrypted::OriginalSyncRoomEncryptedEvent;
use matrix_sdk::ruma::events::room::member::RoomMemberEventContent;
use matrix_sdk::ruma::events::{
    AnySyncMessageLikeEvent, AnySyncTimelineEvent, AnyTimelineEvent, SyncMessageLikeEvent,
};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedEventId, OwnedRoomId, OwnedUserId, RoomId, UserId, uint};
use matrix_sdk::{Client, HttpError, Room, RoomState};
use matrix_sdk_base::sync::RoomUpdates;
use matrix_sdk_ui::room_list_service::State as ListState;
use matrix_sdk_ui::sync_service::State;
use serde_json::Value;
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tracing::Instrument as _;

use super::actor::AccountEvent;
use super::levels::touched;
use super::message_index::limits::{Cut, Next};
use super::message_index::lines::{Gap, Missing, Paged, Wanted, Wish};
use super::message_index::{IndexError, MessageIndex, ReadPage, now_ms};
use super::notify::list_state;
use super::room_settings::{ManyInputs, RoomSettingsLookups};
use super::rows::{Keys, RoomKey};
use super::shared_rooms::{Board, Wants, stands};
use super::steer::{self, Stop, Stopper, Turns, stopper};
use super::waits::{SlowWaits, Wait, WaitsFor};
use crate::fault::Fault;
use crate::key_pool;
use crate::log_events;
use crate::storage::AcctId;
use crate::storage::book::AccountBook;
use crate::storage::keys::random_seed;

/// The setting of how far back a room is fetched.
const HISTORY: &str = "messages.search.history";
/// The setting of how long messages are kept.
const DELETE_AFTER: &str = "messages.search.delete_after";
/// The setting of how much the indexes of a profile may take, in megabytes.
const MAX_DISK: &str = "messages.search.max_disk";

/// How long one request may take. A homeserver that has to ask others for
/// what it lacks can need most of a minute.
const ANSWER: Duration = Duration::from_secs(120);

/// The longest the task sleeps at a time, so that it goes by the clock again
/// after the computer slept.
const LONGEST_SLEEP: Duration = Duration::from_secs(300);

/// How long the task waits before it looks again whether there is space.
const SPACE_AGAIN: u64 = 60_000;

/// How long after a read of the rooms of which the store failed to give
/// something the next one is.
const READ_AGAIN: u64 = 60_000;

/// How long after a look at what is to be deleted the next one is.
const LOOK_AGAIN: u64 = 3_600_000;

/// How long after a deletion that failed the next look is.
const TRY_AGAIN: u64 = 300_000;

/// Up to how many seconds the task waits after a setting changed how far back
/// it goes. One change may reach every account of the profile, or of several,
/// whose requests are not to follow at one moment (D134).
const SPREAD: u32 = 30;

/// How long a wait for the account's turn may take before what is asked for is
/// looked at once more.
const STOOD_IN_LINE: Duration = Duration::from_millis(100);

/// How long it stands in line at once before it looks whether something else
/// is due, which the time alone may have made so.
const STANDS_AT_MOST: Duration = Duration::from_mins(1);

/// How long the end of the task waits for a pause or a cancel to be kept.
const LAST_COMMANDS: Duration = Duration::from_secs(2);

/// When the user loaded messages of the account's rooms: fetching old ones
/// gives way to that, and so does all else that goes on behind (D1361).
#[derive(Clone, Debug, Default)]
pub struct Loads {
    loading: Arc<Mutex<Loading>>,
    turns: Turns,
    waits: SlowWaits,
}

#[derive(Debug, Default)]
struct Loading {
    now: usize,
    ended_ms: Option<u64>,
}

impl Loads {
    /// Those of the account whose turns `turns` are, and which says in
    /// `waits` what its user waits for.
    pub(super) fn at(turns: &Turns, waits: &SlowWaits) -> Self {
        Self {
            loading: Arc::default(),
            turns: turns.clone(),
            waits: waits.clone(),
        }
    }

    /// Loading messages of `room` for `what` begins, until what this returns
    /// is dropped.
    #[must_use]
    pub(super) fn begin(&self, what: WaitsFor, room: RoomKey) -> Load {
        self.with(|loading| loading.now += 1);
        Load {
            loads: self.clone(),
            _awaited: self.turns.awaited(),
            _wait: self.waits.begin(what, Some(room)),
        }
    }

    fn user(&self) -> User {
        self.with(|loading| match (loading.now, loading.ended_ms) {
            (0, None) => User::Never,
            (0, Some(ended_ms)) => User::Until(ended_ms),
            _ => User::Now,
        })
    }

    fn with<T>(&self, work: impl FnOnce(&mut Loading) -> T) -> T {
        work(&mut self.loading.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// The clock the task goes by.
struct Clock {
    began_ms: u64,
    /// How many times faster than the time it runs.
    times: u32,
}

impl Clock {
    fn new(times: Option<u32>) -> Self {
        Self {
            began_ms: now_ms(),
            times: times.unwrap_or(1).max(1),
        }
    }

    fn now_ms(&self) -> u64 {
        self.reads(now_ms())
    }

    /// What it says when the computer's says `wall_ms`, which may have been
    /// set back to before this one began.
    fn reads(&self, wall_ms: u64) -> u64 {
        let Some(passed) = wall_ms.checked_sub(self.began_ms) else {
            return wall_ms;
        };
        let passed = passed.saturating_mul(u64::from(self.times));
        self.began_ms.saturating_add(passed)
    }

    /// How much of its own time has passed since `then`, whoever set the clock.
    fn passed_ms(&self, then: tokio::time::Instant) -> u64 {
        let passed = u64::try_from(then.elapsed().as_millis()).unwrap_or(u64::MAX);
        passed.saturating_mul(u64::from(self.times))
    }

    /// How long to sleep for `ms` of its own to pass.
    fn sleep(&self, ms: u64) -> Duration {
        Duration::from_millis(ms.div_ceil(u64::from(self.times)))
    }
}

/// The user loads messages for as long as this lives.
#[derive(Debug)]
pub struct Load {
    loads: Loads,
    _awaited: steer::Awaited,
    _wait: Wait,
}

impl Drop for Load {
    fn drop(&mut self) {
        self.loads.with(|loading| {
            loading.now = loading.now.saturating_sub(1);
            loading.ended_ms = Some(now_ms());
        });
    }
}

/// The index files of all accounts of a profile, whose space one setting
/// limits.
#[derive(Clone)]
pub struct ProfileIndexes {
    book: Arc<AccountBook>,
    cache: PathBuf,
    profile: String,
    board: Board,
}

impl std::fmt::Debug for ProfileIndexes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProfileIndexes").finish_non_exhaustive()
    }
}

impl ProfileIndexes {
    /// Of the accounts that `book` has in `profile`, whose caches are under
    /// `cache`, and which use `board`.
    #[must_use]
    pub fn new(book: Arc<AccountBook>, cache: PathBuf, profile: String, board: Board) -> Self {
        Self {
            book,
            cache,
            profile,
            board,
        }
    }

    /// Where the accounts say what they want of the rooms they share.
    pub(super) fn board(&self) -> &Board {
        &self.board
    }

    /// The accounts of the profile that are to run (point 3 of section 192);
    /// none where that cannot be told.
    pub(super) async fn to_run(&self) -> BTreeSet<AcctId> {
        let this = self.clone();
        let read = tokio::task::spawn_blocking(move || {
            let accounts = this.book.registry().ok()?.accounts;
            let run = accounts
                .iter()
                .filter(|account| account.profile == this.profile && account.enabled);
            Some(run.map(|account| account.acct).collect())
        });
        read.await.ok().flatten().unwrap_or_default()
    }

    /// How many bytes that of `acct` takes now, and each of all of them. `None`
    /// where that cannot be told.
    async fn sizes(&self, acct: AcctId) -> Option<(u64, Vec<u64>)> {
        let this = self.clone();
        let counted = tokio::task::spawn_blocking(move || {
            let accounts = this.book.registry().ok()?.accounts;
            let of_profile = accounts
                .iter()
                .filter(|account| account.profile == this.profile)
                .map(|account| super::message_index::size(&this.cache, account.acct));
            let own = super::message_index::size(&this.cache, acct);
            Some((own, of_profile.collect()))
        });
        counted.await.ok().flatten()
    }
}

/// Whom the account of `client` ignores, from the store.
pub(super) async fn ignored(client: &Client) -> Result<Vec<OwnedUserId>, IndexError> {
    let list = client.account().account_data().await;
    let list: Option<IgnoredUserListEventContent> = list
        .map_err(|_store| IndexError)?
        .and_then(|list| list.deserialize().ok());
    Ok(list.map_or_else(Vec::new, |list| list.ignored_users.into_keys().collect()))
}

/// What the user wants of the fetching.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryCommand {
    /// Fetch nothing until [`Self::GoOn`], over restarts too.
    Pause,
    /// Go on after a pause, or after a cancel whose setting was not saved.
    GoOn,
    /// Give up all that is missing now. The account's own `messages.search.history`
    /// is set to `arriving` by whoever sends this, before or after. Until it
    /// is read as another than it was, or the user has it go on, nothing is
    /// fetched, over restarts too.
    Cancel,
}

/// Where the fetching of an account's old messages stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistoryStands {
    /// It has not looked yet.
    #[default]
    Unknown,
    /// Nobody chose how far back to fetch: nothing is, and a search asks.
    Unasked,
    /// It goes on, or waits for the next moment to.
    Fetches,
    /// The user paused it.
    Paused,
    /// The account has no connection.
    Offline,
    /// The space that `messages.search.max_disk` allows is used up.
    Full,
    /// All that was wanted and has space is there. Older messages were deleted
    /// to make room, or would be.
    Trimmed,
    /// All that was wanted is there, or cannot be had in this run.
    Done,
}

/// Where the fetching of one room stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomHistory {
    /// More is to be fetched. Nothing is missing since this moment, in
    /// milliseconds since the Unix epoch.
    Since(u64),
    /// All that was wanted is there.
    Done,
    /// The homeserver gives no more of it to this account.
    Ended,
    /// The homeserver refuses the room.
    Refused,
}

/// What changed about the fetching of an account's old messages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryNow {
    /// Where the whole stands.
    pub stands: HistoryStands,
    /// The rooms whose own standing changed. A room that never had anything
    /// to fetch in this run is not among them. After a cancel it is told of
    /// every room anew.
    pub rooms: Vec<(RoomKey, RoomHistory)>,
    /// How many times this run has been told [`HistoryCommand::Cancel`]: what
    /// was said before the last one that was sent is out of date.
    pub cancels: u32,
}

/// What the fetching works with.
pub(super) struct Parts {
    pub client: Client,
    pub acct: AcctId,
    pub keys: Keys,
    pub events: mpsc::UnboundedSender<AccountEvent>,
    pub index: MessageIndex,
    pub lookups: Option<RoomSettingsLookups>,
    pub indexes: Option<ProfileIndexes>,
    pub turns: Turns,
    pub loads: Loads,
    pub sync: Subscriber<State>,
    /// What the room list says after each answer to a sync.
    pub answers: Subscriber<ListState>,
    /// How many times faster than the time its waits pass; only a test's.
    pub times: Option<u32>,
}

/// What reaches the task that fetches.
#[derive(Debug)]
struct Controls {
    commands: mpsc::UnboundedSender<HistoryCommand>,
    settings: watch::Sender<()>,
    wakes: watch::Sender<()>,
    /// Dropped to end the task.
    ends: Option<oneshot::Sender<()>>,
}

/// The task that fetches, as the actor holds it.
#[derive(Debug)]
pub(super) struct History {
    controls: Controls,
    task: JoinHandle<()>,
    /// [`follow_list`].
    list: Option<JoinHandle<()>>,
}

impl History {
    /// Starts it. Without a route to the settings nothing is ever chosen, and
    /// nothing fetched.
    pub(super) fn start(parts: Parts) -> Self {
        let list = parts.indexes.as_ref().map(|indexes| {
            let (client, index) = (parts.client.clone(), parts.index.clone());
            let board = indexes.board().clone();
            tokio::spawn(follow_list(
                parts.answers.clone(),
                client,
                parts.acct,
                index,
                board,
            ))
        });
        let (fetcher, controls) = Fetcher::new(parts);
        Self {
            controls,
            task: tokio::spawn(fetcher.run().in_current_span()),
            list,
        }
    }

    pub(super) fn command(&self, command: HistoryCommand) {
        let _ended = self.controls.commands.send(command);
    }

    /// A setting changed: the two that count here are read again.
    pub(super) fn settings_changed(&self) {
        self.controls.settings.send_replace(());
    }

    /// The computer slept, or its network changed.
    pub(super) fn wake(&self) {
        self.controls.wakes.send_replace(());
    }

    /// Ends the task. An answer under way is dropped, and asked for again at
    /// the next start. What the user asked for before this holds then.
    pub(super) async fn stop(&mut self) {
        drop(self.controls.ends.take());
        let ended = tokio::time::timeout(LAST_COMMANDS, &mut self.task).await;
        if ended.is_err() {
            self.task.abort();
            let _ended = (&mut self.task).await;
        }
        if let Some(list) = self.list.take() {
            list.abort();
            let _ended = list.await;
        }
    }
}

/// What this run knows of a room beside what the index keeps.
#[derive(Debug, Default)]
struct OfRoom {
    /// How many pages it was asked for.
    pages: u32,
    /// The failures since the last page.
    failed: Option<Failed>,
    /// The lines whose gaps are finished for this run.
    finished: BTreeSet<u64>,
    /// The line whose token `/context` has just given.
    fresh: Option<u64>,
    refused: bool,
    /// The event that said how the account stands to the room when it was last
    /// asked for. By another one it may have left and come back.
    member: Option<OwnedEventId>,
}

/// A request to send.
struct Ask {
    room: Room,
    gap: Gap,
}

/// What the task does next.
enum Step {
    Ask(Box<Ask>),
    /// Look again at once: the settings of new rooms are to be read first.
    Again,
    Wait(u64),
    Rest,
}

struct Fetcher {
    clock: Clock,
    parts: Parts,
    commanded: mpsc::UnboundedReceiver<HistoryCommand>,
    changed: watch::Receiver<()>,
    woken: watch::Receiver<()>,
    /// Taken by [`Self::run`].
    ended: Option<oneshot::Receiver<()>>,
    /// The command being carried out.
    doing: Option<HistoryCommand>,
    /// How many cancels this run was told of.
    cancels: u32,
    /// Whether the view is told of every room again.
    anew: bool,
    /// Never used: the task hears of a pause itself. It is held because the
    /// work of one whose controls are gone could not be paused.
    _stopper: Stopper,
    stop: Stop,
    /// Whether the settings are to be read.
    stale: bool,
    /// What the syncs change of the rooms.
    updates: broadcast::Receiver<RoomUpdates>,
    /// Which rooms are direct changed.
    direct: watch::Receiver<()>,
    _handler: EventHandlerDropGuard,
    /// Whom the account ignores changed.
    ignores: watch::Receiver<()>,
    _ignoring: EventHandlerDropGuard,
    /// The rooms and what decides their settings, as last read; none where it
    /// is to be read anew.
    inputs: Option<ManyInputs>,
    /// Those the settings were read for.
    asked: Option<ManyInputs>,
    /// When the store last failed to give something that the settings of a
    /// room may depend on; none where it gave all.
    unread: Option<tokio::time::Instant>,
    /// What was known before of the rooms of which nothing is since then. The
    /// other accounts are told that for a minute: they would begin to fetch
    /// what this one may go on with at the next read.
    stood: HashMap<OwnedRoomId, (Option<Depth>, Kept)>,
    /// How far back each room is fetched; `None` for never chosen.
    depths: HashMap<OwnedRoomId, Option<Depth>>,
    /// The rooms of them whose setting is not known, since something that it
    /// may depend on could not be read.
    unsure: BTreeSet<OwnedRoomId>,
    /// The rooms whose setting was asked for because they are new, and did
    /// not come: they are asked about again at the next look, not at once.
    unknown: BTreeSet<OwnedRoomId>,
    /// The account's own, outside any room.
    account: Option<Depth>,
    /// The same as the settings have it; none before they were read.
    own: Option<String>,
    /// How long the messages of each room are kept. One whose setting did not
    /// come is not there.
    days: HashMap<OwnedRoomId, Kept>,
    /// The same outside any room; none before it was read.
    account_days: Option<Kept>,
    /// How many bytes the profile's indexes may take; none before it was read.
    limit: Option<u64>,
    /// The cut that keeps the index to its space, as of the last look.
    space: Option<SpaceCut>,
    /// When it is looked again at what is to be deleted.
    look_at_ms: u64,
    /// How far it is with deleting what is to be deleted.
    letting: Letting,
    /// Whether the computer slept or its network changed since then.
    woke: bool,
    /// What the clock said at the answer that vouches for it, and when that was
    /// by one that nobody sets.
    answered: Option<(u64, tokio::time::Instant)>,
    /// Whether the settings want messages that there is no space for, as of
    /// the last look.
    trimmed: bool,
    wanted: Wanted,
    /// Whom the account ignores, as last read; none where that failed so far.
    ignored: Option<BTreeSet<OwnedUserId>>,
    /// The rooms whose bottom gap another account fetches, or may, as of the
    /// last look; none before it.
    left: Option<BTreeSet<OwnedRoomId>>,
    /// Since when the task runs.
    began: tokio::time::Instant,
    /// Nothing is asked for before this moment of the clock ([`SPREAD`]).
    not_before_ms: u64,
    runs: HashMap<OwnedRoomId, OfRoom>,
    /// The rooms that syncs brought something of since the last look.
    moved: BTreeSet<OwnedRoomId>,
    /// How many messages without a key came of each room since the log said
    /// so.
    no_key: HashMap<OwnedRoomId, u64>,
    /// The sessions without a key of which one message was tried in this run.
    tried: HashSet<String>,
    last: Option<Answered>,
    /// What the pause after the latest answer is drawn from.
    seed: u64,
    /// How often the homeserver put the latest request off.
    put_off: u32,
    told: (HistoryStands, BTreeMap<RoomKey, RoomHistory>),
}

/// The setting's value as the core knows it.
fn depth(value: &Value) -> Option<Depth> {
    match value.as_str()? {
        "off" => Some(Depth::Off),
        "arriving" => Some(Depth::Arriving),
        "90-days" => Some(Depth::Days(90)),
        "1-year" => Some(Depth::Days(365)),
        "5-years" => Some(Depth::Days(1826)),
        "everything" => Some(Depth::Everything),
        // `ask`, and what no version of kyubi wrote.
        _ => None,
    }
}

/// What the room list has heard of since it began, or went on after an
/// interruption (point 7 of section 192).
#[derive(Clone, Copy, Debug, Default)]
struct List {
    /// The answers that came since the first ones.
    answers: u32,
    /// When the latest came, and whether it had heard of all rooms by then.
    latest: Option<(u64, bool)>,
}

impl List {
    /// Takes an answer in, and says up to when all is heard of: the moment of
    /// the one before, whose rooms have reached the index since.
    fn answered(&mut self, runs: bool, rooms: usize, now_ms: u64) -> u64 {
        if !runs {
            *self = Self::default();
            return 0;
        }
        let before = self.latest;
        self.answers = self.answers.saturating_add(1);
        let rooms = u64::try_from(rooms).unwrap_or(u64::MAX);
        self.latest = Some((now_ms, all_heard(self.answers, rooms)));
        match before {
            Some((at_ms, true)) => at_ms,
            _ => 0,
        }
    }
}

/// Whether the account is now the keeper of a room that it left to another
/// one, or that it did not know the keeper of; `left` are those rooms, and
/// from then on the ones that it leaves now.
fn takes_over(
    left: &mut Option<BTreeSet<OwnedRoomId>>,
    keepers: &HashMap<OwnedRoomId, Keeper>,
) -> bool {
    let others = keepers
        .iter()
        .filter(|(_, keeper)| !matches!(keeper, Keeper::Own))
        .map(|(room, _)| room.clone());
    let before = left.replace(others.collect());
    before.is_some_and(|before| {
        before
            .iter()
            .any(|room| keepers.get(room) == Some(&Keeper::Own))
    })
}

/// Says for the other accounts when the homeserver answers the room list, and
/// up to when the list has heard of every room. A task of its own, as the one
/// that fetches can wait minutes for an answer: it would miss an interruption,
/// and call later what came before.
async fn follow_list(
    mut states: Subscriber<ListState>,
    client: Client,
    acct: AcctId,
    index: MessageIndex,
    board: Board,
) {
    let mut list = List::default();
    while let Some(state) = states.next().await {
        if !responded(list_state(&state)) {
            list = List::default();
            continue;
        }
        let runs = matches!(state, ListState::Running);
        board.answered(acct);
        match list.answered(runs, client.rooms().len(), now_ms()) {
            0 => {}
            heard_ms => index.heard(heard_ms),
        }
    }
}

/// How far the task is with letting go of old messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Letting {
    /// Nothing is to be done before the next look.
    Rests,
    /// It looked at the ages, and what is too old goes. Then it looks at the
    /// space.
    Ages(Next),
    /// What is older than the cuts on record goes.
    Goes(Next),
}

/// How long messages are kept.
#[derive(Clone, Copy, Debug)]
enum Kept {
    Always,
    /// They are deleted after so many days.
    For(u32),
}

impl Kept {
    /// As the setting says.
    fn read(value: &Value) -> Self {
        match value.as_str() {
            Some("30-days") => Self::For(30),
            Some("90-days") => Self::For(90),
            Some("1-year") => Self::For(365),
            Some("5-years") => Self::For(1826),
            _ => Self::Always,
        }
    }

    fn days(self) -> Option<u32> {
        match self {
            Self::Always => None,
            Self::For(days) => Some(days),
        }
    }
}

impl Fetcher {
    /// The task, not started yet, and what reaches it.
    fn new(parts: Parts) -> (Self, Controls) {
        let (commands, commanded) = mpsc::unbounded_channel();
        let (settings, changed) = watch::channel(());
        let (wakes, woken) = watch::channel(());
        let (ends, ended) = oneshot::channel();
        let (stopper, stop) = stopper();
        let stop = stop.at(&parts.turns);
        let updates = parts.client.subscribe_to_all_room_updates();
        let (told, direct) = watch::channel(());
        let handler = parts.client.add_event_handler(move |_: DirectEvent| {
            told.send_replace(());
            std::future::ready(())
        });
        let handler = parts.client.event_handler_drop_guard(handler);
        let (told, ignores) = watch::channel(());
        let ignoring = parts
            .client
            .add_event_handler(move |_: IgnoredUserListEvent| {
                told.send_replace(());
                std::future::ready(())
            });
        let ignoring = parts.client.event_handler_drop_guard(ignoring);
        let fetcher = Self {
            clock: Clock::new(parts.times),
            parts,
            commanded,
            changed,
            woken,
            ended: Some(ended),
            doing: None,
            cancels: 0,
            anew: false,
            woke: false,
            _stopper: stopper,
            stop,
            stale: true,
            updates,
            direct,
            _handler: handler,
            ignores,
            _ignoring: ignoring,
            inputs: None,
            asked: None,
            unread: None,
            stood: HashMap::new(),
            depths: HashMap::new(),
            unsure: BTreeSet::new(),
            unknown: BTreeSet::new(),
            account: None,
            own: None,
            days: HashMap::new(),
            account_days: None,
            limit: None,
            space: None,
            look_at_ms: 0,
            // What an earlier run has not finished.
            letting: Letting::Goes(Next::Delete),
            answered: None,
            trimmed: false,
            wanted: Wanted::default(),
            ignored: None,
            left: None,
            began: tokio::time::Instant::now(),
            not_before_ms: 0,
            runs: HashMap::new(),
            moved: BTreeSet::new(),
            no_key: HashMap::new(),
            tried: HashSet::new(),
            last: None,
            seed: 0,
            put_off: 0,
            told: (HistoryStands::Unknown, BTreeMap::new()),
        };
        let controls = Controls {
            commands,
            settings,
            wakes,
            ends: Some(ends),
        };
        (fetcher, controls)
    }

    /// Fetches until it is told to end.
    async fn run(mut self) {
        let Some(ended) = self.ended.take() else {
            return;
        };
        tokio::select! {
            biased;
            _ended = ended => {}
            () = self.work() => {}
        }
        self.say_no_key();
        self.keep_last_commands().await;
    }

    /// Says in the log how many of the fetched messages have a key that is not
    /// here: once for all of them, since a room the account came to late has
    /// thousands, and none of them is a failure (D1432).
    fn say_no_key(&mut self) {
        let rooms = self.no_key.len();
        let messages = self
            .no_key
            .drain()
            .fold(0, |sum: u64, (_, of_room)| sum.saturating_add(of_room));
        if messages > 0 {
            tracing::info!(name: log_events::HISTORY_NO_KEY, rooms, messages);
        }
    }

    /// Has the next start go by what the user asked for while a request was on
    /// its way, which nothing else looked at any more.
    async fn keep_last_commands(&mut self) {
        let mut commands: Vec<HistoryCommand> = self.doing.take().into_iter().collect();
        while let Ok(command) = self.commanded.try_recv() {
            commands.push(command);
        }
        if commands.is_empty() {
            return;
        }
        // It may have ended before it read that.
        if let Ok(wanted) = self.parts.index.wanted().await {
            self.wanted = wanted;
        }
        for command in commands {
            self.wanted = self.wanted_after(command);
        }
        self.want(self.wanted.clone()).await;
    }

    async fn work(&mut self) {
        let state = self.parts.answers.get();
        self.answers(&state);
        // Before anything is fetched: a pause holds over a restart.
        match self.parts.index.wanted().await {
            Ok(wanted) => self.wanted = wanted,
            // An index that cannot be used has nothing to fetch for.
            Err(IndexError) => return,
        }
        let mut gaps = self.parts.index.gaps();
        let board = self.parts.indexes.as_ref().map(|of| of.board().clone());
        let mut said = board.unwrap_or_default().changes();
        self.read_ignored().await;
        loop {
            gaps.mark_unchanged();
            said.mark_unchanged();
            if self.unread_for() == Some(0) {
                self.look_anew();
            }
            if self.stale {
                self.read_settings().await;
            }
            let step = if self.lets_go().await {
                Step::Wait(0)
            } else {
                self.next().await
            };
            let sleep = match step {
                Step::Ask(ask) => {
                    let began = tokio::time::Instant::now();
                    // Held until the answer is taken in: one request of the
                    // account's bulk work at a time.
                    if let Some((_turn, paused)) = self.turn().await {
                        if paused || began.elapsed() > STOOD_IN_LINE {
                            // What was true then may not be now.
                            if let Step::Ask(ask) = self.next().await {
                                self.ask(*ask).await;
                            }
                        } else {
                            self.ask(*ask).await;
                        }
                    }
                    continue;
                }
                Step::Again => continue,
                Step::Wait(ms) => self.clock.sleep(ms).min(LONGEST_SLEEP),
                Step::Rest => LONGEST_SLEEP,
            };
            let sleep = match self.unread_for() {
                Some(ms) => sleep.min(self.clock.sleep(ms)),
                None => sleep,
            };
            tokio::select! {
                command = self.commanded.recv() => match command {
                    Some(command) => self.command(command).await,
                    None => return,
                },
                Ok(()) = self.changed.changed() => self.stale = true,
                Ok(()) = self.woken.changed() => {
                    self.woke = true;
                    let state = self.parts.answers.get();
                    self.answers(&state);
                }
                Ok(()) = self.direct.changed() => self.look_anew(),
                Ok(()) = self.ignores.changed() => self.read_ignored().await,
                update = self.updates.recv() => self.synced(update.ok()).await,
                Ok(()) = gaps.changed() => {}
                Ok(()) = said.changed() => {}
                Some(_state) = self.parts.sync.next() => {}
                Some(state) = self.parts.answers.next() => self.answers(&state),
                () = tokio::time::sleep(sleep) => {}
            }
        }
    }

    /// How long it is until the rooms are read again because the store failed
    /// to give something of them.
    fn unread_for(&self) -> Option<u64> {
        if self.stale {
            return None;
        }
        let passed_ms = self.clock.passed_ms(self.unread?);
        Some(READ_AGAIN.saturating_sub(passed_ms))
    }

    /// Reads the rooms again, and the settings for them.
    fn look_anew(&mut self) {
        self.inputs = None;
        self.stale = true;
    }

    /// Takes in what a sync brought; none where some were missed, since the
    /// channel is never closed while the client is held here.
    async fn synced(&mut self, update: Option<RoomUpdates>) {
        if let Some(update) = update {
            let rooms = touched(&update);
            self.rooms_changed(&rooms).await;
            self.moved.extend(rooms);
        } else {
            self.moved.extend(self.runs.keys().cloned());
            self.look_anew();
        }
    }

    /// Forgets what this run knows of the rooms that the account may have left
    /// and joined again: the homeserver may give more of them now. Both can be
    /// over before the task looks, and come in one answer that only says that
    /// the account is there.
    async fn joined_again(&mut self) {
        for id in std::mem::take(&mut self.moved) {
            let Some(run) = self.runs.get(&id) else {
                continue;
            };
            if !run.refused && run.finished.is_empty() {
                continue;
            }
            if let Some(room) = self.parts.client.get_room(&id)
                && let Ok(member) = membership(&room).await
                && member != run.member
            {
                self.runs.remove(&id);
            }
        }
    }

    /// Reads what a sync changed of `rooms`. Where that may change a setting,
    /// the settings are read again: they can depend on a room's space, on
    /// whether it is encrypted, and on whether it is direct.
    async fn rooms_changed(&mut self, rooms: &[OwnedRoomId]) {
        let Some(inputs) = &mut self.inputs else {
            return;
        };
        inputs.update(&self.parts.client, rooms).await;
        self.stale |= self.asked.as_ref() != Some(inputs);
    }

    /// Waits for the account's turn, unless something comes first that may
    /// change what is asked for: that can take as long as a whole command
    /// (D1361), and what needs no turn, such as deleting what is too old, is
    /// not to wait for it. A pause that the homeserver wants is waited for
    /// here too; also whether there was one.
    async fn turn(&mut self) -> Option<(steer::Turn, bool)> {
        tokio::select! {
            biased;
            command = self.commanded.recv() => {
                let command = command?;
                self.command(command).await;
            }
            Ok(()) = self.changed.changed() => self.stale = true,
            Ok(()) = self.woken.changed() => {
                self.woke = true;
                let state = self.parts.answers.get();
                self.answers(&state);
            }
            Ok(()) = self.direct.changed() => self.look_anew(),
            Ok(()) = self.ignores.changed() => self.read_ignored().await,
            update = self.updates.recv() => self.synced(update.ok()).await,
            Some(_state) = self.parts.sync.next() => {}
            Some(state) = self.parts.answers.next() => self.answers(&state),
            turn = self.stop.turn() => return turn.ok(),
            () = tokio::time::sleep(STANDS_AT_MOST) => {}
        }
        None
    }

    async fn command(&mut self, command: HistoryCommand) {
        self.doing = Some(command);
        if command == HistoryCommand::Cancel {
            if self.own.is_none() {
                self.read_settings().await;
            }
            self.stale = true;
            self.cancels = self.cancels.saturating_add(1);
            self.anew = true;
        }
        let wanted = self.wanted_after(command);
        if command == HistoryCommand::GoOn && wanted != self.wanted {
            // The user may have had all accounts go on at once.
            self.spread();
        }
        self.want(wanted).await;
        self.doing = None;
    }

    /// What is wanted once the user has asked for `command`.
    fn wanted_after(&self, command: HistoryCommand) -> Wanted {
        let mut wanted = self.wanted.clone();
        match command {
            HistoryCommand::Pause => wanted.paused = true,
            HistoryCommand::GoOn => {
                wanted.paused = false;
                if wanted.resting.take().is_some() {
                    wanted.cancelled_ms = 0;
                }
            }
            HistoryCommand::Cancel => {
                wanted = Wanted {
                    paused: false,
                    cancelled_ms: now_ms(),
                    resting: Some(self.own.clone().unwrap_or_default()),
                };
            }
        }
        wanted
    }

    async fn want(&mut self, wanted: Wanted) {
        self.wanted = wanted.clone();
        // Not kept, it holds for this run at least.
        let _logged = self.parts.index.want(wanted).await;
    }

    /// Reads how far back each room is fetched and how much space there is,
    /// and has the index let go of the rooms of which nothing is kept.
    async fn read_settings(&mut self) {
        let Some(lookups) = &self.parts.lookups else {
            self.stale = false;
            return;
        };
        let account = self.parts.acct.to_string();
        let inputs = match self.inputs.take() {
            Some(inputs) => inputs,
            None => ManyInputs::read(&self.parts.client).await,
        };
        let inputs = self.inputs.insert(inputs);
        let keys = [HISTORY, MAX_DISK, DELETE_AFTER].map(ToOwned::to_owned);
        let (own, rooms, kept_for) = tokio::join!(
            lookups.ask_account(&account, &keys),
            lookups.ask_rooms(&account, inputs, HISTORY),
            lookups.ask_rooms(&account, inputs, DELETE_AFTER),
        );
        // Nobody answers, or not for every room: what was read before stands,
        // and nothing of a room is deleted for want of an answer.
        let (Some(own), Some(rooms), Some(kept_for)) = (own, rooms, kept_for) else {
            return;
        };
        // What it still holds of rooms that the account is no longer in goes
        // by their own settings too.
        let held = self.parts.index.held().await;
        let mut unread = held.is_err() || !inputs.whole();
        let held = held.unwrap_or_default();
        let left = held
            .iter()
            .filter(|room| !inputs.rooms().any(|(joined, _)| joined == *room))
            .filter_map(|room| self.parts.client.get_room(room))
            .collect();
        let left = ManyInputs::read_of(&self.parts.client, left).await;
        unread |= !left.whole();
        let Some(left_for) = lookups.ask_rooms(&account, &left, DELETE_AFTER).await else {
            return;
        };
        // A space that the store did not name may be the one whose setting
        // keeps a room's messages, or has none of it fetched: a room that may
        // be in it has no answer, until the store gives all.
        let client = &self.parts.client;
        let (rooms, kept_for, left_for) = tokio::join!(
            lookups.sure(client, (&account, HISTORY), inputs, rooms),
            lookups.sure(client, (&account, DELETE_AFTER), inputs, kept_for),
            lookups.sure(client, (&account, DELETE_AFTER), &left, left_for),
        );
        let first_time = unread && self.unread.is_none();
        self.unread = unread.then(tokio::time::Instant::now);
        self.stale = false;
        let own_value = own.first().and_then(Option::as_ref);
        let limit = own.get(1).and_then(Option::as_ref).and_then(Value::as_u64);
        let first = self.asked.is_none();
        let before = (self.account, std::mem::take(&mut self.depths), self.limit);
        self.account = own_value.and_then(depth);
        self.limit = limit.map(|limit| limit.saturating_mul(1_000_000));
        self.account_days = own.get(2).and_then(Option::as_ref).map(Kept::read);
        let days = std::mem::take(&mut self.days);
        self.days = inputs
            .rooms()
            .zip(kept_for)
            .chain(left.rooms().zip(left_for))
            .filter_map(|((room, _), read)| Some((room.to_owned(), Kept::read(&read?.value))))
            .collect();
        self.look_at_ms = 0;
        let mut wishes = Vec::new();
        self.unsure.clear();
        for ((room, _direct), read) in inputs.rooms().zip(rooms) {
            let depth = read.as_ref().and_then(|read| depth(&read.value));
            // Of a room without an answer nothing is fetched or deleted.
            if read.is_some() {
                wishes.push(Wish {
                    room: room.to_owned(),
                    kept: keeps(depth),
                    arriving: depth == Some(Depth::Arriving),
                });
            }
            self.depths.insert(room.to_owned(), depth);
            if read.is_none() {
                self.unsure.insert(room.to_owned());
            }
        }
        self.stood = self
            .unsure
            .iter()
            .filter(|_| first_time)
            .filter_map(|room| {
                let depth = before.1.get(room).copied()?;
                Some((room.clone(), (depth, *days.get(room)?)))
            })
            .collect();
        self.asked = Some(inputs.clone());
        // A room the account is no longer in has no setting of its own that
        // could be asked for.
        if own_value.is_some() && !keeps(self.account) {
            let left = held
                .into_iter()
                .filter(|room| !self.depths.contains_key(room));
            wishes.extend(left.map(|room| Wish {
                room,
                kept: false,
                arriving: false,
            }));
        }
        self.unknown.retain(|room| !self.depths.contains_key(room));
        let switched = self.parts.index.keep(wishes).await;
        if !switched.is_empty() {
            // What a room had is deleted, and its space not given back yet.
            self.letting = Letting::Goes(Next::Delete);
        }
        for room in switched {
            self.runs.remove(&room);
        }
        if !first && before != (self.account, self.depths.clone(), self.limit) {
            self.spread();
        }
        if let Some(value) = own_value {
            let value = value.as_str().unwrap_or_default().to_owned();
            self.settled(&value).await;
            self.own = Some(value);
        }
    }

    /// The account's own setting is `value`. A cancel is over with it once it
    /// is another than it was then, and what was given up is wanted again
    /// unless it is the one the cancel makes it.
    async fn settled(&mut self, value: &str) {
        let arriving = self.account == Some(Depth::Arriving);
        let rests = self.wanted.resting.as_deref();
        if rests == Some(value) && !arriving {
            return;
        }
        let wanted = Wanted {
            paused: self.wanted.paused,
            cancelled_ms: if arriving {
                self.wanted.cancelled_ms
            } else {
                0
            },
            resting: None,
        };
        if wanted != self.wanted {
            self.want(wanted).await;
        }
    }

    /// Has the next request wait, for up to [`SPREAD`] seconds.
    fn spread(&mut self) {
        let seed = random_seed().unwrap_or(0);
        let wait_ms = u64::from(delay_in(seed, 0, SPREAD * 1_000));
        self.not_before_ms = self.clock.now_ms().saturating_add(wait_ms);
    }

    /// Does a part of deleting what is to be deleted, where something is
    /// (section 191 of verification.md). Whether there is more.
    async fn lets_go(&mut self) -> bool {
        let done = match self.letting {
            Letting::Rests => {
                let left = self.look_at_ms.saturating_sub(self.clock.now_ms());
                // More than an hour is left only where the clock was set back.
                let waits = (1..=LOOK_AGAIN).contains(&left);
                if self.stale || waits || !self.may_look() {
                    return false;
                }
                self.look_at_ms = self.clock.now_ms().saturating_add(LOOK_AGAIN);
                let looked = self.look(false).await;
                looked.map(|()| Letting::Ages(Next::Delete))
            }
            Letting::Ages(part) => match self.parts.index.let_go(part).await {
                Ok(Some(next)) => Ok(Letting::Ages(next)),
                // What went is no longer in the size of the file. The clock
                // may have been set since.
                Ok(None) if self.may_look() => {
                    let looked = self.look(true).await;
                    looked.map(|()| Letting::Goes(Next::Delete))
                }
                Ok(None) => Ok(Letting::Rests),
                Err(error) => Err(error),
            },
            Letting::Goes(part) => {
                let went = self.parts.index.let_go(part).await;
                went.map(|next| next.map_or(Letting::Rests, Letting::Goes))
            }
        };
        self.letting = done.unwrap_or_else(|IndexError| {
            self.look_at_ms = self.clock.now_ms().saturating_add(TRY_AGAIN);
            Letting::Rests
        });
        self.letting != Letting::Rests
    }

    /// Whether the clock can be trusted with what is deleted for its age.
    fn may_look(&self) -> bool {
        let (answered_ms, passed_ms) = match self.answered {
            Some((at_ms, at)) => (Some(at_ms), self.clock.passed_ms(at)),
            None => (None, 0),
        };
        clock_holds(answered_ms, passed_ms, self.clock.now_ms())
    }

    /// The account's sync says how it stands. An answer over a new connection
    /// says that the homeserver's certificate is valid by this clock.
    fn answers(&mut self, state: &ListState) {
        let answers = responded(list_state(state));
        self.answered = match vouching(self.answered.is_some(), answers, self.woke) {
            Vouching::Stays => return,
            Vouching::Ends => None,
            Vouching::Begins => Some((self.clock.now_ms(), tokio::time::Instant::now())),
        };
        self.woke = false;
    }

    /// Has the core say where the cut of each room goes, and puts it there:
    /// `for_space` for the space too, which is counted now.
    async fn look(&mut self, for_space: bool) -> Result<(), IndexError> {
        let now = self.clock.now_ms();
        let (rooms, was) = self.parts.index.cuts().await?;
        let space = match self.limit.filter(|_| for_space) {
            Some(limit) => space_cut(was, limit, self.fit(limit, now).await?),
            None => was,
        };
        let mut cuts = Vec::new();
        let mut trimmed = false;
        for (room, was_ms) in rooms {
            let known = self.parts.client.get_room(&room);
            // Nothing can be fetched of a room that it left. One that the
            // client has forgotten has no setting of its own.
            let depth = match &known {
                Some(known) if known.state() == RoomState::Joined => self.depth_of(&room),
                _ => None,
            };
            let kept = match known {
                Some(_) => self.days.get(&room).copied(),
                None => self.account_days,
            };
            let Some(kept) = kept else {
                continue;
            };
            let age_ms = cut_by_age(kept.days(), now);
            let cut_ms = wanted_cut(age_ms, space.cut_ms);
            let floor = floor(depth, now, now);
            trimmed |= floor_above(floor, cut_ms) != floor_above(floor, age_ms);
            let anew = match limit(was_ms, cut_ms, floor) {
                Limit::Stays => continue,
                Limit::Moves => false,
                Limit::Anew => true,
            };
            cuts.push(Cut { room, cut_ms, anew });
        }
        let anew: Vec<OwnedRoomId> = cuts
            .iter()
            .filter(|cut| cut.anew)
            .map(|cut| cut.room.clone())
            .collect();
        if space != was || !cuts.is_empty() {
            self.parts.index.cut(space, cuts).await?;
        }
        self.space = Some(space);
        self.trimmed = trimmed;
        for room in &anew {
            self.runs.remove(room);
        }
        if !anew.is_empty() {
            self.spread();
        }
        Ok(())
    }

    /// The cut of a room that the account is in, for the age of its messages.
    fn age_cut(&self, room: &RoomId, now_ms: u64) -> u64 {
        cut_by_age(self.days.get(room).and_then(|kept| kept.days()), now_ms)
    }

    /// The cut that it is to have at `now_ms`, as of the last look.
    fn cut_of(&self, room: &RoomId, now_ms: u64) -> u64 {
        let space_ms = self.space.map_or(0, |space| space.cut_ms);
        wanted_cut(self.age_cut(room, now_ms), space_ms)
    }

    /// Where the cut has to be for the account to keep to its space, if it has
    /// to give way.
    async fn fit(&self, limit: u64, now_ms: u64) -> Result<Option<u64>, IndexError> {
        let Some(indexes) = &self.parts.indexes else {
            return Ok(None);
        };
        let Some((own, sizes)) = indexes.sizes(self.parts.acct).await else {
            return Ok(None);
        };
        let Some(to) = shrink_to(own, &sizes, limit) else {
            return Ok(None);
        };
        let days = self.parts.index.days(now_ms).await?;
        let messages = days
            .iter()
            .fold(0, |sum: u64, day| sum.saturating_add(day.messages));
        Ok(Some(cut_to_fit(&days, may_keep(messages, own, to))))
    }

    /// The setting of a room, after what the user cancelled.
    fn depth_of(&self, room: &OwnedRoomId) -> Option<Depth> {
        // Not one that was never chosen, of which a cancel leaves what arrives.
        if self.unsure.contains(room) {
            return None;
        }
        let depth = self.depths.get(room).copied().flatten();
        after_cancel(depth, self.account, self.wanted.cancelled_ms > 0)
    }

    /// Asks the core what comes next, and tells the view what is new.
    async fn next(&mut self) -> Step {
        let Ok(missing) = self.parts.index.missing().await else {
            // Nobody may rely on an index that cannot be read.
            if let Some(indexes) = &self.parts.indexes {
                indexes.board().take_back(self.parts.acct);
            }
            return Step::Rest;
        };
        let now = self.clock.now_ms();
        let waited_ms = self.clock.passed_ms(self.began);
        self.joined_again().await;
        let keepers = self.keepers(&missing, waited_ms).await;
        let gathering = self.parts.index.gathering();
        let mut waits = Vec::new();
        let mut asks = Vec::new();
        let mut rooms: BTreeMap<RoomKey, RoomHistory> = BTreeMap::new();
        let mut given_up = BTreeSet::new();
        for of_room in missing.into_iter().filter(|room| !room.gaps.is_empty()) {
            let Some(room) = self.parts.client.get_room(&of_room.room) else {
                continue;
            };
            if room.state() != RoomState::Joined {
                // One it joins again may not be refused any more.
                self.runs.remove(&of_room.room);
                continue;
            }
            if self.parts.lookups.is_some() && !self.depths.contains_key(&of_room.room) {
                self.look_anew();
                if self.unknown.insert(of_room.room.clone()) {
                    return Step::Again;
                }
            }
            let since_ms = of_room.since_ms.max(self.wanted.cancelled_ms);
            // What has a cut is not fetched, nor what will have one at the next
            // look.
            let wide = floor(self.depth_of(&of_room.room), now, since_ms);
            let cut_ms = wanted_cut(of_room.cut_ms, self.cut_of(&of_room.room, now));
            let floor = floor_above(wide, cut_ms);
            let run = self.runs.entry(of_room.room.clone()).or_default();
            let key = self.parts.keys.room(&of_room.room);
            let on_record: Vec<GapAt> = of_room.gaps.iter().map(|gap| gap.at).collect();
            let keeper = keepers.get(&of_room.room).copied().unwrap_or(Keeper::Own);
            let lowest = bottom(of_room.created, &on_record);
            // What another account fetches is not missed here.
            let mut all: Vec<GapAt> = on_record
                .iter()
                .copied()
                .filter(|gap| !leaves(keeper, *gap, lowest, since_ms))
                .collect();
            let mut heard_ms = 0;
            if keeper == Keeper::Unknown
                && Record::restored(of_room.top, &all).wanted(floor).is_none()
            {
                // It may turn out to be this account's to fetch.
                all.clone_from(&on_record);
                heard_ms = now.saturating_add(HEARD_BY_MS.saturating_sub(waited_ms));
            }
            if run.refused {
                given_up.insert(of_room.room.clone());
                if Record::restored(of_room.top, &all).wanted(floor).is_some() {
                    rooms.insert(key, RoomHistory::Refused);
                }
                continue;
            }
            // A gap below one that is finished for this run gets its turn.
            let open: Vec<GapAt> = all
                .iter()
                .copied()
                .filter(|gap| !run.finished.contains(&gap.line))
                .collect();
            let Some(wanted) = Record::restored(of_room.top, &open).wanted(floor) else {
                if Record::restored(of_room.top, &all).wanted(floor).is_some() {
                    given_up.insert(of_room.room.clone());
                    rooms.insert(key, RoomHistory::Ended);
                }
                continue;
            };
            if let Cover::Since(since) = Record::restored(of_room.top, &on_record).covers() {
                rooms.insert(key, RoomHistory::Since(since));
            }
            let Some(gap) = of_room.gaps.into_iter().find(|gap| gap.at == wanted) else {
                continue;
            };
            waits.push(Waits {
                reached_ms: wanted.reached_ms,
                first: room.encryption_state().is_encrypted()
                    || room.is_direct().await.unwrap_or(false),
                active_ms: room
                    .latest_event_timestamp()
                    .map_or(0, |time| u64::from(time.get())),
                not_before_ms: not_before(now, run.failed, gathering.get(&of_room.room).copied())
                    .max(heard_ms),
                pages: run.pages,
            });
            asks.push(Ask { room, gap });
        }
        self.parts.index.give_up(given_up);
        let (stands, step) = match self.step(&waits, asks, now).await {
            (HistoryStands::Done, step) if self.trimmed && self.wanted.resting.is_none() => {
                (HistoryStands::Trimmed, step)
            }
            other => other,
        };
        // Of what was given up nothing is to be fetched, though the setting
        // may still want it.
        if self.wanted.resting.is_some() {
            rooms.clear();
        }
        self.tell(stands, rooms);
        step
    }

    /// Who fetches the bottom gap of each room, by what all accounts of the
    /// profile want of it (D895); says what this one wants first. A room that
    /// becomes this account's own has the next request wait.
    async fn keepers(&mut self, rooms: &[Missing], waited_ms: u64) -> HashMap<OwnedRoomId, Keeper> {
        let Some(indexes) = self.parts.indexes.clone() else {
            return HashMap::new();
        };
        // Before the settings were read there is nothing to say.
        if self.asked.is_none() {
            return HashMap::new();
        }
        if self.ignored.is_none() {
            self.read_ignored().await;
        }
        // Nor for an account that may leave somebody out unsaid.
        let Some(ignored) = &self.ignored else {
            return HashMap::new();
        };
        let mut wants = HashMap::new();
        for of_room in rooms {
            let Some(room) = self.parts.client.get_room(&of_room.room) else {
                continue;
            };
            let of_days = self.days.get(&of_room.room).copied();
            let (known, kept) = match (of_days, self.stood.get(&of_room.room)) {
                (Some(kept), _) => (self.depth_of(&of_room.room), kept),
                (None, Some((depth, kept))) => (*depth, *kept),
                (None, None) => continue,
            };
            if room.state() != RoomState::Joined {
                continue;
            }
            let (encrypted, open) = stands(&room);
            if room.history_visibility().is_some() && !open && !of_room.closed {
                // Not on record, it holds for as long as the state says so.
                let _logged = self.parts.index.close(of_room.room.clone()).await;
            }
            // After a cancel nothing older is fetched, whatever the setting
            // still says.
            let depth = match self.wanted.resting {
                Some(_) => Some(Depth::Arriving),
                None => known,
            };
            let run = self.runs.get(&of_room.room);
            let gaps: Vec<GapAt> = of_room.gaps.iter().map(|gap| gap.at).collect();
            let lowest = bottom(of_room.created, &gaps);
            let ended = lowest
                .zip(run)
                .is_some_and(|(gap, run)| run.finished.contains(&gap.line));
            let failed = run.and_then(|run| run.failed);
            wants.insert(
                of_room.room.clone(),
                Wants {
                    back: back(depth),
                    kept: kept.days(),
                    oldest_ms: lowest.map_or(0, |gap| gap.reached_ms),
                    once: fetched_once(encrypted, open, of_room.closed),
                    refused: run.is_some_and(|run| run.refused),
                    ended,
                    failures: failed.map_or(0, |failed| failed.failures),
                },
            );
        }
        let (own, board) = (self.parts.acct, indexes.board());
        board.say(own, &self.parts.index, ignored, wants);
        let to_run = indexes.to_run().await;
        let waited = Duration::from_millis(waited_ms);
        let keepers: HashMap<OwnedRoomId, Keeper> = rooms
            .iter()
            .map(|of_room| {
                let keeper = board.keeper(own, &of_room.room, &to_run, waited);
                (of_room.room.clone(), keeper)
            })
            .collect();
        if takes_over(&mut self.left, &keepers) {
            self.spread();
        }
        keepers
    }

    /// Reads whom the account ignores. What was read before stands where that
    /// fails.
    async fn read_ignored(&mut self) {
        if let Ok(ignored) = ignored(&self.parts.client).await {
            self.ignored = Some(ignored.into_iter().collect());
        }
    }

    async fn step(&self, waits: &[Waits], mut asks: Vec<Ask>, now: u64) -> (HistoryStands, Step) {
        if self.wanted.paused {
            return (HistoryStands::Paused, Step::Rest);
        }
        if self.account.is_none() && asks.is_empty() {
            return (HistoryStands::Unasked, Step::Rest);
        }
        if self.wanted.resting.is_some() {
            return (HistoryStands::Done, Step::Rest);
        }
        let turn = next_room(waits, now);
        if turn == Turn::Rest {
            return (HistoryStands::Done, Step::Rest);
        }
        if !matches!(self.parts.sync.get(), State::Running) {
            return (HistoryStands::Offline, Step::Rest);
        }
        let used = match &self.parts.indexes {
            // Where it cannot be told, there is no space.
            Some(indexes) => match indexes.sizes(self.parts.acct).await {
                Some((_, sizes)) => sizes.into_iter().fold(0, u64::saturating_add),
                None => u64::MAX,
            },
            None => 0,
        };
        if !space_left(used, self.limit.unwrap_or(0)) {
            return (HistoryStands::Full, Step::Wait(SPACE_AGAIN));
        }
        let spread = self.not_before_ms.saturating_sub(now);
        // More than that is left only where the clock was set back.
        if (1..=u64::from(SPREAD) * 1_000).contains(&spread) {
            return (HistoryStands::Fetches, Step::Wait(spread));
        }
        let seed = self.seed;
        let step = match turn {
            Turn::Fetch(at) if at < asks.len() => {
                match pace(now, self.last, self.parts.loads.user(), seed) {
                    0 => Step::Ask(Box::new(asks.swap_remove(at))),
                    wait_ms => Step::Wait(wait_ms),
                }
            }
            Turn::Wait(wait_ms) => Step::Wait(wait_ms),
            Turn::Fetch(_) | Turn::Rest => Step::Rest,
        };
        (HistoryStands::Fetches, step)
    }

    /// Tells the view what changed. A room that is no longer missing anything
    /// is done.
    fn tell(&mut self, stands: HistoryStands, rooms: BTreeMap<RoomKey, RoomHistory>) {
        let (told, before) = &mut self.told;
        let mut changed: Vec<(RoomKey, RoomHistory)> = before
            .iter()
            .filter(|(room, was)| !rooms.contains_key(room) && **was != RoomHistory::Done)
            .map(|(room, _)| (*room, RoomHistory::Done))
            .collect();
        changed.extend(
            rooms
                .into_iter()
                .filter(|(room, now)| self.anew || before.get(room) != Some(now)),
        );
        if *told == stands && changed.is_empty() && !self.anew {
            return;
        }
        self.anew = false;
        let changes = *told != stands;
        *told = stands;
        before.extend(changed.iter().copied());
        let _view_gone = self.parts.events.send(AccountEvent::History(HistoryNow {
            stands,
            rooms: changed,
            cancels: self.cancels,
        }));
        if changes {
            tracing::info!(
                name: log_events::HISTORY_STANDS,
                stands = stands.name(),
            );
            // A connection that is lost for a moment ends nothing.
            if !matches!(stands, HistoryStands::Fetches | HistoryStands::Offline) {
                self.say_no_key();
            }
        }
    }

    /// Sends one request, and takes its answer in.
    async fn ask(&mut self, ask: Ask) {
        let Ask { room, gap } = ask;
        let id = room.room_id().to_owned();
        let line = gap.at.line;
        if let Ok(member) = membership(&room).await {
            self.runs.entry(id.clone()).or_default().member = member;
        }
        self.seed = random_seed().unwrap_or(self.seed);
        let began = tokio::time::Instant::now();
        let (what, came) = if let (None, Some(oldest)) = (&gap.token, &gap.oldest) {
            // The line has events and no token to go on with.
            let mut request = get_context::v3::Request::new(id.clone(), oldest.clone());
            request.limit = uint!(0);
            let sent = self.parts.client.send(request).with_request_config(once());
            let token = sent.await.map(|answer| Came::Token(answer.end));
            (Asked::Context, token)
        } else {
            let run = self.runs.entry(id.clone()).or_default();
            run.pages = run.pages.saturating_add(1);
            let given = gap.token.is_some() && run.fresh != Some(line);
            self.parts.index.gathered(&id);
            let mut request = get_message_events::v3::Request::backward(id.clone());
            request.from.clone_from(&gap.token);
            request.limit = uint!(100);
            let sent = self.parts.client.send(request).with_request_config(once());
            let page = sent.await.map(Came::Page);
            (if given { Asked::Given } else { Asked::Fresh }, page)
        };
        let took_ms = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
        let at_ms = self.clock.now_ms();
        self.last = Some(Answered { at_ms, took_ms });
        let done = match came {
            Ok(Came::Page(answer)) => self.take_page(&room, &gap, answer).await,
            Ok(Came::Token(Some(token))) => {
                let noted = self.parts.index.token(&id, line, Some(token)).await;
                self.runs.entry(id.clone()).or_default().fresh = Some(line);
                noted.is_ok()
            }
            Ok(Came::Token(None)) => false,
            Err(error) => {
                self.failed(&id, line, what, &error).await;
                return;
            }
        };
        self.put_off = 0;
        if !done {
            self.note_failure(&id);
        }
        tracing::debug!(name: log_events::HISTORY_FETCHED, ms = took_ms, done);
    }

    /// Takes a page into the index. Whether it could be.
    async fn take_page(
        &mut self,
        room: &Room,
        gap: &Gap,
        answer: get_message_events::v3::Response,
    ) -> bool {
        let mut events = Vec::with_capacity(answer.chunk.len());
        let mut sessions = Sessions::default();
        for event in answer.chunk {
            events.push(sessions.read(room, event, &mut self.tried).await);
        }
        let no_key = events.iter().filter(|event| event.kind.is_utd()).count();
        let no_key = u64::try_from(no_key).unwrap_or(u64::MAX);
        let line = gap.at.line;
        let oldest = events.iter().filter_map(TimelineEvent::timestamp_raw).min();
        let (lacking, early) = sessions.unread();
        let read = ReadPage {
            events,
            lacking,
            early,
        };
        let taken = self
            .parts
            .index
            .page(room, line, read, gap.token.clone(), answer.end, now_ms())
            .await;
        let run = self.runs.entry(room.room_id().to_owned()).or_default();
        match taken {
            Ok(Paged::Said(after)) => {
                if no_key > 0 {
                    let of_room = self.no_key.entry(room.room_id().to_owned());
                    let of_room = of_room.or_default();
                    *of_room = of_room.saturating_add(no_key);
                }
                run.failed = None;
                run.fresh = None;
                if after == After::Edge {
                    run.finished.insert(line);
                }
                // What the page has beyond the cut does not stay until the
                // next look.
                let cut_ms = self.cut_of(room.room_id(), self.clock.now_ms());
                if oldest.is_some_and(|oldest| u64::from(oldest.get()) < cut_ms) {
                    self.look_at_ms = 0;
                }
                true
            }
            Ok(Paged::Dropped) | Err(IndexError) => false,
        }
    }

    /// What follows from a request that failed.
    async fn failed(&mut self, room: &OwnedRoomId, line: u64, asked: Asked, error: &HttpError) {
        let answer = error.as_client_api_error();
        let status = answer.map(|answer| answer.status_code.as_u16());
        if let Some(ErrorKind::LimitExceeded(limit)) = answer.and_then(|answer| answer.error_kind())
        {
            // The whole account waits. A homeserver that does it again and
            // again has the room wait longer too.
            let again = self.stop.put_off(limit.retry_after.as_ref(), self.put_off);
            self.put_off = self.put_off.saturating_add(1);
            if !again {
                self.put_off = 0;
                self.note_failure(room);
            }
            return;
        }
        let trouble = trouble(status, asked);
        let Fault { why, status, code } = Fault::of(error);
        tracing::info!(name: log_events::HISTORY_REFUSED, why, status, code);
        match trouble {
            Trouble::Refused => self.runs.entry(room.clone()).or_default().refused = true,
            Trouble::Token => {
                let _logged = self.parts.index.token(room, line, None).await;
            }
            Trouble::Later => {}
        }
        self.note_failure(room);
    }

    fn note_failure(&mut self, room: &OwnedRoomId) {
        let at_ms = self.clock.now_ms();
        let run = self.runs.entry(room.clone()).or_default();
        run.failed = Some(Failed {
            at_ms,
            failures: run
                .failed
                .map_or(1, |failed| failed.failures.saturating_add(1)),
        });
    }
}

/// The event that says how the account stands to `room`, from the store; none
/// where no sync brought one.
async fn membership(room: &Room) -> Result<Option<OwnedEventId>, matrix_sdk::Error> {
    let own = room.own_user_id();
    let event = room
        .get_state_event_static_for_key::<RoomMemberEventContent, _>(own)
        .await?;
    Ok(event
        .and_then(|event| event.deserialize().ok())
        .and_then(|event| Some(event.as_sync()?.event_id().to_owned())))
}

/// What a request brought.
enum Came {
    Page(get_message_events::v3::Response),
    /// The token that `/context` names for what is after its event: a page
    /// that goes back from there begins with the event itself. The one for
    /// what is before would skip, at Synapse, events that another server sent
    /// at the same time.
    Token(Option<String>),
}

/// One request, sent once: the task tries again by itself, later.
fn once() -> RequestConfig {
    RequestConfig::new().disable_retry().timeout(ANSWER)
}

/// What one page lacks to be read. Each session is asked about once, so that
/// its events without a key are not all tried (D1432): the history of a room
/// that the account came to late has hundreds of thousands.
#[derive(Default)]
struct Sessions {
    /// Whether the account's client holds a key of each.
    held: HashMap<String, bool>,
    /// The events that the key at hand did not open.
    early: Vec<String>,
}

impl Sessions {
    /// An event of the page as matrix-sdk hands on those of a sync: decrypted
    /// where its key is here (matrix-sdk 0.21.0, `Room::try_decrypt_event`).
    /// One that cannot be read for want of the store waits as one without a
    /// key does.
    ///
    /// Of a session without a key that is not in `tried`, one event is tried
    /// all the same: it has the SDK ask the user's other devices for the key.
    async fn read(
        &mut self,
        room: &Room,
        event: Raw<AnyTimelineEvent>,
        tried: &mut HashSet<String>,
    ) -> TimelineEvent {
        let encrypted = matches!(
            event.deserialize_as::<AnySyncTimelineEvent>(),
            Ok(AnySyncTimelineEvent::MessageLike(
                AnySyncMessageLikeEvent::RoomEncrypted(SyncMessageLikeEvent::Original(_))
            ))
        );
        if !encrypted {
            return TimelineEvent::from_plaintext(event.cast());
        }
        let content = event.get_field::<Value>("content").ok().flatten();
        let session =
            content.and_then(|content| Some(content.get("session_id")?.as_str()?.to_owned()));
        let sender = event.get_field::<OwnedUserId>("sender").ok().flatten();
        let held = match (&session, &sender) {
            (Some(session), Some(sender)) => self.holds(room, session, sender).await,
            // Only trying it tells what it lacks.
            _ => true,
        };
        let first = !held && session.iter().any(|session| tried.insert(session.clone()));
        if held || first {
            let sealed = event.cast_ref_unchecked::<OriginalSyncRoomEncryptedEvent>();
            if let Some(read) = key_pool::read_indexed(room, sealed).await {
                if held && read.kind.is_utd() {
                    self.early.push(event.json().get().to_owned());
                }
                return read;
            }
            // What the store did not give is asked for once more.
            if let Some(session) = &session {
                self.held.insert(session.clone(), false);
            }
        }
        let unread = UnableToDecryptInfo {
            session_id: session,
            reason: UnableToDecryptReason::MissingMegolmSession {
                withheld_code: None,
            },
        };
        TimelineEvent::from_utd(event.cast_unchecked(), unread)
    }

    async fn holds(&mut self, room: &Room, session: &str, sender: &UserId) -> bool {
        if let Some(held) = self.held.get(session) {
            return *held;
        }
        let held = key_pool::holds_key(room, session, sender).await;
        self.held.insert(session.to_owned(), held);
        held
    }

    /// The sessions without a key, and the events that the key of theirs did
    /// not open. A key, or a better one, may have come since.
    fn unread(self) -> (Vec<String>, Vec<String>) {
        let lacking = self.held.into_iter().filter(|(_, held)| !held);
        (lacking.map(|(session, _)| session).collect(), self.early)
    }
}

impl HistoryStands {
    /// Its name in the log.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Unasked => "unasked",
            Self::Fetches => "fetches",
            Self::Paused => "paused",
            Self::Offline => "offline",
            Self::Full => "full",
            Self::Trimmed => "trimmed",
            Self::Done => "done",
        }
    }
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
