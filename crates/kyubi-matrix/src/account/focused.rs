// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Event-focused timelines in the account actor: an event the room's live
//! timeline has not loaded, opened with its context in a panel of its own
//! ([D68](../../../docs/architecture.md#decision-records)).
//!
//! The UI sends [`FocusCommand`]s inside `Command::Focus` and drains
//! [`FocusEvent`]s from `AccountEvent::Focused`. It names the event by
//! what it holds, never by an event ID: an entry of the room's open
//! pinned-events list, or a thread, whose root is the event
//! ([`FocusTarget`]); the actor resolves it. A focused timeline is
//! numbered by the UI (`focus`), which the window interns as it interns a
//! thread's context.
//!
//! This file is SDK glue and conversion (D18). The timeline is
//! matrix-sdk-ui's with `TimelineFocus::Event`, which asks the account's
//! own homeserver for the event and its context (`/context`, egress row 1)
//! and follows nothing live; receipt tracking is off, so opening it sends
//! nothing. Its rows, one for each of the timeline's items, are sent whole
//! when it opens and as diffs after that, in a row-key space of their own;
//! older rows are loaded on the UI's request, which the core's
//! `PageWatch` makes (TL-11 to TL-13). Each row carries what the key pool
//! holds for its event, read from the account's seat (D46), as the room's
//! live timeline does, and the pool's asker hears of every row the
//! account cannot decrypt.

use std::collections::HashMap;
use std::sync::Arc;

use eyeball_im::{Vector, VectorDiff};
use futures_util::StreamExt as _;
use matrix_sdk::ruma::{OwnedEventId, OwnedRoomId};
use matrix_sdk::{Client, Room};
use matrix_sdk_ui::timeline::{
    Timeline, TimelineBuilder, TimelineEventFocusThreadMode, TimelineFocus, TimelineItem,
    TimelineReadReceiptTracking,
};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::{JoinHandle, JoinSet};
use tracing::Instrument as _;

use super::actor::{AccountEvent, BusyGuard, PAGE, PageAnswer};
use super::encrypted_state::TurnsOn;
use super::everyone::MentionMarks;
use super::history::Loads;
use super::rows::{self, Keys, RoomKey, RowKey, TimelineRow};
use super::sealed_changes::{NewKeys, SealedChanges};
use super::threads::ThreadKey;
use super::waits::WaitsFor;
use crate::fault::{self, Cause};
use crate::key_pool::{self, Seat};
use crate::log_events;

/// The row keys of an event-focused timeline are made in a key space of
/// their own, above the pinned-events lists' (`1 << 41`) and the thread
/// timelines' (`1 << 40`): matrix-sdk-ui numbers each timeline's items
/// from 0. The generations count the timelines opened.
const FOCUS_ROW_SPACE: u64 = 1 << 42;

/// How many events of context the homeserver is asked for around the
/// focused event (`num_context_events`, split before and after it).
pub const CONTEXT_EVENTS: u16 = 20;

/// The event a focused timeline is opened on, as the UI holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FocusTarget {
    /// An entry of the room's open pinned-events list.
    Pinned(RowKey),
    /// A thread: its root.
    Thread(ThreadKey),
    /// The event a Matrix link named, which the room's live timeline had
    /// not loaded: the number the link's answer gave
    /// (`super::links::LinkedEvent::NotLoaded`).
    Link(u64),
}

/// A focus command from the UI.
#[derive(Debug)]
pub enum FocusCommand {
    /// Open an event-focused timeline on `target` of `room` and send its
    /// rows as [`FocusEvent::Rows`]; a target the actor cannot resolve, or
    /// a timeline the SDK cannot build, is answered with
    /// [`FocusEvent::Failed`].
    Open {
        /// The room.
        room: RoomKey,
        /// The event.
        target: FocusTarget,
        /// The timeline's number, which the UI chose.
        focus: u64,
    },
    /// Close a focused timeline.
    Close {
        /// The timeline's number.
        focus: u64,
    },
    /// Load older rows of an open focused timeline: [`PAGE`] events back
    /// (`Timeline::paginate_backwards`), on a task of its own, as
    /// `Command::Paginate` loads them for a room's live timeline. The rows
    /// arrive as [`FocusEvent::Timeline`] diffs; the answer says how the
    /// request ended, a timeline that is not open included.
    Paginate {
        /// The timeline's number.
        focus: u64,
        /// Answered when the page is loaded or the request failed.
        done: oneshot::Sender<PageAnswer>,
    },
}

/// What the actor tells the UI about focused timelines.
#[derive(Debug)]
pub enum FocusEvent {
    /// A focused timeline's rows, oldest first, one for each of its items,
    /// and the row of the event it is focused on once loaded. Sent when it
    /// opens; the changes after it come as [`FocusEvent::Timeline`].
    Rows {
        /// The timeline's number.
        focus: u64,
        /// Its rows.
        rows: Vec<TimelineRow>,
        /// The focused event's row.
        target: Option<RowKey>,
    },
    /// The focused timeline could not be opened: the target is unknown, or
    /// the homeserver did not give the event.
    Failed {
        /// The timeline's number.
        focus: u64,
    },
    /// A focused timeline's rows changed since its [`FocusEvent::Rows`]:
    /// the diffs, in order, as `AccountEvent::Timeline` carries a room's.
    Timeline {
        /// The timeline's number.
        focus: u64,
        /// The changes, in order.
        diffs: Vec<VectorDiff<TimelineRow>>,
        /// The focused event's row after them, read again for each batch:
        /// the SDK may clear and refill the rows under new keys.
        target: Option<RowKey>,
    },
}

/// An open focused timeline.
struct Open {
    room: RoomKey,
    timeline: Arc<Timeline>,
    /// What its rows' keys are made with.
    generation: u64,
    forward: JoinHandle<()>,
}

/// The account's event-focused timelines.
pub struct Focused {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    /// The account's seat in the key pool (D46).
    seat: Option<Seat>,
    /// Noted in when the user loads messages here.
    loads: Loads,
    open: HashMap<u64, Open>,
    opened: u64,
    /// The pages being loaded.
    pages: JoinSet<()>,
}

impl Focused {
    /// None open.
    pub fn new(client: Client, keys: Keys, events: mpsc::UnboundedSender<AccountEvent>) -> Self {
        Self {
            client,
            keys,
            events,
            seat: None,
            loads: Loads::default(),
            open: HashMap::new(),
            opened: 0,
            pages: JoinSet::new(),
        }
    }

    /// Marks the focused timelines' rows from the account's seat in the
    /// key pool (D46), and tells the pool's asker of their undecryptable
    /// rows.
    pub(crate) fn with_seat(mut self, seat: Option<Seat>) -> Self {
        self.seat = seat;
        self
    }

    /// Notes in `loads` when the user loads messages here.
    #[must_use]
    pub(super) fn with_loads(mut self, loads: Loads) -> Self {
        self.loads = loads;
        self
    }

    /// Opens a focused timeline numbered `focus` on `event` of `room`, the
    /// event the actor resolved the UI's target to; `None` answers
    /// [`FocusEvent::Failed`]. A second open of the same number replaces
    /// the first.
    pub async fn open(&mut self, room: RoomKey, focus: u64, event: Option<OwnedEventId>) {
        self.close(focus);
        let room_id = self.keys.room_id(room);
        let sdk_room = room_id.as_ref().and_then(|id| self.client.get_room(id));
        let (Some(room_id), Some(sdk_room), Some(target)) = (room_id, sdk_room, event) else {
            self.failed(focus, "target", Cause::default());
            return;
        };
        // Every option explicit (skill gotcha 10): no receipt tracking, so
        // opening it sends nothing; thread replies are shown, not hidden,
        // so the event is found whether or not it is in a thread.
        let _load = self.loads.begin(WaitsFor::Messages, room);
        let built = TimelineBuilder::new(&sdk_room)
            .with_focus(TimelineFocus::Event {
                target: target.clone(),
                num_context_events: CONTEXT_EVENTS,
                thread_mode: TimelineEventFocusThreadMode::Automatic {
                    hide_threaded_events: false,
                },
            })
            .track_read_marker_and_receipts(TimelineReadReceiptTracking::Disabled)
            .build()
            .await;
        let timeline = match built {
            Ok(timeline) => timeline,
            Err(error) => {
                self.failed(focus, "build", fault::cause(&error));
                return;
            }
        };
        self.opened += 1;
        let generation = FOCUS_ROW_SPACE + self.opened;
        let timeline = Arc::new(timeline);
        let (items, stream) = timeline.subscribe().await;
        let forward = Forward {
            room,
            room_id,
            focus,
            generation,
            target,
            keys: self.keys.clone(),
            seat: self.seat.clone(),
            sdk_room,
            mention_marks: MentionMarks::default(),
            sealed_changes: SealedChanges::new(self.keys.clone()),
            events: self.events.clone(),
        };
        let task = tokio::spawn(forward.run(items, stream).in_current_span());
        tracing::debug!(
            name: log_events::ACCOUNT_FOCUS_OPENED,
            context = u64::from(CONTEXT_EVENTS)
        );
        self.open.insert(
            focus,
            Open {
                room,
                timeline,
                generation,
                forward: task,
            },
        );
    }

    /// Loads one page of older rows of focused timeline `focus` on a task
    /// of its own, and answers how it went: a timeline that is not open,
    /// and a failed request, answer [`PageAnswer::Failed`], logged with why.
    /// `busy` is held until it ends.
    pub fn paginate(&mut self, focus: u64, done: oneshot::Sender<PageAnswer>, busy: BusyGuard) {
        let Some(open) = self.open.get(&focus) else {
            fault::failed_by("focus_paginate", "not_open");
            let _answered = done.send(PageAnswer::Failed);
            return;
        };
        let timeline = Arc::clone(&open.timeline);
        while self.pages.try_join_next().is_some() {}
        let load = self.loads.begin(WaitsFor::Messages, open.room);
        self.pages.spawn(
            async move {
                let _load = load;
                let answer = match timeline.paginate_backwards(PAGE).await {
                    Ok(reached_start) => PageAnswer::Loaded { reached_start },
                    Err(error) => {
                        fault::failed("focus_paginate", &error);
                        PageAnswer::Failed
                    }
                };
                drop(busy);
                let _answered = done.send(answer);
            }
            .in_current_span(),
        );
    }

    /// Focused timeline `focus`, if it is open, and what its rows' keys are
    /// made with.
    pub fn open_timeline(&self, focus: u64) -> Option<(Arc<Timeline>, u64)> {
        let open = self.open.get(&focus)?;
        Some((Arc::clone(&open.timeline), open.generation))
    }

    /// Closes focused timeline `focus`, if it is open.
    pub fn close(&mut self, focus: u64) {
        if let Some(open) = self.open.remove(&focus) {
            open.forward.abort();
        }
    }

    /// Ends every focused timeline's task and every page being loaded.
    pub fn stop(&mut self) {
        self.pages.abort_all();
        for (_, open) in self.open.drain() {
            open.forward.abort();
        }
    }

    fn failed(&self, focus: u64, stage: &'static str, cause: Cause) {
        let Cause { why, status, code } = cause;
        tracing::warn!(name: log_events::ACCOUNT_FOCUS_FAILED, stage, why, status, code);
        let _sent = self
            .events
            .send(AccountEvent::Focused(FocusEvent::Failed { focus }));
    }
}

/// The one writer of a focused timeline's rows: it keeps a mirror of the
/// items and of the rows sent, and sends each batch of changes as diffs.
struct Forward {
    room: RoomKey,
    room_id: OwnedRoomId,
    focus: u64,
    generation: u64,
    target: OwnedEventId,
    keys: Keys,
    /// The account's seat in the key pool (D46).
    seat: Option<Seat>,
    /// The room, to ask the push rules about its messages.
    sdk_room: Room,
    /// Which rows are to everyone in the room (D506).
    mention_marks: MentionMarks,
    /// What the encrypted changes of the room say (D1098).
    sealed_changes: SealedChanges,
    events: mpsc::UnboundedSender<AccountEvent>,
}

impl Forward {
    /// Converts an item with what the key pool holds for it (D46), as the
    /// room timeline's forwarder does.
    fn convert(&self, item: &Arc<TimelineItem>) -> TimelineRow {
        let pool = self
            .seat
            .as_ref()
            .and_then(|seat| seat.entry(item.as_event()?.event_id()?));
        let mut row = rows::row(&self.keys, self.room, self.generation, item, pool);
        self.sealed_changes.attach(item, &mut row);
        self.mention_marks.attach(item, &mut row);
        row
    }

    /// Tells the pool's asker how an event stands in the account's own
    /// client, as the room timeline's forwarder does ([`Seat::report`]):
    /// a row of an event-focused panel is seen as a row of the room's own
    /// timeline is. The asker asks the core which undecryptable events the
    /// pool takes.
    fn report(&self, item: &Arc<TimelineItem>) {
        if let Some(seat) = &self.seat {
            seat.report(&self.room_id, item);
        }
    }

    /// The row of the event the timeline is focused on, once loaded.
    fn target_row(
        &self,
        mirror: &Vector<Arc<TimelineItem>>,
        shown: &Vector<TimelineRow>,
    ) -> Option<RowKey> {
        mirror
            .iter()
            .zip(shown.iter())
            .find(|(item, _)| item.as_event().and_then(|e| e.event_id()) == Some(&*self.target))
            .map(|(_, row)| row.key)
    }

    fn send(&self, event: FocusEvent) -> bool {
        self.events.send(AccountEvent::Focused(event)).is_ok()
    }

    /// Converts every item again and returns a `Set` for each row that
    /// changed: after the key pool's results or a replied-to message did.
    fn reconvert(
        &self,
        mirror: &Vector<Arc<TimelineItem>>,
        shown: &mut Vector<TimelineRow>,
    ) -> Vec<VectorDiff<TimelineRow>> {
        let mut out = Vec::new();
        for (index, item) in mirror.iter().enumerate() {
            let row = self.convert(item);
            if shown.get(index) != Some(&row) {
                shown.set(index, row.clone());
                out.push(VectorDiff::Set { index, value: row });
            }
        }
        out
    }

    /// Converts every item again and sends the rows that changed.
    fn resend(&self, mirror: &Vector<Arc<TimelineItem>>, shown: &mut Vector<TimelineRow>) -> bool {
        let diffs = self.reconvert(mirror, shown);
        diffs.is_empty()
            || self.send(FocusEvent::Timeline {
                focus: self.focus,
                diffs,
                target: self.target_row(mirror, shown),
            })
    }

    async fn run(
        self,
        items: Vector<Arc<TimelineItem>>,
        stream: impl futures_util::Stream<Item = Vec<VectorDiff<Arc<TimelineItem>>>>,
    ) {
        // What the key pool shows for the rows changes when another account
        // of the profile decrypts one (D46).
        // Subscribed before the first item is reported: a request to
        // report again sent after that report and before a later
        // subscription would be lost, and a change to what the pool holds
        // sent after a row is converted would leave it stale.
        let mut pool_changes = self.seat.as_ref().map(Seat::changes);
        let mut reports = self.seat.as_ref().map(Seat::reports);
        // And a change to a message that a row answers (D690).
        let mut quotes = Some(self.keys.quotes().changes());
        // And the keys, before any encrypted change is opened.
        let mut new_keys = NewKeys::of(&self.keys);
        let mut turns_on = TurnsOn::of(&self.keys, &self.room_id);
        let mut mirror = items;
        self.mention_marks
            .learn(&self.sdk_room, mirror.iter())
            .await;
        self.sealed_changes
            .learn(&self.sdk_room, mirror.iter())
            .await;
        let mut shown: Vector<TimelineRow> = mirror.iter().map(|i| self.convert(i)).collect();
        for item in &mirror {
            self.report(item);
        }
        let target = self.target_row(&mirror, &shown);
        if !self.send(FocusEvent::Rows {
            focus: self.focus,
            rows: shown.iter().cloned().collect(),
            target,
        }) {
            return;
        }
        let mut stream = std::pin::pin!(stream);
        loop {
            tokio::select! {
                diffs = stream.next() => {
                    let Some(diffs) = diffs else { break };
                    let items =
                        || diffs.iter().flat_map(|diff| super::actor::diff_values(diff));
                    self.mention_marks.learn(&self.sdk_room, items()).await;
                    self.sealed_changes.learn(&self.sdk_room, items()).await;
                    let mut out = Vec::with_capacity(diffs.len());
                    for diff in diffs {
                        for item in super::actor::diff_values(&diff) {
                            self.report(item);
                        }
                        let rows = diff.clone().map(|item| self.convert(&item));
                        diff.apply(&mut mirror);
                        rows.clone().apply(&mut shown);
                        out.push(rows);
                    }
                    let target = self.target_row(&mirror, &shown);
                    let event = FocusEvent::Timeline { focus: self.focus, diffs: out, target };
                    if !self.send(event) {
                        break;
                    }
                }
                change = super::actor::next_change(&mut pool_changes) => {
                    match change {
                        Ok(room) if room != self.room_id => continue,
                        Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                        Err(broadcast::error::RecvError::Closed) => {
                            pool_changes = None;
                            continue;
                        }
                    }
                    if !self.resend(&mirror, &mut shown) {
                        break;
                    }
                }
                () = turns_on.came(&self.room_id) => {
                    if !self.resend(&mirror, &mut shown) {
                        break;
                    }
                }
                () = new_keys.came(&self.room_id) => {
                    if self.sealed_changes.learn_again(&self.sdk_room, mirror.iter()).await
                        && !self.resend(&mirror, &mut shown)
                    {
                        break;
                    }
                }
                changed = super::actor::quoted_in(&mut quotes, &self.room_id) => {
                    if changed && !self.resend(&mirror, &mut shown) {
                        break;
                    }
                }
                again = key_pool::report_again(&mut reports) => {
                    // The account's own client may be read again (KS-45):
                    // every item is reported afresh.
                    if again {
                        for item in &mirror {
                            self.report(item);
                        }
                    }
                }
            }
        }
    }
}
