// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pinned events in the account actor: pinning and unpinning a row, and a
//! room's pinned-events list
//! ([features-and-mscs.md, Pinned events](../../../docs/features-and-mscs.md#pinned-events)).
//!
//! The UI sends [`PinCommand`]s inside `Command::Pins` and drains
//! [`PinEvent`]s from `AccountEvent::Pins`. It names a room by its
//! [`RoomKey`] and an event by its row's [`RowKey`]; the event IDs, the
//! `m.room.pinned_events` content and the senders never leave the actor.
//!
//! This file is SDK glue and conversion (D18). Pinning and unpinning read
//! the room's pinned list from the homeserver (`Room::load_pinned_events`)
//! and send the new `m.room.pinned_events` state event when it changed;
//! the room's info is not read, since its list may be older than the
//! homeserver's. The list a pin or an unpin sends is the core's `pin_edit`
//! (PN-1 to PN-3), over the list's entries and the event numbered for the
//! call; an unpin takes out every entry of the event (D380). Whether the user may send that
//! state event is the core's GT-6, asked through the pins module's room
//! predicate before the UI offers the actions; the homeserver checks it
//! again. The list is a
//! matrix-sdk-ui timeline with `TimelineFocus::PinnedEvents`, which loads
//! the pinned events and follows the state event.

use std::collections::HashMap;
use std::sync::Arc;

use eyeball_im::{Vector, VectorDiff};
use futures_util::StreamExt as _;
use kyubi_core::key_pool::{Provenance, RowAction, needs_confirmation};
use kyubi_core::pins::{PinEdit, pin_edit};
use matrix_sdk::ruma::OwnedEventId;
use matrix_sdk::ruma::events::StateEventType;
use matrix_sdk::ruma::events::room::pinned_events::RoomPinnedEventsEventContent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::{Client, Room};
use matrix_sdk_ui::timeline::{
    Timeline, TimelineBuilder, TimelineFocus, TimelineItem, TimelineReadReceiptTracking,
};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};
use tokio::task::{JoinHandle, JoinSet};
use tracing::Instrument as _;

use super::actor::{AccountEvent, Busy, BusyGuard};
use super::moderation::{Stop, newest, stopper};
use super::read_only::ReadOnly;
use super::rows::{self, Keys, RoomKey, RowKey, TimelineRow};
use super::state_writes::{Seals, StateError, encrypts_state, not_sent, send_state};
use super::steer::Turns;
use crate::fault::{self, Cause, Fault};
use crate::key_pool::Seat;
use crate::log_events;
use crate::storage::AcctId;

/// The row keys of a pinned-events timeline are made in a key space of
/// their own: matrix-sdk-ui numbers each timeline's items from 0, so the
/// list's items would otherwise share keys with its room's live timeline.
/// Thread timelines use `1 << 40` and up; the list's generations start
/// here and count the lists opened.
const PIN_ROW_SPACE: u64 = 1 << 41;

/// A pins command from the UI.
pub enum PinCommand {
    /// Pin rows of an open timeline of the room, its own or a thread's: the
    /// list read from the
    /// homeserver, with the events added in one change.
    Pin {
        /// The room; the timeline must be open.
        room: RoomKey,
        /// The rows, in the order they are added.
        rows: Vec<RowKey>,
        /// Whether the user confirmed pinning a row the key pool decrypted
        /// (D56). A pin that needs the confirmation is refused without it:
        /// the core's `needs_confirmation` (KS-24).
        confirmed: bool,
        /// Answered when the state event is sent, or refused.
        done: oneshot::Sender<PinOutcome>,
    },
    /// Unpin rows, the list read from the homeserver without them in one
    /// change: rows of a timeline of the room, as for [`PinCommand::Pin`],
    /// or entries of its open pinned-events list.
    Unpin {
        /// The room.
        room: RoomKey,
        /// The rows or list entries.
        rows: Vec<RowKey>,
        /// Whether the user confirmed unpinning a row the key pool
        /// decrypted, as for [`PinCommand::Pin`].
        confirmed: bool,
        /// Answered when the state event is sent, or refused.
        done: oneshot::Sender<PinOutcome>,
    },
    /// Open the room's pinned-events list and send it as
    /// [`PinEvent::List`] whenever it changes.
    OpenList {
        /// The room.
        room: RoomKey,
    },
    /// Close the room's pinned-events list.
    CloseList {
        /// The room.
        room: RoomKey,
    },
    /// The row of the room's open live timeline that shows the event an
    /// entry of its open pinned-events list names, so the panel can select
    /// it: `None` when the live timeline has not loaded it.
    Locate {
        /// The room.
        room: RoomKey,
        /// The list's entry.
        entry: RowKey,
        /// Answered with the live row, if loaded.
        done: oneshot::Sender<Option<RowKey>>,
    },
}

impl PinCommand {
    /// The room and the first of the rows it is about, if any: all stand in
    /// one timeline.
    pub(crate) fn row(&self) -> Option<(RoomKey, RowKey)> {
        match self {
            Self::Pin { room, rows, .. } | Self::Unpin { room, rows, .. } => {
                Some((*room, *rows.first()?))
            }
            _ => None,
        }
    }
}

impl std::fmt::Debug for PinCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (name, room) = match self {
            Self::Pin { room, .. } => ("Pin", room),
            Self::Unpin { room, .. } => ("Unpin", room),
            Self::OpenList { room } => ("OpenList", room),
            Self::CloseList { room } => ("CloseList", room),
            Self::Locate { room, .. } => ("Locate", room),
        };
        f.debug_struct(name)
            .field("room", room)
            .finish_non_exhaustive()
    }
}

/// What a pin or unpin did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinChange {
    /// The pinned list changed: the state event was sent.
    Changed,
    /// Nothing to change: the event was pinned already, or was not pinned.
    Unchanged,
}

/// Why a pin or unpin was refused. The messages name no identifier.
#[derive(Debug, thiserror::Error)]
pub enum PinError {
    /// The room's timeline, or its pinned-events list, is not open.
    #[error("the room's timeline is not open")]
    NotOpen,
    /// The row is not in the timeline or the list, or is not an event.
    #[error("the row is not in the timeline")]
    NoSuchRow,
    /// The row is a local echo that has no event ID yet.
    #[error("the message is not sent yet")]
    NotSent,
    /// The row was decrypted with another account's keys (D46), and the
    /// user has not confirmed the change: pinning or unpinning such a row
    /// asks first (D56; the core's `needs_confirmation`, KS-24).
    #[error("that row was decrypted with another account's keys; confirm first")]
    NeedsConfirmation,
    /// The homeserver refused, or the request failed.
    #[error("the homeserver refused the change")]
    Request(#[source] Box<matrix_sdk::Error>),
    /// The room's pinned list, or whether it is encrypted, could not be read:
    /// nothing was sent.
    #[error("the room's pinned list can't be read")]
    Unreadable,
    /// The list would have to be encrypted and could not be: nothing was
    /// sent (D1092).
    #[error("the pinned list could not be encrypted, so it was not sent")]
    NotEncrypted,
    /// The core's answer named an entry the call did not number, which
    /// PN-2 rules out: nothing was sent.
    #[error("the pinned list could not be built")]
    Unnumbered,
    /// The room, or the account, is read-only (D350), or whether it is could
    /// not be read; nothing was sent.
    #[error(transparent)]
    HeldBack(#[from] super::read_only::HeldBack),
}

impl PinError {
    /// The written-out reason, for logs and snapshots.
    pub fn name(&self) -> &'static str {
        match self {
            Self::NotOpen => "not_open",
            Self::NoSuchRow => "no_such_row",
            Self::NotSent => "not_sent",
            Self::NeedsConfirmation => "needs_confirmation",
            Self::Request(_) => "request",
            Self::Unreadable => "unreadable",
            Self::NotEncrypted => "not_encrypted",
            Self::Unnumbered => "unnumbered",
            Self::HeldBack(why) => why.name(),
        }
    }
}

/// What a pin or unpin answers.
pub type PinOutcome = Result<PinChange, PinError>;

/// A channel for a pin or unpin's answer.
pub fn pin_reply() -> (oneshot::Sender<PinOutcome>, oneshot::Receiver<PinOutcome>) {
    oneshot::channel()
}

/// What the actor tells the UI about pins.
#[derive(Debug)]
pub enum PinEvent {
    /// The room's pinned-events list, in the order the SDK gives it, as
    /// rows: event rows only. Sent when the list opens and when it changes.
    List {
        /// The room.
        room: RoomKey,
        /// The pinned events.
        rows: Vec<TimelineRow>,
    },
}

/// An open pinned-events list.
struct OpenList {
    timeline: Arc<Timeline>,
    generation: u64,
    forward: JoinHandle<()>,
}

/// The account's pins: its open pinned-events lists.
pub struct Pins {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    turns: Turns,
    /// Who says whether a list that leaves encrypted is held back.
    gate: ReadOnly,
    lists: HashMap<RoomKey, OpenList>,
    opened: u64,
    /// The changes under way.
    changes: JoinSet<()>,
}

impl Pins {
    /// No list open.
    pub fn new(client: Client, keys: Keys, events: mpsc::UnboundedSender<AccountEvent>) -> Self {
        // Without the account's identities: `at` brings the gate that has them.
        let gate = ReadOnly::new(client.clone(), keys.clone(), AcctId::new_random(), None);
        Self {
            client,
            keys,
            events,
            turns: Turns::default(),
            gate,
            lists: HashMap::new(),
            opened: 0,
            changes: JoinSet::new(),
        }
    }

    /// Takes its turns among the account's other changes of rooms, and asks
    /// the account's gate.
    pub(super) fn at(mut self, turns: &Turns, gate: &ReadOnly) -> Self {
        self.turns = turns.clone();
        self.gate = gate.clone();
        self
    }

    /// Carries out a command for an account outside a key pool, where every
    /// row is the account's own. `live` gives a room's open live timeline
    /// and the generation its row keys were made with.
    pub async fn command(
        &mut self,
        command: PinCommand,
        live: impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
    ) {
        let busy = Busy::default().raise();
        self.command_in(command, live, None, busy).await;
    }

    /// Carries out a command. `live` gives a room's open live timeline and
    /// the generation its row keys were made with; `seat` is the account's
    /// seat in the key pool, which says whose keys decrypted a row.
    pub(crate) async fn command_in(
        &mut self,
        command: PinCommand,
        live: impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
        seat: Option<&Seat>,
        busy: BusyGuard,
    ) {
        match command {
            PinCommand::Pin {
                room,
                rows,
                confirmed,
                done,
            } => {
                let of = (room, &*rows, true);
                let change = self.change(of, confirmed, &live, seat).await;
                self.carry_out(change, true, done, busy);
            }
            PinCommand::Unpin {
                room,
                rows,
                confirmed,
                done,
            } => {
                let of = (room, &*rows, false);
                let change = self.change(of, confirmed, &live, seat).await;
                self.carry_out(change, false, done, busy);
            }
            PinCommand::OpenList { room } => self.open(room).await,
            PinCommand::CloseList { room } => {
                if let Some(open) = self.lists.remove(&room) {
                    open.forward.abort();
                }
            }
            PinCommand::Locate { room, entry, done } => {
                let found = self.locate(room, entry, &live).await;
                let _answered = done.send(found);
            }
        }
    }

    /// The live row showing the event of list entry `entry`, if the room's
    /// live timeline has loaded it.
    async fn locate(
        &self,
        room: RoomKey,
        entry: RowKey,
        live: &impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
    ) -> Option<RowKey> {
        let list = self.lists.get(&room)?;
        let event = find(&self.keys, room, list.generation, &list.timeline, entry).await?;
        let id = event.event_id()?.to_owned();
        let (timeline, generation) = live(room)?;
        timeline
            .items()
            .await
            .iter()
            .find(|i| {
                i.as_event()
                    .and_then(|e| e.event_id())
                    .is_some_and(|e| *e == *id)
            })
            .map(|i| self.keys.row(room, generation, i))
    }

    /// The event an entry of the room's open pinned-events list names, for
    /// an event-focused timeline (D68); `None` when the list is not open or
    /// has no such entry, or the entry is not sent.
    pub(crate) async fn event_of_entry(
        &self,
        room: RoomKey,
        entry: RowKey,
    ) -> Option<OwnedEventId> {
        let list = self.lists.get(&room)?;
        let event = find(&self.keys, room, list.generation, &list.timeline, entry).await?;
        event.event_id().map(ToOwned::to_owned)
    }

    /// Ends every list's task.
    pub fn stop(&mut self) {
        for (_, open) in self.lists.drain() {
            open.forward.abort();
        }
        self.changes.abort_all();
    }

    /// The event a row names: a row of the room's live timeline, else an
    /// entry of its pinned-events list. Whether `action` on a live row the
    /// key pool decrypted asks the user first is the core's
    /// `needs_confirmation` (KS-24, D56); one that does is refused unless
    /// `confirmed`.
    async fn event_of(
        &self,
        room: RoomKey,
        row: RowKey,
        action: RowAction,
        confirmed: bool,
        live: &impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
        seat: Option<&Seat>,
    ) -> Result<OwnedEventId, PinError> {
        let main = live(room);
        let list = self
            .lists
            .get(&room)
            .map(|l| (Arc::clone(&l.timeline), l.generation));
        if main.is_none() && list.is_none() {
            return Err(PinError::NotOpen);
        }
        if let Some((timeline, generation)) = main
            && let Some(event) = find(&self.keys, room, generation, &timeline, row).await
        {
            let undecryptable = event.content().is_unable_to_decrypt();
            let id = event.event_id().ok_or(PinError::NotSent)?.to_owned();
            // Outside a key pool every row is the account's own.
            let provenance = seat.map_or(Provenance::Own, |s| s.provenance(&id, undecryptable));
            if needs_confirmation(action, provenance) && !confirmed {
                return Err(PinError::NeedsConfirmation);
            }
            return Ok(id);
        }
        if let Some((timeline, generation)) = list
            && let Some(event) = find(&self.keys, room, generation, &timeline, row).await
        {
            return Ok(event.event_id().ok_or(PinError::NotSent)?.to_owned());
        }
        Err(PinError::NoSuchRow)
    }

    /// What pinning or unpinning rows asks of the room.
    async fn change(
        &self,
        (room, rows, pin): (RoomKey, &[RowKey], bool),
        confirmed: bool,
        live: &impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
        seat: Option<&Seat>,
    ) -> Result<Change, PinError> {
        let (action, edit) = if pin {
            (RowAction::Pin, PinEdit::Pin)
        } else {
            (RowAction::Unpin, PinEdit::Unpin)
        };
        // One that cannot be changed leaves the list as it is.
        let mut events = Vec::with_capacity(rows.len());
        for row in rows {
            let event = self.event_of(room, *row, action, confirmed, live, seat);
            events.push(event.await?);
        }
        let room = self
            .keys
            .room_id(room)
            .and_then(|id| self.client.get_room(&id))
            .ok_or(PinError::NotOpen)?;
        Ok(Change {
            room,
            events,
            edit,
            keys: self.keys.clone(),
            turns: self.turns.clone(),
            gate: self.gate.clone(),
        })
    }

    /// Carries out `change` beside the actor's other work: the account's turn
    /// may be a while in coming.
    fn carry_out(
        &mut self,
        change: Result<Change, PinError>,
        pin: bool,
        done: oneshot::Sender<PinOutcome>,
        busy: BusyGuard,
    ) {
        while self.changes.try_join_next().is_some() {}
        let work = async move {
            let result = match change {
                Ok(change) => change.make().await,
                Err(error) => Err(error),
            };
            let _answered = done.send(logged(pin, result));
            drop(busy);
        };
        self.changes.spawn(work.in_current_span());
    }

    async fn open(&mut self, room: RoomKey) {
        if let Some(open) = self.lists.remove(&room) {
            open.forward.abort();
        }
        let Some(sdk_room) = self
            .keys
            .room_id(room)
            .and_then(|id| self.client.get_room(&id))
        else {
            return;
        };
        // Every option explicit (skill gotcha 10): no receipt tracking, so
        // opening the list sends nothing.
        let built = TimelineBuilder::new(&sdk_room)
            .with_focus(TimelineFocus::PinnedEvents)
            .track_read_marker_and_receipts(TimelineReadReceiptTracking::Disabled)
            .build()
            .await;
        let timeline = match built {
            Ok(timeline) => timeline,
            Err(error) => {
                fault::failed_in("pins_open", room.0, Fault::of(&error));
                return;
            }
        };
        self.opened += 1;
        let generation = PIN_ROW_SPACE + self.opened;
        let timeline = Arc::new(timeline);
        let (items, stream) = timeline.subscribe().await;
        let forward = ForwardList {
            room,
            generation,
            keys: self.keys.clone(),
            events: self.events.clone(),
        };
        let task = tokio::spawn(forward.run(items, stream).in_current_span());
        self.lists.insert(
            room,
            OpenList {
                timeline,
                generation,
                forward: task,
            },
        );
    }
}

/// A reply channel for [`PinCommand::Locate`], so a caller needs no tokio
/// of its own to make one.
pub fn locate_reply() -> (
    oneshot::Sender<Option<RowKey>>,
    oneshot::Receiver<Option<RowKey>>,
) {
    oneshot::channel()
}

/// The list a pin or an unpin of `events` sends, as the core's `pin_edit`
/// decides it for one after the other (PN-1 to PN-3), or `None` when nothing
/// is sent. `pinned` is the list read
/// from the homeserver. Its entries and the events are numbered for the one
/// call, two of them the same number exactly when they are the same event
/// ID, and the answer's numbers are turned back into their event IDs in
/// the answer's order. The answer holds only numbers given here (PN-2, PN-3); a
/// number that names no event ID is refused with
/// [`PinError::Unnumbered`] and sends nothing.
fn edited_list(
    pinned: &[OwnedEventId],
    events: &[OwnedEventId],
    edit: PinEdit,
) -> Result<Option<Vec<OwnedEventId>>, PinError> {
    // `ids[n]` is the event ID numbered `n`.
    let mut ids: Vec<OwnedEventId> = Vec::new();
    let mut numbers: HashMap<OwnedEventId, u64> = HashMap::new();
    let mut number = |id: &OwnedEventId| -> u64 {
        if let Some(n) = numbers.get(id) {
            return *n;
        }
        let n = u64::try_from(ids.len()).unwrap_or(u64::MAX);
        numbers.insert(id.clone(), n);
        ids.push(id.clone());
        n
    };
    let listed: Vec<u64> = pinned.iter().map(&mut number).collect();
    let events: Vec<u64> = events.iter().map(&mut number).collect();
    let mut sent: Option<Vec<u64>> = None;
    for event in events {
        if let Some(next) = pin_edit(sent.as_ref().unwrap_or(&listed), event, edit) {
            sent = Some(next);
        }
    }
    let Some(sent) = sent else {
        return Ok(None);
    };
    sent.iter()
        .map(|n| usize::try_from(*n).ok().and_then(|n| ids.get(n)).cloned())
        .collect::<Option<Vec<_>>>()
        .map(Some)
        .ok_or(PinError::Unnumbered)
}

/// The event item of `timeline` whose row key is `row`.
async fn find(
    keys: &Keys,
    room: RoomKey,
    generation: u64,
    timeline: &Timeline,
    row: RowKey,
) -> Option<matrix_sdk_ui::timeline::EventTimelineItem> {
    timeline
        .items()
        .await
        .iter()
        .find(|i| keys.row(room, generation, i) == row)
        .and_then(|i| i.as_event().cloned())
}

/// A change of a room's pinned list.
struct Change {
    room: Room,
    /// Those that are pinned or unpinned, all in one change.
    events: Vec<OwnedEventId>,
    edit: PinEdit,
    keys: Keys,
    turns: Turns,
    gate: ReadOnly,
}

impl Change {
    /// Reads the list and writes the new one, in one turn of the account's:
    /// whatever else sends the room's state again would undo it otherwise.
    async fn make(self) -> PinOutcome {
        // Nobody can pause it or call it off.
        let (_never, stop) = stopper();
        let mut stop = stop.at(&self.turns);
        let _kept = stop.keep().await.map_err(|_stopped| PinError::Unreadable)?;
        // The list is read from the homeserver before every change, never
        // from the room's info: a list the store kept from an earlier
        // session, or one sync has not brought up to date, would overwrite
        // a newer one. A room with no list (`404`) has an empty one; a
        // failed read changes nothing.
        let (pinned, on) = self.held(&mut stop).await?;
        let Some(pinned) = edited_list(&pinned, &self.events, self.edit)? else {
            return Ok(PinChange::Unchanged);
        };
        let content = Raw::new(&RoomPinnedEventsEventContent::new(pinned))
            .map_err(|e| PinError::Request(Box::new(e.into())))?;
        let kind = StateEventType::RoomPinnedEvents;
        let content = content.cast_unchecked();
        let gate = &self.gate;
        send_state(&self.room, (&kind, ""), content, Seals { on, gate }, None)
            .await
            .map_err(|e| match e {
                StateError::HeldBack(why) => PinError::HeldBack(why),
                StateError::Sdk(e) if not_sent(&e) => PinError::NotEncrypted,
                StateError::Sdk(e) => PinError::Request(Box::new(e)),
            })?;
        Ok(PinChange::Changed)
    }

    /// The pinned list as the homeserver has it, and whether the room's state
    /// is encrypted.
    async fn held(&self, stop: &mut Stop) -> Result<(Vec<OwnedEventId>, bool), PinError> {
        let room = &self.room;
        let on = encrypts_state(&self.keys, room, stop).await;
        let on = on.map_err(|_unread| PinError::Unreadable)?;
        if !on {
            let pinned = room.load_pinned_events().await;
            let pinned = pinned.map_err(|e| PinError::Request(Box::new(e)))?;
            return Ok((pinned.unwrap_or_default(), on));
        }
        let kind = StateEventType::RoomPinnedEvents;
        let held = newest(room, on, kind, "", stop).await;
        let content = held.map_err(|_unread| PinError::Unreadable)?;
        // A deleted list has nothing in it.
        let Some(content) = content.filter(|content| !content.is_empty()) else {
            return Ok((Vec::new(), on));
        };
        let read: Result<RoomPinnedEventsEventContent, _> =
            serde_json::from_value(Value::Object(content));
        read.map(|content| (content.pinned, on))
            .map_err(|_unread| PinError::Unreadable)
    }
}

/// Logs a pin or unpin's answer, without what it named.
fn logged(pin: bool, result: PinOutcome) -> PinOutcome {
    match &result {
        Ok(change) => tracing::info!(
            name: log_events::ACCOUNT_PIN_CHANGED,
            pin,
            changed = *change == PinChange::Changed,
        ),
        Err(e) => {
            let Cause { why, status, code } = fault::cause(e);
            tracing::warn!(
                name: log_events::ACCOUNT_PIN_FAILED,
                pin,
                reason = e.name(),
                why,
                status,
                code
            );
        }
    }
    result
}

/// The one writer of a pinned-events list: it keeps a mirror of the
/// timeline's items and sends the event rows whenever they change. The
/// list is short (the pinned events of one room), so it is sent whole.
struct ForwardList {
    room: RoomKey,
    generation: u64,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
}

impl ForwardList {
    fn send(&self, mirror: &Vector<Arc<TimelineItem>>) -> bool {
        let rows: Vec<TimelineRow> = mirror
            .iter()
            .filter(|i| i.as_event().is_some())
            .map(|i| rows::row(&self.keys, self.room, self.generation, i, None))
            .collect();
        tracing::debug!(name: log_events::ACCOUNT_PINS_LISTED, rows = rows.len());
        self.events
            .send(AccountEvent::Pins(PinEvent::List {
                room: self.room,
                rows,
            }))
            .is_ok()
    }

    async fn run(
        self,
        items: Vector<Arc<TimelineItem>>,
        mut stream: impl futures_util::Stream<Item = Vec<VectorDiff<Arc<TimelineItem>>>> + Unpin,
    ) {
        let mut mirror = items;
        if !self.send(&mirror) {
            return;
        }
        while let Some(diffs) = stream.next().await {
            for diff in diffs {
                diff.apply(&mut mirror);
            }
            if !self.send(&mirror) {
                return;
            }
        }
    }
}
