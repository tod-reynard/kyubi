// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The inbox
//! ([D430, D431, D433 to D435](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, The inbox](../../../../docs/ui-and-keyboard.md#the-inbox);
//! [verification.md §110](../../../../docs/verification.md#110-the-inbox)):
//! the messages that would have notified, of every account of the window's
//! profile, under their rooms, and the invitations.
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
//!   another device, each once, when it comes. A message that was read
//!   before it was heard of comes with that said ([`NotifyFacts::read`]).
//!   What was deleted is kept, for a message that arrives after it.
//! - **What waited before the session started** each account looks for
//!   after its first sync, and further back when the user asks (D434,
//!   `kyubi_matrix::account::look`), in one room or, as a task
//!   (`look_rooms.rs`, D1244), in all that it did not look through.
//! - **The rooms** are the room lists' entries. The list drawn is made again
//!   before a frame, and before an action that reads it, once something it
//!   rests on changed ([`Workspace::refresh_inbox`]).
//! - **Being put out of a room** is a message of its own (D438), which
//!   comes with the account's list ([`Workspace::inbox_put_out`]). The room
//!   is in no room list any more, so its entry comes from there, too. The
//!   bans from rooms the account was never in are listed at the end, on a
//!   folded line of their own (D439, `other_bans.rs`).
//! - **Marking rooms read** is asked of each room's own account. Several at
//!   once are a task (`read_rooms.rs`).
//!
//! Nothing here is written to disk (Q730). How it is drawn is
//! `inbox_view.rs`, and how a message is opened `landing.rs`.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet, VecDeque};

use gpui::{
    App, Context, InteractiveElement, ScrollStrategy, Task, UniformListScrollHandle, Window,
};
use kyubi_core::inbox::handed::handed_on;
use kyubi_core::inbox::look::further_after;
use kyubi_core::inbox::parts::{notes_on, rooms_on};
use kyubi_core::inbox::unloaded::{not_loaded, unchecked};
use kyubi_core::inbox::{
    self, Filter, GROUP_NOTES, Group, InboxRoom, MAX_NOTES, Note, Receipt, Row, Tab,
    Turn as Turned, View, Waiting,
};
use kyubi_core::layout::{AcctRef, Axis, OpenKind, Side};
use kyubi_core::levels::Level;
use kyubi_core::levels::everyone::RoomMentions;
use kyubi_core::moderation::Act;
use kyubi_core::navigator::Step;
use kyubi_core::notify::{EventFacts, SharedEvent};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::look::{LookEnd, LookEvent, LookFurther};
use kyubi_matrix::account::mark_read::{MarkRead, Marked, ReadRoom};
use kyubi_matrix::account::notify::{NotifyFacts, ReadPart};
use kyubi_matrix::account::put_out::OutOf;
use kyubi_matrix::account::rows::{Membership, RoomActivity, RoomEntry, RoomKey, UserKey};
use kyubi_matrix::account::steer::Stop;
use kyubi_settings::groups::DirectCounts;
use tokio::sync::{mpsc, oneshot};

use super::inbox_requests::reason_of;
use super::look_rooms::unchecked_words;
use super::navigator::OpenRoom;
use super::other_bans::{BansUi, ban_words, bans_words};
use super::own_deleted::Standing;
use super::people::{UNNAMED_PERSON, label_of, plain_name};
use super::read_rooms::UNDER_WAY;
use super::status::StatusLine;
use super::{Workspace, labels, landing, put_out};
use crate::accounts::room_label;
use crate::notify::actions::{self, FilterArg, RowArg, Select, SplitArg, TabArg};
use crate::views::ViewKind;

/// An (account, room), the account by its index.
pub(super) type Place = (usize, RoomKey);

/// Said where the row to act on has left the list since it was drawn.
const LEFT: &str = "Refused: the inbox no longer lists that";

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

/// How an account marks rooms read ([`MarkRead`]).
#[derive(Default)]
pub(super) struct Marks {
    /// It sends nothing until it is told.
    pub(super) turn: Option<oneshot::Receiver<()>>,
    /// Pauses or ends it.
    pub(super) stop: Option<Stop>,
    /// Whether they are read for this account only (D1249).
    pub(super) alone: bool,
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
    /// What it is.
    pub(super) says: Says,
}

/// What a message's row is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Says {
    /// A message of a room.
    Message,
    /// That the account was put out of the room (D438). The sender is who did
    /// it, empty where nobody is named.
    PutOut,
    /// That somebody else, the sender, deleted messages of the account's
    /// (D1081).
    Deleted,
}

impl NoteText {
    /// What somebody did to the account, by their name, or their user ID where
    /// it is not `named`.
    pub(super) const fn of_others_act(
        sender: String,
        named: bool,
        text: String,
        says: Says,
    ) -> Self {
        Self {
            sender,
            named,
            text,
            encrypted: false,
            says,
        }
    }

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
        if self.says == Says::PutOut && self.sender.is_empty() {
            return String::new();
        }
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
        /// How many of its messages are unread, listed or not.
        waits: usize,
        /// How many of its unread messages mention the account.
        mentions: usize,
        /// The number of the message it opens at, if it has one.
        opens: Option<u64>,
    },
    /// A message under its room's line.
    Note {
        at: Place,
        /// The window's number for the event.
        event: u64,
        mention: bool,
        /// Whether it is to everyone in the room, and to nobody else.
        everyone: bool,
        /// Whether it is a reply in a thread.
        thread: bool,
        /// Whether it counts as read.
        read: bool,
        /// Its time, in milliseconds since the Unix epoch.
        time: u64,
    },
    /// Shows the messages of a room that are not listed, or only the newest
    /// again.
    More {
        at: Place,
        /// How many are not listed; 0 where all are.
        more: usize,
    },
    /// Says how many unread messages of a room are not loaded, and looks for
    /// them (D1244).
    Older {
        at: Place,
        /// How many, as its account counts them.
        missing: u64,
        /// Whether the account is looking.
        looking: bool,
    },
    /// Says how many rooms were not looked through to where the user stopped
    /// reading, and looks through them (D1244).
    Unchecked {
        /// How many.
        count: usize,
        /// Whether that is under way.
        checking: bool,
    },
    /// The folded line of the bans from rooms the accounts were never in.
    Bans {
        /// How many it lists.
        count: usize,
        /// How many of them the user has not seen.
        unseen: usize,
        /// Whether they stand under it.
        open: bool,
    },
    /// One of these bans.
    Ban {
        at: Place,
        /// Whether the user has seen it.
        read: bool,
        /// Its time, in milliseconds since the Unix epoch.
        time: u64,
    },
    /// Somebody who asks to join a room, which `at` may answer (D742).
    Request {
        at: Place,
        /// Who asks, by their interned key.
        user: UserKey,
        /// The profile's numbers for the room and the person, the same
        /// whichever account answers.
        shared: (u64, u64),
        /// When they asked, in milliseconds since the Unix epoch.
        time: u64,
    },
}

impl Line {
    /// The room the row is of, but for a line that is of many.
    pub(super) const fn place(self) -> Option<Place> {
        match self {
            Self::Room { at, .. }
            | Self::Note { at, .. }
            | Self::More { at, .. }
            | Self::Older { at, .. }
            | Self::Ban { at, .. }
            | Self::Request { at, .. } => Some(at),
            Self::Bans { .. } | Self::Unchecked { .. } => None,
        }
    }

    /// Whether the row is an invitation, to a room the account is not in.
    pub(super) const fn is_invitation(self) -> bool {
        matches!(self, Self::Room { invited: true, .. })
    }

    /// What the row is of.
    const fn subject(self) -> RowOf {
        let (place, event, row, user) = match self {
            Self::Room { at, .. } | Self::Ban { at, .. } => (Some(at), None, None, None),
            Self::Note { at, event, .. } => (Some(at), Some(event), None, None),
            Self::More { at, .. } => (Some(at), None, Some(RowArg::More), None),
            Self::Older { at, .. } => (Some(at), None, Some(RowArg::Older), None),
            Self::Bans { .. } => (None, None, Some(RowArg::Bans), None),
            Self::Unchecked { .. } => (None, None, Some(RowArg::Unchecked), None),
            Self::Request { at, user, .. } => (Some(at), None, None, Some(user)),
        };
        RowOf {
            place,
            event,
            row,
            user,
        }
    }

    /// The row as the core follows the selection by.
    fn row(self) -> Option<Row> {
        Some(match self {
            Self::Room { at, .. } | Self::Ban { at, .. } => Row::Room {
                account: acct_ref(at.0)?,
                room: at.1.0,
            },
            Self::Note { event, .. } => Row::Note { event },
            Self::Bans { .. } => Row::Bans,
            Self::Unchecked { .. } => Row::Unchecked,
            Self::Request {
                shared: (room, user),
                ..
            } => Row::Request { room, user },
            Self::More { at, .. } => Row::More {
                account: acct_ref(at.0)?,
                room: at.1.0,
            },
            Self::Older { at, .. } => Row::Older {
                account: acct_ref(at.0)?,
                room: at.1.0,
            },
        })
    }
}

/// What a row is of.
#[derive(Clone, Copy, PartialEq, Eq)]
struct RowOf {
    /// Its room.
    place: Option<Place>,
    /// The message, for a message's row.
    event: Option<u64>,
    /// Which other row of the room it is.
    row: Option<RowArg>,
    /// Who asks to join the room, for their row.
    user: Option<UserKey>,
}

/// What the list was made from beside what marks it out of date: for each
/// account whether it is removed and how many rooms it lists.
type Seen = Vec<(bool, usize)>;

/// What the open question before "Mark all read" names.
pub(super) struct Asking {
    /// The rooms, which are marked read on the homeserver.
    pub(super) rooms: Vec<Place>,
}

/// What the window keeps of the inbox.
pub(super) struct InboxUi {
    /// The messages held, the latest first: the core's list.
    notes: Vec<Note>,
    /// What their rows say, by number.
    texts: HashMap<u64, NoteText>,
    /// The entries of deleted messages that the rows were made with, by number
    /// (D1081). They are no part of `notes`.
    standing: HashMap<u64, Standing>,
    numbers: Numbers,
    /// The latest events that were deleted, for a message that arrives
    /// after its deletion.
    deleted: VecDeque<u64>,
    /// The held messages that are to everyone in their room alone (D506), by
    /// the account that heard them, and whether each notifies in a room set
    /// to mentions where such a one is an ordinary message.
    to_everyone: HashMap<(u32, u64), bool>,
    /// What each account said of its rooms beside their entries.
    activity: HashMap<Place, RoomActivity>,
    /// The tab shown, and which messages the first one lists (D437). Only
    /// the core's step changes it.
    view: View,
    /// The rows and the selection of the other tabs, as they were left.
    left: Vec<(Tab, Vec<Line>, Option<usize>)>,
    /// The rows of the tab shown, in order.
    pub(super) lines: Vec<Line>,
    /// The selected row's place in `lines`.
    selected: Option<usize>,
    /// The rooms "Mark all read" would cover now, in order.
    markable: Vec<Place>,
    /// Those of them for which receipts are sent (IB-38).
    receives: Vec<Place>,
    /// How many messages wait, whatever the filter, and whether a mention
    /// does.
    messages: Waiting,
    /// How many invitations do.
    invites: Waiting,
    /// Whether the number of the messages has a mention's look for a direct
    /// chat among them (NL-15).
    calls: bool,
    /// How many people ask to join a room.
    requests: Waiting,
    /// How many removals, bans and deletions the user has not seen (D1247).
    removals: Waiting,
    /// The rooms whose messages are all listed, as the user asked.
    whole: HashSet<Place>,
    /// The rooms of which older messages may be unread, each with the time
    /// from which a look would go on.
    further: HashMap<Place, u64>,
    /// How many rooms each account has still to look through, where any.
    to_look: HashMap<usize, usize>,
    /// The rooms the user asked to look further back in, until they were.
    looking: HashSet<Place>,
    /// The rooms that the line of those not looked through is about, in order
    /// (IB-44).
    pub(super) unchecked: Vec<Place>,
    /// Whether the rows are out of date.
    stale: bool,
    seen: Seen,
    /// The folded line of bans (D439).
    pub(super) bans: BansUi,
    /// The open question before "Mark all read".
    pub(super) asking: Option<Asking>,
    /// The rooms whose receipts are on their way, or wait for their
    /// account's turn.
    marking: HashSet<Place>,
    /// The rooms whose last receipts did not go out.
    unmarked: HashSet<Place>,
    pub(super) scroll: UniformListScrollHandle,
}

const NONE_WAITS: Waiting = Waiting {
    count: 0,
    mention: false,
};

impl Default for InboxUi {
    fn default() -> Self {
        Self {
            notes: Vec::new(),
            texts: HashMap::new(),
            standing: HashMap::new(),
            to_everyone: HashMap::new(),
            numbers: Numbers::default(),
            deleted: VecDeque::new(),
            activity: HashMap::new(),
            view: View {
                tab: Tab::Messages,
                filter: Filter::All,
                show_read: false,
            },
            left: Vec::new(),
            lines: Vec::new(),
            selected: None,
            markable: Vec::new(),
            receives: Vec::new(),
            messages: NONE_WAITS,
            invites: NONE_WAITS,
            calls: false,
            requests: NONE_WAITS,
            removals: NONE_WAITS,
            whole: HashSet::new(),
            further: HashMap::new(),
            to_look: HashMap::new(),
            looking: HashSet::new(),
            unchecked: Vec::new(),
            stale: true,
            seen: Vec::new(),
            bans: BansUi::default(),
            asking: None,
            marking: HashSet::new(),
            unmarked: HashSet::new(),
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
        .on_action(cx.listener(|this, a: &Select, _, cx| {
            this.select_inbox_row(a, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::ShowMore, w, cx| {
            this.show_more_in_inbox(a.room, w, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::LetIn, w, cx| {
            this.answer_in_inbox(Act::Invite, w, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::TurnDown, w, cx| {
            this.answer_in_inbox(Act::Remove, w, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::BanAsker, w, cx| {
            this.answer_in_inbox(Act::Ban, w, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::ToggleBans, _, cx| this.toggle_bans(cx)))
        .on_action(cx.listener(|this, a: &actions::LookFurther, _, cx| {
            this.look_further(a.room, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::CheckRooms, _, cx| this.look_through_rooms(cx)))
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
        .on_action(cx.listener(|this, a: &actions::MarkReadAlone, _, cx| {
            this.mark_inbox_read_as(a.room, true, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::OpenAs, w, cx| {
            this.open_inbox_row_as(a.account, w, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::MarkAllRead, w, cx| this.ask_mark_all(w, cx)))
        .on_action(cx.listener(|this, _: &actions::ConfirmMarkAll, _, cx| {
            this.confirm_mark_all(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::CancelMarkAll, _, cx| {
            this.cancel_mark_all(cx);
        }))
        .on_action(cx.listener(|this, a: &actions::SetTab, w, cx| {
            this.turn_inbox(Turned::Tab(tab_of(a.tab)), cx);
            this.open_inbox(w, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::NextTab, _, cx| {
            this.turn_inbox(Turned::NextTab, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::PrevTab, _, cx| {
            this.turn_inbox(Turned::PrevTab, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::SetFilter, _, cx| {
            this.turn_inbox(Turned::Filter(filter_of(a.filter)), cx);
        }))
        .on_action(cx.listener(|this, _: &actions::NextFilter, _, cx| {
            this.turn_inbox(Turned::NextFilter, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::PrevFilter, _, cx| {
            this.turn_inbox(Turned::PrevFilter, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::ToggleRead, _, cx| {
            this.turn_inbox(Turned::ShowRead, cx);
        }))
}

/// The layout's account of an index.
pub(super) fn acct_ref(account: usize) -> Option<AcctRef> {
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
    }
}

/// A tab's name, as an action's argument and a snapshot have it, and as it
/// reads.
pub(super) const fn tab_name(tab: Tab) -> (&'static str, &'static str) {
    match tab {
        Tab::Messages => ("messages", "Messages"),
        Tab::Invites => ("invites", "Invites"),
        Tab::Requests => ("requests", "Requests"),
        Tab::Removals => ("removals", "Removals"),
    }
}

const fn tab_of(arg: TabArg) -> Tab {
    match arg {
        TabArg::Messages => Tab::Messages,
        TabArg::Invites => Tab::Invites,
        TabArg::Requests => Tab::Requests,
        TabArg::Removals => Tab::Removals,
    }
}

/// What the row that looks for a room's older messages says.
pub(super) fn older_words(missing: u64, looking: bool) -> String {
    let (messages, them) = if missing == 1 {
        ("message", "it")
    } else {
        ("messages", "them")
    };
    if looking {
        format!("Looking for {missing} unread {messages}\u{2026}")
    } else {
        format!("{missing} unread {messages} not loaded. Look for {them}")
    }
}

/// `text` on one line.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The view model of the inbox.
#[derive(Debug)]
pub struct InboxSnap {
    /// The tab shown: `notifications`, `invites` or `requests`.
    pub tab: &'static str,
    /// Which messages the first tab lists: `all`, `mentions`, `direct` or
    /// `threads`.
    pub filter: &'static str,
    /// Whether the messages already read are listed.
    pub show_read: bool,
    /// How many messages, invitations, requests to join and removals wait,
    /// whatever the tab and the filter.
    pub waiting: usize,
    /// How many of them are invitations.
    pub invites: usize,
    /// How many of them are requests to join.
    pub requests: usize,
    /// How many of them are removals, bans and deleted messages.
    pub removals: usize,
    /// How many rooms are still to be looked through for older messages.
    pub to_look: usize,
    /// The rows, in order.
    pub rows: Vec<InboxRowSnap>,
    /// The selected row's position in `rows`.
    pub selected: Option<usize>,
    /// How many rooms the open question would mark read.
    pub asking: Option<usize>,
    /// The question about an invitation, where one is open.
    pub leaving: Option<Box<super::LeavingSnap>>,
}

/// One row of the inbox. No room, event or user ID.
#[derive(Debug)]
pub struct InboxRowSnap {
    /// `room`, `invitation`, `message`, `put_out` for having been removed or
    /// banned, `deleted` for own messages that somebody else deleted, `more`,
    /// `older`, `unchecked` for the line of the rooms that were not looked
    /// through, `bans` for the folded line of bans from rooms one was never
    /// in, `ban` for one of these, or `request` for somebody who asks to join
    /// a room.
    pub kind: &'static str,
    /// The account's position, from 1; 0 for a line that is of all: the bans
    /// and the rooms not looked through.
    pub account: usize,
    /// The room's interned key; 0 for a line that is of all.
    pub room: u64,
    /// The message's number, for a message.
    pub message: Option<u64>,
    /// The interned key of who asks to join, for a request.
    pub user: Option<u64>,
    /// The room's name, the sender's for a message, or that of who asks to
    /// join.
    pub name: String,
    /// The message's text, who invited and what is known of them, the reason
    /// somebody gives for asking to join, or what a line says.
    pub text: Option<String>,
    /// A room's unread messages, how many a row would show more, how many are
    /// not loaded, how many rooms were not looked through, or how many of the
    /// bans were not seen.
    pub unread: u64,
    /// Whether it mentions the account, or a room's unread messages do.
    pub mention: bool,
    /// Whether the message is to everyone in the room, and to the account
    /// only so.
    pub everyone: bool,
    /// Whether the message is a reply in a thread.
    pub thread: bool,
    /// Whether it counts as read.
    pub read: bool,
}

impl InboxUi {
    pub(super) const fn tab(&self) -> Tab {
        self.view.tab
    }

    /// How many wait on a tab, and whether a mention does.
    pub(super) const fn waits_on(&self, tab: Tab) -> Waiting {
        match tab {
            Tab::Messages => self.messages,
            Tab::Invites => self.invites,
            Tab::Requests => self.requests,
            Tab::Removals => self.removals,
        }
    }

    /// What the row that shows a room's other messages says; `more` is how
    /// many they are, 0 where all are listed. On the tab of requests it is
    /// about people.
    pub(super) fn more_words(&self, more: usize) -> String {
        match more {
            0 => "Show fewer".to_owned(),
            n if self.view.tab == Tab::Requests => format!("Show {n} more who ask to join"),
            n => format!("Show {n} more"),
        }
    }

    pub(super) const fn filter(&self) -> Filter {
        self.view.filter
    }

    pub(super) const fn shows_read(&self) -> bool {
        self.view.show_read
    }

    pub(super) const fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Whether the number of messages has a mention's look, though none of them
    /// needs to be one (D1245).
    pub(super) const fn calls(&self) -> bool {
        self.calls
    }

    /// How many messages, invitations, requests to join and removals wait, and
    /// whether a mention does.
    pub(super) fn waiting(&self) -> Waiting {
        inbox::waiting_in_all(&[self.messages, self.invites, self.requests, self.removals])
    }

    /// Whether rooms were not looked through back to where the user stopped
    /// reading.
    pub(super) fn reaches_not_back(&self) -> bool {
        !self.further.is_empty()
    }

    /// Those of `rooms` that were not looked through so far.
    pub(super) fn short_of(&self, rooms: &[Place]) -> Vec<Place> {
        let short = rooms.iter().filter(|at| self.further.contains_key(at));
        short.copied().collect()
    }

    /// How many rooms are still to be looked through for older messages.
    pub(super) fn to_look(&self) -> usize {
        self.to_look.values().sum()
    }

    /// How the looks of an account for older messages stand (D434).
    pub(super) fn looks(&mut self, account: usize, event: LookEvent) {
        match event {
            LookEvent::Waiting(0) => {
                self.to_look.remove(&account);
            }
            LookEvent::Waiting(rooms) => {
                self.to_look.insert(account, rooms);
            }
            LookEvent::Looked { room, further } => {
                let at = (account, room);
                self.looking.remove(&at);
                match further {
                    Some(from) => self.further.insert(at, from),
                    None => self.further.remove(&at),
                };
            }
        }
        self.stale = true;
    }

    /// Whether "Mark all read" would cover a room now.
    pub(super) fn can_mark(&self) -> bool {
        !self.markable.is_empty() || !self.bans.unseen().is_empty()
    }

    /// The receipts of a room are not on their way any more. Whether they
    /// were, and nobody has said what became of them: then it stays unread.
    pub(super) fn marks_end(&mut self, at: Place) -> bool {
        let open = self.marking.remove(&at);
        if open {
            self.unmarked.insert(at);
        }
        open
    }

    /// Whether the receipts of a room are on their way.
    pub(super) fn is_marking(&self, at: Place) -> bool {
        self.marking.contains(&at)
    }

    /// Whether the last receipts of a room did not go out.
    pub(super) fn is_unmarked(&self, at: Place) -> bool {
        self.unmarked.contains(&at)
    }

    /// What a message's row says.
    pub(super) fn text(&self, event: u64) -> Option<&NoteText> {
        let standing = || self.standing.get(&event).map(|entry| &entry.text);
        self.texts.get(&event).or_else(standing)
    }

    /// The entry of deleted messages of a number, where it is one's.
    pub(super) fn standing(&self, number: u64) -> Option<&Standing> {
        self.standing.get(&number)
    }

    /// The messages held, without such entries.
    pub(super) fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// The number of an event.
    pub(super) fn number(&mut self, event: SharedEvent) -> u64 {
        self.numbers.number(event)
    }

    /// Changes the held messages by one of the core's calls.
    fn change(&mut self, by: impl FnOnce(Vec<Note>) -> Vec<Note>) {
        self.notes = by(std::mem::take(&mut self.notes));
        let held: HashSet<u64> = self.notes.iter().map(|note| note.event).collect();
        self.texts.retain(|event, _| held.contains(event));
        self.to_everyone
            .retain(|(_, event), _| held.contains(event));
        self.stale = true;
    }

    /// A receipt for `part` of a room, as the core names it.
    fn receipt(&mut self, part: ReadPart) -> Receipt {
        match part {
            ReadPart::Whole => Receipt::Whole,
            ReadPart::Main => Receipt::Main,
            ReadPart::Thread(root) => Receipt::Thread(self.numbers.number(root)),
        }
    }

    /// The account's own receipt moved: the messages it covers are read.
    fn read_up_to(&mut self, account: usize, room: RoomKey, receipt: Receipt, at: u64) {
        let Some(acct) = acct_ref(account) else {
            return;
        };
        self.further.retain(|place, from| {
            *place != (account, room) || further_after(true, *from, receipt, at)
        });
        self.change(|notes| inbox::receipt_seen(notes, acct, room.0, receipt, at));
    }

    /// The event of number `number`.
    pub(super) fn shared_event(&self, number: u64) -> Option<SharedEvent> {
        self.numbers.event(number)
    }

    /// The number of `event`, where it has one.
    pub(super) fn known_number(&self, event: SharedEvent) -> Option<u64> {
        self.numbers.of.get(&(event.room, event.id)).copied()
    }

    /// The event of number `event` was deleted.
    fn deleted(&mut self, event: u64) {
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
    fn heard_activity(&mut self, account: usize, rooms: Vec<(RoomKey, RoomActivity)>) {
        for (room, activity) in rooms {
            self.activity.insert((account, room), activity);
        }
        self.stale = true;
    }

    /// The room lists changed.
    pub(super) const fn rooms_changed(&mut self) {
        self.stale = true;
    }

    /// The actor of account `account` has ended: none of its looks goes on.
    pub(super) fn looks_gone(&mut self, account: usize) {
        self.looking.retain(|(of, _)| *of != account);
        self.stale = true;
    }

    /// An account was removed.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.whole.retain(|(of, _)| *of != account);
        self.further.retain(|(of, _), _| *of != account);
        self.to_look.remove(&account);
        self.looking.retain(|(of, _)| *of != account);
        self.activity.retain(|(of, _), _| *of != account);
        self.unmarked.retain(|(of, _)| *of != account);
        self.marking.retain(|(of, _)| *of != account);
        if let Some(asking) = self.asking.as_mut() {
            asking.rooms.retain(|(of, _)| *of != account);
        }
        self.asking.take_if(|asking| asking.rooms.is_empty());
        self.left.clear();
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
            && !self.whole.iter().any(|(of, _)| *of == account)
            && !self.further.keys().any(|(of, _)| *of == account)
            && !self.to_look.contains_key(&account)
            && !self.looking.iter().any(|(of, _)| *of == account)
            && !self.activity.keys().any(|(of, _)| *of == account)
            && !self.marking.iter().any(|(of, _)| *of == account)
            && !self.standing.values().any(|entry| entry.account == account)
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
    /// Account `account`'s own receipt moved: what it covers is read, in the
    /// inbox and in the room's number.
    pub(super) fn read_up_to(&mut self, account: usize, room: RoomKey, part: ReadPart, at: u64) {
        let receipt = self.inbox.receipt(part);
        self.inbox.read_up_to(account, room, receipt, at);
        if let (Some(acct), Some(model)) = (acct_ref(account), self.accounts.get_mut(account)) {
            model.heard.read(acct, room, receipt, at);
        }
    }

    /// Takes away the desktop's notification of an event that was deleted.
    pub(super) fn dismiss_deleted(&mut self, event: SharedEvent, cx: &App) {
        let of = self.notifier.of_messages(|shown| shown == event);
        self.notifier.dismiss(&of, cx);
    }

    /// An event was deleted, for every account that heard it.
    pub(super) fn note_deleted(&mut self, event: SharedEvent) {
        let event = self.inbox.numbers.number(event);
        self.inbox.deleted(event);
        for model in &mut self.accounts {
            model.heard.forget(event);
        }
    }

    /// What account `account` said of its rooms beside their entries.
    pub(super) fn heard_activity(&mut self, account: usize, rooms: Vec<(RoomKey, RoomActivity)>) {
        if let Some(model) = self.accounts.get_mut(account) {
            for (room, activity) in &rooms {
                if activity.silenced {
                    model.silenced.insert(*room);
                } else {
                    model.silenced.remove(room);
                }
            }
        }
        self.inbox.heard_activity(account, rooms);
    }

    /// An account's push rules flagged an event: the inbox holds it where
    /// the core lists it (IB-1), and the account where it heard it (HN-1).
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
        let number = self.inbox.numbers.number(facts.event);
        if !inbox::listed(&event, facts.settings, &facts.own) {
            // It may have been, before the account had its key.
            let held = self.inbox.notes.iter().find(|note| note.event == number);
            if held.is_some_and(|note| note.account == acct) {
                self.inbox
                    .change(|notes| inbox::note_removed(notes, number));
            }
            if let Some(model) = self.accounts.get_mut(account) {
                model.heard.forget(number);
            }
            return;
        }
        self.make_room_in_inbox();
        let inbox = &mut self.inbox;
        if inbox.deleted.contains(&number) {
            return;
        }
        let thread = facts.root.map(|root| inbox.numbers.number(root));
        let note = Note {
            event: number,
            account: acct,
            room: facts.room.0,
            mention: facts.push_highlight,
            loud: facts.loud,
            thread,
            at: facts.at,
            done: facts.read,
            stands: false,
            out: false,
        };
        // A reply in a thread the user follows is loud by that alone.
        let to_everyone = facts
            .everyone
            .then_some(facts.loud && (!facts.push_highlight || facts.thread.is_some()));
        if let Some(ordinary) = to_everyone {
            inbox.to_everyone.insert((acct.raw(), number), ordinary);
        }
        if let Some(model) = self.accounts.get_mut(account) {
            model.heard.hear(note, to_everyone);
        }
        let text = super::rich_rows::spoiler_free(facts.html.as_deref(), &facts.body);
        let said = NoteText {
            sender: facts.sender_name.clone(),
            named: facts.sender_named,
            text: one_line(&text),
            encrypted: facts.encrypted,
            says: Says::Message,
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
    }

    /// Has the messages to everyone that account `account` heard count as its
    /// settings say now (D506).
    pub(super) fn everyone_counts_again(&mut self, account: usize) {
        let Some(acct) = acct_ref(account) else {
            return;
        };
        let Some(model) = self.accounts.get_mut(account) else {
            return;
        };
        let mut heard = std::mem::take(&mut model.heard);
        heard.everyone_counts(|room| model.room_mentions(room));
        model.heard = heard;
        let inbox = &mut self.inbox;
        for note in inbox.notes.iter_mut().filter(|note| note.account == acct) {
            if let Some(ordinary) = inbox.to_everyone.get(&(acct.raw(), note.event)) {
                note.mention = model.room_mentions(RoomKey(note.room)) == RoomMentions::Mention;
                note.loud = note.mention || *ordinary;
            }
        }
    }

    /// Holds what an account's list says of rooms it was put out of, each as
    /// one message that mentions the account (IB-27), in place of what the
    /// list said `before`.
    pub(super) fn inbox_put_out(&mut self, account: usize, before: &[OutOf]) {
        let (Some(acct), Some(model)) = (acct_ref(account), self.accounts.get(account)) else {
            return;
        };
        let list: Vec<OutOf> = model.out.iter().filter(|out| !out.quiet).cloned().collect();
        for out in before.iter().filter(|out| !out.quiet) {
            let number = self.inbox.numbers.number(out.event);
            self.inbox
                .change(|notes| inbox::note_removed(notes, number));
        }
        for out in &list {
            let room = out.room.room;
            let at = out.removal.at;
            // What waited in the room is out of reach.
            if !before.iter().any(|held| held.event == out.event) {
                self.read_up_to(account, room, ReadPart::Whole, at);
            }
            self.make_room_in_inbox();
            let number = self.inbox.numbers.number(out.event);
            let by = out.by.as_ref();
            self.inbox.texts.insert(
                number,
                NoteText::of_others_act(
                    by.map_or_else(String::new, |by| by.name.clone()),
                    by.is_some_and(|by| by.id.is_some()),
                    put_out::row_words(out),
                    Says::PutOut,
                ),
            );
            let note = Note {
                event: number,
                account: acct,
                room: room.0,
                mention: true,
                loud: true,
                thread: None,
                at,
                done: out.removal.seen,
                stands: false,
                out: true,
            };
            self.inbox.change(|notes| inbox::note_added(notes, note));
        }
        self.inbox.stale = true;
    }

    /// Lets the oldest message that counts as read go from a full list. The
    /// core lets the one go that was read, and else the oldest, and does not
    /// see that a room was muted since: its messages, which are not drawn,
    /// would push out unread ones that are.
    fn make_room_in_inbox(&mut self) {
        if self.inbox.notes.len() < MAX_NOTES {
            return;
        }
        let rooms = self.inbox_rooms();
        let notes = &self.inbox.notes;
        let read = (0..notes.len())
            .rev()
            .find(|at| inbox::note_read(&rooms, notes, *at))
            .and_then(|at| notes.get(at))
            .map(|note| note.event);
        if let Some(event) = read {
            self.inbox.change(|notes| inbox::note_removed(notes, event));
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
                // While it is not known, all that the account has heard is
                // listed, as it is counted (HN-2).
                let level = model.level(entry.room);
                // An invitation has no level that the account's could reach.
                let muted = muted || invited && model.muted_by_level;
                let missing = labels::missing_in(model, entry);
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
                    silenced: level == Some(Level::Mute) || self.room_is_muted(index, entry.room),
                    mentions_only: matches!(level, Some(Level::Mentions | Level::Quiet)),
                    whole: self.inbox.whole.contains(&(index, entry.room)),
                    further: self.inbox.further.contains_key(&(index, entry.room)),
                    unread: entry.messages,
                    missing: missing.messages,
                    missing_mentions: missing.mentions,
                    at: activity.at,
                })
            }));
            // A room the account is out of has what its list says, and no
            // level of its own (IB-27).
            let out = model.out.iter().filter(|out| !out.quiet).filter(|out| {
                self.put_out_of(index, out.room.room)
                    .is_some_and(|shown| shown.event == out.event)
            });
            rooms.extend(out.map(|out| {
                let waits = u64::from(!out.removal.seen);
                InboxRoom {
                    account,
                    room: out.room.room.0,
                    direct: out.room.direct,
                    invited: false,
                    muted: muted || model.muted_by_level,
                    silenced: false,
                    mentions_only: false,
                    whole: false,
                    further: false,
                    unread: waits,
                    missing: 0,
                    missing_mentions: 0,
                    at: out.removal.at,
                }
            }));
        }
        rooms
    }

    /// Lists each message that is read where it is listed, and waits in another
    /// account, under that one (IB-46).
    fn hand_on_notes(&mut self, rooms: &[InboxRoom]) {
        let accounts = self.live_accounts();
        let heard: Vec<Note> = accounts
            .into_iter()
            .filter_map(|account| self.accounts.get(account))
            .flat_map(|model| model.heard.notes().iter().filter(|note| !note.done))
            .copied()
            .collect();
        if !heard.is_empty() {
            let notes = std::mem::take(&mut self.inbox.notes);
            self.inbox.notes = handed_on(rooms, notes, &heard);
        }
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
        self.hand_on_notes(&rooms);
        let bans = self.ban_lines(self.inbox.view);
        let (asking, requests) = self.request_lines();
        let (all, standing) = self.notes_with_deletions();
        // What others did to the user has a tab of its own (IB-45).
        let about = (rooms_on(&rooms, true), notes_on(&all, true));
        let said = (rooms, notes_on(&all, false));
        let direct_calls = self.direct_counts == DirectCounts::Mention;
        let checking = self.tasks.checks_rooms();
        let inbox = &mut self.inbox;
        inbox.standing = standing;
        inbox.stale = false;
        inbox.seen = seen;
        let removals = inbox::inbox_groups(&about.0, &about.1, Filter::All, false);
        inbox.removals = inbox::waiting(&removals);
        let on_removals = inbox.view.tab == Tab::Removals;
        let messages = inbox::inbox_groups(&said.0, &said.1, Filter::All, false);
        inbox.messages = inbox::waiting(&messages);
        inbox.calls = direct_calls && inbox::direct_waits(&said.0, &messages);
        let invites = inbox::inbox_groups(&said.0, &said.1, Filter::Invites, false);
        inbox.invites = inbox::invites_waiting(&said.0, &invites);
        inbox.requests = inbox::requests_waiting(&asking);
        let (rooms, notes) = if on_removals { about } else { said };
        let place = |group: &Group| {
            let room = rooms.get(group.room)?;
            Some((index_of(room.account)?, RoomKey(room.room)))
        };
        let groups = match inbox::listed_by(inbox.view) {
            None => Vec::new(),
            Some((Filter::All, false)) if on_removals => removals,
            Some((Filter::All, false)) => messages,
            Some((Filter::Invites, false)) => invites,
            Some((filter, read)) => inbox::inbox_groups(&rooms, &notes, filter, read),
        };
        let to_mark = inbox::to_mark(&rooms, &groups);
        let places = |of: &mut dyn Iterator<Item = usize>| -> Vec<Place> {
            of.filter_map(|at| {
                let room = rooms.get(at)?;
                Some((index_of(room.account)?, RoomKey(room.room)))
            })
            .collect()
        };
        inbox.markable = places(&mut to_mark.iter().copied());
        let receives = |at: &usize| inbox::takes_receipt(&rooms, &notes, *at);
        inbox.receives = places(&mut to_mark.iter().copied().filter(receives));
        let read: Vec<bool> = (0..notes.len())
            .map(|at| inbox::note_read(&rooms, &notes, at))
            .collect();
        let mut waits: HashMap<(usize, RoomKey), usize> = HashMap::new();
        for (note, read) in notes.iter().zip(&read) {
            if let Some(account) = index_of(note.account).filter(|_| !read) {
                *waits.entry((account, RoomKey(note.room))).or_default() += 1;
            }
        }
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
                waits: waits.get(&at).copied().unwrap_or(0),
                mentions: group.mentions,
                opens: group
                    .opens
                    .and_then(|at| notes.get(at))
                    .map(|note| note.event),
            });
            lines.extend(group.notes.iter().filter_map(|&n| {
                let note = notes.get(n)?;
                Some(Line::Note {
                    at,
                    event: note.event,
                    mention: note.mention,
                    everyone: inbox
                        .to_everyone
                        .contains_key(&(note.account.raw(), note.event)),
                    thread: note.thread.is_some(),
                    read: read.get(n).copied().unwrap_or(false),
                    time: note.at,
                })
            }));
            if group.more > 0 || room.whole && group.notes.len() > GROUP_NOTES {
                lines.push(Line::More {
                    at,
                    more: group.more,
                });
            }
            let missing = not_loaded(room, inbox.view.filter);
            if missing > 0 {
                lines.push(Line::Older {
                    at,
                    missing,
                    looking: inbox.looking.contains(&at),
                });
            }
        }
        inbox.unchecked = match inbox.view.tab {
            Tab::Messages => places(&mut unchecked(&rooms, inbox.view.filter).into_iter()),
            Tab::Invites | Tab::Requests | Tab::Removals => Vec::new(),
        };
        if !inbox.unchecked.is_empty() {
            lines.push(Line::Unchecked {
                count: inbox.unchecked.len(),
                checking,
            });
        }
        lines.extend(requests);
        lines.extend(bans);
        let rows =
            |lines: &[Line]| -> Vec<Row> { lines.iter().filter_map(|line| line.row()).collect() };
        let before = rows(&inbox.lines);
        let at = inbox.selected.unwrap_or(before.len());
        inbox.selected = inbox::reselect(&before, at, &rows(&lines));
        let asking = |lines: &[Line]| -> Vec<(u64, u64)> {
            let who = |line: &Line| match line {
                Line::Request { shared, .. } => Some(*shared),
                _ => None,
            };
            lines.iter().filter_map(who).collect()
        };
        let (were, are) = (asking(&inbox.lines), asking(&lines));
        inbox.lines = lines;
        // People below those that were there move nobody.
        if !are.starts_with(&were) {
            self.askers_moved();
        }
    }

    /// Has the invitations read while the inbox shows them, and only then.
    pub(super) fn read_inbox_invitations(&mut self, cx: &mut Context<'_, Self>) {
        let listing = self.inbox.view.tab == Tab::Invites
            && self
                .layout
                .find(ViewKind::Notifications.key())
                .is_some_and(|panel| self.on_screen(panel));
        self.list_invitations(listing, cx);
    }

    /// Says that the inbox changed by an action.
    pub(super) fn inbox_acted(&mut self, cx: &mut Context<'_, Self>) {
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
            self.asker_chosen(cx);
            self.select_inbox(at, cx);
        }
    }

    /// The place of the row an action or a menu names: a room's by its
    /// interned key, a message's by its number, that of somebody who asks to
    /// join a room by theirs, and another row of a room by which it is.
    pub(super) fn inbox_place(&self, named: &Select) -> Option<usize> {
        self.inbox.lines.iter().position(|line| {
            let of = line.subject();
            if named.message.is_some() {
                return of.event == named.message;
            }
            let key = of.place.and_then(|at| self.interned_context(at.0, at.1));
            of.event.is_none()
                && of.row == named.row
                && of.user.map(|user| user.0) == named.user
                && key == named.room
                && of.place.is_some() == named.room.is_some()
        })
    }

    /// The row of the room of interned key `key`.
    fn inbox_place_of_room(&self, key: u64) -> Option<Line> {
        let named = Select {
            room: Some(key),
            ..Select::default()
        };
        let at = self.inbox_place(&named)?;
        self.inbox.lines.get(at).copied()
    }

    /// `notifications::Select`.
    pub(super) fn select_inbox_row(&mut self, named: &Select, cx: &mut Context<'_, Self>) {
        self.refresh_inbox();
        if let Some(at) = self.inbox_place(named) {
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
    pub(super) fn chosen_line(&mut self) -> Result<Line, &'static str> {
        let drawn = self.inbox_line().map(Line::subject);
        self.refresh_inbox();
        let line = self
            .inbox_line()
            .ok_or("Refused: select something in the inbox first")?;
        if drawn.is_some_and(|drawn| drawn != line.subject()) {
            return Err(LEFT);
        }
        Ok(line)
    }

    /// `notifications::OpenSelected`, `WriteSelected`, `PreviewSelected` and
    /// `SplitSelected`: opens the selected message in its room, or a room at
    /// the message its heading opens (D435). A row that shows more messages,
    /// or looks for older ones, does that, and a request to join opens the
    /// list of who asks at its person.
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
        let Some((account, room)) = line.place() else {
            match line {
                Line::Unchecked { .. } => self.look_through_rooms(cx),
                _ => self.toggle_bans(cx),
            }
            return;
        };
        self.status = None;
        // What it says stands in the room's panel, not at a message; a
        // space has no such panel.
        if let Some(out) = self.put_out_of(account, room)
            && out.room.space
        {
            self.see_put_out(account, &[room], cx);
            self.refuse_in_inbox("The space has no messages to show", cx);
            return;
        }
        let event = match line {
            Line::Note { event, .. } => Some(event),
            Line::Room { opens, .. } => opens,
            Line::Request { user, .. } if matches!(how, OpenRoom::Read | OpenRoom::Write) => {
                self.open_requests(account, room, window, cx);
                self.want_member(user, cx);
                return;
            }
            Line::Ban { .. }
            | Line::Bans { .. }
            | Line::Unchecked { .. }
            | Line::Request { .. } => None,
            Line::More { at, .. } => {
                self.toggle_whole(at, window, cx);
                return;
            }
            Line::Older { at, .. } => {
                self.look_further_in(at, cx);
                return;
            }
        };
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
        self.end_landing(cx);
        // An entry of deleted messages goes to the line of the newest.
        let goes_to = event.and_then(|number| match self.inbox.text(number)?.says {
            Says::PutOut => None,
            Says::Message => self.inbox.numbers.event(number),
            Says::Deleted => self.inbox.standing(number).map(|entry| entry.event),
        });
        if let Some(number) = event
            && let Some(event) = goes_to
            && self.status.is_none()
        {
            let way = match how {
                OpenRoom::Peek => landing::Way::Stay,
                OpenRoom::Write | OpenRoom::WriteTab => landing::Way::Write,
                OpenRoom::Read | OpenRoom::Keep(_) => landing::Way::Go,
            };
            let mut notes = self.inbox.notes.iter();
            let root = notes
                .find(|note| note.event == number)
                .and_then(|note| self.inbox.numbers.event(note.thread?));
            let target = landing::Target {
                account,
                room,
                event,
                root,
                deleted: self.inbox.standing(number).is_some(),
            };
            self.land_on(target, way, window, cx);
            if !matches!(how, OpenRoom::Peek) {
                self.see_standing(number, cx);
            }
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

    /// The room of a row that an action names, or of the selected row.
    fn inbox_room(&mut self, named: Option<u64>) -> Result<Place, &'static str> {
        let Some(key) = named else {
            let of_no_room = "Refused: that line is of no single room";
            return self.chosen_line()?.place().ok_or(of_no_room);
        };
        self.refresh_inbox();
        self.inbox_place_of_room(key)
            .and_then(Line::place)
            .ok_or(LEFT)
    }

    /// Refuses an action of the inbox, and says why.
    pub(super) fn refuse_in_inbox(&mut self, why: &'static str, cx: &mut Context<'_, Self>) {
        self.status = Some(why.into());
        cx.notify();
    }

    /// Whether the room of a row has messages that are not listed, or lists
    /// more than it does by itself.
    pub(super) fn inbox_has_more(&self, line: Line) -> bool {
        let mut lines = self.inbox.lines.iter();
        lines.any(|row| matches!(row, Line::More { at, .. } if Some(*at) == line.place()))
    }

    /// Whether older messages of the room of a row can be looked for.
    pub(super) fn inbox_has_older(&self, line: Line) -> bool {
        let mut lines = self.inbox.lines.iter();
        lines.any(
            |row| matches!(row, Line::Older { at, looking: false, .. } if Some(*at) == line.place()),
        )
    }

    /// `notifications::ShowMore`: lists all messages of the room of `named`,
    /// or of the selected row, or only the newest again.
    pub(super) fn show_more_in_inbox(
        &mut self,
        named: Option<u64>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match self.inbox_room(named) {
            Ok(at) => self.toggle_whole(at, window, cx),
            Err(why) => self.refuse_in_inbox(why, cx),
        }
    }

    fn toggle_whole(&mut self, at: Place, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.status = None;
        // All who ask to join stand in the room's own list.
        if self.inbox.view.tab == Tab::Requests {
            self.open_requests(at.0, at.1, window, cx);
            return;
        }
        if !self.inbox.whole.remove(&at) {
            self.inbox.whole.insert(at);
        }
        self.inbox.stale = true;
        self.inbox_acted(cx);
    }

    /// `notifications::LookFurther`: has the account look further back for
    /// unread messages of the room of `named`, or of the selected row.
    pub(super) fn look_further(&mut self, named: Option<u64>, cx: &mut Context<'_, Self>) {
        match self.inbox_room(named) {
            Ok(at) => self.look_further_in(at, cx),
            Err(why) => self.refuse_in_inbox(why, cx),
        }
    }

    fn look_further_in(&mut self, at: Place, cx: &mut Context<'_, Self>) {
        if !self.inbox.further.contains_key(&at) {
            self.refuse_in_inbox("Refused: no older messages of that room are waiting", cx);
            return;
        }
        // A second press while the account looks asks nothing more.
        if !self.inbox.looking.insert(at) {
            return;
        }
        if !self.ask_to_look(at, None) {
            self.refuse_in_inbox("Refused: the account has stopped", cx);
            return;
        }
        self.status = None;
        self.inbox.stale = true;
        self.inbox_acted(cx);
    }

    /// Has the account of `at` look further back in that room, and answer
    /// `done` at the end. False where the account has stopped.
    pub(super) fn ask_to_look(
        &mut self,
        at: Place,
        done: Option<oneshot::Sender<LookEnd>>,
    ) -> bool {
        let ask = Command::LookFurther(LookFurther { room: at.1, done });
        let asked = self
            .accounts
            .get(at.0)
            .is_some_and(|model| !model.removed && model.handle.command(ask).is_ok());
        if asked {
            self.inbox.looking.insert(at);
        } else {
            self.inbox.looking.remove(&at);
        }
        self.inbox.stale = true;
        asked
    }

    /// The look in `at` was given up: its account stopped.
    pub(super) fn look_given_up(&mut self, at: Place) {
        self.inbox.looking.remove(&at);
        self.inbox.stale = true;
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

    /// `notifications::SetTab`, `NextTab`, `PrevTab`, `SetFilter`,
    /// `NextFilter`, `PrevFilter` and `ToggleRead`: the core says what is
    /// shown then (IB-11, IB-23). A tab comes back as it was left, and the
    /// selected row is in view.
    pub(super) fn turn_inbox(&mut self, turn: Turned, cx: &mut Context<'_, Self>) {
        let inbox = &mut self.inbox;
        let view = inbox::turned(inbox.view, turn);
        if view.tab != inbox.view.tab {
            let lines = std::mem::take(&mut inbox.lines);
            let selected = inbox.selected.take();
            inbox.left.push((inbox.view.tab, lines, selected));
            if let Some(at) = inbox.left.iter().position(|(of, ..)| *of == view.tab) {
                (_, inbox.lines, inbox.selected) = inbox.left.swap_remove(at);
            }
            // The question is about the rooms of the tab that was shown.
            inbox.asking = None;
        }
        inbox.view = view;
        inbox.stale = true;
        self.inbox_acted(cx);
        if let Some(at) = self.inbox.selected {
            self.inbox
                .scroll
                .scroll_to_item(at, ScrollStrategy::Nearest);
        }
    }

    /// Whether the room of a row can be marked read.
    pub(super) fn inbox_marks(&self, line: Line) -> bool {
        match line {
            Line::Bans { unseen, .. } => return unseen > 0,
            Line::Ban { read, .. } => return !read,
            _ => {}
        }
        self.inbox.lines.iter().any(|room| {
            matches!(room, Line::Room { at, invited: false, unread: true, .. }
                if Some(*at) == line.place())
        })
    }

    /// `notifications::MarkRead`: marks the room of `named`, or of the
    /// selected row, read through its own account.
    pub(super) fn mark_inbox_read(&mut self, named: Option<u64>, cx: &mut Context<'_, Self>) {
        self.mark_inbox_read_as(named, false, cx);
    }

    /// As [`Self::mark_inbox_read`]; with `alone`, for that account only
    /// (`notifications::MarkReadAlone`, D1249).
    pub(super) fn mark_inbox_read_as(
        &mut self,
        named: Option<u64>,
        alone: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let chosen = match named {
            Some(key) => {
                self.refresh_inbox();
                self.inbox_place_of_room(key).ok_or(LEFT)
            }
            None => self.chosen_line(),
        };
        let bans = match chosen {
            Ok(Line::Bans { .. }) => Some(self.inbox.bans.unseen().to_vec()),
            Ok(Line::Ban { at, read, .. }) => Some(if read { Vec::new() } else { vec![at] }),
            _ => None,
        };
        if let Some(bans) = bans {
            self.status = bans.is_empty().then(|| "Refused: that is read".into());
            self.see_bans(&bans, cx);
            cx.notify();
            return;
        }
        let place = match chosen {
            Ok(line) => line.place(),
            Err(refused) => {
                self.status = Some(refused.into());
                cx.notify();
                return;
            }
        };
        if self.inbox.view.tab == Tab::Requests {
            self.refuse_in_inbox("Refused: a request to join has nothing to read", cx);
            return;
        }
        let line = place.and_then(|place| {
            let mut lines = self.inbox.lines.iter();
            lines.find(|line| matches!(line, Line::Room { at, .. } if *at == place))
        });
        let refused = match line {
            None => Some("Refused: select something in the inbox first"),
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
            if self.inbox.view.tab == Tab::Removals {
                self.see_removals_in(&[place], cx);
                cx.notify();
                return;
            }
            // The filter may leave out what waits there.
            let receives = self.inbox.receives.contains(&place);
            if receives && let Some(marking) = self.read_room_as(place, alone, cx) {
                marking.detach();
            }
        }
        cx.notify();
    }

    /// Marks one room read through its account. The task ends when that is
    /// done, or could not be; none where nothing was asked.
    pub(super) fn read_room(
        &mut self,
        place: Place,
        cx: &mut Context<'_, Self>,
    ) -> Option<Task<()>> {
        self.read_room_as(place, false, cx)
    }

    /// As [`Self::read_room`]; with `alone`, for that account only.
    fn read_room_as(
        &mut self,
        (account, room): Place,
        alone: bool,
        cx: &mut Context<'_, Self>,
    ) -> Option<Task<()>> {
        let how = Marks {
            alone,
            ..Marks::default()
        };
        let (_, mut answers) = self.send_marks(account, vec![room], how, cx)?;
        Some(cx.spawn(async move |this, cx| {
            let mut read = false;
            while let Some(marked) = answers.recv().await {
                read = marked.read.is_ok();
                let told = this.update(cx, |ws, cx| ws.room_marked(account, &marked, cx));
                if told.is_err() {
                    return;
                }
            }
            // An actor that stopped answers nothing more.
            let _told = this.update(cx, |ws, cx| {
                let _open = ws.inbox.marks_end((account, room));
                if !read {
                    ws.status = Some(StatusLine::failed("One room could not be marked read"));
                    ws.data_revision += 1;
                    cx.notify();
                }
            });
        }))
    }

    /// Asks one account for the receipts of rooms of its own: those it was
    /// asked for, and where their answers come. None where nothing was asked.
    pub(super) fn send_marks(
        &mut self,
        account: usize,
        rooms: Vec<RoomKey>,
        Marks { turn, stop, alone }: Marks,
        cx: &mut Context<'_, Self>,
    ) -> Option<(Vec<RoomKey>, mpsc::UnboundedReceiver<Marked>)> {
        // A room the account is out of takes no receipt.
        let (out, rooms): (Vec<_>, Vec<_>) = rooms
            .into_iter()
            .partition(|room| self.put_out_of(account, *room).is_some());
        self.see_put_out(account, &out, cx);
        let rooms: Vec<RoomKey> = rooms
            .into_iter()
            .filter(|room| !self.inbox.is_marking((account, *room)))
            .collect();
        let model = self.accounts.get(account).filter(|m| !m.removed)?;
        if rooms.is_empty() {
            return None;
        }
        let (done, answers) = mpsc::unbounded_channel();
        let command = MarkRead {
            rooms: rooms
                .iter()
                .map(|room| ReadRoom {
                    room: *room,
                    threads: self.inbox.open_threads((account, *room)),
                })
                .collect(),
            turn,
            stop,
            alone,
            done,
        };
        if model.handle.command(Command::MarkRead(command)).is_err() {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return None;
        }
        self.inbox
            .marking
            .extend(rooms.iter().map(|room| (account, *room)));
        Some((rooms, answers))
    }

    /// Those of `rooms` with something unread, by the rule for the next unread
    /// room (IB-10), asked of each alone. The user named the rooms, so a mute
    /// or a level that keeps one out of the inbox does not matter here.
    pub(super) fn unread_among(&self, rooms: &[Place]) -> Vec<Place> {
        let all = self.inbox_rooms();
        let unread = |place: &Place| {
            let named = all
                .iter()
                .find(|of| index_of(of.account) == Some(place.0) && of.room == place.1.0);
            named.is_some_and(|named| {
                let named = InboxRoom {
                    muted: false,
                    silenced: false,
                    mentions_only: false,
                    ..*named
                };
                inbox::next_unread(&[named], &self.inbox.notes, None).is_some()
            })
        };
        rooms.iter().copied().filter(unread).collect()
    }

    /// The receipts of one room went out, or did not. Only what they cover
    /// is read: a message that arrived meanwhile stays.
    pub(super) fn room_marked(
        &mut self,
        account: usize,
        marked: &Marked,
        cx: &mut Context<'_, Self>,
    ) {
        // Of an account removed meanwhile nothing is kept.
        if self.inbox.marking.remove(&(account, marked.room)) {
            let place = (account, marked.room);
            if marked.read.is_ok() {
                self.inbox.unmarked.remove(&place);
            } else {
                self.inbox.unmarked.insert(place);
            }
            for (part, at) in marked.read.iter().flatten() {
                self.read_up_to(account, marked.room, *part, *at);
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `notifications::MarkAllRead`: asks before it marks the rooms the
    /// core names (IB-9).
    pub(super) fn ask_mark_all(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.refresh_inbox();
        let refused = if self.tasks.marks_rooms() {
            Some(UNDER_WAY)
        } else if !self.inbox.can_mark() {
            Some("Refused: the inbox shows no unread room")
        } else {
            None
        };
        if let Some(refused) = refused {
            self.status = Some(refused.into());
            cx.notify();
            return;
        }
        // What others did to the user is seen here alone, which needs no
        // question.
        if self.inbox.view.tab == Tab::Removals {
            self.status = None;
            let bans = self.inbox.bans.unseen().to_vec();
            self.see_bans(&bans, cx);
            let rooms = self.inbox.markable.clone();
            self.see_removals_in(&rooms, cx);
            return;
        }
        // The question is drawn in the inbox.
        self.open_inbox(window, cx);
        self.inbox.asking = Some(Asking {
            rooms: self.inbox.receives.clone(),
        });
        self.data_revision += 1;
        cx.notify();
    }

    /// Counts as seen that accounts were put out of `rooms`, and that others
    /// deleted their messages there.
    fn see_removals_in(&mut self, rooms: &[Place], cx: &mut Context<'_, Self>) {
        for (account, room) in rooms {
            self.see_put_out(*account, &[*room], cx);
        }
        self.see_deletions_in(rooms, cx);
    }

    /// `notifications::CancelMarkAll`.
    pub(super) fn cancel_mark_all(&mut self, cx: &mut Context<'_, Self>) {
        self.inbox.asking = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// `notifications::ConfirmMarkAll`: marks the rooms the question names
    /// read, as a task (D1082).
    pub(super) fn confirm_mark_all(&mut self, cx: &mut Context<'_, Self>) {
        let Some(Asking { rooms }) = self.inbox.asking.take() else {
            self.status = Some(StatusLine::refused("Refused: no question is waiting"));
            cx.notify();
            return;
        };
        self.status = None;
        let _task = self.read_rooms(rooms, cx);
        self.inbox_acted(cx);
    }

    /// The room list's entry of a row's room.
    pub(super) fn inbox_entry(&self, at: Place) -> Option<&RoomEntry> {
        let model = self.accounts.get(at.0)?;
        let out = model.out.iter().map(|out| &out.room);
        let mut entries = model.rooms.iter().chain(out);
        entries.find(|entry| entry.room == at.1)
    }

    /// The inbox's view model.
    pub(super) fn inbox_snap(&self, panel: u64, cx: &App) -> InboxSnap {
        let rows = self.inbox.lines.iter().map(|line| {
            let place = line.place();
            let entry = place.and_then(|at| self.inbox_entry(at));
            let row = InboxRowSnap {
                kind: "room",
                account: place.map_or(0, |(account, _)| account + 1),
                room: place.map_or(0, |(_, room)| room.0),
                message: None,
                user: None,
                name: entry.map_or_else(String::new, |entry| entry.name.clone()),
                text: None,
                unread: entry.map_or(0, |entry| entry.messages),
                mention: false,
                everyone: false,
                thread: false,
                read: false,
            };
            match *line {
                Line::Room {
                    invited,
                    unread,
                    mention,
                    waits,
                    ..
                } => InboxRowSnap {
                    kind: if invited { "invitation" } else { "room" },
                    text: if invited {
                        place
                            .and_then(|(account, room)| self.invitation_words(account, room))
                            .map(|words| words.said())
                    } else {
                        None
                    },
                    unread: waits as u64,
                    mention,
                    read: !unread,
                    ..row
                },
                Line::Note {
                    event,
                    mention,
                    everyone,
                    thread,
                    read,
                    ..
                } => {
                    let said = self.inbox.text(event);
                    InboxRowSnap {
                        kind: match said.map(|said| said.says) {
                            Some(Says::PutOut) => "put_out",
                            Some(Says::Deleted) => "deleted",
                            Some(Says::Message) | None => "message",
                        },
                        message: Some(event),
                        name: said.map_or_else(String::new, NoteText::sender_label),
                        text: said.map(|said| said.shown().to_owned()),
                        unread: 0,
                        mention,
                        everyone,
                        thread,
                        read,
                        ..row
                    }
                }
                Line::More { more, .. } => InboxRowSnap {
                    kind: "more",
                    text: Some(self.inbox.more_words(more)),
                    unread: more as u64,
                    ..row
                },
                Line::Bans { count, unseen, .. } => InboxRowSnap {
                    kind: "bans",
                    text: Some(bans_words(count)),
                    unread: unseen as u64,
                    read: unseen == 0,
                    ..row
                },
                Line::Ban { at, read, .. } => {
                    let out = self.put_out_of(at.0, at.1);
                    InboxRowSnap {
                        kind: "ban",
                        name: out.map_or_else(String::new, room_label),
                        text: out.map(ban_words),
                        unread: 0,
                        read,
                        ..row
                    }
                }
                Line::Request { at, user, .. } => {
                    let asks = self.request_of(at, user);
                    InboxRowSnap {
                        kind: "request",
                        user: Some(user.0),
                        name: asks.map_or_else(String::new, |asks| label_of(&asks.person)),
                        text: asks.and_then(reason_of),
                        unread: 0,
                        ..row
                    }
                }
                Line::Older {
                    missing, looking, ..
                } => InboxRowSnap {
                    kind: "older",
                    text: Some(older_words(missing, looking)),
                    unread: missing,
                    ..row
                },
                Line::Unchecked { count, checking } => InboxRowSnap {
                    kind: "unchecked",
                    text: Some(unchecked_words(count, checking)),
                    unread: count as u64,
                    ..row
                },
            }
        });
        InboxSnap {
            tab: tab_name(self.inbox.view.tab).0,
            filter: filter_name(self.inbox.view.filter).0,
            show_read: self.inbox.view.show_read,
            waiting: self.inbox.waiting().count,
            invites: self.inbox.invites.count,
            requests: self.inbox.requests.count,
            removals: self.inbox.removals.count,
            to_look: self.inbox.to_look(),
            rows: rows.collect(),
            selected: self.inbox.selected,
            asking: self.inbox.asking.as_ref().map(|asking| asking.rooms.len()),
            leaving: self.leaving_snap(panel, cx).map(Box::new),
        }
    }
}
