// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The live-region announcer
//! ([ui-and-keyboard.md, Accessibility](../../../../docs/ui-and-keyboard.md#accessibility);
//! [verification.md §34](../../../../docs/verification.md#34-announcements)).
//!
//! GPUI has no live-region API (Q66), so [`LiveRegion`] is kyubi's own
//! element on GPUI's two accessibility hooks: role `Status`, AccessKit's
//! `live` polite or assertive, and the text as both label and value, with
//! the `accessibility_id` `kyubi.announcer` (D25).
//!
//! What it says, when, and how politely is the core's decision:
//! `kyubi_core::announce::Announcer::step` takes the focused panel's
//! context, an event and a monotonic clock, and answers what to say and in
//! how many milliseconds to step again (AN-1 to AN-8). The workspace steps
//! it on each new message in a timeline, whenever the focus moves, and when
//! the wake time passes. Which rows of a batch of timeline changes are new
//! messages is the core's answer too: `kyubi_core::announce::new_messages`
//! (AN-9). The element writes only what the core returns.
//!
//! Left (TODO.md, "The live-region announcer"): send failures and a lost
//! Tor connection are not fed to it yet.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use eyeball_im::VectorDiff;
use gpui::{
    AnyElement, App, Bounds, Context, Element, ElementId, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, ParentElement, Pixels, Role, SharedString, Task, Window, div,
};
use kyubi_core::announce::{
    Announcement, Announcer, CarriedRow, Focus, Heard, Politeness, RowOrigin, RowShows,
    new_messages, politeness,
};
use kyubi_core::timeline::DiffKind;
use kyubi_matrix::account::actor::{AccountEvent, diff_kind};
use kyubi_matrix::account::rows::{RoomKey, RowContent, SendState, TimelineRow};

use super::{PanelKind, Workspace};

/// The announcer's `accessibility_id`.
pub(super) const ANNOUNCER_ID: &str = "kyubi.announcer";

/// The live region's label while it has said nothing.
const EMPTY_LABEL: &str = "Announcements";

/// A live region: a `Status` node whose text a screen reader speaks when it
/// changes, politely or at once.
pub(super) struct LiveRegion {
    text: SharedString,
    assertive: bool,
}

impl LiveRegion {
    fn new(text: SharedString, assertive: bool) -> Self {
        Self { text, assertive }
    }
}

impl Element for LiveRegion {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::Name("announcer".into()))
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        // Drawn as one small line of text, so a sighted user sees what a
        // screen reader is told.
        let mut inner = div().child(self.text.clone()).into_any_element();
        let layout = inner.request_layout(window, cx);
        (layout, inner)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        inner: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        inner.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        inner: &mut AnyElement,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        inner.paint(window, cx);
    }

    fn a11y_role(&self) -> Option<Role> {
        Some(Role::Status)
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        // A `Status` node always has a label (the accessibility contract,
        // ui-and-keyboard.md): the region's name until it has something to
        // say. A reader speaks a live region's changes, not its first state.
        if self.text.is_empty() {
            node.set_label(EMPTY_LABEL.to_owned());
        } else {
            node.set_label(self.text.to_string());
        }
        node.set_value(self.text.to_string());
        node.set_live(if self.assertive {
            accesskit::Live::Assertive
        } else {
            accesskit::Live::Polite
        });
        node.set_author_id(ANNOUNCER_ID.to_owned());
    }
}

/// The announcer's state in the workspace.
pub(super) struct AnnouncerUi {
    /// The core's announcer; taken by each step and put back.
    announcer: Option<Announcer>,
    /// The clock's zero.
    started: Instant,
    /// The focus the core last saw.
    focus: Option<Focus>,
    /// What the region says now.
    text: SharedString,
    assertive: bool,
    /// The sender names of the messages heard, by account and sender key,
    /// for the text: the name the row itself shows.
    names: HashMap<(u64, u64), String>,
    /// The step the core asked for.
    wake: Option<Task<()>>,
}

impl Default for AnnouncerUi {
    fn default() -> Self {
        Self {
            announcer: Some(Announcer::start()),
            started: Instant::now(),
            focus: None,
            text: SharedString::default(),
            assertive: false,
            names: HashMap::new(),
            wake: None,
        }
    }
}

impl AnnouncerUi {
    /// The text of an announcement, with the sender's name as the row
    /// shows it.
    fn text_of(&self, account: u64, announcement: &Announcement) -> String {
        match announcement {
            Announcement::Messages { count, sender } => {
                let name = sender.and_then(|s| self.names.get(&(account, s)));
                match (count, name) {
                    (1, Some(name)) => format!("New message from {name}"),
                    (n, Some(name)) => format!("{n} new messages from {name}"),
                    (1, None) => "1 new message".to_owned(),
                    (n, None) => format!("{n} new messages"),
                }
            }
            Announcement::SendFailed => "Message not sent".to_owned(),
            Announcement::TorLost => "Tor connection lost".to_owned(),
        }
    }

    /// The text the region says now, for the snapshot.
    pub(super) fn said(&self) -> Option<String> {
        (!self.text.is_empty()).then(|| self.text.to_string())
    }
}

/// The rows a diff carries, in order.
fn carried(diff: &VectorDiff<TimelineRow>) -> Vec<&TimelineRow> {
    match diff {
        VectorDiff::Append { values } | VectorDiff::Reset { values } => values.iter().collect(),
        VectorDiff::PushFront { value }
        | VectorDiff::PushBack { value }
        | VectorDiff::Insert { value, .. }
        | VectorDiff::Set { value, .. } => vec![value],
        VectorDiff::Clear
        | VectorDiff::PopFront
        | VectorDiff::PopBack
        | VectorDiff::Remove { .. }
        | VectorDiff::Truncate { .. } => Vec::new(),
    }
}

/// A row as the core's `new_messages` reads it: what it shows and where it
/// comes from, variant by variant, and the diff that carries it.
fn carried_row(diff: usize, row: &TimelineRow) -> CarriedRow {
    CarriedRow {
        diff,
        shows: match &row.content {
            RowContent::Message { .. } => RowShows::Message,
            RowContent::Undecryptable => RowShows::Undecryptable,
            RowContent::Other => RowShows::Other,
            RowContent::Virtual(_) => RowShows::Virtual,
            RowContent::Typed { .. } => RowShows::Typed,
            RowContent::OtherMessageLike { .. } => RowShows::OtherMessageLike,
            RowContent::OtherState { .. } => RowShows::OtherState,
            RowContent::UnknownMsgType { .. } => RowShows::UnknownMsgType,
        },
        own: row.own,
        origin: match row.send_state {
            SendState::Remote => RowOrigin::Remote,
            SendState::Sending => RowOrigin::Sending,
            SendState::Sent => RowOrigin::Sent,
            SendState::Failed(_) => RowOrigin::Failed,
        },
        sender: row.sender.map(|sender| sender.0),
    }
}

/// The new messages of a timeline event, which the announcer hears: the
/// rows the core's `new_messages` names (AN-9), from the kinds of the
/// batch's diffs, every row it carries and the number of rows the account
/// mirror held of the room's timeline before the batch (`held`; `None`
/// where it holds no such timeline). History is never among them.
pub(super) fn added_rows(
    event: &AccountEvent,
    held: impl Fn(RoomKey) -> Option<usize>,
) -> Option<(RoomKey, Vec<TimelineRow>)> {
    let AccountEvent::Timeline { room, diffs, .. } = event else {
        return None;
    };
    let kinds: Vec<DiffKind> = diffs.iter().map(diff_kind).collect();
    let rows: Vec<(usize, &TimelineRow)> = diffs
        .iter()
        .enumerate()
        .flat_map(|(place, diff)| carried(diff).into_iter().map(move |row| (place, row)))
        .collect();
    let facts: Vec<CarriedRow> = rows
        .iter()
        .map(|(place, row)| carried_row(*place, row))
        .collect();
    let heard: Vec<TimelineRow> = new_messages(held(*room), &kinds, &facts)
        .into_iter()
        .filter_map(|at| rows.get(at).map(|(_, row)| (*row).clone()))
        .collect();
    (!heard.is_empty()).then_some((*room, heard))
}

/// The account's number as the core's `Focus` and `Heard` carry it: its
/// place in the workspace, from 1.
fn account_number(account: usize) -> u64 {
    u64::try_from(account).map_or(u64::MAX, |a| a.saturating_add(1))
}

impl Workspace {
    /// The focused panel's context as the core reads it: the account and
    /// room of a timeline panel, or of a thread panel's room.
    pub(super) fn announce_focus(&self) -> Option<Focus> {
        match self.panel_kind(self.layout.focused_panel()) {
            PanelKind::Timeline(account, room) | PanelKind::Thread(account, room, _) => {
                Some(Focus {
                    account: account_number(account),
                    room: Some(room.0),
                })
            }
            _ => None,
        }
    }

    /// Steps the core's announcer with `event` and the focus now, says what
    /// it answers, and asks to be stepped again when it says.
    fn step_announcer(&mut self, event: Option<Heard>, cx: &mut Context<'_, Self>) {
        let focus = self.announce_focus();
        let now_ms =
            u64::try_from(self.announcer.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let Some(announcer) = self.announcer.announcer.take() else {
            return;
        };
        let stepped = announcer.step(focus, event, now_ms);
        self.announcer.announcer = Some(stepped.announcer);
        self.announcer.focus = focus;
        if let Some(say) = stepped.say {
            let account = focus.map_or(0, |f| f.account);
            self.announcer.text = self.announcer.text_of(account, &say).into();
            self.announcer.assertive = politeness(say) == Politeness::Assertive;
            cx.notify();
        }
        self.announcer.wake = stepped.wake_in_ms.map(|ms| {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(ms))
                    .await;
                let _stepped = this.update(cx, |this, cx| this.step_announcer(None, cx));
            })
        });
    }

    /// Steps the announcer when the focus moved since its last step.
    pub(super) fn update_announcer(&mut self, cx: &mut Context<'_, Self>) {
        if self.announce_focus() != self.announcer.focus {
            self.step_announcer(None, cx);
        }
    }

    /// The new messages of `room`'s timeline in account `account`, as
    /// [`added_rows`] gave them: the core's announcer hears each.
    pub(super) fn heard_rows(
        &mut self,
        account: usize,
        room: RoomKey,
        added: &[TimelineRow],
        cx: &mut Context<'_, Self>,
    ) {
        let number = account_number(account);
        for row in added {
            // A new message has a sender (AN-9).
            let Some(sender) = row.sender else {
                continue;
            };
            self.announcer
                .names
                .insert((number, sender.0), row.sender_name.clone());
            self.step_announcer(
                Some(Heard::Message {
                    account: number,
                    room: room.0,
                    sender: sender.0,
                }),
                cx,
            );
        }
    }

    /// The live region, always in the tree so a screen reader knows it.
    pub(super) fn render_announcer(&self) -> impl IntoElement {
        LiveRegion::new(self.announcer.text.clone(), self.announcer.assertive)
    }
}
