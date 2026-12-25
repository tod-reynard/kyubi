// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The inbox
//! ([D430, D431](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, The inbox](../../../../docs/ui-and-keyboard.md#the-inbox);
//! [verification.md §110](../../../../docs/verification.md#110-the-inbox)):
//! the unread rooms of every account of the window's profile, each with the
//! messages of it that notified, and the invitations.
//!
//! The rules are the core's (`kyubi_core::inbox`): which messages are
//! listed, which count as read, the groups and their order, what "Mark all
//! read" covers, where the selection goes and which room is next. This file
//! keeps what they are asked with and carries out what they answer:
//!
//! - **The messages** come with the notifier's facts
//!   ([`Workspace::note_arrived`]), under a number of the window for each
//!   event of a room ([`Numbers`]): the profile's own number names an event
//!   ID alone, which two rooms may share.
//! - **What was read** comes as the account's own receipts, from here or
//!   another device. The newest for each part of a room is kept, and handed
//!   to the core again when a message arrives, since a receipt can come
//!   before the message it covers. So is what was deleted.
//! - **The rooms** are the room lists' entries. The list drawn is made again
//!   before a frame, and before an action that reads it, once something it
//!   rests on changed ([`Workspace::refresh_inbox`]).
//! - **Marking rooms read** is asked of each room's own account, and several
//!   accounts take turns by the core's `fan_out_schedule` (D11).
//!
//! Nothing here is written to disk (Q730). How it is drawn is
//! `inbox_view.rs`.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, InteractiveElement, ScrollStrategy, Task, UniformListScrollHandle, Window};
use kyubi_core::inbox::{self, Filter, Group, InboxRoom, MAX_NOTES, Note, Receipt, Row};
use kyubi_core::layout::{AcctRef, Axis, OpenKind, Side};
use kyubi_core::levels::{Level, notifying};
use kyubi_core::navigator::Step;
use kyubi_core::notify::{EventFacts, SharedEvent};
use kyubi_core::timing::{Draw, GapBounds, fan_out_schedule};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::focused::FocusTarget;
use kyubi_matrix::account::links::{LinkCommand, LinkedEvent};
use kyubi_matrix::account::mark_read::{MarkRead, Marked, ReadRoom};
use kyubi_matrix::account::notify::{NotifyFacts, ReadPart};
use kyubi_matrix::account::rows::{Membership, RoomActivity, RoomEntry, RoomKey, RowKey};
use kyubi_matrix::account::threads::ThreadCommand;
use kyubi_matrix::key_pool::{FAN_OUT_MAX_GAP_MS, FAN_OUT_MIN_GAP_MS};
use tokio::sync::{mpsc, oneshot};

use super::nav_style::LatestLine;
use super::navigator::OpenRoom;
use super::page_turns::AskedBy;
use super::people::{UNNAMED_PERSON, plain_name};
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::{PanelKind, Workspace};
use crate::notify::actions::{self, FilterArg, SplitArg};
use crate::views::ViewKind;

/// An (account, room), the account by its index.
type Place = (usize, RoomKey);

/// One account's turn in "Mark all read": how long it waits once the one
/// before is done, in milliseconds, what tells it to start where it waits
/// at all, and the task that ends when it is done.
type Turn = (u32, Option<oneshot::Sender<()>>, Task<usize>);

/// Said where the row to act on has left the list since it was drawn.
const LEFT: &str = "Refused: the inbox no longer lists that";

/// The part of a room a receipt covers, as a key: the room with its
/// threads, the room without them, or the thread of a root.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Part {
    Whole,
    Main,
    Thread(u64),
}

impl Part {
    const fn receipt(self) -> Receipt {
        match self {
            Self::Whole => Receipt::Whole,
            Self::Main => Receipt::Main,
            Self::Thread(root) => Receipt::Thread(root),
        }
    }
}

/// The window's number for each event of a room, from 1.
#[derive(Default)]
struct Numbers {
    of: HashMap<(u64, u64), u64>,
    events: Vec<SharedEvent>,
}

impl Numbers {
    /// The number of `event`: the one it has, or the next.
    fn number(&mut self, event: SharedEvent) -> u64 {
        *self.of.entry((event.room, event.id)).or_insert_with(|| {
            self.events.push(event);
            self.events.len() as u64
        })
    }

    /// The event a number was given to.
    fn event(&self, number: u64) -> Option<SharedEvent> {
        let at = usize::try_from(number).ok()?.checked_sub(1)?;
        self.events.get(at).copied()
    }
}

/// What a message's row says.
pub(super) struct NoteText {
    /// The sender's name in the room, or their user ID where they have
    /// none: text to draw only then (D92).
    pub(super) sender: String,
    /// Whether `sender` is a name.
    pub(super) named: bool,
    /// Its text on one line, or what stands for a text with a spoiler;
    /// empty for a message that came without one.
    pub(super) text: String,
    /// Whether its room is encrypted: a message without a text is then
    /// most likely one whose key has not come.
    encrypted: bool,
}

impl NoteText {
    /// What the row says: the text, or why there is none.
    pub(super) fn shown(&self) -> &str {
        match (self.text.is_empty(), self.encrypted) {
            (false, _) => &self.text,
            (true, true) => "An encrypted message",
            (true, false) => "A message without text",
        }
    }

    /// What a label or a snapshot calls the sender.
    pub(super) fn sender_label(&self) -> String {
        Some(plain_name(&self.sender))
            .filter(|name| self.named && !name.is_empty())
            .unwrap_or_else(|| UNNAMED_PERSON.to_owned())
    }
}

/// One row of the inbox.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Line {
    /// A room's own line, or an invitation.
    Room {
        at: Place,
        /// Whether the account is only invited to it.
        invited: bool,
        /// Whether it is unread.
        unread: bool,
        /// Whether one of its unread messages mentions the account.
        mention: bool,
        /// How many of its messages are listed under it.
        listed: usize,
    },
    /// A message under its room's line.
    Note {
        at: Place,
        /// The window's number for the event.
        event: u64,
        mention: bool,
        /// Whether it is a reply in a thread.
        thread: bool,
        /// Whether it counts as read.
        read: bool,
        /// Its time, in milliseconds since the Unix epoch.
        time: u64,
    },
}

impl Line {
    /// The room the row is of.
    pub(super) const fn place(self) -> Place {
        match self {
            Self::Room { at, .. } | Self::Note { at, .. } => at,
        }
    }

    /// Whether the row is an invitation, to a room the account is not in.
    pub(super) const fn is_invitation(self) -> bool {
        matches!(self, Self::Room { invited: true, .. })
    }

    /// What the row is of: its room, and the message for a message's row.
    const fn subject(self) -> (Place, Option<u64>) {
        match self {
            Self::Room { at, .. } => (at, None),
            Self::Note { at, event, .. } => (at, Some(event)),
        }
    }

    /// The row as the core follows the selection by.
    fn row(self) -> Option<Row> {
        Some(match self {
            Self::Room { at, .. } => Row::Room {
                account: acct_ref(at.0)?,
                room: at.1.0,
            },
            Self::Note { event, .. } => Row::Note { event },
        })
    }
}

/// What the list was made from beside what marks it out of date: for each
/// account whether it is removed and how many rooms it lists.
type Seen = Vec<(bool, usize)>;

/// What the window keeps of the inbox.
pub(super) struct InboxUi {
    /// The messages held, newest arrival first: the core's list.
    notes: Vec<Note>,
    /// What their rows say, by number.
    texts: HashMap<u64, NoteText>,
    numbers: Numbers,
    /// The time of the newest receipt of the account's own for each part of
    /// a room.
    read_up_to: HashMap<(Place, Part), u64>,
    /// The latest events that were deleted, for a message that arrives
    /// after its deletion.
    deleted: VecDeque<u64>,
    /// What each account said of its rooms beside their entries.
    activity: HashMap<Place, RoomActivity>,
    filter: Filter,
    show_read: bool,
    /// The rows, in order.
    pub(super) lines: Vec<Line>,
    /// The selected row's place in `lines`.
    selected: Option<usize>,
    /// The rooms "Mark all read" would cover now, in order.
    markable: Vec<Place>,
    /// How many rooms and invitations wait, whatever the filter, and
    /// whether a room among them has an unread mention.
    waiting: (usize, bool),
    /// Whether the rows are out of date.
    stale: bool,
    seen: Seen,
    /// The rooms the open question before "Mark all read" names.
    pub(super) asking: Option<Vec<Place>>,
    /// The rooms whose receipts are on their way, or wait for their
    /// account's turn.
    marking: HashSet<Place>,
    /// Whether a "Mark all read" is under way.
    taking_turns: bool,
    /// The message to select in a timeline whose rows are not here yet.
    landing: Option<(Place, RowKey)>,
    pub(super) scroll: UniformListScrollHandle,
}

impl Default for InboxUi {
    fn default() -> Self {
        Self {
            notes: Vec::new(),
            texts: HashMap::new(),
            numbers: Numbers::default(),
            read_up_to: HashMap::new(),
            deleted: VecDeque::new(),
            activity: HashMap::new(),
            filter: Filter::All,
            show_read: false,
            lines: Vec::new(),
            selected: None,
            markable: Vec::new(),
            waiting: (0, false),
            stale: true,
            seen: Vec::new(),
            asking: None,
            marking: HashSet::new(),
            taking_turns: false,
            landing: None,
            scroll: UniformListScrollHandle::new(),
        }
    }
}

/// The handlers of the inbox's actions.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, _: &actions::OpenInbox, w, cx| this.open_inbox(w, cx)))
        .on_action(cx.listener(|this, _: &actions::ToggleInbox, w, cx| {
            this.toggle_view(ViewKind::Notifications, w, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::OpenNextUnread, w, cx| {
            this.open_next_unread(w, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::SelectNext, _, cx| {
            this.move_inbox_selection(Step::Next, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::SelectPrev, _, cx| {
            this.move_inbox_selection(Step::Prev, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::SelectFirst, _, cx| {
            this.move_inbox_selection(Step::First, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::SelectLast, _, cx| {
            this.move_inbox_selection(Step::Last, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::Select, _, cx| {
            this.select_inbox_row(a.room, a.message, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::OpenSelected, w, cx| {
            this.open_inbox_row(OpenRoom::Read, w, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::WriteSelected, w, cx| {
            this.open_inbox_row(OpenRoom::Write, w, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::PreviewSelected, w, cx| {
            this.open_inbox_row(OpenRoom::Peek, w, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::SplitSelected, w, cx| {
            this.split_inbox_row(a.direction, w, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::MarkRead, _, cx| {
            this.mark_inbox_read(a.room, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::MarkAllRead, w, cx| this.ask_mark_all(w, cx)))
        .on_action(cx.listener(|this, _: &actions::ConfirmMarkAll, _, cx| {
            this.confirm_mark_all(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::CancelMarkAll, _, cx| {
            this.cancel_mark_all(cx);
        }))
        .on_action(cx.listener(|this, a: &actions::SetFilter, _, cx| {
            this.show_inbox_filter(filter_of(a.filter), cx);
        }))
        .on_action(cx.listener(|this, _: &actions::NextFilter, _, cx| {
            this.turn_inbox_filter(false, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::PrevFilter, _, cx| {
            this.turn_inbox_filter(true, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::ToggleRead, _, cx| {
            this.toggle_inbox_read(cx);
        }))
}

/// The layout's account of an index.
fn acct_ref(account: usize) -> Option<AcctRef> {
    Some(AcctRef::new(u32::try_from(account.checked_add(1)?).ok()?))
}

/// The index of a layout account.
fn index_of(account: AcctRef) -> Option<usize> {
    usize::try_from(account.raw()).ok()?.checked_sub(1)
}

/// A filter's name, as an action's argument and a snapshot have it, and as
/// its button reads.
pub(super) const fn filter_name(filter: Filter) -> (&'static str, &'static str) {
    match filter {
        Filter::All => ("all", "All"),
        Filter::Mentions => ("mentions", "Mentions"),
        Filter::Direct => ("direct", "Direct"),
        Filter::Threads => ("threads", "Threads"),
        Filter::Invites => ("invites", "Invites"),
    }
}

const fn filter_of(arg: FilterArg) -> Filter {
    match arg {
        FilterArg::All => Filter::All,
        FilterArg::Mentions => Filter::Mentions,
        FilterArg::Direct => Filter::Direct,
        FilterArg::Threads => Filter::Threads,
        FilterArg::Invites => Filter::Invites,
    }
}

/// `text` on one line.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The view model of the inbox.
#[derive(Debug)]
pub struct InboxSnap {
    /// `all`, `mentions`, `direct`, `threads` or `invites`.
    pub filter: &'static str,
    /// Whether the messages already read are listed.
    pub show_read: bool,
    /// How many rooms and invitations wait, whatever the filter.
    pub waiting: usize,
    /// The rows, in order.
    pub rows: Vec<InboxRowSnap>,
    /// The selected row's position in `rows`.
    pub selected: Option<usize>,
    /// How many rooms the open question would mark read.
    pub asking: Option<usize>,
}

/// One row of the inbox. No room, event or user ID.
#[derive(Debug)]
pub struct InboxRowSnap {
    /// `room`, `invitation` or `message`.
    pub kind: &'static str,
    /// The account's position, from 1.
    pub account: usize,
    /// The room's interned key.
    pub room: u64,
    /// The message's number, for a message.
    pub message: Option<u64>,
    /// The room's name, or the sender's for a message.
    pub name: String,
    /// The message's text, or the room's latest message where its line
    /// shows it.
    pub text: Option<String>,
    /// A room's unread messages.
    pub unread: u64,
    /// Whether it mentions the account, or a room's unread messages do.
    pub mention: bool,
    /// Whether the message is a reply in a thread.
    pub thread: bool,
    /// Whether it counts as read.
    pub read: bool,
}

impl InboxUi {
    pub(super) const fn filter(&self) -> Filter {
        self.filter
    }

    pub(super) const fn shows_read(&self) -> bool {
        self.show_read
    }

    pub(super) const fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// How many rooms and invitations wait, and whether one of the rooms
    /// has an unread mention.
    pub(super) const fn waiting(&self) -> (usize, bool) {
        self.waiting
    }

    /// Whether "Mark all read" would cover a room now.
    pub(super) const fn can_mark(&self) -> bool {
        !self.markable.is_empty()
    }

    /// Whether the receipts of a room are on their way.
    pub(super) fn is_marking(&self, at: Place) -> bool {
        self.marking.contains(&at)
    }

    /// What a message's row says.
    pub(super) fn text(&self, event: u64) -> Option<&NoteText> {
        self.texts.get(&event)
    }

    /// Changes the held messages by one of the core's calls.
    fn change(&mut self, by: impl FnOnce(Vec<Note>) -> Vec<Note>) {
        self.notes = by(std::mem::take(&mut self.notes));
        let held: HashSet<u64> = self.notes.iter().map(|note| note.event).collect();
        self.texts.retain(|event, _| held.contains(event));
        self.stale = true;
    }

    /// The account's own receipt moved: the messages it covers are read.
    pub(super) fn read_up_to(&mut self, account: usize, room: RoomKey, part: ReadPart, at: u64) {
        let Some(acct) = acct_ref(account) else {
            return;
        };
        let part = match part {
            ReadPart::Whole => Part::Whole,
            ReadPart::Main => Part::Main,
            ReadPart::Thread(root) => Part::Thread(self.numbers.number(root)),
        };
        let latest = self.read_up_to.entry(((account, room), part)).or_insert(at);
        *latest = at.max(*latest);
        self.change(|notes| inbox::receipt_seen(notes, acct, room.0, part.receipt(), at));
    }

    /// An event was deleted.
    pub(super) fn deleted(&mut self, event: SharedEvent) {
        let event = self.numbers.number(event);
        if !self.deleted.contains(&event) {
            self.deleted.push_front(event);
            self.deleted.truncate(MAX_NOTES);
        }
        self.change(|notes| inbox::note_removed(notes, event));
    }

    /// When something last happened in a room of account `account`, in
    /// milliseconds; 0 where the account has not said.
    pub(super) fn last_active(&self, account: usize, room: RoomKey) -> u64 {
        let place = (account, room);
        self.activity.get(&place).map_or(0, |room| room.at)
    }

    /// What an account said of its rooms beside their entries.
    pub(super) fn heard_activity(&mut self, account: usize, rooms: Vec<(RoomKey, RoomActivity)>) {
        for (room, activity) in rooms {
            self.activity.insert((account, room), activity);
        }
        self.stale = true;
    }

    /// The room lists changed.
    pub(super) const fn rooms_changed(&mut self) {
        self.stale = true;
    }

    /// An account was removed.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.read_up_to.retain(|((of, _), _), _| *of != account);
        self.activity.retain(|(of, _), _| *of != account);
        self.marking.retain(|(of, _)| *of != account);
        self.landing.take_if(|((of, _), _)| *of == account);
        if let Some(rooms) = self.asking.as_mut() {
            rooms.retain(|(of, _)| *of != account);
        }
        self.asking.take_if(|rooms| rooms.is_empty());
        if let Some(acct) = acct_ref(account) {
            self.change(|notes| inbox::account_removed(notes, acct));
        }
    }

    /// Whether nothing of an account is kept.
    #[cfg(test)]
    pub(super) fn holds_nothing_of(&self, account: usize) -> bool {
        let of = |note: &Note| index_of(note.account) == Some(account);
        !self.notes.iter().any(of)
            && self.texts.len() == self.notes.len()
            && !self.read_up_to.keys().any(|((of, _), _)| *of == account)
            && !self.activity.keys().any(|(of, _)| *of == account)
            && !self.marking.iter().any(|(of, _)| *of == account)
    }

    /// The roots of the threads of a room that hold a message not done, as
    /// the account's actor names them.
    fn open_threads(&self, at: Place) -> Vec<SharedEvent> {
        let mut roots: Vec<u64> = self
            .notes
            .iter()
            .filter(|note| {
                index_of(note.account) == Some(at.0) && note.room == at.1.0 && !note.done
            })
            .filter_map(|note| note.thread)
            .collect();
        roots.sort_unstable();
        roots.dedup();
        roots
            .into_iter()
            .filter_map(|root| self.numbers.event(root))
            .collect()
    }
}

impl Workspace {
    /// An account's push rules flagged an event: the inbox holds it where
    /// the core lists it (IB-1).
    pub(super) fn note_arrived(&mut self, account: usize, facts: &NotifyFacts) {
        let Some(acct) = acct_ref(account) else {
            return;
        };
        let event = EventFacts {
            account: acct,
            room: facts.room.0,
            event: facts.event,
            sender: facts.sender,
            encrypted: facts.encrypted,
            push_notify: facts.push_notify,
            push_highlight: facts.push_highlight,
            thread: facts.thread,
            sender_name: &facts.sender_name,
            body: &facts.body,
            room_name: "",
        };
        if !inbox::listed(&event, facts.settings, &facts.own) {
            return;
        }
        let inbox = &mut self.inbox;
        let number = inbox.numbers.number(facts.event);
        if inbox.deleted.contains(&number) {
            return;
        }
        let thread = facts.root.map(|root| inbox.numbers.number(root));
        let note = Note {
            event: number,
            account: acct,
            room: facts.room.0,
            mention: facts.push_highlight,
            thread,
            at: facts.at,
            done: false,
        };
        let text = super::rich_rows::spoiler_free(facts.html.as_deref(), &facts.body);
        let said = NoteText {
            sender: facts.sender_name.clone(),
            named: facts.sender_named,
            text: one_line(&text),
            encrypted: facts.encrypted,
        };
        match inbox.texts.entry(number) {
            Entry::Vacant(place) => {
                place.insert(said);
            }
            // One account may hear of a message before it has its key.
            Entry::Occupied(mut held) if held.get().text.is_empty() => {
                held.insert(said);
            }
            Entry::Occupied(_) => {}
        }
        inbox.change(|notes| inbox::note_added(notes, note));
        // A receipt may have come before the message it covers.
        let at = (account, facts.room);
        let parts = [
            Some(Part::Whole),
            Some(Part::Main),
            thread.map(Part::Thread),
        ];
        for part in parts.into_iter().flatten() {
            if let Some(read) = inbox.read_up_to.get(&(at, part)).copied() {
                inbox.change(|notes| {
                    inbox::receipt_seen(notes, acct, facts.room.0, part.receipt(), read)
                });
            }
        }
    }

    /// Has the inbox's rows made again before they are drawn next.
    pub(super) fn inbox_is_stale(&mut self) {
        self.inbox.stale = true;
    }

    /// The rooms of the window's accounts, as the core reads them.
    fn inbox_rooms(&self) -> Vec<InboxRoom> {
        let mut rooms = Vec::new();
        for (index, model) in self.accounts.iter().enumerate() {
            let Some(account) = acct_ref(index).filter(|_| !model.removed) else {
                continue;
            };
            let muted = self.account_mute_holds(index);
            rooms.extend(model.rooms.iter().filter_map(|entry| {
                let invited = match entry.membership {
                    Membership::Invited => true,
                    // A space the account is in holds no messages.
                    Membership::Joined if !entry.space => false,
                    _ => return None,
                };
                // Before the account has told a room's level, what its push
                // rules say stands in for it (D500).
                let level = model.levels.get(&entry.room).map(|known| known.level);
                let activity = self
                    .inbox
                    .activity
                    .get(&(index, entry.room))
                    .copied()
                    .unwrap_or_default();
                Some(InboxRoom {
                    account,
                    room: entry.room.0,
                    direct: entry.direct,
                    invited,
                    muted,
                    silenced: level.map_or(activity.silenced, |level| level == Level::Mute)
                        || self.room_is_muted(index, entry.room),
                    unread: entry.messages,
                    notifying: level.map_or(entry.notifications, |level| {
                        notifying(level, entry.messages, entry.highlights)
                    }),
                    mentions: entry.highlights,
                    at: activity.at,
                })
            }));
        }
        rooms
    }

    /// Makes the inbox's rows again if something they rest on changed, and
    /// moves the selection as the core says (IB-12).
    pub(super) fn refresh_inbox(&mut self) {
        let seen: Seen = self
            .accounts
            .iter()
            .map(|model| (model.removed, model.rooms.len()))
            .collect();
        if !self.inbox.stale && self.inbox.seen == seen {
            return;
        }
        let rooms = self.inbox_rooms();
        let inbox = &mut self.inbox;
        inbox.stale = false;
        inbox.seen = seen;
        let place = |group: &Group| {
            let room = rooms.get(group.room)?;
            Some((index_of(room.account)?, RoomKey(room.room)))
        };
        let waiting = inbox::inbox_groups(&rooms, &inbox.notes, Filter::All, false);
        inbox.waiting = (waiting.len(), waiting.iter().any(|group| group.mention));
        let groups = if inbox.filter == Filter::All && !inbox.show_read {
            waiting
        } else {
            inbox::inbox_groups(&rooms, &inbox.notes, inbox.filter, inbox.show_read)
        };
        inbox.markable = inbox::to_mark(&rooms, &groups)
            .into_iter()
            .filter_map(|at| {
                let room = rooms.get(at)?;
                Some((index_of(room.account)?, RoomKey(room.room)))
            })
            .collect();
        let mut lines = Vec::new();
        for group in &groups {
            let (Some(at), Some(room)) = (place(group), rooms.get(group.room)) else {
                continue;
            };
            lines.push(Line::Room {
                at,
                invited: room.invited,
                unread: group.unread,
                mention: group.mention,
                listed: group.notes.len(),
            });
            lines.extend(group.notes.iter().filter_map(|&n| {
                let note = inbox.notes.get(n)?;
                Some(Line::Note {
                    at,
                    event: note.event,
                    mention: note.mention,
                    thread: note.thread.is_some(),
                    // Without "Show read" the core lists no read message.
                    read: inbox.show_read && inbox::note_read(&rooms, &inbox.notes, n),
                    time: note.at,
                })
            }));
        }
        let rows =
            |lines: &[Line]| -> Vec<Row> { lines.iter().filter_map(|line| line.row()).collect() };
        let before = rows(&inbox.lines);
        let at = inbox.selected.unwrap_or(before.len());
        inbox.selected = inbox::reselect(&before, at, &rows(&lines));
        inbox.lines = lines;
    }

    /// Says that the inbox changed by an action.
    fn inbox_acted(&mut self, cx: &mut Context<'_, Self>) {
        self.refresh_inbox();
        self.data_revision += 1;
        cx.notify();
    }

    /// `notifications::OpenInbox`: focuses the inbox where it is, or opens
    /// it in the bottom dock.
    pub(super) fn open_inbox(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open_in_bottom_dock(ViewKind::Notifications, window, cx);
    }

    /// Selects the row at `at`, in view.
    fn select_inbox(&mut self, at: usize, cx: &mut Context<'_, Self>) {
        if at < self.inbox.lines.len() {
            self.inbox.selected = Some(at);
            self.inbox
                .scroll
                .scroll_to_item(at, ScrollStrategy::Nearest);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `notifications::SelectNext`, `SelectPrev`, `SelectFirst` and
    /// `SelectLast`.
    pub(super) fn move_inbox_selection(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        self.refresh_inbox();
        if let Some(at) = super::move_in(self.inbox.selected, self.inbox.lines.len(), step) {
            self.select_inbox(at, cx);
        }
    }

    /// The place of the row an action or a menu names: a room's by its
    /// interned key, a message's by its number.
    pub(super) fn inbox_place(&self, room: Option<u64>, message: Option<u64>) -> Option<usize> {
        self.inbox.lines.iter().position(|line| match *line {
            Line::Room { at, .. } => {
                message.is_none() && room.is_some() && self.interned_context(at.0, at.1) == room
            }
            Line::Note { event, .. } => message == Some(event),
        })
    }

    /// `notifications::Select`.
    pub(super) fn select_inbox_row(
        &mut self,
        room: Option<u64>,
        message: Option<u64>,
        cx: &mut Context<'_, Self>,
    ) {
        self.refresh_inbox();
        if let Some(at) = self.inbox_place(room, message) {
            self.select_inbox(at, cx);
        } else {
            // The action that follows a click finds nothing selected,
            // rather than the row that took this one's place.
            self.inbox.selected = None;
            self.status = Some(LEFT.into());
            cx.notify();
        }
    }

    /// The inbox's selected row.
    pub(super) fn inbox_line(&self) -> Option<Line> {
        self.inbox.lines.get(self.inbox.selected?).copied()
    }

    /// The selected row, to act on. Refused where the row that was selected
    /// has left since it was drawn: the selection is then on its neighbour,
    /// which nobody chose.
    fn chosen_line(&mut self) -> Result<Line, &'static str> {
        let drawn = self.inbox_line().map(Line::subject);
        self.refresh_inbox();
        let line = self
            .inbox_line()
            .ok_or("Refused: nothing is selected in the inbox")?;
        if drawn.is_some_and(|drawn| drawn != line.subject()) {
            return Err(LEFT);
        }
        Ok(line)
    }

    /// `notifications::OpenSelected`, `WriteSelected`, `PreviewSelected` and
    /// `SplitSelected`: opens the selected row's room, at the message for a
    /// message's row.
    pub(super) fn open_inbox_row(
        &mut self,
        how: OpenRoom,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let line = match self.chosen_line() {
            Ok(line) => line,
            Err(refused) => {
                self.status = Some(refused.into());
                cx.notify();
                return;
            }
        };
        let (account, room) = line.place();
        self.status = None;
        match how {
            OpenRoom::Peek => self.preview_room(account, room, false, window, cx),
            OpenRoom::Read | OpenRoom::Write => {
                self.preview_room(account, room, true, window, cx);
            }
            OpenRoom::WriteTab => {
                self.open_room(account, room, OpenKind::Target, window, cx);
            }
            OpenRoom::Keep(kind) => self.open_room(account, room, kind, window, cx),
        }
        self.set_landing(None, cx);
        if let Line::Note { event, .. } = line
            && self.status.is_none()
        {
            let stays = matches!(how, OpenRoom::Peek);
            let mut notes = self.inbox.notes.iter();
            let thread = notes
                .find(|note| note.event == event)
                .and_then(|n| n.thread);
            self.land_on((account, room), event, thread, stays, window, cx);
        }
        // An open the core refused left another panel focused.
        if matches!(how, OpenRoom::Write | OpenRoom::WriteTab)
            && self.panel_room(self.layout.focused_panel()) == Some((account, room))
        {
            self.focus_composer(window, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `notifications::SplitSelected`.
    pub(super) fn split_inbox_row(
        &mut self,
        direction: SplitArg,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let axis = match direction {
            SplitArg::Right => Axis::Horizontal,
            SplitArg::Down => Axis::Vertical,
        };
        let beside = OpenKind::Beside(axis, Side::After);
        self.open_inbox_row(OpenRoom::Keep(beside), window, cx);
    }

    /// Selects message `event` in the timeline of `at` that was just opened,
    /// once the account's actor has said which row it is. Where the timeline
    /// does not hold it, its `thread` opens, or for a message outside threads
    /// an event panel (D68), but not from a preview, which `stays` in the
    /// inbox.
    fn land_on(
        &mut self,
        at: Place,
        event: u64,
        thread: Option<u64>,
        stays: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (Some(event), Some(model)) = (self.inbox.numbers.event(event), self.accounts.get(at.0))
        else {
            return;
        };
        let root = thread.and_then(|root| self.inbox.numbers.event(root));
        let handle = Arc::clone(&model.handle);
        let (done, answer) = oneshot::channel();
        let command = LinkCommand::Locate {
            room: at.1,
            event,
            done,
        };
        if handle.command(Command::Links(command)).is_err() {
            self.status = Some("Refused: the account has stopped".into());
            return;
        }
        self.seek_message(at.0, at.1);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Some(found)) = answer.await else {
                let _gone = this.update(cx, |this, cx| this.message_lost(at.0, at.1, cx));
                return;
            };
            let thread = match (found, root) {
                (LinkedEvent::NotLoaded(_), Some(root)) if !stays => {
                    let (done, answer) = oneshot::channel();
                    let find = ThreadCommand::Find {
                        room: at.1,
                        root,
                        done,
                    };
                    let _asked = handle.command(Command::Threads(find));
                    answer.await.ok().flatten()
                }
                _ => None,
            };
            let _updated = this.in_place(cx, |this, window, cx| {
                let focused = this.layout.focused_panel();
                let there = this.panel_kind(focused) == PanelKind::Timeline(at.0, at.1);
                match (found, thread) {
                    (LinkedEvent::Row(row), _) => {
                        this.set_landing(Some((at, row)), cx);
                        this.settle_landing(cx);
                        return;
                    }
                    (LinkedEvent::NotLoaded(_), Some(thread)) if there => {
                        this.open_thread(focused, at.0, at.1, thread, window, cx);
                    }
                    (LinkedEvent::NotLoaded(key), None) if there && !stays => {
                        let target = FocusTarget::Link(key);
                        this.open_focused(focused, at.0, at.1, target, window, cx);
                    }
                    (LinkedEvent::NotLoaded(_), _) => {}
                }
                this.message_lost(at.0, at.1, cx);
            });
        })
        .detach();
    }

    /// Has the next rows land on the message `next`, if any, in place of the
    /// one looked for so far, whose room is then opened for none.
    fn set_landing(&mut self, next: Option<(Place, RowKey)>, cx: &mut Context<'_, Self>) {
        let before = std::mem::replace(&mut self.inbox.landing, next);
        if let Some((at, _)) = before
            && next.is_none_or(|(next, _)| next != at)
        {
            self.message_lost(at.0, at.1, cx);
        }
    }

    /// Selects the message an open from the inbox is to land on, if the
    /// timeline's rows are here: they come apart from the actor's answer. A
    /// row that cannot be selected, as of a message deleted since, is not
    /// waited for.
    pub(super) fn settle_landing(&mut self, cx: &mut Context<'_, Self>) {
        let Some(((account, room), row)) = self.inbox.landing else {
            return;
        };
        let panels: Vec<_> = self
            .layout
            .panels()
            .into_iter()
            .filter(|panel| self.panel_kind(*panel) == PanelKind::Timeline(account, room))
            .collect();
        if panels.is_empty() {
            self.inbox.landing = None;
            return;
        }
        let mut landed = false;
        for panel in panels {
            if self.select_key(panel, row, AskedBy::Later, cx) {
                self.readers.point_out(panel.raw(), true);
                landed = true;
            }
        }
        let rows = self.accounts.get(account).map(|m| &m.timelines);
        let here = rows
            .and_then(|timelines| timelines.get(&room))
            .is_some_and(|rows| rows.iter().any(|r| r.key == row));
        if landed {
            self.inbox.landing = None;
        } else if here {
            self.set_landing(None, cx);
        }
    }

    /// `notifications::OpenNextUnread`: opens the next unread room of any
    /// account that is not the focused one (IB-10).
    pub(super) fn open_next_unread(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let rooms = self.inbox_rooms();
        let focused = self
            .panel_room(self.layout.focused_panel())
            .and_then(|(account, room)| Some((acct_ref(account)?, room.0)));
        let next = inbox::next_unread(&rooms, &self.inbox.notes, focused)
            .and_then(|at| rooms.get(at))
            .and_then(|room| Some((index_of(room.account)?, RoomKey(room.room))));
        let Some((account, room)) = next else {
            self.status = Some("No other room is unread".into());
            cx.notify();
            return;
        };
        // A preview is the navigator's; with none open the room gets a tab.
        if self.layout.find(ViewKind::Navigator.key()).is_some() {
            self.preview_room(account, room, true, window, cx);
        } else {
            self.open_room(account, room, OpenKind::Target, window, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `notifications::NextFilter` and `PrevFilter` (IB-11).
    pub(super) fn turn_inbox_filter(&mut self, back: bool, cx: &mut Context<'_, Self>) {
        self.show_inbox_filter(inbox::next_filter(self.inbox.filter, back), cx);
    }

    /// `notifications::SetFilter`.
    fn show_inbox_filter(&mut self, filter: Filter, cx: &mut Context<'_, Self>) {
        self.inbox.filter = filter;
        self.inbox.stale = true;
        self.inbox_acted(cx);
        if let Some(at) = self.inbox.selected {
            self.inbox
                .scroll
                .scroll_to_item(at, ScrollStrategy::Nearest);
        }
    }

    /// `notifications::ToggleRead`.
    pub(super) fn toggle_inbox_read(&mut self, cx: &mut Context<'_, Self>) {
        self.inbox.show_read = !self.inbox.show_read;
        self.inbox.stale = true;
        self.inbox_acted(cx);
    }

    /// Whether the room of a row can be marked read.
    pub(super) fn inbox_marks(&self, line: Line) -> bool {
        self.inbox.lines.iter().any(|room| {
            matches!(room, Line::Room { at, invited: false, unread: true, .. }
                if *at == line.place())
        })
    }

    /// `notifications::MarkRead`: marks the room of `named`, or of the
    /// selected row, read through its own account.
    pub(super) fn mark_inbox_read(&mut self, named: Option<u64>, cx: &mut Context<'_, Self>) {
        let chosen = match named {
            Some(key) => {
                self.refresh_inbox();
                self.inbox_place(Some(key), None)
                    .and_then(|at| self.inbox.lines.get(at).copied())
                    .ok_or(LEFT)
            }
            None => self.chosen_line(),
        };
        let place = match chosen {
            Ok(line) => Some(line.place()),
            Err(refused) => {
                self.status = Some(refused.into());
                cx.notify();
                return;
            }
        };
        let line = place.and_then(|place| {
            let mut lines = self.inbox.lines.iter();
            lines.find(|line| matches!(line, Line::Room { at, .. } if *at == place))
        });
        let refused = match line {
            None => Some("Refused: nothing is selected in the inbox"),
            Some(Line::Room { invited: true, .. }) => {
                Some("Refused: an invitation has nothing to read")
            }
            Some(Line::Room { unread: false, .. }) => Some("Refused: the room is read"),
            Some(_) => None,
        };
        if let Some(refused) = refused {
            self.status = Some(refused.into());
        } else if let Some(place) = place {
            self.status = None;
            if let Some(marking) = self.mark_rooms(place.0, vec![place.1], None, cx) {
                marking.detach();
            }
        }
        cx.notify();
    }

    /// Marks one room read through its own account, and says so once its
    /// receipts are out.
    pub(super) fn mark_room_read(
        &mut self,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(marking) = self.mark_rooms(account, vec![room], None, cx) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            if marking.await == 0 {
                let _told = this.update(cx, |ws, cx| {
                    ws.status = Some("The room is marked read".into());
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Asks one account for the receipts of rooms of its own, and takes what
    /// they cover out of the inbox once they are out. With `turn` the
    /// account sends nothing until it is told. The task ends when the
    /// account has done them all, with how many it could not do.
    fn mark_rooms(
        &mut self,
        account: usize,
        rooms: Vec<RoomKey>,
        turn: Option<oneshot::Receiver<()>>,
        cx: &mut Context<'_, Self>,
    ) -> Option<Task<usize>> {
        let rooms: Vec<RoomKey> = rooms
            .into_iter()
            .filter(|room| !self.inbox.is_marking((account, *room)))
            .collect();
        let model = self.accounts.get(account).filter(|m| !m.removed)?;
        if rooms.is_empty() {
            return None;
        }
        let (done, mut answers) = mpsc::unbounded_channel();
        let command = MarkRead {
            rooms: rooms
                .iter()
                .map(|room| ReadRoom {
                    room: *room,
                    threads: self.inbox.open_threads((account, *room)),
                })
                .collect(),
            turn,
            done,
        };
        if model.handle.command(Command::MarkRead(command)).is_err() {
            self.status = Some("Refused: the account has stopped".into());
            cx.notify();
            return None;
        }
        self.inbox
            .marking
            .extend(rooms.iter().map(|room| (account, *room)));
        Some(cx.spawn(async move |this, cx| {
            let mut failed = 0_usize;
            while let Some(marked) = answers.recv().await {
                failed += usize::from(marked.read.is_none());
                let told = this.update(cx, |ws, cx| ws.room_marked(account, &marked, cx));
                if told.is_err() {
                    return failed;
                }
            }
            // An actor that stopped answers nothing more.
            let _told = this.update(cx, |ws, cx| {
                for room in &rooms {
                    failed += usize::from(ws.inbox.marking.remove(&(account, *room)));
                }
                if failed > 0 {
                    let text = match failed {
                        1 => "One room could not be marked read".to_owned(),
                        n => format!("{n} rooms could not be marked read"),
                    };
                    ws.status = Some(StatusLine::failed(text));
                    ws.data_revision += 1;
                    cx.notify();
                }
            });
            failed
        }))
    }

    /// The receipts of one room went out, or did not. Only what they cover
    /// is read: a message that arrived meanwhile stays.
    fn room_marked(&mut self, account: usize, marked: &Marked, cx: &mut Context<'_, Self>) {
        // Of an account removed meanwhile nothing is kept.
        if self.inbox.marking.remove(&(account, marked.room)) {
            for (part, at) in marked.read.iter().flatten() {
                self.inbox.read_up_to(account, marked.room, *part, *at);
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `notifications::MarkAllRead`: asks before it marks the rooms the
    /// core names (IB-9).
    pub(super) fn ask_mark_all(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.refresh_inbox();
        let refused = if self.inbox.taking_turns {
            Some("Refused: the rooms are being marked read")
        } else if self.inbox.markable.is_empty() {
            Some("Refused: the inbox shows no unread room")
        } else {
            None
        };
        if let Some(refused) = refused {
            self.status = Some(refused.into());
            cx.notify();
            return;
        }
        // The question is drawn in the inbox.
        self.open_inbox(window, cx);
        self.inbox.asking = Some(self.inbox.markable.clone());
        self.data_revision += 1;
        cx.notify();
    }

    /// `notifications::CancelMarkAll`.
    pub(super) fn cancel_mark_all(&mut self, cx: &mut Context<'_, Self>) {
        self.inbox.asking = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// `notifications::ConfirmMarkAll`: marks the rooms the question names
    /// read. One account's go at once; several accounts take turns, by the
    /// core's `fan_out_schedule` from a fresh seed of the operating system's
    /// for each, each once the one before is done and its own gap is over
    /// (D11, TM-1 to TM-4). Every account chooses at once, in its own store,
    /// what its receipts name, so that a message which arrives during the
    /// others' turns stays unread. An account no seed can be drawn for sends
    /// nothing.
    pub(super) fn confirm_mark_all(&mut self, cx: &mut Context<'_, Self>) {
        let Some(places) = self.inbox.asking.take() else {
            self.status = Some(StatusLine::refused("Refused: no question is waiting"));
            cx.notify();
            return;
        };
        self.status = None;
        let mut accounts: Vec<(usize, Vec<RoomKey>)> = Vec::new();
        for (account, room) in places {
            match accounts.iter_mut().find(|(of, _)| *of == account) {
                Some((_, rooms)) => rooms.push(room),
                None => accounts.push((account, vec![room])),
            }
        }
        if let [(account, rooms)] = accounts.as_slice() {
            if let Some(marking) = self.mark_rooms(*account, rooms.clone(), None, cx) {
                self.take_turns(vec![(0, None, marking)], cx);
            }
            self.inbox_acted(cx);
            return;
        }
        let mut draws = Vec::new();
        let mut waiting: Vec<(u128, usize, Vec<RoomKey>)> = Vec::new();
        for (account, rooms) in accounts {
            let raw = self.accounts.get(account).map(|m| m.acct.as_u128());
            let seed = kyubi_matrix::storage::keys::random_seed();
            let (Some(raw), Ok(seed)) = (raw, seed) else {
                self.status = Some(StatusLine::failed(
                    "No randomness to space the accounts' receipts: some rooms stay unread",
                ));
                continue;
            };
            draws.push(Draw {
                account: kyubi_core::key_pool::AcctId::new(raw),
                seed,
            });
            waiting.push((raw, account, rooms));
        }
        let bounds = GapBounds {
            min: FAN_OUT_MIN_GAP_MS,
            max: FAN_OUT_MAX_GAP_MS,
        };
        let turns: Vec<Turn> = fan_out_schedule(&draws, bounds)
            .into_iter()
            .filter_map(|step| {
                let at = waiting
                    .iter()
                    .position(|(raw, ..)| *raw == step.account.raw())?;
                let (_, account, rooms) = waiting.swap_remove(at);
                let (go, turn) = oneshot::channel();
                let marking = self.mark_rooms(account, rooms, Some(turn), cx)?;
                Some((step.wait, Some(go), marking))
            })
            .collect();
        self.take_turns(turns, cx);
        self.inbox_acted(cx);
    }

    /// Lets the accounts send one after another, each after its gap.
    fn take_turns(&mut self, turns: Vec<Turn>, cx: &mut Context<'_, Self>) {
        self.inbox.taking_turns = true;
        cx.spawn(async move |this, cx| {
            for (wait, go, marking) in turns {
                if let Some(go) = go {
                    cx.background_executor()
                        .timer(Duration::from_millis(u64::from(wait)))
                        .await;
                    // The window is gone: what waits is called off.
                    if this.upgrade().is_none() {
                        return;
                    }
                    let _told = go.send(());
                }
                let _told_of = marking.await;
            }
            let _told = this.update(cx, |ws, cx| {
                ws.inbox.taking_turns = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// The room list's entry of a row's room.
    pub(super) fn inbox_entry(&self, at: Place) -> Option<&RoomEntry> {
        self.accounts
            .get(at.0)?
            .rooms
            .iter()
            .find(|entry| entry.room == at.1)
    }

    /// What a room's line shows of its latest message: only where none of
    /// its messages is listed.
    pub(super) fn inbox_latest(&self, line: Line) -> Option<LatestLine> {
        let Line::Room {
            at,
            invited: false,
            listed: 0,
            ..
        } = line
        else {
            return None;
        };
        let latest = self.inbox_entry(at)?.latest.as_ref()?;
        Some(LatestLine::of(latest))
    }

    /// The inbox's view model.
    pub(super) fn inbox_snap(&self) -> InboxSnap {
        let rows = self.inbox.lines.iter().map(|line| {
            let (account, room) = line.place();
            let entry = self.inbox_entry(line.place());
            let row = InboxRowSnap {
                kind: "room",
                account: account + 1,
                room: room.0,
                message: None,
                name: entry.map_or_else(String::new, |entry| entry.name.clone()),
                text: self.inbox_latest(*line).map(|line| line.said()),
                unread: entry.map_or(0, |entry| entry.messages),
                mention: false,
                thread: false,
                read: false,
            };
            match *line {
                Line::Room {
                    invited,
                    unread,
                    mention,
                    ..
                } => InboxRowSnap {
                    kind: if invited { "invitation" } else { "room" },
                    mention,
                    read: !unread,
                    ..row
                },
                Line::Note {
                    event,
                    mention,
                    thread,
                    read,
                    ..
                } => {
                    let said = self.inbox.text(event);
                    InboxRowSnap {
                        kind: "message",
                        message: Some(event),
                        name: said.map_or_else(String::new, NoteText::sender_label),
                        text: said.map(|said| said.shown().to_owned()),
                        unread: 0,
                        mention,
                        thread,
                        read,
                        ..row
                    }
                }
            }
        });
        InboxSnap {
            filter: filter_name(self.inbox.filter).0,
            show_read: self.inbox.show_read,
            waiting: self.inbox.waiting.0,
            rows: rows.collect(),
            selected: self.inbox.selected,
            asking: self.inbox.asking.as_ref().map(Vec::len),
        }
    }
}
