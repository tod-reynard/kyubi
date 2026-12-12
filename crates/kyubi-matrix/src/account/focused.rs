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
//! nothing. Its rows are sent whole, as the pinned-events list's are, in a
//! row-key space of their own. The key pool is not asked: a row the
//! account cannot decrypt shows as undecryptable here (TODO.md).

use std::collections::HashMap;
use std::sync::Arc;

use eyeball_im::{Vector, VectorDiff};
use futures_util::StreamExt as _;
use matrix_sdk::Client;
use matrix_sdk::ruma::OwnedEventId;
use matrix_sdk_ui::timeline::{
    TimelineBuilder, TimelineEventFocusThreadMode, TimelineFocus, TimelineItem,
    TimelineReadReceiptTracking,
};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::Instrument as _;

use super::actor::AccountEvent;
use super::rows::{self, Keys, RoomKey, RowKey, TimelineRow};
use super::threads::ThreadKey;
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
}

/// What the actor tells the UI about focused timelines.
#[derive(Debug)]
pub enum FocusEvent {
    /// A focused timeline's rows, oldest first, event rows only, and the
    /// row of the event it is focused on once loaded. Sent when it opens
    /// and whenever it changes.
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
}

/// An open focused timeline.
struct Open {
    forward: JoinHandle<()>,
}

/// The account's event-focused timelines.
pub struct Focused {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    open: HashMap<u64, Open>,
    opened: u64,
}

impl Focused {
    /// None open.
    pub fn new(client: Client, keys: Keys, events: mpsc::UnboundedSender<AccountEvent>) -> Self {
        Self {
            client,
            keys,
            events,
            open: HashMap::new(),
            opened: 0,
        }
    }

    /// Opens a focused timeline numbered `focus` on `event` of `room`, the
    /// event the actor resolved the UI's target to; `None` answers
    /// [`FocusEvent::Failed`]. A second open of the same number replaces
    /// the first.
    pub async fn open(&mut self, room: RoomKey, focus: u64, event: Option<OwnedEventId>) {
        self.close(focus);
        let sdk_room = self
            .keys
            .room_id(room)
            .and_then(|id| self.client.get_room(&id));
        let (Some(sdk_room), Some(target)) = (sdk_room, event) else {
            self.failed(focus, "target");
            return;
        };
        // Every option explicit (skill gotcha 10): no receipt tracking, so
        // opening it sends nothing; thread replies are shown, not hidden,
        // so the event is found whether or not it is in a thread.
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
        let Ok(timeline) = built else {
            self.failed(focus, "build");
            return;
        };
        self.opened += 1;
        let generation = FOCUS_ROW_SPACE + self.opened;
        let timeline = Arc::new(timeline);
        let (items, stream) = timeline.subscribe().await;
        let forward = Forward {
            room,
            focus,
            generation,
            target,
            keys: self.keys.clone(),
            events: self.events.clone(),
        };
        // The task holds the timeline, so it lives as long as the task.
        let task = tokio::spawn(
            async move {
                let _timeline = timeline;
                forward.run(items, stream).await;
            }
            .in_current_span(),
        );
        tracing::info!(
            name: log_events::ACCOUNT_FOCUS_OPENED,
            context = u64::from(CONTEXT_EVENTS)
        );
        self.open.insert(focus, Open { forward: task });
    }

    /// Closes focused timeline `focus`, if it is open.
    pub fn close(&mut self, focus: u64) {
        if let Some(open) = self.open.remove(&focus) {
            open.forward.abort();
        }
    }

    /// Ends every focused timeline's task.
    pub fn stop(&mut self) {
        for (_, open) in self.open.drain() {
            open.forward.abort();
        }
    }

    fn failed(&self, focus: u64, stage: &'static str) {
        tracing::warn!(name: log_events::ACCOUNT_FOCUS_FAILED, stage);

        let _sent = self
            .events
            .send(AccountEvent::Focused(FocusEvent::Failed { focus }));
    }
}

/// The one writer of a focused timeline's rows: it keeps a mirror of the
/// items and sends the event rows whole whenever they change.
struct Forward {
    room: RoomKey,
    focus: u64,
    generation: u64,
    target: OwnedEventId,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
}

impl Forward {
    fn send(&self, mirror: &Vector<Arc<TimelineItem>>) -> bool {
        let mut target = None;
        let rows: Vec<TimelineRow> = mirror
            .iter()
            .filter_map(|i| Some((i, i.as_event()?)))
            .map(|(item, event)| {
                let row = rows::row(&self.keys, self.room, self.generation, item, None);
                if event.event_id() == Some(&*self.target) {
                    target = Some(row.key);
                }
                row
            })
            .collect();
        self.events
            .send(AccountEvent::Focused(FocusEvent::Rows {
                focus: self.focus,
                rows,
                target,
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
