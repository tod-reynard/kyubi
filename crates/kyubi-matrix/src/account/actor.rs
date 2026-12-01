// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account actor: the tokio tasks that own one account's `Client`, its
//! `SyncService`, its `RoomListService` and its open `Timeline`s, and talk to
//! the UI over channels
//! ([architecture.md](../../../docs/architecture.md#runtimes-and-threads)).
//!
//! The UI sends [`Command`]s through an [`AccountHandle`] and drains
//! [`AccountEvent`]s: the account's state, and room-list and timeline
//! changes as `VectorDiff`s of kyubi-owned [`RoomEntry`]s and
//! [`TimelineRow`]s. No SDK type, stream or tokio handle reaches a view.
//!
//! The code here is async glue and conversion only (D18): it awaits SDK
//! calls, converts what they return with [`super::rows`] and forwards it.
//! It makes no decision over the data; the one choice an account makes on
//! its own, the state after `SessionChange::UnknownToken`, is left to the
//! core's `after_unknown_token` once it exists, and until then the actor
//! only reports the token as rejected (TODO.md, the account actor).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use eyeball_im::VectorDiff;
use futures_util::StreamExt as _;
use matrix_sdk::ruma::events::room::message::RoomMessageEventContent;
use matrix_sdk::ruma::presence::PresenceState;
use matrix_sdk::{AuthSession, Client, SessionChange};
use matrix_sdk_ui::room_list_service::filters::{
    BoxedFilterFn, new_filter_all, new_filter_identifiers, new_filter_non_left, new_filter_not,
    new_filter_space,
};
use matrix_sdk_ui::spaces::{SpaceFilter, SpaceService};
use matrix_sdk_ui::sync_service::{State as SyncState, SyncService};
use matrix_sdk_ui::timeline::{
    Timeline, TimelineBuilder, TimelineFocus, TimelineReadReceiptTracking,
};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tracing::Instrument as _;

use super::rows::{self, Keys, RoomEntry, RoomKey, SpaceTab, TimelineRow};
use crate::log_events;
use crate::storage::{AcctId, SecretStore, StoreKey, StoredSession};

/// The account's state, as the account manager and the account markers
/// show it ([accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#states)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountState {
    /// Building services; not syncing yet.
    Starting,
    /// Sync is running.
    Syncing,
    /// Sync stopped on a network error.
    Offline,
    /// Sync stopped on another error.
    Error,
    /// The server rejected the access token; sync and sending stop. Whether
    /// that is a soft or a hard sign-out is the core's decision (planned).
    TokenRejected {
        /// The server's `soft_logout` flag, passed through unread.
        soft_logout: bool,
    },
    /// The actor was shut down.
    Stopped,
}

impl AccountState {
    /// The state's name, as logs and snapshots give it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Syncing => "syncing",
            Self::Offline => "offline",
            Self::Error => "error",
            Self::TokenRejected { .. } => "token_rejected",
            Self::Stopped => "stopped",
        }
    }
}

/// A command from the UI.
#[derive(Debug)]
pub enum Command {
    /// Open the live timeline of a room and stream its rows.
    OpenTimeline {
        /// The room.
        room: RoomKey,
    },
    /// Send a plain-text message through the room's timeline and send
    /// queue. The reply comes once the message is queued, with its local
    /// echo in the timeline.
    SendText {
        /// The room; its timeline must be open.
        room: RoomKey,
        /// The text.
        body: String,
        /// Answered when queued.
        done: oneshot::Sender<Result<(), SendError>>,
    },
    /// Show this tab's rooms in [`AccountEvent::TabRooms`]: the rooms
    /// outside any space, or one joined space's rooms (the navigator, D38).
    /// Nothing leaves the machine: the tab is an SDK room-list filter over
    /// what sync already holds.
    BrowseTab {
        /// The tab.
        tab: Tab,
    },
    /// Stop syncing and end every task.
    Shutdown,
}

/// A space tab of the navigator (D38).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    /// The pinned tab: joined rooms that are no space's descendant and are
    /// not spaces themselves.
    Outside,
    /// A top-level joined space: its direct children.
    Space(RoomKey),
}

/// What the actor tells the UI.
#[derive(Debug)]
pub enum AccountEvent {
    /// The account's state changed.
    State(AccountState),
    /// The room list changed.
    Rooms(Vec<VectorDiff<RoomEntry>>),
    /// The account's top-level joined spaces changed: the navigator's
    /// space tabs, in the SDK's order.
    Spaces(Vec<VectorDiff<SpaceTab>>),
    /// The browsed tab's rooms changed; a new tab starts with a reset.
    TabRooms {
        /// The tab the actor was browsing when it sent these changes, so
        /// the UI shows a list only once it belongs to the tab chosen.
        tab: Tab,
        /// The changes, in order.
        diffs: Vec<VectorDiff<RoomEntry>>,
    },
    /// An open timeline changed.
    Timeline {
        /// The room.
        room: RoomKey,
        /// The changes, in order.
        diffs: Vec<VectorDiff<TimelineRow>>,
    },
}

/// Why a send failed.
#[derive(Debug, thiserror::Error)]
pub enum SendError {
    /// The room's timeline is not open.
    #[error("the room's timeline is not open")]
    NotOpen,
    /// The send queue refused the message.
    #[error("the message could not be queued")]
    Queue(#[source] Box<matrix_sdk_ui::timeline::Error>),
    /// The actor has stopped.
    #[error("the account actor has stopped")]
    Gone,
}

/// The actor has stopped and takes no more commands.
#[derive(Debug, thiserror::Error)]
#[error("the account actor has stopped")]
pub struct ActorGone;

/// The UI's only view of an account (architecture.md, Runtimes and
/// threads). View tests use a fake that implements it.
pub trait AccountHandle: Send + Sync {
    /// The account's `acct-id`.
    fn acct(&self) -> AcctId;

    /// Sends a command to the actor; it never blocks.
    ///
    /// # Errors
    ///
    /// [`ActorGone`] when the actor has stopped.
    fn command(&self, command: Command) -> Result<(), ActorGone>;

    /// How many operations the UI waits on are in flight (a send, a
    /// timeline opening), for the idle signal. The sync long poll is not
    /// counted.
    fn busy(&self) -> usize;
}

/// A counter of operations in flight, raised by a [`BusyGuard`].
#[derive(Clone, Default, Debug)]
pub struct Busy(Arc<AtomicUsize>);

impl Busy {
    /// Raises the counter until the guard drops.
    pub fn raise(&self) -> BusyGuard {
        self.0.fetch_add(1, Ordering::SeqCst);
        BusyGuard(Arc::clone(&self.0))
    }

    /// The current count.
    pub fn get(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

/// Lowers its [`Busy`] counter on drop.
#[derive(Debug)]
pub struct BusyGuard(Arc<AtomicUsize>);

impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The handle of a running actor.
#[derive(Clone, Debug)]
pub struct ActorHandle {
    acct: AcctId,
    commands: mpsc::UnboundedSender<Command>,
    busy: Busy,
}

impl AccountHandle for ActorHandle {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        self.commands.send(command).map_err(|_closed| ActorGone)
    }

    fn busy(&self) -> usize {
        self.busy.get()
    }
}

/// Where a refreshed session is written: the keyring entry or
/// `session.enc` of the account (D14), through `storage::session::persist`.
pub struct SessionWriter {
    /// The secret store the account's entries are in.
    pub store: Arc<dyn SecretStore>,
    /// `<data>`.
    pub data: PathBuf,
    /// The account.
    pub acct: AcctId,
    /// The account's store key, which seals `session.enc`.
    pub key: Arc<StoreKey>,
}

impl SessionWriter {
    /// Writes `session` on a blocking thread, as keyring calls block.
    async fn write(&self, session: StoredSession) {
        let store = Arc::clone(&self.store);
        let data = self.data.clone();
        let acct = self.acct;
        let key = Arc::clone(&self.key);
        let written = tokio::task::spawn_blocking(move || {
            crate::storage::session::persist(store.as_ref(), &data, acct, &key, &session)
        })
        .await;
        tracing::info!(
            name: log_events::ACCOUNT_SESSION_PERSISTED,
            ok = matches!(written, Ok(Ok(_)))
        );
    }
}

/// Starting the actor failed.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// The sync service could not be built.
    #[error("the sync service could not be built")]
    Sync(#[source] matrix_sdk_ui::sync_service::Error),
    /// The room list could not be opened.
    #[error("the room list could not be opened")]
    RoomList(#[source] matrix_sdk_ui::room_list_service::Error),
}

/// Starts the actor for a client whose session is restored: privacy
/// defaults first, then `SyncService` and its `RoomListService` (D13), then
/// the tasks that forward state and room-list changes, write refreshed
/// sessions, and serve commands.
///
/// # Errors
///
/// When the sync service or the room list cannot be built.
pub async fn start(
    acct: AcctId,
    client: Client,
    sessions: SessionWriter,
) -> Result<(ActorHandle, mpsc::UnboundedReceiver<AccountEvent>), StartError> {
    let (events, events_rx) = mpsc::unbounded_channel();
    let _sent = events.send(AccountEvent::State(AccountState::Starting));
    // Presence offline before the first sync (privacy-and-security.md,
    // Defaults); `immediate: false` sends nothing, it sets what sync sends.
    let span = tracing::span!(
        tracing::Level::INFO,
        log_events::ACCOUNT_SPAN,
        acct = %acct
    );
    let presence_offline = client
        .set_presence(PresenceState::Offline, None, false)
        .await
        .is_ok();
    let sync = SyncService::builder(client.clone())
        .build()
        .await
        .map_err(StartError::Sync)?;
    let room_list = sync
        .room_list_service()
        .all_rooms()
        .await
        .map_err(StartError::RoomList)?;
    // A second view of the same list, for the navigator's browsed tab.
    let tab_list = sync
        .room_list_service()
        .all_rooms()
        .await
        .map_err(StartError::RoomList)?;
    let keys = Keys::default();
    let busy = Busy::default();
    let (commands, commands_rx) = mpsc::unbounded_channel();

    let mut tasks: Vec<JoinHandle<()>> = Vec::new();
    // Sync state.
    let mut states = sync.state();
    let state_events = events.clone();
    tasks.push(tokio::spawn(
        async move {
            while let Some(state) = states.next().await {
                let state = match state {
                    SyncState::Idle => AccountState::Starting,
                    SyncState::Running => AccountState::Syncing,
                    SyncState::Offline => AccountState::Offline,
                    SyncState::Terminated => AccountState::Stopped,
                    SyncState::Error(_) => AccountState::Error,
                };
                tracing::info!(name: log_events::ACCOUNT_STATE_CHANGED, state = state.name());
                if state_events.send(AccountEvent::State(state)).is_err() {
                    break;
                }
            }
        }
        .instrument(span.clone()),
    ));
    // The room list: every room not left, in the SDK's order.
    let list_events = events.clone();
    let list_keys = keys.clone();
    tasks.push(tokio::spawn(
        async move {
            let (stream, controller) = room_list.entries_with_dynamic_adapters(200);
            controller.set_filter(Box::new(new_filter_non_left()));
            let mut stream = std::pin::pin!(stream);
            while let Some(diffs) = stream.next().await {
                let diffs = diffs
                    .into_iter()
                    .map(|diff| diff.map(|item| rows::entry(&list_keys, &item)))
                    .collect();
                if list_events.send(AccountEvent::Rooms(diffs)).is_err() {
                    break;
                }
            }
        }
        .instrument(span.clone()),
    ));
    // The navigator's space tabs: the top-level joined spaces, from the
    // space graph the SDK keeps over synced state (no request).
    let spaces = Arc::new(SpaceService::new(client.clone()).await);
    let space_events = events.clone();
    let space_keys = keys.clone();
    let space_service = Arc::clone(&spaces);
    tasks.push(tokio::spawn(
        async move {
            let (initial, stream) = space_service.subscribe_to_top_level_joined_spaces().await;
            let values = initial
                .iter()
                .map(|s| rows::space(&space_keys, s))
                .collect();
            if space_events
                .send(AccountEvent::Spaces(vec![VectorDiff::Reset { values }]))
                .is_err()
            {
                return;
            }
            let mut stream = std::pin::pin!(stream);
            while let Some(diffs) = stream.next().await {
                let diffs = diffs
                    .into_iter()
                    .map(|diff| diff.map(|s| rows::space(&space_keys, &s)))
                    .collect();
                if space_events.send(AccountEvent::Spaces(diffs)).is_err() {
                    break;
                }
            }
        }
        .instrument(span.clone()),
    ));
    // The browsed tab's rooms: a second view of the room list whose SDK
    // filter follows the tab, rebuilt when the space graph changes.
    let (tabs, tab_choices) = mpsc::unbounded_channel();
    tasks.push(tokio::spawn(
        browse_tabs(tab_list, spaces, keys.clone(), events.clone(), tab_choices)
            .instrument(span.clone()),
    ));
    // Sessions: write every refreshed session at once (skill gotcha 21).
    let mut changes = client.subscribe_to_session_changes();
    let session_client = client.clone();
    let session_events = events.clone();
    tasks.push(tokio::spawn(
        async move {
            while let Ok(change) = changes.recv().await {
                match change {
                    SessionChange::TokensRefreshed => {
                        if let Some(AuthSession::Matrix(session)) = session_client.session() {
                            sessions.write(StoredSession::Matrix(session)).await;
                        }
                    }
                    SessionChange::UnknownToken(info) => {
                        let state = AccountState::TokenRejected {
                            soft_logout: info.soft_logout,
                        };
                        tracing::info!(
                            name: log_events::ACCOUNT_STATE_CHANGED,
                            state = state.name()
                        );
                        let _sent = session_events.send(AccountEvent::State(state));
                    }
                }
            }
        }
        .instrument(span.clone()),
    ));

    sync.start().await;
    span.in_scope(|| tracing::info!(name: log_events::ACCOUNT_STARTED, presence_offline));
    let handle = ActorHandle {
        acct,
        commands,
        busy: busy.clone(),
    };
    tokio::spawn(
        serve(Actor {
            client,
            sync,
            keys,
            busy,
            events,
            timelines: HashMap::new(),
            tasks,
            tabs,
            commands: commands_rx,
        })
        .instrument(span),
    );
    Ok((handle, events_rx))
}

struct Actor {
    client: Client,
    sync: SyncService,
    keys: Keys,
    busy: Busy,
    events: mpsc::UnboundedSender<AccountEvent>,
    timelines: HashMap<RoomKey, Arc<Timeline>>,
    tasks: Vec<JoinHandle<()>>,
    tabs: mpsc::UnboundedSender<Tab>,
    commands: mpsc::UnboundedReceiver<Command>,
}

/// Streams the browsed tab's rooms. The tab's SDK filter is rebuilt when
/// the tab changes and when the space graph does, since the rooms outside
/// any space and a space's children both depend on it. Starts on
/// [`Tab::Outside`].
async fn browse_tabs(
    list: matrix_sdk_ui::room_list_service::RoomList,
    spaces: Arc<SpaceService>,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    mut choices: mpsc::UnboundedReceiver<Tab>,
) {
    let (stream, controller) = list.entries_with_dynamic_adapters(200);
    let mut stream = std::pin::pin!(stream);
    let (initial, filter_stream) = spaces.subscribe_to_space_filters().await;
    let mut filters = initial;
    let mut filter_stream = std::pin::pin!(filter_stream);
    let mut tab = Tab::Outside;
    controller.set_filter(tab_filter(tab, &filters, &keys));
    loop {
        tokio::select! {
            diffs = stream.next() => {
                let Some(diffs) = diffs else { break };
                let diffs = diffs
                    .into_iter()
                    .map(|diff| diff.map(|item| rows::entry(&keys, &item)))
                    .collect();
                if events.send(AccountEvent::TabRooms { tab, diffs }).is_err() {
                    break;
                }
            }
            choice = choices.recv() => {
                let Some(choice) = choice else { break };
                tab = choice;
                controller.set_filter(tab_filter(tab, &filters, &keys));
            }
            changed = filter_stream.next() => {
                let Some(changed) = changed else { break };
                for diff in changed {
                    diff.apply(&mut filters);
                }
                controller.set_filter(tab_filter(tab, &filters, &keys));
            }
        }
    }
}

/// The SDK room-list filter that shows a tab's rooms. A space tab is the
/// space's direct children (the SDK's level-0 `SpaceFilter` descendants);
/// the outside tab is every joined room that is no space's descendant at
/// any level the SDK tracks and is not a space itself. Which rooms a tab
/// lists is a library filter here; the navigator's lists as a verified
/// core decision are open (TODO.md, verification.md §14).
fn tab_filter(tab: Tab, filters: &eyeball_im::Vector<SpaceFilter>, keys: &Keys) -> BoxedFilterFn {
    match tab {
        Tab::Space(space) => {
            let space = keys.room_id(space);
            let children = filters
                .iter()
                .find(|f| f.level == 0 && Some(&f.space_room.room_id) == space.as_ref())
                .map_or_else(Vec::new, |f| f.descendants.clone());
            Box::new(new_filter_all(vec![
                Box::new(new_filter_non_left()),
                Box::new(new_filter_identifiers(children)),
            ]))
        }
        Tab::Outside => {
            let in_spaces: Vec<_> = filters
                .iter()
                .flat_map(|f| f.descendants.iter().cloned())
                .collect();
            Box::new(new_filter_all(vec![
                Box::new(new_filter_non_left()),
                Box::new(new_filter_not(Box::new(new_filter_space()))),
                Box::new(new_filter_not(Box::new(new_filter_identifiers(in_spaces)))),
            ]))
        }
    }
}

/// The command loop.
async fn serve(mut actor: Actor) {
    while let Some(command) = actor.commands.recv().await {
        match command {
            Command::OpenTimeline { room } => {
                let _busy = actor.busy.raise();
                actor.open_timeline(room).await;
            }
            Command::SendText { room, body, done } => {
                let _busy = actor.busy.raise();
                let result = actor.send_text(room, body).await;
                if let Err(e) = &result {
                    let reason = match e {
                        SendError::NotOpen => "not_open",
                        SendError::Queue(_) => "queue",
                        SendError::Gone => "gone",
                    };
                    tracing::warn!(name: log_events::ACCOUNT_SEND_FAILED, reason);
                }
                let _answered = done.send(result);
            }
            Command::BrowseTab { tab } => {
                let _sent = actor.tabs.send(tab);
            }
            Command::Shutdown => break,
        }
    }
    actor.sync.stop().await;
    for task in &actor.tasks {
        task.abort();
    }
    let _sent = actor
        .events
        .send(AccountEvent::State(AccountState::Stopped));
}

impl Actor {
    /// Opens a room's live timeline once and streams its rows; a second
    /// open sends the current rows again as a reset.
    async fn open_timeline(&mut self, room: RoomKey) {
        if let Some(timeline) = self.timelines.get(&room) {
            let items = timeline.items().await;
            let values = items.iter().map(|i| rows::row(&self.keys, i)).collect();
            let _sent = self.events.send(AccountEvent::Timeline {
                room,
                diffs: vec![VectorDiff::Reset { values }],
            });
            return;
        }
        let Some(room_id) = self.keys.room_id(room) else {
            return;
        };
        let Some(sdk_room) = self.client.get_room(&room_id) else {
            return;
        };
        // Every option explicit (skill gotcha 10): live focus with threaded
        // replies inline, as threads are off; no receipt tracking, so
        // opening a room sends nothing.
        let Ok(timeline) = TimelineBuilder::new(&sdk_room)
            .with_focus(TimelineFocus::Live {
                hide_threaded_events: false,
            })
            .track_read_marker_and_receipts(TimelineReadReceiptTracking::Disabled)
            .build()
            .await
        else {
            return;
        };
        let timeline = Arc::new(timeline);
        let (items, stream) = timeline.subscribe().await;
        let values: eyeball_im::Vector<TimelineRow> =
            items.iter().map(|i| rows::row(&self.keys, i)).collect();
        tracing::info!(name: log_events::ACCOUNT_TIMELINE_OPENED, rows = values.len());
        let _sent = self.events.send(AccountEvent::Timeline {
            room,
            diffs: vec![VectorDiff::Reset { values }],
        });
        let keys = self.keys.clone();
        let events = self.events.clone();
        self.tasks.push(tokio::spawn(
            async move {
                let mut stream = std::pin::pin!(stream);
                while let Some(diffs) = stream.next().await {
                    let diffs = diffs
                        .into_iter()
                        .map(|diff| diff.map(|item| rows::row(&keys, &item)))
                        .collect();
                    if events.send(AccountEvent::Timeline { room, diffs }).is_err() {
                        break;
                    }
                }
            }
            .in_current_span(),
        ));
        // Fill the first screen from the event cache or the server.
        let _filled = timeline.paginate_backwards(30).await;
        self.timelines.insert(room, timeline);
    }

    async fn send_text(&self, room: RoomKey, body: String) -> Result<(), SendError> {
        let timeline = self.timelines.get(&room).ok_or(SendError::NotOpen)?;
        timeline
            .send(RoomMessageEventContent::text_plain(body).into())
            .await
            .map(|_handle| ())
            .map_err(|e| SendError::Queue(Box::new(e)))
    }
}

/// What a [`Command::SendText`] is answered with.
pub type SendOutcome = Result<(), SendError>;

/// The channel a [`Command::SendText`] is answered on, so a caller needs no
/// tokio of its own to make one.
pub fn send_reply() -> (oneshot::Sender<SendOutcome>, oneshot::Receiver<SendOutcome>) {
    oneshot::channel()
}
