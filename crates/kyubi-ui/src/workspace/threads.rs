// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The views `kyubi-ui` hosts for the threads module: the thread panel and
//! the thread list ([features-and-mscs.md, Threads](../../../../docs/features-and-mscs.md#threads);
//! [ui-and-keyboard.md, Views](../../../../docs/ui-and-keyboard.md#views)).
//!
//! The module's actions reach these views through the view host
//! ([`kyubi_feature_api::host`]): its handlers, installed only where the
//! core resolves the module active for the panel's context, hand their
//! request to [`Workspace::host_request`], which carries it out as layout
//! edits and account commands for that panel's own account (D11).
//!
//! What a thread's badge shows, which threads the list shows under its
//! filter, and whether subscribing is offered are
//! `kyubi_core::thread_rules`' answers (TH-1 to TH-12); this file converts
//! the actor's [`ThreadInfo`] into the core's facts, and `threads_view.rs`
//! draws the answers.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::pin::Pin;
use std::rc::Rc;

use eyeball_im::Vector;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, FollowMode, Global,
    IntoElement as _, ListAlignment, ListOffset, ListState, ParentElement as _, Pixels, Role,
    WeakEntity, Window, WindowId, div, px,
};
use gpui_base::input::{InputAccessibility, TextareaState};
use kyubi_core::changes::Look;
use kyubi_core::key_pool::{RowKind, selectable};
use kyubi_core::layout::{
    AcctRef, ContextKey, OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole, Region, SidePlace,
};
use kyubi_core::levels::everyone::RoomMentions;
use kyubi_core::navigator::Step;
use kyubi_core::room_sidebar::SidebarList;
use kyubi_core::thread_rules::{
    self, RoomBadge, Subscription, ThreadBadge, ThreadFilter, ThreadListFacts, ThreadMark,
    UnreadDrop, UnreadLook, UnreadMove, UnreadPress, UnreadWait,
};
use kyubi_core::timeline::refills_first_screen;
use kyubi_core::timeline_list::{
    ListCall, ListRow, PageWatch, Screen, list_call, selection_after, selection_place,
};
use kyubi_feature_api::actions::ActionCx;
use kyubi_feature_api::host::{
    Broadcast, HeldSend, HostError, HostRequest, PanelPlace, ViewHost, ViewHostGlobal,
};
use kyubi_matrix::account::actor::{Command, SendError, ToThread, diff_kind};
use kyubi_matrix::account::drafts::DraftPlace;
use kyubi_matrix::account::long_messages::Goes;
use kyubi_matrix::account::mentions::DraftText;
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{
    Divider, Person, RoomKey, RowContent, RowKey, RowPool, RowThread, SendState, TimelineRow,
};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::threads::{
    Counts, ListUpdate, Paging, ThreadCommand, ThreadEntry, ThreadError, ThreadEvent, ThreadInfo,
    ThreadKey, subscription_name,
};

use super::arrived::Arrived;
use super::composer_marks::new_composer;
use super::drafts::ReplyTo;
use super::focused_row::Shows;
use super::long_message::{self, LongAsk};
use super::nontext::NonText;
use super::rich_rows::as_said;
use super::row_actions::{Act, Pointed};
use super::runs::{self, LastRuns, Run};
use super::send_as::{PendingSend, SEND_WAITS, SendNumber, UNCONFIRMED, hold_in};
use super::several_messages::MessageAct;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::thread_reactions::{Asks, ThreadReaction};
use super::timeline_list::{EARLIER_ROW_GONE, NO_EARLIER_ROW, Record, RowMove};
use super::timeline_view::RowFrame;
use super::to_bot::ToBot;
use super::who_reacted::Card;
use super::{PanelKind, Workspace, move_in, row_readers};
use crate::accounts::Reader;
use crate::features::Looks;
use crate::settings::SettingsGlobal;
use crate::snapshot::{ModelSnap, RowSnap, SendAsSnap, ThreadEntrySnap};
use crate::views::ViewKind;

/// The key-context and view names of the two views.
pub(super) const THREAD_VIEW: &str = "thread";
pub(super) const THREAD_LIST_VIEW: &str = "thread_list";

/// The two views' absolute selects (D25): what selecting a thread panel's
/// row or a thread list's entry through the accessibility tree does. The
/// threads module's actions carry no arguments (`HostRequest`), so these
/// are the host's; `j` and `k` (`threads::SelectNext` and `SelectPrev`)
/// reach the same selection from the keyboard.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Select a row of the focused thread panel by its interned key, as in
    /// its `.row.<k>` ID.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = thread)]
    pub struct SelectRow {
        /// The row's interned key.
        pub row: u64,
    }

    /// Select an entry of the focused thread list by its thread's interned
    /// key, as in its `.entry.<k>` ID.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = thread_list)]
    pub struct Select {
        /// The thread's interned key.
        pub thread: u64,
    }
}

/// An open thread's root (sender, text), once loaded, and its facts.
pub(super) type Header = (Option<(Person, String)>, ThreadInfo);

/// One account's thread data, as the actor sent it.
#[derive(Default)]
struct AccountThreads {
    /// Each open thread timeline's rows.
    timelines: HashMap<(RoomKey, ThreadKey), Vector<TimelineRow>>,
    /// Each open thread's root (sender, text) and facts.
    info: HashMap<(RoomKey, ThreadKey), Header>,
    /// Each open thread list.
    lists: HashMap<RoomKey, ListData>,
}

/// One room's thread list, as the actor sent it.
pub(super) struct ListData {
    entries: Vector<ThreadEntry>,
    paging: Paging,
    /// Whether its first page has ended, loaded or not: the actor sent an
    /// `Idle` for it since the list was asked for. A list asked for again
    /// is a new one, with this unset ([`ThreadsUi::list_asked`],
    /// `ListUpdate::Opened`).
    first_page_ended: bool,
    /// Whether the page loaded last could not be loaded.
    failed: bool,
    /// The room's main-timeline counts: the room badge's other input.
    main: Counts,
}

impl ListData {
    /// The room's badge: the core's, over its main timeline's counts and
    /// every listed thread (TH-6 to TH-8), where `@room` counts as `setting`.
    pub(super) fn room_badge(&self, setting: RoomMentions) -> RoomBadge {
        let facts: Vec<_> = self.entries.iter().map(|e| e.info.facts(setting)).collect();
        thread_rules::room_badge(self.main.by(setting), &facts)
    }
}

impl Default for ListData {
    fn default() -> Self {
        Self {
            entries: Vector::new(),
            paging: Paging::Loading,
            first_page_ended: false,
            failed: false,
            main: Counts::NONE,
        }
    }
}

/// A thread panel's send that waits for the user's answer.
enum ThreadWaiting {
    /// What `writing.composer.confirm_send` asks about: the panel's reply, as
    /// `PendingSend::Text` without a reply target, or a module's send held
    /// in it, such as a poll vote (`PendingSend::Module`).
    Send(PendingSend),
    /// A long reply: how it goes is asked first (`long_message.rs`).
    Long {
        /// The question.
        ask: LongAsk,
        /// The reply.
        said: Said,
        /// Whether the user confirmed this reply to a pooled root, which it
        /// carries again.
        root_confirmed: bool,
    },
    /// What `writing.composer.confirm_send` asks about once the user has confirmed
    /// this reply to a pooled root, which it carries again.
    PooledSend(Said),
    /// A reply the actor refused because the thread's root is one the key
    /// pool shows from another account's keys and the user has not
    /// confirmed replying to it (the core's `needs_confirmation`, KS-24;
    /// D46). Confirming sends this reply again with the confirmation; the
    /// next reply asks again.
    PooledRoot {
        /// The reply.
        said: Said,
        /// Whether it already carried the user's confirmation that
        /// `writing.composer.confirm_send` asked for, which it carries again.
        send_confirmed: bool,
    },
    /// A sticker or a file the actor refused for the same reason.
    PooledNonText {
        /// The sticker or the file.
        send: NonText,
        /// Whether it already carried the user's confirmation that
        /// `writing.composer.confirm_send` asked for, which it carries again.
        send_confirmed: bool,
    },
    /// A command to a bot the actor refused for the same reason.
    PooledToBot {
        /// The command.
        send: ToBot,
        /// Whether it already carried the user's confirmation that
        /// `writing.composer.confirm_send` asked for, which it carries again.
        send_confirmed: bool,
    },
    /// A reaction to one of the thread's messages (`thread_reactions.rs`).
    Reaction {
        /// The reaction.
        reaction: ThreadReaction,
        /// What it waits for.
        asks: Asks,
    },
}

/// What a thread panel sends: a text, and the message of the thread that it
/// answers, if it answers one and not the thread alone (D1437).
#[derive(Clone)]
struct Said {
    body: DraftText,
    reply: Option<ReplyTo>,
}

/// A thread reply as it was sent to the actor, for its answer.
struct SentReply {
    /// The thread it goes to, whose draft it was.
    place: DraftPlace,
    said: Said,
    /// Whether it carried the user's confirmation that
    /// `writing.composer.confirm_send` asked for.
    send_confirmed: bool,
    /// Whether the user confirmed this reply to a pooled root.
    root_confirmed: bool,
    /// The question it asks about its length, if it does.
    ask: Option<LongAsk>,
}

/// Puts `arriving`, a thread panel's send that has to wait for the user,
/// behind the panel's dialog, whose waiting send is `slot`, as the core's
/// `hold_send` answers (SA-15): one send waits a panel, whichever dialog
/// it waits behind, and the send it refused, if any, is handed back.
fn hold_thread(slot: &mut Option<ThreadWaiting>, arriving: ThreadWaiting) -> Option<ThreadWaiting> {
    let held = kyubi_core::send::hold_send(slot.take(), arriving);
    *slot = Some(held.waits);
    held.refused
}

/// What a thread panel's snapshot names a reply to a pooled root that
/// waits for the user's confirmation.
pub(super) const POOLED_THREAD_REPLY: &str = "pooled_thread_reply";

/// The notice of a waiting move to an unread thread dropped because the
/// thread panel's composer holds a draft, which the move would drop.
pub(super) const KEPT_FOR_DRAFT: &str = "Stayed in this thread: its reply has a draft";

/// The notice of a move to an unread thread that finds none.
const NO_UNREAD_THREAD: &str = "No other unread thread";

/// A thread panel's or thread list's own state.
struct PanelUi {
    /// A thread panel's selected row.
    row: Option<RowKey>,
    /// The row that was selected before the keys came from the composer,
    /// for `timeline::ReturnToRow` (D863).
    earlier: Option<RowKey>,
    /// The row a jump led to, drawn as selected while it is, also where the
    /// composer has the keys (D521).
    led: Option<RowKey>,
    /// Where the pointer is among a thread panel's rows.
    pointed: Pointed,
    /// A thread panel's open card about the selected row (`who_reacted.rs`,
    /// D267, D514).
    card: Option<Card>,
    /// A thread panel's one send that waits for the user (SA-15),
    /// answered by `send_as::Confirm` or `send_as::Cancel`.
    send_confirm: Option<ThreadWaiting>,
    /// The replies from the panel whose answer has not come.
    sends: Vec<SendNumber>,
    /// A thread list's selected thread.
    thread: Option<ThreadKey>,
    /// A thread list's filter.
    filter: ThreadFilter,
    /// A thread panel's `threads::NextUnread` or `PrevUnread` that waits
    /// for its room's thread list: the core's (TH-14 to TH-16).
    unread: UnreadWait,
}

impl Default for PanelUi {
    fn default() -> Self {
        Self {
            row: None,
            earlier: None,
            led: None,
            pointed: Pointed::default(),
            card: None,
            send_confirm: None,
            sends: Vec::new(),
            thread: None,
            filter: ThreadFilter::All,
            unread: UnreadWait::none(),
        }
    }
}

impl PanelUi {
    /// Whether it asks about sending its reply.
    const fn asks_to_reply(&self) -> bool {
        matches!(
            self.send_confirm,
            Some(
                ThreadWaiting::PooledRoot { .. }
                    | ThreadWaiting::PooledSend(_)
                    | ThreadWaiting::PooledToBot { .. }
                    | ThreadWaiting::Long { .. }
                    | ThreadWaiting::Send(PendingSend::Text { .. } | PendingSend::ToBot(_))
            )
        )
    }
}

/// What the shell keeps of each thread and thread list panel of a workspace
/// that is not shown, by panel number.
#[derive(Default)]
pub(super) struct ThreadState {
    panels: HashMap<u64, PanelUi>,
    composers: HashMap<u64, Entity<TextareaState>>,
}

/// The thread panels of a workspace, shown or not, for a send that any panel
/// of messages may hold.
pub(super) struct ThreadPanels<'a> {
    panels: &'a mut HashMap<u64, PanelUi>,
    composers: &'a HashMap<u64, Entity<TextareaState>>,
}

impl ThreadPanels<'_> {
    /// Puts `pending` behind the confirmation of panel `panel`, as
    /// [`hold_thread`] does, or behind `room`, the one of a room's timeline,
    /// where the panel shows no thread. Says whether another send waits
    /// there, which stays.
    pub(super) fn hold(
        self,
        panel: u64,
        room: &mut Option<PendingSend>,
        pending: PendingSend,
    ) -> bool {
        if !self.composers.contains_key(&panel) {
            return hold_in(room, pending).is_some();
        }
        let slot = &mut self.panels.entry(panel).or_default().send_confirm;
        hold_thread(slot, ThreadWaiting::Send(pending)).is_some()
    }
}

impl ThreadState {
    /// Its panels.
    pub(super) const fn panels(&mut self) -> ThreadPanels<'_> {
        ThreadPanels {
            panels: &mut self.panels,
            composers: &self.composers,
        }
    }

    /// Keeps the state of the `live` panels alone.
    pub(super) fn keep(&mut self, live: &[u64]) {
        self.panels.retain(|raw, _| live.contains(raw));
        self.composers.retain(|raw, _| live.contains(raw));
    }

    /// Whether panel `panel` asks about sending its reply.
    pub(super) fn asks_to_reply(&self, panel: u64) -> bool {
        self.panels.get(&panel).is_some_and(PanelUi::asks_to_reply)
    }

    /// Whether nothing in panel `panel` waits for the user or an answer.
    pub(super) fn is_idle(&self, panel: u64) -> bool {
        self.panels
            .get(&panel)
            .is_none_or(|ui| ui.send_confirm.is_none() && ui.sends.is_empty())
    }

    /// Takes `left`'s panel `old` over as panel `now`.
    pub(super) fn carry(&mut self, left: &mut Self, old: u64, now: PanelId) {
        if let Some(composer) = left.composers.remove(&old) {
            self.composers.insert(now.raw(), composer);
        }
        if let Some(mut ui) = left.panels.remove(&old) {
            match &mut ui.send_confirm {
                Some(ThreadWaiting::Send(pending)) => pending.move_to(now),
                Some(ThreadWaiting::PooledNonText { send, .. }) => send.move_to(now),
                Some(ThreadWaiting::PooledToBot { send, .. }) => send.move_to(now),
                Some(ThreadWaiting::Reaction { reaction, .. }) => reaction.move_to(now),
                Some(
                    ThreadWaiting::PooledSend(_)
                    | ThreadWaiting::PooledRoot { .. }
                    | ThreadWaiting::Long { .. },
                )
                | None => {}
            }
            self.panels.insert(now.raw(), ui);
        }
    }
}

/// The workspace's thread state.
#[derive(Default)]
pub(super) struct ThreadsUi {
    /// The interned thread contexts: context key to (account, room, thread).
    threads: HashMap<u64, (usize, RoomKey, ThreadKey)>,
    /// The interned thread list contexts: context key to (account, room).
    lists: HashMap<u64, (usize, RoomKey)>,
    /// Each account's data, by its index.
    data: HashMap<usize, AccountThreads>,
    /// Each panel's own state, by `PanelId`.
    panels: HashMap<u64, PanelUi>,
    /// Each thread panel's composer, by `PanelId`.
    composers: HashMap<u64, Entity<TextareaState>>,
    /// The threads, as (account, room, thread), whose root the user
    /// confirmed replying to when the timeline's pooled-row confirmation
    /// asked (KS-24): their panels' replies carry the confirmation, until
    /// no panel shows the thread.
    confirmed_roots: HashSet<(usize, RoomKey, ThreadKey)>,
    /// Each thread panel's list, by `PanelId`.
    pub(super) shown: HashMap<u64, ShownThread>,
    /// The paging watch of each thread shown (`thread_paging.rs`).
    pub(super) watches: HashMap<(usize, RoomKey, ThreadKey), Rc<RefCell<PageWatch>>>,
    /// The threads, as (account, room, thread), a diff of which did not fit
    /// their rows (TL-3): opened again at the next reconcile.
    unfit: Vec<(usize, RoomKey, ThreadKey)>,
}

/// A thread panel's list: one item for each row of its thread's mirror,
/// oldest first, drawn or not, as a timeline panel's list holds
/// (`timeline_list.rs`).
pub(super) struct ShownThread {
    /// The thread the panel shows, as (account, room, thread).
    pub(super) thread: (usize, RoomKey, ThreadKey),
    /// The list GPUI draws.
    pub(super) list: ListState,
    /// The revision of the rows: it moves with every change of them.
    pub(super) revision: u64,
    /// What the list drew in its latest layout.
    pub(super) record: Record,
    /// What the panel's latest step of its thread's watch saw: the rows'
    /// revision and the rows on screen. None before its first step.
    pub(super) stepped: Option<(u64, Option<Screen>)>,
    /// How its rows stood among their senders' messages when they were last
    /// drawn (D264).
    runs: LastRuns,
}

/// How far above and below the viewport a thread panel's list measures
/// rows, as a timeline panel's does.
const OVERDRAW: f32 = 400.;

/// The rows of `list` in view, or none where the list stands at its end:
/// GPUI names no row on screen there (verification.md §36, reading 38), and
/// from there the newest row is the one the core answers.
pub(super) fn rows_in_view(list: &ListState) -> Option<Screen> {
    if list.is_following_tail() || list.is_scrolled_to_end() != Some(false) {
        return None;
    }
    let view = list.viewport_bounds();
    let first = list.logical_scroll_top().item_ix;
    let seen = (first..list.item_count())
        .take_while(|place| {
            let bounds = list.bounds_for_item(*place);
            bounds.is_some_and(|bounds| bounds.intersects(&view))
        })
        .count();
    Some(Screen {
        first,
        end: first + seen,
    })
}

/// Carries out one call of the core's on a thread panel's list (TL-1), as
/// a timeline panel's list does.
fn carry_out(list: &ListState, call: ListCall) {
    match call {
        ListCall::Splice { start, end, count } => list.splice(start..end, count),
        ListCall::Replace { index } => list.splice(index..index + 1, 1),
        ListCall::Reset { count } => list.reset(count),
        ListCall::Nothing | ListCall::Unfit => {}
    }
}

/// Where a thread panel's list stands before a batch that changes its rows
/// `held`: the key of the row at the top of its view and how far into that
/// row, as a timeline panel's (`TimelineLists::anchor`). None when the list
/// follows its tail, which the batch keeps.
fn anchor_of(list: &ListState, held: &Vector<TimelineRow>) -> Option<(RowKey, Pixels)> {
    if list.is_following_tail() {
        return None;
    }
    let top = list.logical_scroll_top();
    held.get(top.item_ix)
        .map(|row| (row.key, top.offset_in_item))
}

/// Puts the list back where `anchor` says it stood, unless it still stands
/// there. A key no row of `rows` holds leaves the list where it is.
fn restore(list: &ListState, (key, offset_in_item): (RowKey, Pixels), rows: &Vector<TimelineRow>) {
    if let Some(item_ix) = rows.iter().position(|row| row.key == key)
        && list.logical_scroll_top().item_ix != item_ix
    {
        list.scroll_to(ListOffset {
            item_ix,
            offset_in_item,
        });
    }
}

impl ThreadsUi {
    /// Forgets every panel's state, composer and list, for a newly loaded
    /// workspace whose panel numbers mean other panels (`layouts.rs`).
    pub(super) fn forget_panels(&mut self) {
        self.panels.clear();
        self.composers.clear();
        self.shown.clear();
    }

    /// Forgets the selection and the filter of the thread list at the side
    /// of timeline panel `panel`: it is gone.
    pub(super) fn forget_list_panel(&mut self, panel: u64) {
        self.panels.remove(&panel);
    }

    /// Takes the state its panels leave behind with their workspace. A move
    /// to the next unread thread that waited for a thread list ends.
    pub(super) fn take_state(&mut self) -> ThreadState {
        let mut panels = std::mem::take(&mut self.panels);
        for ui in panels.values_mut() {
            ui.unread = UnreadWait::none();
        }
        ThreadState {
            panels,
            composers: std::mem::take(&mut self.composers),
        }
    }

    /// Puts the state of a workspace that comes back in place.
    pub(super) fn put_state(&mut self, state: ThreadState) {
        self.panels = state.panels;
        self.composers = state.composers;
    }

    /// Whether thread panel `panel` draws its thread's newest row, read
    /// from its list as a timeline panel's is (`TimelineLists::at_tail`):
    /// it follows its tail, or it is scrolled to its end. A panel without
    /// a list draws nothing yet.
    pub(super) fn at_tail(&self, panel: u64) -> bool {
        self.shown.get(&panel).is_some_and(|shown| {
            shown.list.is_following_tail() || shown.list.is_scrolled_to_end() == Some(true)
        })
    }

    /// Whether thread panel `panel` has a move to an unread thread waiting
    /// for its room's thread list.
    #[cfg(test)]
    pub(super) fn unread_waits(&self, panel: u64) -> bool {
        self.panels.get(&panel).is_some_and(|ui| ui.unread.waits())
    }

    /// The row selected in thread panel `panel`.
    pub(super) fn selected_row(&self, panel: u64) -> Option<RowKey> {
        self.panels.get(&panel)?.row
    }

    /// Whether the row now selected in thread panel `panel` is one that a
    /// jump led to.
    fn points_out(&self, panel: u64) -> bool {
        let ui = self.panels.get(&panel);
        ui.is_some_and(|ui| ui.led.is_some() && ui.led == ui.row)
    }

    /// Selects a row of thread panel `panel`, for the view tests.
    #[cfg(test)]
    pub(super) fn select(&mut self, panel: u64, row: RowKey) {
        self.panels.entry(panel).or_default().row = Some(row);
    }

    /// How the rows of thread panel `panel` stand among their senders'
    /// messages, where `places` holds the rows it draws; the rows that
    /// gained or lost their head since the last frame are measured again
    /// (D264).
    pub(super) fn runs(&self, panel: u64, places: &[Option<usize>], arrived: &Arrived) -> Vec<Run> {
        let Some(shown) = self.shown.get(&panel) else {
            return Vec::new();
        };
        let (account, room, thread) = shown.thread;
        let Some(rows) = self.rows(account, room, thread) else {
            return Vec::new();
        };
        let drawn = |ix, row: &TimelineRow| {
            matches!(row.content, RowContent::Virtual(Divider::Day(_)))
                || places.get(ix).copied().flatten().is_some()
        };
        let reached = |row| arrived.reached(account, row);
        let runs = runs::runs(rows, None, drawn, |_| true, reached);
        shown.runs.settle(&shown.list, rows, &runs);
        runs
    }

    /// The list of thread panel `panel`, once it was reconciled.
    pub(super) fn list_of(&self, panel: u64) -> Option<&ListState> {
        self.shown.get(&panel).map(|shown| &shown.list)
    }

    /// Measures every row of every thread panel's list again, as
    /// `TimelineLists::remeasure` does (D170).
    pub(super) fn remeasure(&self) {
        for shown in self.shown.values() {
            shown.list.remeasure();
        }
    }

    /// Measures the rows `which` picks again in each thread panel of
    /// (`account`, `room`): a fallback row's formatted text, parsed off the
    /// UI thread, or an image's preview changes a row's height.
    pub(super) fn remeasure_rows(
        &self,
        account: usize,
        room: RoomKey,
        which: &dyn Fn(&TimelineRow) -> bool,
    ) {
        for shown in self.shown.values() {
            let (a, r, thread) = shown.thread;
            if (a, r) != (account, room) {
                continue;
            }
            let rows = self.rows(account, room, thread).into_iter().flatten();
            for (place, _) in rows.enumerate().filter(|(_, row)| which(row)) {
                shown.list.remeasure_items(place..place + 1);
            }
        }
    }

    /// What a context key names, if it is a thread's or a thread list's.
    pub(super) fn kind(&self, context: u64) -> Option<PanelKind> {
        if let Some((account, room, thread)) = self.threads.get(&context) {
            return Some(PanelKind::Thread(*account, *room, *thread));
        }
        self.lists
            .get(&context)
            .map(|(account, room)| PanelKind::ThreadList(*account, *room))
    }

    /// Takes an actor's thread event for account `index`. A thread
    /// timeline's diffs go to its mirror through the core's `list_call`, as
    /// a room timeline's do (`AccountModel::apply_timeline`, TL-1 to TL-3),
    /// and its calls to the lists of the panels that show the thread. A
    /// diff that does not fit, and every diff after it in the batch, is
    /// applied to nothing, and the thread is noted to be opened again.
    pub(super) fn apply(&mut self, index: usize, event: ThreadEvent) {
        let data = self.data.entry(index).or_default();
        match event {
            ThreadEvent::Timeline {
                room,
                thread,
                diffs,
            } => {
                let rows = data.timelines.entry((room, thread)).or_default();
                let mut len = rows.len();
                let mut calls = Vec::with_capacity(diffs.len());
                let mut kinds = Vec::with_capacity(diffs.len());
                let held = rows.clone();
                for diff in diffs {
                    let step = list_call(len, crate::accounts::list_diff(&diff));
                    if step.call == ListCall::Unfit {
                        if !self.unfit.contains(&(index, room, thread)) {
                            self.unfit.push((index, room, thread));
                        }
                        break;
                    }
                    kinds.push(diff_kind(&diff));
                    diff.apply(rows);
                    len = step.len;
                    calls.push(step.call);
                }
                for shown in self
                    .shown
                    .values_mut()
                    .filter(|s| s.thread == (index, room, thread))
                {
                    // A batch that replaces the rows, or takes them out and
                    // puts them in again around older ones, loses the
                    // list's scroll position: where it stood is read first.
                    let anchor = anchor_of(&shown.list, &held);
                    for call in &calls {
                        carry_out(&shown.list, *call);
                    }
                    if let Some(anchor) = anchor {
                        restore(&shown.list, anchor, rows);
                    }
                    if calls.iter().any(|call| *call != ListCall::Nothing) {
                        shown.revision = shown.revision.wrapping_add(1);
                    }
                }
                // Whether the applied diffs replaced the rows is the core's
                // (EF-10), as for a room's timeline.
                if refills_first_screen(&kinds)
                    && let Some(watch) = self.watches.get(&(index, room, thread))
                {
                    watch.borrow_mut().replaced();
                }
            }
            ThreadEvent::Info {
                room,
                thread,
                root,
                info,
            } => {
                let held = data.info.entry((room, thread)).or_insert((None, info));
                if root.is_some() {
                    held.0 = root;
                }
                held.1 = info;
            }
            ThreadEvent::List { room, update } => {
                let list = data.lists.entry(room).or_default();
                match update {
                    // An `Idle` of the list before may have come after the
                    // new one was asked for.
                    ListUpdate::Opened => *list = ListData::default(),
                    ListUpdate::Entries(diffs) => {
                        for diff in diffs {
                            diff.apply(&mut list.entries);
                        }
                    }
                    ListUpdate::Paging(paging) => {
                        list.paging = paging;
                        match paging {
                            Paging::Loading => list.failed = false,
                            Paging::Idle { .. } => list.first_page_ended = true,
                        }
                    }
                    ListUpdate::Main(counts) => list.main = counts,
                    ListUpdate::Failed => list.failed = true,
                }
            }
        }
    }

    /// Notes that the room's list was asked for, the first time or again:
    /// no page of it has ended, so no waiting move is made from a page of
    /// the list before it (TH-15). What that list held is shown until the
    /// actor says that the new one is open.
    pub(super) fn list_asked(&mut self, account: usize, room: RoomKey) {
        let lists = &mut self.data.entry(account).or_default().lists;
        let list = lists.entry(room).or_default();
        list.paging = Paging::Loading;
        list.first_page_ended = false;
        list.failed = false;
    }

    pub(super) fn list(&self, account: usize, room: RoomKey) -> Option<&ListData> {
        self.data.get(&account)?.lists.get(&room)
    }

    pub(super) fn rows(
        &self,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
    ) -> Option<&Vector<TimelineRow>> {
        self.data.get(&account)?.timelines.get(&(room, thread))
    }

    /// The panels shown.
    pub(super) const fn panels(&mut self) -> ThreadPanels<'_> {
        ThreadPanels {
            panels: &mut self.panels,
            composers: &self.composers,
        }
    }

    /// The rows of each thread of `room` that is loaded.
    pub(super) fn rows_in(
        &self,
        account: usize,
        room: RoomKey,
    ) -> impl Iterator<Item = &Vector<TimelineRow>> {
        let data = self.data.get(&account).into_iter();
        let all = data.flat_map(|data| &data.timelines);
        all.filter(move |((of, _), _)| *of == room)
            .map(|(_, rows)| rows)
    }

    /// Whether thread panel `panel` asks about sending its reply.
    pub(super) fn asks_to_reply(&self, panel: u64) -> bool {
        self.panels.get(&panel).is_some_and(PanelUi::asks_to_reply)
    }

    /// Whether thread panel `panel` asks about a send that answers one of the
    /// thread's messages.
    pub(super) fn asks_about_answer(&self, panel: u64) -> bool {
        let ui = self.panels.get(&panel);
        match ui.and_then(|ui| ui.send_confirm.as_ref()) {
            Some(
                ThreadWaiting::Long { said, .. }
                | ThreadWaiting::PooledSend(said)
                | ThreadWaiting::PooledRoot { said, .. },
            ) => said.reply.is_some(),
            Some(ThreadWaiting::Send(pending)) => pending.replies(),
            Some(ThreadWaiting::PooledNonText { send, .. }) => send.replies(),
            Some(ThreadWaiting::PooledToBot { .. } | ThreadWaiting::Reaction { .. }) | None => {
                false
            }
        }
    }

    /// Thread panel `panel`'s composer.
    pub(super) fn composer(&self, panel: u64) -> Option<&Entity<TextareaState>> {
        self.composers.get(&panel)
    }

    /// Takes the composer of thread panel `panel` out, with its text.
    pub(super) fn take_composer(&mut self, panel: u64) -> Option<Entity<TextareaState>> {
        self.composers.remove(&panel)
    }

    /// Whether a send waits for the user in thread panel `panel`.
    pub(super) fn waits(&self, panel: u64) -> bool {
        self.panels
            .get(&panel)
            .is_some_and(|u| u.send_confirm.is_some())
    }

    /// The question thread panel `panel` asks about a long reply.
    pub(super) fn long_ask(&self, panel: u64) -> Option<&LongAsk> {
        match self.panels.get(&panel)?.send_confirm.as_ref()? {
            ThreadWaiting::Long { ask, .. } => Some(ask),
            _ => None,
        }
    }

    /// As [`Self::long_ask`], to change what its box says.
    pub(super) fn long_ask_mut(&mut self, panel: u64) -> Option<&mut LongAsk> {
        match self.panels.get_mut(&panel)?.send_confirm.as_mut()? {
            ThreadWaiting::Long { ask, .. } => Some(ask),
            _ => None,
        }
    }

    /// Drops an edit that waits for the user in thread panel `panel`.
    pub(super) fn drop_waiting_edit(&mut self, panel: u64) {
        if let Some(ui) = self.panels.get_mut(&panel)
            && matches!(&ui.send_confirm, Some(ThreadWaiting::Send(send)) if send.is_edit())
        {
            ui.send_confirm = None;
        }
    }

    /// Puts `pending` behind thread panel `panel`'s confirmation, as
    /// [`hold_thread`] does. Whether another send waits there, which stays.
    pub(super) fn hold(&mut self, panel: u64, pending: PendingSend) -> bool {
        let slot = &mut self.panels.entry(panel).or_default().send_confirm;
        hold_thread(slot, ThreadWaiting::Send(pending)).is_some()
    }

    /// Has thread panel `panel` ask whether `send` may answer the
    /// thread's root, which another account's keys decrypted. Whether another
    /// send waits there, which stays (D70).
    pub(super) fn hold_nontext(&mut self, panel: u64, send: NonText, send_confirmed: bool) -> bool {
        let slot = &mut self.panels.entry(panel).or_default().send_confirm;
        let arriving = ThreadWaiting::PooledNonText {
            send,
            send_confirmed,
        };
        hold_thread(slot, arriving).is_some()
    }

    /// The same for a command to a bot.
    pub(super) fn hold_to_bot(&mut self, panel: u64, send: ToBot, send_confirmed: bool) -> bool {
        let slot = &mut self.panels.entry(panel).or_default().send_confirm;
        let arriving = ThreadWaiting::PooledToBot {
            send,
            send_confirmed,
        };
        hold_thread(slot, arriving).is_some()
    }

    /// `send_as::Cancel` in thread panel `panel`: drops its waiting send, and
    /// gives back a sticker or a file. A reply's draft stays in the composer.
    pub(super) fn drop_waiting(&mut self, panel: u64) -> Option<PendingSend> {
        match self.panels.get_mut(&panel)?.send_confirm.take()? {
            ThreadWaiting::Send(pending) => Some(pending),
            ThreadWaiting::PooledNonText { send, .. } => Some(PendingSend::NonText(send)),
            _ => None,
        }
    }

    /// Whether what waits for the user in thread panel `panel` is file
    /// `item` of its review dialog.
    pub(super) fn file_waits(&self, panel: u64, item: u64) -> bool {
        let waiting = self.panels.get(&panel).map(|ui| &ui.send_confirm);
        matches!(
            waiting,
            Some(Some(
                ThreadWaiting::Send(PendingSend::NonText(send))
                    | ThreadWaiting::PooledNonText { send, .. }
            )) if send.file() == Some(item)
        )
    }

    /// Has thread panel `panel` ask what `reaction` waits for. Whether
    /// another send waits there, which stays (D70).
    pub(super) fn hold_reaction(
        &mut self,
        panel: u64,
        reaction: ThreadReaction,
        asks: Asks,
    ) -> bool {
        let slot = &mut self.panels.entry(panel).or_default().send_confirm;
        hold_thread(slot, ThreadWaiting::Reaction { reaction, asks }).is_some()
    }

    /// Where the pointer is among thread panel `panel`'s rows.
    pub(super) fn pointed(&self, panel: u64) -> Pointed {
        self.panels
            .get(&panel)
            .map_or_else(Pointed::default, |ui| ui.pointed)
    }

    /// The same, to move it; none once the panel shows no thread.
    pub(super) fn pointed_mut(&mut self, panel: u64) -> Option<&mut Pointed> {
        self.shown
            .contains_key(&panel)
            .then(|| &mut self.panels.entry(panel).or_default().pointed)
    }

    /// The card thread panel `panel` shows about its selected message.
    pub(super) fn card(&self, panel: u64) -> Option<&Card> {
        self.panels.get(&panel)?.card.as_ref()
    }

    /// The same card, to open or close it.
    pub(super) fn card_slot(&mut self, panel: u64) -> &mut Option<Card> {
        &mut self.panels.entry(panel).or_default().card
    }

    /// Whether the user confirmed answering the root of a thread, which
    /// another account's keys decrypted, when they opened it.
    pub(super) fn root_confirmed(&self, account: usize, room: RoomKey, thread: ThreadKey) -> bool {
        self.confirmed_roots.contains(&(account, room, thread))
    }

    pub(super) fn info(&self, account: usize, room: RoomKey, thread: ThreadKey) -> Option<&Header> {
        self.data.get(&account)?.info.get(&(room, thread))
    }

    /// Who wrote the message a thread started with, and its text: from the
    /// thread itself, or while it loads from the room's list of threads.
    pub(super) fn root(
        &self,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
    ) -> Option<(&Person, &str)> {
        if let Some((Some((sender, text)), _)) = self.info(account, room, thread) {
            return Some((sender, text));
        }
        let entries = &self.list(account, room)?.entries;
        let entry = entries.iter().find(|e| e.thread == thread)?;
        Some((&entry.root, &entry.root_body))
    }

    /// Thread list `panel`'s selected thread.
    pub(super) fn selected_entry(&self, panel: u64) -> Option<ThreadKey> {
        self.panels.get(&panel).and_then(|ui| ui.thread)
    }

    /// Thread list `panel`'s filter.
    pub(super) fn filter(&self, panel: u64) -> ThreadFilter {
        self.panels
            .get(&panel)
            .map_or(ThreadFilter::All, |ui| ui.filter)
    }

    /// Forgets a list the actor could not open at all (it did not know the
    /// room): no page of it will ever end, so the next press asks again.
    fn drop_refused_list(&mut self, account: usize, room: RoomKey) {
        if let Some(data) = self.data.get_mut(&account) {
            let refused = |l: &ListData| l.failed && !l.first_page_ended;
            data.lists.retain(|key, l| *key != room || !refused(l));
        }
    }

    /// How the room's thread list stands, for a move to an unread thread
    /// (TH-14, TH-15).
    fn list_facts(&self, account: usize, room: RoomKey) -> ThreadListFacts {
        let list = self.list(account, room);
        ThreadListFacts {
            held: list.is_some(),
            first_page_ended: list.is_some_and(|l| l.first_page_ended),
            failed: list.is_some_and(|l| l.failed),
        }
    }

    /// The marks of the threads the room's list holds, in its order, and
    /// the place of `thread` among them. A thread panel has no filter, so
    /// every listed thread counts.
    fn list_marks(
        &self,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
        setting: RoomMentions,
    ) -> (Vec<ThreadMark>, Option<usize>) {
        let Some(list) = self.list(account, room) else {
            return (Vec::new(), None);
        };
        let marks = list
            .entries
            .iter()
            .map(|e| thread_rules::thread_badge(e.info.facts(setting)).mark)
            .collect();
        (marks, list.entries.iter().position(|e| e.thread == thread))
    }

    /// The thread at `place` of the room's list, as an answer over
    /// [`Self::list_marks`] names it.
    fn listed(&self, account: usize, room: RoomKey, place: usize) -> Option<ThreadKey> {
        Some(self.list(account, room)?.entries.get(place)?.thread)
    }
}

/// The written-out name of a mark, for labels and snapshots.
pub(super) fn mark_name(mark: ThreadMark) -> &'static str {
    match mark {
        ThreadMark::None => "none",
        ThreadMark::Quiet => "quiet",
        ThreadMark::Unread => "unread",
        ThreadMark::Mention => "mention",
    }
}

/// What a badge says, for the accessible label: the mark and the counts.
pub(super) fn badge_text(badge: ThreadBadge) -> String {
    match badge.mark {
        ThreadMark::None => "nothing unread".to_owned(),
        ThreadMark::Quiet => "unread, not counted".to_owned(),
        ThreadMark::Unread => format!("{} unread", badge.count),
        ThreadMark::Mention => {
            format!("{} unread, {}", badge.count, mentions_text(badge.mentions))
        }
    }
}

/// A room badge as labels read it: the thread list's and the navigator's.
pub(super) fn room_badge_text(badge: RoomBadge) -> String {
    if !badge.unread {
        return "nothing unread".to_owned();
    }
    let mut text = match badge.count {
        // What is unread there counts for nothing, as in a muted room.
        0 => "unread".to_owned(),
        count => format!("{count} unread"),
    };
    if badge.mentions > 0 {
        text.push_str(", ");
        text.push_str(&mentions_text(badge.mentions));
    }
    text
}

/// How many mentions, in words.
pub(super) fn mentions_text(count: u64) -> String {
    match count {
        1 => "1 mention".to_owned(),
        _ => format!("{count} mentions"),
    }
}

/// The row's text, for the rows thread panel `p` draws, with the spoilers
/// it has not revealed masked.
fn row_text(ws: &Workspace, p: u64, row: &TimelineRow) -> Option<String> {
    match &row.content {
        RowContent::Message { body, .. } => Some(ws.shown_body(p, row, body)),
        RowContent::Undecryptable => Some(super::row_actions::undecryptable_text(row)),
        _ => super::changes::deletion(row).map(|line| line.label),
    }
}

/// What thread panels draw `row` by, a row of their room's threads: as the
/// room's timeline does, but that each deleted message stands by itself
/// (D1033).
fn row_kind(
    row: &TimelineRow,
    dispatched: super::row_actions::Dispatched<'_>,
    looks: &Looks,
) -> RowKind {
    match &row.content {
        RowContent::Change(change) if change.is_deleted_message() => {
            if looks.of(row, change) == Look::Hidden {
                RowKind::Undrawn
            } else {
                RowKind::Change
            }
        }
        _ => super::row_actions::row_kind(row, dispatched),
    }
}

/// Whether a timeline panel's request is for the threads at its side while
/// they have its keys.
const fn answered_by_list(request: HostRequest) -> bool {
    matches!(
        request,
        HostRequest::OpenThread
            | HostRequest::OpenThreadElsewhere
            | HostRequest::FocusParentTimeline
            | HostRequest::ToggleThreadSubscription
            | HostRequest::MarkThreadRead
            | HostRequest::ToggleThreadFilter
            | HostRequest::LoadMoreThreads
            | HostRequest::SelectNextThread
            | HostRequest::SelectPrevThread
            | HostRequest::NextUnreadThread
            | HostRequest::PrevUnreadThread
    )
}

/// Whether the core counts a thread's badge as something to go to: it
/// makes its room unread (TH-7).
pub(super) fn wants_reading(badge: ThreadBadge) -> bool {
    matches!(badge.mark, ThreadMark::Unread | ThreadMark::Mention)
}

/// The view host: the workspace of each window.
#[derive(Default)]
pub(crate) struct Hosts(HashMap<WindowId, WeakEntity<Workspace>>);

impl Global for Hosts {}

struct Host;

/// The workspace of `window`, which hosts its modules' views.
pub(super) fn workspace_of(window: &Window, app: &App) -> Result<Entity<Workspace>, HostError> {
    let id = window.window_handle().window_id();
    app.try_global::<Hosts>()
        .and_then(|h| h.0.get(&id).cloned())
        .and_then(|w| w.upgrade())
        .ok_or(HostError::NoHost)
}

impl ViewHost for Host {
    fn place(&self, cx: &ActionCx, window: &Window, app: &App) -> Result<PanelPlace, HostError> {
        let workspace = workspace_of(window, app)?;
        workspace.read(app).panel_place(cx.panel)
    }

    fn tell(
        &self,
        text: String,
        _cx: &ActionCx,
        window: &mut Window,
        app: &mut App,
    ) -> Result<(), HostError> {
        let workspace = workspace_of(window, app)?;
        workspace.update(app, |ws, wcx| {
            // By the host's contract the text says why the action did nothing.
            ws.status = Some(StatusLine::refused(text));
            ws.data_revision += 1;
            wcx.notify();
        });
        Ok(())
    }

    fn request(
        &self,
        request: HostRequest,
        cx: &ActionCx,
        window: &mut Window,
        app: &mut App,
    ) -> Result<(), HostError> {
        let id = window.window_handle().window_id();
        let workspace = app
            .try_global::<Hosts>()
            .and_then(|h| h.0.get(&id).cloned())
            .and_then(|w| w.upgrade())
            .ok_or(HostError::NoHost)?;
        let panel = cx.panel;
        workspace.update(app, |ws, wcx| ws.host_request(request, panel, window, wcx))
    }

    fn broadcast(
        &self,
        broadcast: Broadcast,
        cx: &ActionCx,
        window: &mut Window,
        app: &mut App,
    ) -> Result<(), HostError> {
        let workspace = workspace_of(window, app)?;
        let panel = cx.panel;
        workspace.update(app, |ws, wcx| {
            ws.open_broadcast(panel, broadcast, window, wcx)
        })
    }

    fn hold_send(
        &self,
        held: HeldSend,
        cx: &ActionCx,
        window: &mut Window,
        app: &mut App,
    ) -> Result<(), HostError> {
        let id = window.window_handle().window_id();
        let workspace = app
            .try_global::<Hosts>()
            .and_then(|h| h.0.get(&id).cloned())
            .and_then(|w| w.upgrade())
            .ok_or(HostError::NoHost)?;
        let panel = cx.panel;
        workspace.update(app, |ws, wcx| ws.hold_module_send(panel, held, window, wcx))
    }
}

/// Makes `workspace` the view host of its window, and installs the host.
pub(super) fn register_host(window: &Window, workspace: WeakEntity<Workspace>, cx: &mut App) {
    if !cx.has_global::<ViewHostGlobal>() {
        cx.set_global(ViewHostGlobal(Rc::new(Host)));
    }
    let id = window.window_handle().window_id();
    cx.default_global::<Hosts>().0.insert(id, workspace);
}

impl Workspace {
    /// Makes context `key`, a restored panel's, the thread panel of
    /// (account, room, thread), once the account answered that it still
    /// has the room and threads are on (`session.rs`, D110). The panel
    /// keeps its context, so the core is not asked to change anything.
    pub(super) fn adopt_thread_context(
        &mut self,
        key: u64,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
    ) {
        self.threads.threads.insert(key, (account, room, thread));
    }

    /// Makes context `key`, a restored panel's, the thread list of
    /// (account, room), as [`Self::adopt_thread_context`] does a thread.
    pub(super) fn adopt_thread_list_context(&mut self, key: u64, account: usize, room: RoomKey) {
        self.threads.lists.insert(key, (account, room));
    }

    /// The context key of a thread, interned on first use.
    fn thread_context(&mut self, account: usize, room: RoomKey, thread: ThreadKey) -> ContextKey {
        let interned = self.pick_key(
            self.threads
                .threads
                .iter()
                .filter(|(_, v)| **v == (account, room, thread))
                .map(|(key, _)| *key),
        );
        if let Some(key) = interned {
            return ContextKey::new(key);
        }
        let key = self.next_context;
        self.next_context += 1;
        self.threads.threads.insert(key, (account, room, thread));
        ContextKey::new(key)
    }

    /// What a thread panel of (account, room, thread) is to the core: for
    /// an open, and for a restored layout (`session.rs`).
    pub(super) fn thread_facts(
        &mut self,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
    ) -> Option<PanelFacts> {
        let raw = u32::try_from(account + 1).ok()?;
        Some(PanelFacts {
            context: self.thread_context(account, room, thread),
            role: PanelRole::Timeline,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        })
    }

    /// What the thread list of (account, room) is to the core: for an
    /// open, and for a restored layout (`session.rs`).
    pub(super) fn thread_list_facts(
        &mut self,
        account: usize,
        room: RoomKey,
    ) -> Option<PanelFacts> {
        let raw = u32::try_from(account + 1).ok()?;
        Some(PanelFacts {
            context: self.thread_list_context(account, room),
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        })
    }

    /// The context key of a room's thread list, interned on first use.
    fn thread_list_context(&mut self, account: usize, room: RoomKey) -> ContextKey {
        let interned = self.pick_key(
            self.threads
                .lists
                .iter()
                .filter(|(_, v)| **v == (account, room))
                .map(|(key, _)| *key),
        );
        if let Some(key) = interned {
            return ContextKey::new(key);
        }
        let key = self.next_context;
        self.next_context += 1;
        self.threads.lists.insert(key, (account, room));
        ContextKey::new(key)
    }

    /// A thread panel's composer, for the composer actions.
    pub(super) fn thread_composer(&self, panel: PanelId) -> Option<Entity<TextareaState>> {
        self.threads.composers.get(&panel.raw()).cloned()
    }

    /// Makes a composer for every thread panel that has none, drops those
    /// of closed panels, and stops the actor's thread timelines and lists
    /// no panel shows any more.
    pub(super) fn reconcile_threads(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panels = self.layout.panels();
        let live: Vec<u64> = panels.iter().map(PanelId::raw).collect();
        self.threads.composers.retain(|raw, _| live.contains(raw));
        self.threads.panels.retain(|raw, _| live.contains(raw));
        // A panel's list goes with the panel, or with the thread it showed.
        let kinds: HashMap<u64, PanelKind> = panels
            .iter()
            .map(|p| (p.raw(), self.panel_kind(*p)))
            .collect();
        self.threads.shown.retain(|raw, shown| {
            let (account, room, thread) = shown.thread;
            kinds.get(raw) == Some(&PanelKind::Thread(account, room, thread))
        });
        let mut shown_threads = Vec::new();
        let mut shown_lists = Vec::new();
        for panel in panels {
            match self.panel_kind(panel) {
                PanelKind::Thread(account, room, thread) => {
                    shown_threads.push((account, room, thread));
                    self.keep_thread_panel_list(panel.raw(), (account, room, thread), cx);
                    // A thread panel keeps its room's thread list once
                    // one is loaded, for `threads::NextUnread`.
                    shown_lists.push((account, room));
                    if let std::collections::hash_map::Entry::Vacant(slot) =
                        self.threads.composers.entry(panel.raw())
                    {
                        // One that edits goes on with an edit set aside.
                        let of = (account, room, Some(thread));
                        let edits = self.edits.bring_back(of, panel);
                        slot.insert(edits.unwrap_or_else(|| cx.new(|cx| new_composer(window, cx))));
                    }
                    if let (Some(state), Some(model)) = (
                        self.threads.composers.get(&panel.raw()),
                        self.accounts.get(account),
                    ) {
                        let label = format!(
                            "Reply in thread in {} as {}",
                            model.room_name(room),
                            model.label
                        );
                        let id = format!("kyubi.panel.{THREAD_VIEW}.{}.composer", panel.raw());
                        state.update(cx, |state, _| {
                            state.set_accessibility(
                                InputAccessibility::new(Some(Role::MultilineTextInput))
                                    .with_label(Some(label.into()))
                                    .with_accessibility_id(Some(id.into())),
                            );
                        });
                    }
                }
                PanelKind::ThreadList(account, room) => shown_lists.push((account, room)),
                PanelKind::Timeline(account, room) if self.threads_shown(panel.raw()) => {
                    shown_lists.push((account, room));
                    // A sidebar restored before its account came asks now.
                    self.keep_thread_list(account, room);
                }
                _ => {}
            }
        }
        self.threads
            .watches
            .retain(|key, _| shown_threads.contains(key));
        // A confirmation for a pooled root lasts while a panel shows its
        // thread: reopened later, the thread asks again (D46).
        self.threads
            .confirmed_roots
            .retain(|key| shown_threads.contains(key));
        // What the actors keep open follows what the panels show.
        for (index, data) in &mut self.threads.data {
            let Some(model) = self.accounts.get(*index) else {
                continue;
            };
            let closed: Vec<(RoomKey, ThreadKey)> = data
                .timelines
                .keys()
                .filter(|(room, thread)| !shown_threads.contains(&(*index, *room, *thread)))
                .copied()
                .collect();
            for (room, thread) in closed {
                data.timelines.remove(&(room, thread));
                data.info.remove(&(room, thread));
                let _sent = model
                    .handle
                    .command(Command::Threads(ThreadCommand::Close { room, thread }));
            }
            let closed: Vec<RoomKey> = data
                .lists
                .keys()
                .filter(|room| !shown_lists.contains(&(*index, **room)))
                .copied()
                .collect();
            for room in closed {
                data.lists.remove(&room);
                let _sent = model
                    .handle
                    .command(Command::Threads(ThreadCommand::CloseList { room }));
            }
        }
        // A thread whose diff did not fit its rows is opened again through
        // its own account, which has the actor send its rows again as a
        // reset, as a room timeline is (`timeline_list.rs`).
        for (account, room, thread) in std::mem::take(&mut self.threads.unfit) {
            if !shown_threads.contains(&(account, room, thread)) {
                continue;
            }
            self.status = Some(
                "The thread shown was out of step with the account; it is opened again".into(),
            );
            self.forget_revealed(account, room, Shows::Thread(thread));
            if let Some(model) = self.accounts.get(account) {
                let _sent = model
                    .handle
                    .command(Command::Threads(ThreadCommand::Open { room, thread }));
            }
        }
        // Looked at once the frame has ended, when the layout may change.
        if self.threads.panels.values().any(|ui| ui.unread.waits()) {
            cx.defer_in(window, Self::look_at_unread);
        }
    }

    /// Asks the core what becomes of each thread panel's
    /// `threads::NextUnread` or `PrevUnread` that waits for its room's
    /// thread list (TH-15), and carries the answer out: the thread shown in
    /// the panel's place, or the move dropped, with a notice where the user
    /// has not simply moved on. Asked after every frame in which a move
    /// waits, so after each change of the focus, of the thread shown and of
    /// the list, as each of them draws one.
    fn look_at_unread(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        for panel in self.layout.panels() {
            if !self
                .threads
                .panels
                .get(&panel.raw())
                .is_some_and(|ui| ui.unread.waits())
            {
                continue;
            }
            let PanelKind::Thread(account, room, thread) = self.panel_kind(panel) else {
                continue;
            };
            let focused = self.layout.focused_panel() == panel;
            let list = self.threads.list_facts(account, room);
            let draft = self.thread_draft_held(panel, cx);
            let setting = self.room_mentions(account, room);
            let (marks, at) = self.threads.list_marks(account, room, thread, setting);
            let Some(ui) = self.threads.panels.get_mut(&panel.raw()) else {
                continue;
            };
            let look = ui.unread.looked(focused, thread.0, list, draft, &marks, at);
            let notice = match look {
                UnreadLook::Idle | UnreadLook::Waits => continue,
                UnreadLook::Show(place) => {
                    if let Some(next) = self.threads.listed(account, room, place) {
                        self.show_thread_in_place(panel, account, room, next, window, cx);
                    }
                    None
                }
                UnreadLook::Dropped(UnreadDrop::Left | UnreadDrop::NoList) => None,
                UnreadLook::Dropped(UnreadDrop::Failed) => {
                    Some(StatusLine::failed("The room's threads could not be loaded"))
                }
                UnreadLook::Dropped(UnreadDrop::Draft) => Some(KEPT_FOR_DRAFT.into()),
                UnreadLook::Dropped(UnreadDrop::NoneUnread) => Some(NO_UNREAD_THREAD.into()),
            };
            if notice.is_some() {
                self.notice = notice;
            }
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// Whether thread panel `panel` holds what the user has yet to send: a
    /// draft in its composer, or a file under review.
    fn thread_draft_held(&self, panel: PanelId, cx: &App) -> bool {
        self.review_dialogs.dialogs.contains_key(&panel.raw())
            || self
                .thread_composer(panel)
                .is_some_and(|composer| !composer.read(cx).value().is_empty())
    }

    /// Makes thread panel `panel`'s list, at the length of its thread's
    /// mirror, unless it has one. It follows its tail, and a scroll event
    /// redraws the workspace, so the receipts read whether it reached its
    /// end (`receipts.rs`).
    fn keep_thread_panel_list(
        &mut self,
        panel: u64,
        thread: (usize, RoomKey, ThreadKey),
        cx: &mut Context<'_, Self>,
    ) {
        if self.threads.shown.contains_key(&panel) {
            return;
        }
        let (account, room, key) = thread;
        let len = self.threads.rows(account, room, key).map_or(0, Vector::len);
        let list = ListState::new(len, ListAlignment::Bottom, px(OVERDRAW));
        list.set_follow_mode(FollowMode::Tail);
        let this = cx.entity().downgrade();
        list.set_scroll_handler(move |_event, _window, cx| {
            // Inside the list's borrow: the workspace hears of it once the
            // borrow has ended (the gpui skill's gotcha 8).
            let this = this.clone();
            cx.defer(move |cx| {
                let _heard = this.update(cx, |_, cx| cx.notify());
            });
        });
        self.threads.shown.insert(
            panel,
            ShownThread {
                thread,
                list,
                revision: 0,
                record: Record::default(),
                stepped: None,
                runs: LastRuns::default(),
            },
        );
    }

    /// The rows of a thread as the selection reads them: every row of its
    /// mirror, in its order, with its key and the kind the panel draws it
    /// by (KS-35; a module's row by the core's choice for the room, D55).
    pub(super) fn thread_list_rows(
        &self,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
        cx: &App,
    ) -> Vec<ListRow> {
        let modules = super::row_actions::modules_or_none(cx);
        let dispatched = self.thread_dispatched(&modules, account, room, cx);
        let looks = self.looks(account, room, LookupFor::Thread, cx);
        self.threads
            .rows(account, room, thread)
            .map_or_else(Vec::new, |rows| {
                rows.iter()
                    .map(|r| ListRow {
                        key: r.key.0,
                        kind: row_kind(r, dispatched, &looks),
                    })
                    .collect()
            })
    }

    /// Takes an actor's thread event for account `index`. Where a thread's
    /// rows changed, each panel that shows the thread and had its selected
    /// row among them asks the core where the selection stands
    /// (`selection_after`, TL-8 to TL-10), as a timeline panel does.
    pub(super) fn thread_event(
        &mut self,
        index: usize,
        event: ThreadEvent,
        cx: &mut Context<'_, Self>,
    ) {
        let ThreadEvent::Timeline { room, thread, .. } = &event else {
            return self.threads.apply(index, event);
        };
        let (room, thread) = (*room, *thread);
        let before: Vec<u64> = self
            .threads
            .rows(index, room, thread)
            .into_iter()
            .flatten()
            .map(|row| row.key.0)
            .collect();
        self.threads.apply(index, event);
        let rows = self.thread_list_rows(index, room, thread, cx);
        let shown = self.threads.shown.iter();
        let panels: Vec<u64> = shown
            .filter(|(_, shown)| shown.thread == (index, room, thread))
            .map(|(panel, _)| *panel)
            .collect();
        for panel in panels {
            self.relist_messages(panel, &rows, &HashMap::new());
            if let Some(ui) = self.threads.panels.get_mut(&panel)
                && let Some(row) = ui.row
                // One chosen before the thread's rows came waits for them.
                && before.contains(&row.0)
            {
                ui.row = selection_after(&before, &rows, Some(row.0))
                    .and_then(|to| rows.get(to.place))
                    .map(|row| RowKey(row.key));
            }
        }
    }

    /// Shows thread panel `panel`'s selected row: where the core places it
    /// (`selection_place`, TL-4), the list follows its tail again for the
    /// newest row, and otherwise stops following and reveals the row, as a
    /// timeline panel's move does (TL-7).
    fn reveal_thread_row(
        &mut self,
        panel: u64,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
        cx: &App,
    ) {
        let Some(list) = self.threads.list_of(panel).cloned() else {
            return;
        };
        let rows = self.thread_list_rows(account, room, thread, cx);
        let selected = self
            .threads
            .panels
            .get(&panel)
            .and_then(|u| u.row)
            .map(|k| k.0);
        let Some(at) = selection_place(&rows, selected) else {
            return;
        };
        let before = self.jump_begins(&list);
        if at.newest {
            list.set_follow_mode(FollowMode::Tail);
        } else {
            list.pause_following_tail();
            super::timeline_list::reveal_row(&list, at.place);
        }
        self.jump_ends(before, &list, at.newest, cx);
    }

    /// Moves the selection of thread panel `panel`, whose composer the keys
    /// have just left, by `step`, as a timeline panel's (D863).
    pub(super) fn move_thread_row(
        &mut self,
        panel: PanelId,
        step: RowMove,
        cx: &mut Context<'_, Self>,
    ) {
        let PanelKind::Thread(account, room, thread) = self.panel_kind(panel) else {
            return;
        };
        let rows = self.thread_list_rows(account, room, thread, cx);
        let screen = self.threads.list_of(panel.raw()).and_then(rows_in_view);
        let ui = self.threads.panels.entry(panel.raw()).or_default();
        let before = ui.row;
        let to = step.to(&rows, before.map(|key| key.0), screen);
        ui.row = to.and_then(|to| rows.get(to.place)).map(|r| RowKey(r.key));
        if before.is_some() && before != ui.row {
            ui.earlier = before;
        }
        if step != RowMove::FromComposer {
            self.reveal_thread_row(panel.raw(), account, room, thread, cx);
            self.page_at_press(panel.raw(), cx);
        }
        self.thread_row_chosen(panel, &rows);
        self.data_revision += 1;
        cx.notify();
    }

    /// The selection of thread panel `panel`, which lists `rows`, went
    /// elsewhere by another way than a tick.
    fn thread_row_chosen(&mut self, panel: PanelId, rows: &[ListRow]) {
        if let Some(at) = self.messages_at(panel) {
            self.message_chosen(at, rows);
        }
    }

    /// `timeline::ReturnToRow` in thread panel `panel`.
    pub(super) fn return_to_thread_row(&mut self, panel: PanelId, cx: &mut Context<'_, Self>) {
        let PanelKind::Thread(account, room, thread) = self.panel_kind(panel) else {
            return;
        };
        let ui = self.threads.panels.entry(panel.raw()).or_default();
        let Some(earlier) = ui.earlier else {
            self.status = Some(NO_EARLIER_ROW.into());
            cx.notify();
            return;
        };
        let before = ui.row;
        let rows = self.thread_list_rows(account, room, thread, cx);
        if selection_place(&rows, Some(earlier.0)).is_none() {
            self.refuse(EARLIER_ROW_GONE, cx);
            return;
        }
        let ui = self.threads.panels.entry(panel.raw()).or_default();
        (ui.row, ui.earlier) = (Some(earlier), before.or(ui.earlier));
        self.reveal_thread_row(panel.raw(), account, room, thread, cx);
        self.thread_row_chosen(panel, &rows);
        self.data_revision += 1;
        cx.notify();
    }

    /// Selects row `key` of `thread` in the thread panel of `at` and shows
    /// it.
    pub(super) fn select_in_thread(
        &mut self,
        at: super::messages_at::MessagesAt,
        thread: ThreadKey,
        key: RowKey,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = at.panel.raw();
        self.threads.panels.entry(panel).or_default().row = Some(key);
        self.reveal_thread_row(panel, at.account, at.room, thread, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `thread::SelectRow`: selects row `row` of the focused thread panel,
    /// where the panel lists it (the rows `j` and `k` move over), and
    /// reveals it as they do.
    pub(super) fn select_thread_row(&mut self, row: u64, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let PanelKind::Thread(account, room, thread) = self.panel_kind(panel) else {
            self.status = Some("Refused: go to a thread first".into());
            cx.notify();
            return;
        };
        let modules = super::row_actions::modules_or_none(cx);
        let dispatched = self.thread_dispatched(&modules, account, room, cx);
        let listed = self
            .threads
            .rows(account, room, thread)
            .is_some_and(|rows| {
                super::row_actions::listed(rows, dispatched)
                    .iter()
                    .any(|r| r.key.0 == row)
            });
        if !listed {
            // As in a room's timeline (B615).
            self.threads.panels.entry(panel.raw()).or_default().row = None;
            self.status = Some("Refused: that message is not in this thread any more".into());
            cx.notify();
            return;
        }
        self.threads.panels.entry(panel.raw()).or_default().row = Some(RowKey(row));
        self.reveal_thread_row(panel.raw(), account, room, thread, cx);
        self.page_at_press(panel.raw(), cx);
        let rows = self.thread_list_rows(account, room, thread, cx);
        self.thread_row_chosen(panel, &rows);
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// Selects `row` in the focused thread panel and points it out, as a
    /// jump there. Says whether the panel lists it.
    pub(super) fn jump_in_thread(&mut self, row: RowKey, cx: &mut Context<'_, Self>) -> bool {
        self.select_thread_row(row.0, cx);
        let panel = self.layout.focused_panel().raw();
        let ui = self.threads.panels.entry(panel).or_default();
        ui.led = ui.row.filter(|now| *now == row);
        ui.led.is_some()
    }

    /// The (account, room) whose thread list `panel` shows: a thread list's
    /// own, or a timeline's while it has its threads at its side.
    pub(super) fn thread_list_of(&self, panel: PanelId) -> Option<(usize, RoomKey)> {
        match self.panel_kind(panel) {
            PanelKind::ThreadList(account, room) => Some((account, room)),
            PanelKind::Timeline(account, room) if self.threads_shown(panel.raw()) => {
                Some((account, room))
            }
            _ => None,
        }
    }

    /// The account of the list `panel` shows and the facts of `thread` in
    /// it, while it is listed there.
    pub(super) fn listed_thread(
        &self,
        panel: u64,
        thread: ThreadKey,
    ) -> Option<(usize, RoomKey, ThreadInfo)> {
        let (account, room) = self.thread_list_of(self.panel_numbered(panel)?)?;
        let entries = self.shown_entries(panel, account, room);
        let entry = entries.iter().find(|e| e.thread == thread)?;
        Some((account, room, entry.info))
    }

    /// Whether `thread` is open in a thread panel through `account`.
    pub(super) fn thread_is_open(&self, account: usize, room: RoomKey, thread: ThreadKey) -> bool {
        let shown = PanelKind::Thread(account, room, thread);
        let panels = self.layout.panels();
        panels.into_iter().any(|p| self.panel_kind(p) == shown)
    }

    /// Selects a thread of panel `p`'s list, which shows (account, room),
    /// when none is: the one that is open, or else the first.
    pub(super) fn select_first_thread(&mut self, p: u64, account: usize, room: RoomKey) {
        if self.threads.selected_entry(p).is_some() {
            return;
        }
        let entries = self.shown_entries(p, account, room);
        let open = entries
            .iter()
            .find(|e| self.thread_is_open(account, room, e.thread));
        if let Some(entry) = open.or(entries.first()) {
            self.threads.panels.entry(p).or_default().thread = Some(entry.thread);
        }
    }

    /// `thread_list::Select`: selects the focused thread list's entry of
    /// thread `thread`, where its filter shows it, as `j` and `k` move the
    /// selection. Answers whether it is selected.
    pub(super) fn select_thread_entry(&mut self, thread: u64, cx: &mut Context<'_, Self>) -> bool {
        let panel = self.layout.focused_panel();
        let Some((account, room)) = self.thread_list_of(panel) else {
            self.status = Some("Refused: go to a room's list of threads first".into());
            cx.notify();
            return false;
        };
        let shown = self
            .shown_entries(panel.raw(), account, room)
            .iter()
            .any(|e| e.thread.0 == thread);
        if !shown {
            self.status = Some("Refused: the thread list shows no such thread".into());
            cx.notify();
            return false;
        }
        self.threads.panels.entry(panel.raw()).or_default().thread = Some(ThreadKey(thread));
        self.status = None;
        self.data_revision += 1;
        cx.notify();
        true
    }

    /// A press on the entry of `thread` in thread list `panel`: selects it
    /// and opens it, as `threads::Open` does. A thread the list no longer
    /// shows opens nothing, since the selection would be another thread,
    /// which the press did not choose.
    pub(super) fn press_thread(
        &mut self,
        panel: PanelId,
        thread: ThreadKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.activate_panel(panel.raw(), window, cx);
        if self.layout.focused_panel() == panel
            && let Some((account, room)) = self.thread_list_of(panel)
            && self.select_thread_entry(thread.0, cx)
        {
            self.open_thread(panel, account, room, thread, window, cx);
        }
    }

    /// Carries out a threads module request for `panel` (the panel its
    /// handler ran on).
    pub(super) fn host_request(
        &mut self,
        request: HostRequest,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some(panel) = self.layout.panels().into_iter().find(|p| p.raw() == panel) else {
            return Err(HostError::NotHere);
        };
        // The spaces module's requests (`space_browser.rs`), which say in
        // the status line why they refuse.
        if Self::is_space_request(request) {
            let result = self.space_request(request, panel, window, cx);
            self.data_revision += 1;
            cx.notify();
            return result;
        }
        let kind = match self.panel_kind(panel) {
            // The threads at a timeline's side answer while they have its
            // keys, as a thread list's own panel does.
            PanelKind::Timeline(account, room)
                if self.active_list(panel.raw()) == Some(SidebarList::Threads)
                    && answered_by_list(request) =>
            {
                PanelKind::ThreadList(account, room)
            }
            kind => kind,
        };
        let result = match (request, kind) {
            (HostRequest::OpenThread, PanelKind::Timeline(account, room)) => {
                self.open_thread_from_row(panel, account, room, window, cx)
            }
            (HostRequest::OpenThread, PanelKind::ThreadList(account, room)) => {
                let thread = self
                    .threads
                    .panels
                    .get(&panel.raw())
                    .and_then(|u| u.thread)
                    .ok_or(HostError::NothingSelected)?;
                self.open_thread(panel, account, room, thread, window, cx);
                Ok(())
            }
            (HostRequest::OpenThreadElsewhere, PanelKind::ThreadList(account, room))
                if self.threads_shown(panel.raw()) =>
            {
                let thread = self
                    .threads
                    .selected_entry(panel.raw())
                    .ok_or(HostError::NothingSelected)?;
                let in_tab = !self.threads_open_in_tab(account, cx);
                self.open_thread_in(in_tab, panel, account, room, thread, window, cx);
                Ok(())
            }
            (
                HostRequest::ToggleThreadSidebar | HostRequest::FocusThreadSidebar,
                PanelKind::Timeline(account, room),
            ) if !self.not_joined_yet(account, room) => {
                if request == HostRequest::ToggleThreadSidebar {
                    self.toggle_sidebar(SidebarList::Threads, window, cx);
                } else {
                    self.focus_sidebar(SidebarList::Threads, window, cx);
                }
                Ok(())
            }
            // From a thread, the way back to the list it is one of.
            (HostRequest::FocusThreadSidebar, PanelKind::Thread(account, room, _)) => {
                self.focus_parent(account, room, window, cx);
                let at = self.layout.focused_panel();
                if self.panel_kind(at) == PanelKind::Timeline(account, room) {
                    self.focus_sidebar(SidebarList::Threads, window, cx);
                }
                Ok(())
            }
            (
                HostRequest::OpenThreadList,
                PanelKind::Timeline(account, room) | PanelKind::Thread(account, room, _),
            ) => {
                self.open_thread_list(panel, account, room, window, cx);
                Ok(())
            }
            (HostRequest::ReplyInThread, PanelKind::Thread(..)) => {
                if let Some(composer) = self.thread_composer(panel) {
                    let handle = composer.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                }
                Ok(())
            }
            (HostRequest::CloseThread, PanelKind::Thread(account, room, _)) => {
                self.edit(window, cx, |l| l.close(panel));
                self.focus_parent(account, room, window, cx);
                Ok(())
            }
            (
                HostRequest::FocusParentTimeline,
                PanelKind::Thread(account, room, _) | PanelKind::ThreadList(account, room),
            ) => {
                self.activate_sidebar(panel.raw(), false);
                self.focus_parent(account, room, window, cx);
                Ok(())
            }
            (HostRequest::ToggleThreadSubscription, PanelKind::Thread(account, room, thread)) => {
                self.toggle_subscription(account, room, thread, cx)
            }
            (HostRequest::ToggleThreadSubscription, PanelKind::ThreadList(account, room)) => {
                let thread = self
                    .threads
                    .panels
                    .get(&panel.raw())
                    .and_then(|u| u.thread)
                    .ok_or(HostError::NothingSelected)?;
                self.toggle_subscription(account, room, thread, cx)
            }
            (HostRequest::MarkThreadRead, PanelKind::Thread(account, room, thread)) => {
                self.mark_read(account, room, thread, cx);
                Ok(())
            }
            (HostRequest::MarkThreadRead, PanelKind::ThreadList(account, room)) => {
                let thread = self
                    .threads
                    .selected_entry(panel.raw())
                    .ok_or(HostError::NothingSelected)?;
                self.mark_read(account, room, thread, cx);
                Ok(())
            }
            (HostRequest::ToggleThreadFilter, PanelKind::ThreadList(..)) => {
                let ui = self.threads.panels.entry(panel.raw()).or_default();
                ui.filter = match ui.filter {
                    ThreadFilter::All => ThreadFilter::Mine,
                    ThreadFilter::Mine => ThreadFilter::All,
                };
                Ok(())
            }
            (HostRequest::LoadMoreThreads, PanelKind::ThreadList(account, room)) => {
                if let Some(model) = self.accounts.get(account) {
                    let _sent = model
                        .handle
                        .command(Command::Threads(ThreadCommand::Paginate { room }));
                }
                Ok(())
            }
            (
                HostRequest::SelectNextThread | HostRequest::SelectPrevThread,
                PanelKind::ThreadList(account, room),
            ) => {
                let step = if request == HostRequest::SelectNextThread {
                    Step::Next
                } else {
                    Step::Prev
                };
                let keys: Vec<ThreadKey> = self
                    .shown_entries(panel.raw(), account, room)
                    .iter()
                    .map(|e| e.thread)
                    .collect();
                let ui = self.threads.panels.entry(panel.raw()).or_default();
                let at = ui.thread.and_then(|t| keys.iter().position(|k| *k == t));
                ui.thread = move_in(at, keys.len(), step).and_then(|i| keys.get(i).copied());
                Ok(())
            }
            (
                HostRequest::SelectNextThread
                | HostRequest::SelectPrevThread
                | HostRequest::SelectThreadRoot,
                PanelKind::Thread(account, room, thread),
            ) => {
                if request == HostRequest::SelectNextThread && self.steps_down(panel, window, cx) {
                    return Ok(());
                }
                let modules = super::row_actions::modules_or_none(cx);
                let dispatched = self.thread_dispatched(&modules, account, room, cx);
                let keys: Vec<RowKey> =
                    self.threads
                        .rows(account, room, thread)
                        .map_or_else(Vec::new, |rows| {
                            super::row_actions::listed(rows, dispatched)
                                .iter()
                                .map(|r| r.key)
                                .collect()
                        });
                let ui = self.threads.panels.entry(panel.raw()).or_default();
                // The root is the thread timeline's first event.
                ui.row = if request == HostRequest::SelectThreadRoot {
                    keys.first().copied()
                } else {
                    let step = if request == HostRequest::SelectNextThread {
                        Step::Next
                    } else {
                        Step::Prev
                    };
                    let at = ui.row.and_then(|r| keys.iter().position(|k| *k == r));
                    move_in(at, keys.len(), step).and_then(|i| keys.get(i).copied())
                };
                self.reveal_thread_row(panel.raw(), account, room, thread, cx);
                self.page_at_press(panel.raw(), cx);
                Ok(())
            }
            // Which thread is the next with something unread is the core's
            // answer over the list's order and each thread's mark (TH-13).
            (
                HostRequest::NextUnreadThread | HostRequest::PrevUnreadThread,
                PanelKind::ThreadList(account, room),
            ) => {
                let step = if request == HostRequest::NextUnreadThread {
                    UnreadMove::Next
                } else {
                    UnreadMove::Prev
                };
                let setting = self.room_mentions(account, room);
                let entries = self.shown_entries(panel.raw(), account, room);
                let marks: Vec<ThreadMark> = entries
                    .iter()
                    .map(|e| thread_rules::thread_badge(e.info.facts(setting)).mark)
                    .collect();
                let ui = self.threads.panels.entry(panel.raw()).or_default();
                let at = ui
                    .thread
                    .and_then(|t| entries.iter().position(|e| e.thread == t));
                match thread_rules::next_unread(&marks, at, step).and_then(|i| entries.get(i)) {
                    Some(entry) => ui.thread = Some(entry.thread),
                    None => self.notice = Some(NO_UNREAD_THREAD.into()),
                }
                Ok(())
            }
            // From a thread panel the thread the core finds is shown in the
            // panel's place, from the room's thread list.
            (
                HostRequest::NextUnreadThread | HostRequest::PrevUnreadThread,
                PanelKind::Thread(account, room, thread),
            ) => {
                let step = if request == HostRequest::NextUnreadThread {
                    UnreadMove::Next
                } else {
                    UnreadMove::Prev
                };
                self.threads.drop_refused_list(account, room);
                let list = self.threads.list_facts(account, room);
                let setting = self.room_mentions(account, room);
                let (marks, at) = self.threads.list_marks(account, room, thread, setting);
                let ui = self.threads.panels.entry(panel.raw()).or_default();
                match ui.unread.pressed(thread.0, step, list, &marks, at) {
                    UnreadPress::Show(place) => {
                        if let Some(next) = self.threads.listed(account, room, place) {
                            self.show_thread_in_place(panel, account, room, next, window, cx);
                        }
                    }
                    UnreadPress::Nothing => self.notice = Some(NO_UNREAD_THREAD.into()),
                    // No list of the room is held: it is asked for now, on
                    // the user's move and through the panel's own account,
                    // and the move waits for it (`look_at_unread`).
                    UnreadPress::Ask => {
                        self.keep_thread_list(account, room);
                        self.notice = Some("Loading the room's threads".into());
                    }
                    UnreadPress::Wait => {
                        self.notice = Some("The room's threads are still loading".into());
                    }
                }
                Ok(())
            }
            // The pins and reporting modules' requests (`pins.rs`,
            // `reporting.rs`).
            (
                HostRequest::PinSelected | HostRequest::UnpinSelected,
                PanelKind::Timeline(..) | PanelKind::Thread(..),
            ) if self.pins_ticked(request, panel.raw(), window, cx) => Ok(()),
            (HostRequest::ReportSelectedEvent, PanelKind::Timeline(..) | PanelKind::Thread(..))
                if self.act_on_ticked(MessageAct::Report, window, cx) =>
            {
                Ok(())
            }
            (
                HostRequest::PinSelected | HostRequest::UnpinSelected,
                PanelKind::Timeline(..) | PanelKind::Thread(..),
            ) => {
                let at = self.messages_at(panel).ok_or(HostError::NotHere)?;
                self.pin_request(request == HostRequest::PinSelected, at, cx)
            }
            // While the members at the timeline's side have the keys, the
            // sender to report is the member selected there.
            (HostRequest::ReportSelectedSender, PanelKind::Timeline(account, room))
                if self.active_list(panel.raw()) == Some(SidebarList::Members) =>
            {
                self.open_member_report(panel.raw(), account, room, window, cx)
            }
            (
                HostRequest::ReportRoom
                | HostRequest::ReportSelectedEvent
                | HostRequest::ReportSelectedSender,
                PanelKind::Timeline(..) | PanelKind::Thread(..),
            ) => {
                let at = self.messages_at(panel).ok_or(HostError::NotHere)?;
                self.open_report(request, at, window, cx)
            }
            (HostRequest::ReportRoom, PanelKind::View(ViewKind::Navigator)) => {
                self.open_navigator_report(panel.raw(), window, cx)
            }
            (HostRequest::ReportSelectedSender, PanelKind::Members(account, room)) => {
                self.open_member_report(panel.raw(), account, room, window, cx)
            }
            (HostRequest::ReportSelectedSender, PanelKind::Person(account, person)) => {
                self.open_person_report(panel.raw(), account, person, window, cx)
            }
            // The polls module's dialog (`poll_dialog.rs`).
            (HostRequest::OpenPollDialog, PanelKind::Timeline(..)) => {
                self.open_poll_dialog(panel.raw(), window, cx);
                Ok(())
            }
            _ => Err(HostError::NotHere),
        };
        if let Err(e) = &result {
            self.status = Some(format!("Refused: {e}").into());
        }
        self.data_revision += 1;
        cx.notify();
        result
    }

    /// The selection and thread of panel `panel`, for a module's action
    /// that acts on the selected row: a timeline's selected row, or a
    /// thread panel's with its thread.
    pub(super) fn panel_place(&self, panel: u64) -> Result<PanelPlace, HostError> {
        let id = self
            .layout
            .panels()
            .into_iter()
            .find(|p| p.raw() == panel)
            .ok_or(HostError::NotHere)?;
        match self.panel_kind(id) {
            PanelKind::Timeline(..) => Ok(PanelPlace {
                selected: self.timeline_ui.get(&panel).and_then(|u| u.selected),
                thread: None,
            }),
            PanelKind::Thread(_, _, thread) => Ok(PanelPlace {
                selected: self.threads.panels.get(&panel).and_then(|u| u.row),
                thread: Some(thread),
            }),
            _ => Err(HostError::NotHere),
        }
    }

    /// How a thread panel of `account` in `room` draws the rows the core
    /// timeline does not: as the room's timeline does, by the core's choice
    /// for the room's resolutions (D55).
    pub(super) fn thread_dispatched<'a>(
        &'a self,
        modules: &'a kyubi_feature_api::registry::Modules,
        account: usize,
        room: RoomKey,
        cx: &App,
    ) -> super::row_actions::Dispatched<'a> {
        let Some(model) = self.accounts.get(account) else {
            return super::row_actions::Dispatched::NotDrawn;
        };
        super::row_actions::Dispatched::Chosen {
            modules,
            resolutions: self.features.resolutions(account, Some(room)),
            setting: self.features.unsupported_events(
                account,
                room,
                LookupFor::Thread,
                &model.acct.to_string(),
                cx,
            ),
        }
    }

    /// A thread panel's row a module's renderer or the fallback draws, in
    /// panel `p`; `None` for the rows the panel draws itself.
    fn thread_module_row(
        &self,
        row: &TimelineRow,
        (account, room): (usize, RoomKey),
        dispatched: super::row_actions::Dispatched<'_>,
        p: u64,
        cx: &mut Context<'_, Self>,
    ) -> Option<crate::module_rows::DrawnRow> {
        let super::row_actions::Dispatched::Chosen {
            modules,
            resolutions,
            setting,
        } = dispatched
        else {
            return None;
        };
        if !row.content.is_dispatched() {
            return None;
        }
        let choice = modules.choose(row, resolutions, setting)?;
        // A formatted `m.text` the fallback may draw is parsed off the UI
        // thread, as the room's timeline panel has it parsed, whether or
        // not that panel has drawn the row.
        self.parse_fallback((account, room), row, cx);
        let revealed = self.spoilers_revealed(p, row.key);
        let formatted = |html: &std::sync::Arc<str>| self.fallback_formatted(html, revealed);
        crate::module_rows::prepare_in(
            THREAD_VIEW,
            row,
            choice,
            setting,
            (&self.tokens, &formatted),
            p,
        )
    }

    /// The thread list's entries its filter shows, in the actor's order:
    /// the core's `listed` (TH-10).
    pub(super) fn shown_entries(
        &self,
        panel: u64,
        account: usize,
        room: RoomKey,
    ) -> Vec<ThreadEntry> {
        let filter = self.threads.filter(panel);
        self.threads
            .list(account, room)
            .map_or_else(Vec::new, |list| {
                list.entries
                    .iter()
                    .filter(|e| {
                        thread_rules::listed(
                            filter,
                            e.info.subscription,
                            e.info.participated,
                            e.info.mentioned,
                        )
                    })
                    .cloned()
                    .collect()
            })
    }

    /// Asks the account's actor which thread the timeline's selected row
    /// belongs to, then opens it.
    fn open_thread_from_row(
        &mut self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let row = self
            .timeline_ui
            .get(&panel.raw())
            .and_then(|u| u.selected)
            .ok_or(HostError::NothingSelected)?;
        let model = self.accounts.get(account).ok_or(HostError::NotHere)?;
        // A thread panel replies to its root through this account: on a row
        // the key pool shows from another account's keys, replying asks
        // first (the core's `needs_confirmation`, KS-24, D46), so the
        // timeline panel's pooled-row confirmation asks before the thread
        // opens, and `pooled_row::Continue` opens it confirmed.
        let selected = model
            .timelines
            .get(&room)
            .and_then(|rows| rows.iter().find(|r| r.key == row))
            .cloned();
        // A change is no message that a thread could begin with, but one that
        // began a thread and was deleted still leads to it (D1033).
        if let Some(selected) = &selected
            && let Some(why) = super::row_actions::no_message(selected)
            && selected.thread.is_none()
        {
            self.status = Some(why.into());
            self.data_revision += 1;
            cx.notify();
            return Ok(());
        }
        if let Some(selected) = selected
            && self.asks_first(panel.raw(), &Act::OpenThread, &selected)
        {
            self.data_revision += 1;
            cx.notify();
            return Ok(());
        }
        self.resolve_and_open_thread(panel, account, room, row, false, window, cx)
    }

    /// Asks the account's actor which thread `row` belongs to, then opens
    /// it; with `confirmed`, the user confirmed replying to its root, and
    /// the thread panel's replies carry that confirmation (KS-24).
    #[expect(
        clippy::too_many_arguments,
        reason = "the panel, its context, the row and the confirmation, each needed once"
    )]
    pub(super) fn resolve_and_open_thread(
        &mut self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        row: RowKey,
        confirmed: bool,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let model = self.accounts.get(account).ok_or(HostError::NotHere)?;
        let (done, answer) = kyubi_matrix::account::threads::reply();
        if model
            .handle
            .command(Command::Threads(ThreadCommand::Resolve { room, row, done }))
            .is_err()
        {
            return Err(HostError::NotHere);
        }
        let asked = self.asked_at(panel);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Some(thread)) = answer.await else {
                let _updated = this.update(cx, |this, cx| {
                    this.status = Some("Refused: that message has no thread".into());
                    cx.notify();
                });
                return;
            };
            let _updated = this.in_place(cx, |this, window, cx| {
                if !this.still_asking(asked) {
                    return;
                }
                if confirmed {
                    this.threads.confirmed_roots.insert((account, room, thread));
                }
                this.open_thread(panel, account, room, thread, window, cx);
            });
        })
        .detach();
        Ok(())
    }

    /// Whether `messages.threads.open_in` has account `account`'s threads open in a
    /// tab of their timeline's group.
    pub(super) fn threads_open_in_tab(&self, account: usize, cx: &App) -> bool {
        let model = self.accounts.get(account);
        model.is_some_and(|model| open_in_tab(&model.profile, cx))
    }

    /// Opens a thread panel from `from`, where `messages.threads.open_in` says.
    pub(super) fn open_thread(
        &mut self,
        from: PanelId,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let in_tab = self.threads_open_in_tab(account, cx);
        self.open_thread_in(in_tab, from, account, room, thread, window, cx);
    }

    /// Opens a thread panel from `from` and asks the account's actor, and no
    /// other, to stream it (D11). From a timeline, or the threads at its
    /// side, it lands in a tab of the timeline's group with `in_tab`, and
    /// otherwise in the timeline's thread place; from anywhere else in the
    /// default target. The keys go along, so threads that lie over the
    /// messages of a narrow timeline give way to them (D611).
    #[expect(
        clippy::too_many_arguments,
        reason = "where to open, from which panel, and the thread's context, each needed once"
    )]
    pub(super) fn open_thread_in(
        &mut self,
        in_tab: bool,
        from: PanelId,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(facts) = self.thread_facts(account, room, thread) else {
            return;
        };
        let from_timeline = matches!(self.panel_kind(from), PanelKind::Timeline(..));
        let Some(profile) = self.accounts.get(account).map(|m| m.profile.clone()) else {
            return;
        };
        self.activate_sidebar(from.raw(), false);
        let share = self.thread_share(from.raw());
        let groups = self.layout.reading_order(Region::Centre).len();
        let replaces = tab_replaces(&profile, cx);
        // The room whose tab a thread is, where only asking makes a tab and
        // `messages.threads.tab_replaces` asks for one for each thread.
        let asked = self.tabs_only_when_asked(cx);
        let navigator = self.layout.find(ViewKind::Navigator.key());
        let tabs_of = (asked && in_tab && !replaces)
            .then(|| self.layout.side_opener(from, navigator))
            .flatten();
        match (from_timeline, in_tab) {
            _ if let Some(room) = tabs_of => {
                self.edit(window, cx, |l| l.open_thread_tab(room, facts, false));
            }
            // The one place beside the room (D961).
            _ if asked => {
                let place = if in_tab {
                    SidePlace::OwnGroup
                } else {
                    SidePlace::Beside
                };
                self.open_beside(from, facts, place, window, cx);
            }
            // `tab` (D60): a tab of the timeline's own group, in place of
            // its earlier thread tab when `messages.threads.tab_replaces` is on
            // (LT-43).
            (true, true) => {
                self.edit(window, cx, |l| l.open_thread_tab(from, facts, replaces));
            }
            // `split`: the timeline's thread place, which the core makes
            // with the first thread (LT-30). It never makes the navigator's
            // sidebar one (D94), so nothing is asked of it here.
            (true, false) => self.edit(window, cx, |l| l.open(from, facts, OpenKind::Thread)),
            (false, _) => self.edit(window, cx, |l| l.open(from, facts, OpenKind::Target)),
        }
        // A split made for it leaves the list beside the room's messages
        // where it can (D613); one that was there keeps the widths it has.
        if let Some(share) = share.filter(|_| {
            from_timeline && !in_tab && self.layout.reading_order(Region::Centre).len() > groups
        }) {
            self.share_width(from, self.layout.focused_panel(), share, cx);
        }
        if let Some(model) = self.accounts.get(account) {
            let _sent = model
                .handle
                .command(Command::Threads(ThreadCommand::Open { room, thread }));
        }
    }

    /// Has the account's actor, and no other (D11), load the room's thread
    /// list unless it is loaded or asked for. `threads::NextUnread` asks
    /// for it the first time it is used in a thread panel of a room whose
    /// list is not loaded; opening a thread asks for none.
    fn keep_thread_list(&mut self, account: usize, room: RoomKey) {
        if self.threads.list(account, room).is_none() {
            self.ask_thread_list(account, room);
        }
    }

    /// Asks account `index`'s actor, which is another than before, for the
    /// threads and the thread lists shown of it.
    pub(super) fn threads_again(&mut self, index: usize) {
        let Some(data) = self.threads.data.get(&index) else {
            return;
        };
        let threads: Vec<(RoomKey, ThreadKey)> = data.timelines.keys().copied().collect();
        let lists: Vec<RoomKey> = data.lists.keys().copied().collect();
        if let Some(model) = self.accounts.get(index) {
            for (room, thread) in threads {
                let _sent = model
                    .handle
                    .command(Command::Threads(ThreadCommand::Open { room, thread }));
            }
        }
        for room in lists {
            self.ask_thread_list(index, room);
        }
    }

    /// As [`Self::keep_thread_list`], and again for a list that could not be
    /// read: the user asked to see it.
    pub(super) fn refresh_thread_list(&mut self, account: usize, room: RoomKey) {
        self.threads.drop_refused_list(account, room);
        self.keep_thread_list(account, room);
    }

    /// Asks the account's actor for the room's thread list from its first
    /// page.
    pub(super) fn ask_thread_list(&mut self, account: usize, room: RoomKey) {
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        if model
            .handle
            .command(Command::Threads(ThreadCommand::OpenList { room }))
            .is_ok()
        {
            self.threads.list_asked(account, room);
        }
    }

    /// Shows `thread` where `panel` is: the core's `replace_context`
    /// (LT-31) puts a panel for it in `panel`'s group at its tab index,
    /// with `panel`'s links and its mark as its timeline's thread panel, or
    /// focuses the panel that shows the thread already. The account's
    /// actor, and no other, streams it (D11); the thread the panel showed
    /// is closed when the layout is next reconciled.
    fn show_thread_in_place(
        &mut self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let context = self.thread_context(account, room, thread);
        let Ok(raw) = u32::try_from(account + 1) else {
            return;
        };
        let facts = PanelFacts {
            context,
            role: PanelRole::Timeline,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        // The panel's questions, ticks, dialogs and what its draft answers
        // go with it when the layout is reconciled, once its draft is kept.
        // It stays as it is where another panel shows the thread already.
        self.edited_in_place(panel, window, cx, |l| l.replace_context(panel, facts));
        if let Some(model) = self.accounts.get(account) {
            let _sent = model
                .handle
                .command(Command::Threads(ThreadCommand::Open { room, thread }));
        }
    }

    /// Opens the room's thread list in the default target and asks the
    /// account's actor to page it.
    pub(super) fn open_thread_list(
        &mut self,
        from: PanelId,
        account: usize,
        room: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(facts) = self.thread_list_facts(account, room) else {
            return;
        };
        self.open_beside(from, facts, SidePlace::Beside, window, cx);
        self.ask_thread_list(account, room);
    }

    /// Focuses the room's timeline panel through the same account, or opens
    /// it.
    fn focus_parent(
        &mut self,
        account: usize,
        room: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let context = self.timeline_context(account, room);
        let Ok(raw) = u32::try_from(account + 1) else {
            return;
        };
        let facts = PanelFacts {
            context,
            role: PanelRole::Timeline,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        let from = self.layout.focused_panel();
        self.open_like_a_room(from, facts, window, cx);
    }

    /// Subscribes to or unsubscribes from a thread, where the core offers it
    /// (TH-11).
    fn toggle_subscription(
        &mut self,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let subscription = self
            .threads
            .info(account, room, thread)
            .map(|(_, info)| info.subscription)
            .or_else(|| {
                self.threads
                    .list(account, room)?
                    .entries
                    .iter()
                    .find(|e| e.thread == thread)
                    .map(|e| e.info.subscription)
            })
            .unwrap_or(Subscription::Unavailable);
        if !thread_rules::subscription_offered(subscription) {
            return Err(HostError::NotHere);
        }
        let model = self.accounts.get(account).ok_or(HostError::NotHere)?;
        let (done, answer) = kyubi_matrix::account::threads::reply();
        let subscribed = !matches!(subscription, Subscription::Subscribed);
        let _sent = model
            .handle
            .command(Command::Threads(ThreadCommand::SetSubscription {
                room,
                thread,
                subscribed,
                done,
            }));
        cx.spawn(async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                if !matches!(outcome, Ok(Ok(()))) {
                    this.status = Some(StatusLine::failed(
                        "The thread subscription could not be changed",
                    ));
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    /// Sends a threaded read receipt for the thread (MSC3771), public or
    /// private as `privacy.activity.read_receipts` resolves for the thread's room:
    /// the actor reads it, as it does for an automatic receipt (D54). The
    /// handler that asks runs on the focused thread panel, whose account is
    /// the one that sends (D11).
    fn mark_read(
        &mut self,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = kyubi_matrix::account::threads::reply();
        let _sent = model
            .handle
            .command(Command::Threads(ThreadCommand::MarkRead {
                room,
                thread,
                done,
            }));
        cx.spawn(async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                if !matches!(outcome, Ok(Ok(()))) {
                    this.status = Some(StatusLine::failed("The thread could not be marked read"));
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Sends the draft of a thread panel's composer in its thread; true when
    /// `panel` is a thread panel. The draft stays until the reply is queued,
    /// and a second send of it waits for that answer. A slash command is run
    /// here and never sent, as from a timeline panel's composer
    /// (`slash.rs`): a dispatched one clears the draft, a refused one keeps
    /// it.
    pub(super) fn send_in_thread(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let PanelKind::Thread(account, room, _) = self.panel_kind(panel) else {
            return false;
        };
        let Some(composer) = self.thread_composer(panel) else {
            return true;
        };
        let Some(at) = self.messages_at(panel) else {
            return true;
        };
        if self.sending_at(at) {
            self.status = Some(super::outages::STILL_SENDING.into());
            cx.notify();
            return true;
        }
        let body = self.draft_in(&composer, account, cx);
        if body.text.trim().is_empty() {
            return true;
        }
        if let Some(why) = self.asks_elsewhere(at) {
            self.refuse(why, cx);
            return true;
        }
        let body = match self.compose(account, room, &body, window, cx) {
            super::slash::Composed::Send(text) => text,
            super::slash::Composed::Command(clear) => {
                if clear {
                    composer.update(cx, |state, cx| state.set_value("", window, cx));
                    self.vim.refilled(composer.entity_id());
                }
                return true;
            }
            super::slash::Composed::ToBot(order) => {
                self.send_order(at, *order, window, cx);
                return true;
            }
        };
        match self.answered_by_draft(at) {
            Ok(reply) => {
                let said = Said { body, reply };
                self.send_thread_reply(panel, said, false, false, window, cx);
            }
            Err(why) => self.refuse(why, cx),
        }
        true
    }

    /// Sends `body` in the thread of the thread panel `panel`, answering no
    /// message of it, as the panel's account and with the panel's context as
    /// the reply's (`send_as.rs`); with `confirmed`, carrying the user's
    /// confirmation for that account.
    pub(super) fn dispatch_thread_send(
        &mut self,
        panel: PanelId,
        body: DraftText,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let said = Said { body, reply: None };
        self.send_thread_reply(panel, said, confirmed, false, window, cx);
    }

    /// Sends `said` in the thread of the thread panel `panel`, as
    /// [`Self::dispatch_thread_send`] does; with `root_confirmed`, carrying
    /// the user's confirmation of this reply to a pooled root, which the
    /// panel's held reply gives (`ThreadWaiting::PooledRoot`). A thread
    /// opened confirmed from its root's row carries it for every reply.
    fn send_thread_reply(
        &mut self,
        panel: PanelId,
        said: Said,
        confirmed: bool,
        root_confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let PanelKind::Thread(account, room, thread) = self.panel_kind(panel) else {
            return;
        };
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let acct = model.acct;
        let asked_root = root_confirmed;
        let root_confirmed = root_confirmed || self.threads.root_confirmed(account, room, thread);
        let send_as = SendAs {
            acct,
            confirmed_for: confirmed.then_some(acct),
        };
        let body = said.body.clone();
        let (command, answer): (_, Pin<Box<dyn Future<Output = _>>>) = match said.reply {
            None => {
                let (done, answer) = kyubi_matrix::account::threads::reply();
                let command = Command::Threads(ThreadCommand::Send {
                    send_as,
                    target: Target { acct, room },
                    room,
                    thread,
                    body,
                    confirmed: root_confirmed,
                    done,
                });
                let answer = async move { answer.await.unwrap_or(Err(ThreadError::Gone)) };
                (command, Box::pin(answer))
            }
            Some(reply) => {
                let (done, answer) = kyubi_matrix::account::actor::send_reply();
                let command = Command::SendReply {
                    send_as,
                    room,
                    thread: Some(ToThread {
                        thread,
                        confirmed: root_confirmed,
                    }),
                    row: reply.row,
                    target: reply.target,
                    body,
                    notify: reply.notify,
                    confirmed: reply.confirmed,
                    done,
                };
                let answer = async move {
                    answer.await.map_or(Err(ThreadError::Gone), |sent| {
                        sent.map_err(|e| match e {
                            SendError::RootNeedsConfirmation => ThreadError::NeedsConfirmation,
                            e => ThreadError::SendAs(e),
                        })
                    })
                };
                (command, Box::pin(answer))
            }
        };
        if model.handle.command(command).is_err() {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        let place = DraftPlace {
            room,
            thread: Some(thread),
        };
        self.drafts.begin_send(account, place, said.reply);
        self.watch_send(account, place, cx);
        let number = self.next_send();
        let ui = self.threads.panels.entry(panel.raw()).or_default();
        ui.sends.push(number);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let refused = match &outcome {
                Err(ThreadError::SendAs(refused)) => Some(refused),
                _ => None,
            };
            let ask = long_message::asked(&this, cx, (account, room, true), refused).await;
            let _updated = this.in_place(cx, |this, window, cx| {
                let sent = SentReply {
                    ask,
                    place,
                    said,
                    send_confirmed: confirmed,
                    root_confirmed: asked_root,
                };
                this.thread_sent(number, account, sent, outcome, window, cx);
            });
        })
        .detach();
    }

    /// Carries out the actor's answer to a thread reply: clears the draft
    /// once it is queued, keeps the reply for the confirmation
    /// `writing.composer.confirm_send` asks for unless another send waits there
    /// (the core's `hold_send`, D70), and otherwise says it failed. A reply
    /// refused or failed keeps its draft.
    fn thread_sent(
        &mut self,
        number: SendNumber,
        account: usize,
        sent: SentReply,
        outcome: Result<(), ThreadError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let SentReply {
            place,
            said,
            send_confirmed,
            root_confirmed,
            ask,
        } = sent;
        let answered = self.drafts.end_send(account, place);
        if outcome.is_ok() {
            self.draft_sent(account, place, Some(&said.body), answered, cx);
        }
        let from = |panels: &HashMap<u64, PanelUi>| {
            let mut all = panels.iter();
            all.find(|(_, ui)| ui.sends.contains(&number))
                .map(|(panel, _)| *panel)
        };
        let shown = from(&self.threads.panels);
        // The message itself is asked about first, as choosing Reply does,
        // and the draft waits for the answer. The root may be next.
        let unasked = matches!(
            outcome,
            Err(ThreadError::SendAs(SendError::NeedsConfirmation))
        );
        let asks_row = unasked
            && shown
                .zip(answered)
                .is_some_and(|(panel, row)| self.ask_for_reply(panel, account, place, row));
        let (panel, panels) = match (shown, &mut self.session.previous) {
            (None, Some(previous)) => {
                let panels = &mut previous.timelines.threads.panels;
                (from(panels), panels)
            }
            _ => (shown, &mut self.threads.panels),
        };
        let mut ui = panel.and_then(|panel| panels.get_mut(&panel));
        if let Some(ui) = &mut ui {
            ui.sends.retain(|n| *n != number);
        }
        // What waits for the user where the reply came from.
        let arriving = match outcome {
            Ok(()) => None,
            Err(_) if asks_row => None,
            Err(ThreadError::SendAs(SendError::Long(_))) => ask.map(|ask| ThreadWaiting::Long {
                ask,
                said,
                root_confirmed,
            }),
            Err(ThreadError::SendAs(SendError::ConfirmSend)) => Some(if root_confirmed {
                ThreadWaiting::PooledSend(said)
            } else {
                let Said { body, reply } = said;
                ThreadWaiting::Send(PendingSend::Text { body, reply })
            }),
            // A thread panel opened other than from its root's row (the
            // thread list, a move to the next unread thread) carries no
            // confirmation for a pooled root: the actor refuses the reply,
            // and the panel holds it behind its dialog, which names the
            // account whose keys decrypted the root, until the user
            // confirms or cancels it (KS-24, D46). It waits as any other
            // send waits (SA-15).
            Err(ThreadError::NeedsConfirmation) => Some(ThreadWaiting::PooledRoot {
                said,
                send_confirmed,
            }),
            Err(e) => {
                self.status = Some(StatusLine::failed(format!("Send failed: {e}")));
                None
            }
        };
        match (arriving, ui) {
            (None, _) => {}
            (Some(_), None) => {
                self.status = Some(StatusLine::failed(super::send_as::PANEL_GONE));
            }
            (Some(arriving), Some(ui)) => {
                if hold_thread(&mut ui.send_confirm, arriving).is_some() {
                    self.status = Some(SEND_WAITS.into());
                } else if shown.is_none() {
                    self.status = Some(StatusLine::failed(UNCONFIRMED));
                }
                // The dialog takes the keys: focus leaves the composer for
                // the panel.
                if let Some(panel) = shown {
                    self.sync_focus_from(panel, window, cx);
                }
            }
        }
        // So does the question about the message.
        if asks_row && let Some(panel) = shown {
            self.sync_focus_from(panel, window, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Whether the thread panel `panel` waits for the user to confirm a
    /// send (`send_as::Confirm`, `send_as::Cancel`).
    pub(super) fn thread_send_confirming(&self, panel: u64) -> bool {
        self.threads
            .panels
            .get(&panel)
            .is_some_and(|u| u.send_confirm.is_some())
    }

    /// What thread panel `panel` waits to send, as snapshots name it:
    /// `thread_reply`, the module's kind of a send held in it, or
    /// `pooled_thread_reply`; and the text of the dialog it waits behind.
    pub(super) fn thread_send_waiting(
        &self,
        reader: Reader,
        panel: PanelId,
    ) -> Option<(&'static str, String)> {
        let PanelKind::Thread(account, room, thread) = self.panel_kind(panel) else {
            return None;
        };
        let label = self.accounts.get(account)?.name(reader);
        match self
            .threads
            .panels
            .get(&panel.raw())?
            .send_confirm
            .as_ref()?
        {
            ThreadWaiting::Send(PendingSend::Module { kind, .. }) => {
                Some((*kind, super::send_as::confirm_text(label)))
            }
            ThreadWaiting::Send(change @ PendingSend::Change { .. }) => {
                Some((change.name(), super::send_as::confirm_text(label)))
            }
            ThreadWaiting::Send(send @ (PendingSend::NonText(_) | PendingSend::ToBot(_))) => {
                Some((send.name(), super::send_as::question(send, label, reader)))
            }
            ThreadWaiting::Send(send @ PendingSend::React { .. }) => {
                Some((send.name(), super::send_as::confirm_text(label)))
            }
            ThreadWaiting::Send(PendingSend::Text { .. }) | ThreadWaiting::PooledSend(_) => {
                Some(("thread_reply", super::send_as::confirm_text(label)))
            }
            // A question of its own (`long_message.rs`).
            ThreadWaiting::Long { .. } | ThreadWaiting::Send(PendingSend::Long { .. }) => None,
            ThreadWaiting::PooledRoot { .. }
            | ThreadWaiting::PooledNonText { .. }
            | ThreadWaiting::PooledToBot { .. } => {
                let by = self.root_decrypter(reader, account, room, thread);
                Some((
                    POOLED_THREAD_REPLY,
                    super::row_actions::confirm_text(&Act::Reply, 1, label, &by),
                ))
            }
            ThreadWaiting::Reaction { reaction, asks } => {
                Some(("react", self.reaction_question(reader, reaction, *asks)?))
            }
        }
    }

    /// The user ID that the same dialog draws, where the command that waits is
    /// for a bot whose name does not tell it apart.
    pub(super) fn thread_waiting_bot(&self, panel: PanelId) -> Option<&str> {
        match self
            .threads
            .panels
            .get(&panel.raw())?
            .send_confirm
            .as_ref()?
        {
            ThreadWaiting::Send(send) => send.bot()?.drawn_id(),
            _ => None,
        }
    }

    /// The name of the account whose keys decrypted the thread's root, as
    /// the root's row in the room's loaded timeline is marked; "another
    /// account" when the root is not loaded there.
    fn root_decrypter(
        &self,
        reader: Reader,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
    ) -> String {
        let root = self.root_row(account, room, thread);
        let by = root.and_then(|root| match root.pool {
            Some(RowPool::Shown { by, .. }) => Some(by),
            _ => None,
        });
        by.map_or_else(
            || "another account".to_owned(),
            |by| self.decrypter(reader, by).1,
        )
    }

    /// The root of `thread` in the room's loaded timeline.
    fn root_row(&self, account: usize, room: RoomKey, thread: ThreadKey) -> Option<&TimelineRow> {
        let mut rows = self.accounts.get(account)?.timelines.get(&room)?.iter();
        rows.find(|row| matches!(&row.thread, Some(RowThread::Root(root)) if root.thread == thread))
    }

    /// Keeps a module's send in thread panel `panel` behind the panel's
    /// confirmation, as a timeline panel keeps one (`send_as.rs`).
    ///
    /// # Errors
    ///
    /// [`HostError::SendWaits`] when another send waits there: the
    /// module's send is refused and not held (D70).
    pub(super) fn hold_thread_send(
        &mut self,
        panel: PanelId,
        held: HeldSend,
    ) -> Result<(), HostError> {
        let slot = &mut self
            .threads
            .panels
            .entry(panel.raw())
            .or_default()
            .send_confirm;
        let arriving = ThreadWaiting::Send(PendingSend::Module {
            kind: held.kind,
            held: Rc::new(RefCell::new(Some(held))),
        });
        match hold_thread(slot, arriving) {
            None => Ok(()),
            Some(_refused) => {
                self.status = Some(SEND_WAITS.into());
                Err(HostError::SendWaits)
            }
        }
    }

    /// `send_as::Confirm` in a thread panel: sends its waiting reply again
    /// with the user's confirmation for the panel's account, or has the
    /// module send its held send again, confirmed; or sends its reply to a
    /// pooled root again with the user's confirmation of that reply.
    pub(super) fn thread_send_confirm_continue(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // A long reply waits for its own answers.
        if self.long_ask(panel.raw()).is_some() {
            return;
        }
        let Some(pending) = self
            .threads
            .panels
            .get_mut(&panel.raw())
            .and_then(|u| u.send_confirm.take())
        else {
            return;
        };
        match pending {
            ThreadWaiting::Send(PendingSend::Text { body, reply }) => {
                let said = Said { body, reply };
                self.send_thread_reply(panel, said, true, false, window, cx);
            }
            ThreadWaiting::PooledSend(said) => {
                self.send_thread_reply(panel, said, true, true, window, cx);
            }
            ThreadWaiting::Send(PendingSend::Module { held, .. }) => {
                let taken = held.borrow_mut().take();
                if let Some(held) = taken {
                    (held.resend)(window, cx);
                }
            }
            ThreadWaiting::Send(PendingSend::Change { at, row, change }) => {
                self.send_change(at, row, change, true, window, cx);
            }
            ThreadWaiting::Send(PendingSend::NonText(send)) => {
                self.send_nontext(send, true, window, cx);
            }
            ThreadWaiting::PooledNonText {
                send,
                send_confirmed,
            } => self.send_nontext(send.confirmed_root(), send_confirmed, window, cx),
            ThreadWaiting::Send(PendingSend::ToBot(send)) => {
                self.send_to_bot(send, true, window, cx);
            }
            ThreadWaiting::PooledToBot {
                send,
                send_confirmed,
            } => self.send_to_bot(send.confirmed_root(), send_confirmed, window, cx),
            ThreadWaiting::Reaction { reaction, asks } => {
                self.send_thread_reaction(reaction.confirmed(asks), window, cx);
            }
            // A long reply is answered by `Self::thread_long_answer`.
            ThreadWaiting::Send(PendingSend::Long { .. }) | ThreadWaiting::Long { .. } => {}
            // One to several of its messages goes as a room's does.
            ThreadWaiting::Send(pending @ PendingSend::React { .. }) => {
                if let PanelKind::Thread(account, room, _) = self.panel_kind(panel) {
                    self.dispatch_send(panel.raw(), account, room, pending, true, window, cx);
                }
            }
            ThreadWaiting::PooledRoot {
                said,
                send_confirmed,
            } => self.send_thread_reply(panel, said, send_confirmed, true, window, cx),
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Sends the long reply thread panel `panel` asks about again, as `goes`
    /// says.
    pub(super) fn thread_long_answer(
        &mut self,
        panel: PanelId,
        goes: Goes,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let ui = self.threads.panels.get_mut(&panel.raw());
        if let Some(ThreadWaiting::Long {
            mut said,
            root_confirmed,
            ..
        }) = ui.and_then(|ui| ui.send_confirm.take())
        {
            said.body.goes = goes;
            self.send_thread_reply(panel, said, false, root_confirmed, window, cx);
        }
    }

    /// A thread panel's title.
    pub(super) fn thread_title(&self, reader: Reader, account: usize, room: RoomKey) -> String {
        self.accounts.get(account).map_or_else(
            || "Thread".to_owned(),
            |a| format!("Thread in {} - {}", a.room_name(room), a.name(reader)),
        )
    }

    /// The first line of the message a thread started with, once known.
    pub(super) fn thread_start(
        &self,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
    ) -> Option<String> {
        let (_, text) = self.threads.root(account, room, thread)?;
        text.lines()
            .find(|line| !line.trim().is_empty())
            .map(str::to_owned)
    }

    /// A thread list's title.
    pub(super) fn thread_list_title(
        &self,
        reader: Reader,
        account: usize,
        room: RoomKey,
    ) -> String {
        self.accounts.get(account).map_or_else(
            || "Threads".to_owned(),
            |a| format!("Threads of {} - {}", a.room_name(room), a.name(reader)),
        )
    }

    /// The place among the rows thread panel `panel` selects of each row of
    /// its thread's mirror, from 0, and how many it selects: the rows the
    /// core's `selectable` takes (KS-35). A row it does not select is drawn
    /// as an item without height.
    pub(super) fn thread_positions(
        &self,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
        modules: &kyubi_feature_api::registry::Modules,
        cx: &App,
    ) -> (Vec<Option<usize>>, usize) {
        let dispatched = self.thread_dispatched(modules, account, room, cx);
        let looks = self.looks(account, room, LookupFor::Thread, cx);
        let mut count = 0;
        let places = self
            .threads
            .rows(account, room, thread)
            .map_or_else(Vec::new, |rows| {
                rows.iter()
                    .map(|r| {
                        selectable(row_kind(r, dispatched, &looks)).then(|| {
                            count += 1;
                            count - 1
                        })
                    })
                    .collect()
            });
        (places, count)
    }

    /// Draws row `ix` of the thread's mirror in thread panel `panel`: a
    /// module's row by its renderer, a message or an undecryptable row with
    /// its sender, the shared-key badge and its send state, the rule over a
    /// day's first, and any other row as an item without height.
    pub(super) fn render_thread_row(
        &self,
        panel: PanelId,
        (account, room, thread): (usize, RoomKey, ThreadKey),
        ix: usize,
        modules: &kyubi_feature_api::registry::Modules,
        ((places, loaded), runs): (&(Vec<Option<usize>>, usize), &[Run]),
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let run = runs.get(ix).copied().unwrap_or(Run::ALONE);
        let empty = || div().into_any_element();
        let Some(rows) = self.threads.rows(account, room, thread) else {
            return empty();
        };
        let Some(r) = rows.get(ix) else {
            return empty();
        };
        if let RowContent::Virtual(day @ Divider::Day(_)) = r.content {
            return if run.rule {
                self.render_divider_row(day)
            } else {
                empty()
            };
        }
        let Some(at) = places.get(ix).copied().flatten() else {
            return empty();
        };
        let loaded = *loaded;
        let p = panel.raw();
        let selected = self.threads.panels.get(&p).and_then(|u| u.row);
        let is_selected = selected == Some(r.key);
        // A module's rows, such as a poll in the thread, are drawn by the
        // renderer the core chooses, as in the room's timeline.
        let dispatched = self.thread_dispatched(modules, account, room, cx);
        if let Some(drawn) = self.thread_module_row(r, (account, room), dispatched, p, cx) {
            let frame = RowFrame {
                view: THREAD_VIEW,
                id: format!("thread-row-{p}"),
                role: Role::Article,
                panel: p,
                place: (account, room),
                row: r,
                at: Some((at, loaded)),
                selected: is_selected,
                shown: self.selection_shown(p) || self.threads.points_out(p),
                label: drawn.label,
                readers: Some(row_readers::at_row(rows, places, ix)),
                run,
                select: Box::new(actions::SelectRow { row: r.key.0 }),
            };
            let mut below = vec![drawn.body];
            below.extend(self.render_reactions(THREAD_VIEW, p, r));
            let row = self.row_frame(frame, below);
            let at = (p, account);
            return self
                .with_buttons(row, THREAD_VIEW, at, rows, (ix, runs), cx)
                .into_any_element();
        }
        let Some(text) = row_text(self, p, r) else {
            return empty();
        };
        // A row the key pool shows from another account's keys carries the
        // shared-key badge, as in the room's timeline (D46).
        let badge = match r.pool {
            Some(RowPool::Shown { by, .. }) => {
                let (_, by_label) = self.decrypter(Reader::Tree, by);
                Some(super::row_actions::badge_text(&by_label))
            }
            _ => None,
        };
        let said = as_said(r, text.clone());
        let mut label = format!("{}, {said}", crate::accounts::sender_label(r));
        if let Some(badge) = &badge {
            label.push_str(", ");
            label.push_str(badge);
        }
        match r.send_state {
            SendState::Sending => label.push_str(", sending"),
            SendState::Failed(failure) => {
                label.push_str(", not sent: ");
                label.push_str(failure.text());
            }
            _ => {}
        }
        if let Some((text, _)) = super::unsent::change_note(r) {
            label.push_str(", ");
            label.push_str(&text);
        }
        let shown = self.selection_shown(p) || self.threads.points_out(p);
        let frame = RowFrame {
            view: THREAD_VIEW,
            id: format!("thread-row-{p}"),
            role: Role::Article,
            panel: p,
            place: (account, room),
            row: r,
            at: Some((at, loaded)),
            selected: is_selected,
            shown,
            label,
            readers: Some(row_readers::at_row(rows, places, ix)),
            run,
            select: Box::new(actions::SelectRow { row: r.key.0 }),
        };
        // A message's formatted body is drawn as the timeline draws it, and
        // its links and spoilers act (D382).
        let body = if let Some(line) = super::changes::deletion(r) {
            let at = (THREAD_VIEW, format!("thread-row-{p}"), p);
            let chosen = is_selected && shown;
            self.render_deleted(at, (account, room), (r, chosen), &line, cx)
        } else if matches!(r.content, RowContent::Message { .. }) {
            self.render_panel_body(THREAD_VIEW, (p, ix), (account, room), r, text, cx)
        } else {
            div().child(crate::emoji::text(text)).into_any_element()
        };
        let mut below = vec![body];
        below.extend(
            self.messages_at(panel)
                .and_then(|at| self.render_buttons(at, r)),
        );
        below.extend(self.render_reactions(THREAD_VIEW, p, r));
        let row = self.row_frame(frame, below);
        let at = (p, account);
        self.with_buttons(row, THREAD_VIEW, at, rows, (ix, runs), cx)
            .into_any_element()
    }

    /// A thread panel's or thread list's view model.
    pub(super) fn thread_model(&self, panel: PanelId, cx: &App) -> Option<ModelSnap> {
        match self.panel_kind(panel) {
            PanelKind::Thread(account, room, thread) => {
                let model = self.accounts.get(account)?;
                let info = self.threads.info(account, room, thread);
                let facts = info.map(|(_, i)| *i);
                let setting = model.room_mentions(room);
                let badge = facts.map(|i| thread_rules::thread_badge(i.facts(setting)));
                let modules = super::row_actions::modules_or_none(cx);
                let dispatched = self.thread_dispatched(&modules, account, room, cx);
                let (places, _) = self.thread_positions(account, room, thread, &modules, cx);
                let rows = self
                    .threads
                    .rows(account, room, thread)
                    .map_or_else(Vec::new, |rows| {
                        rows.iter()
                            .enumerate()
                            .filter(|(at, _)| places.get(*at).is_some_and(Option::is_some))
                            .map(|(at, r)| RowSnap {
                                key: r.key.0,
                                ticked: self.message_is_ticked(panel.raw(), r.key.0),
                                sender: r.sender.map(|s| s.0),
                                own: r.own,
                                state: match r.send_state {
                                    SendState::Remote => "remote",
                                    SendState::Sending => "sending",
                                    SendState::Sent => "sent",
                                    SendState::Failed(_) => "failed",
                                },
                                failure: match r.send_state {
                                    SendState::Failed(failure) => Some(failure.name()),
                                    _ => None,
                                },
                                text: match (&r.content, dispatched) {
                                    (RowContent::Message { body, .. }, _) => {
                                        Some(as_said(r, self.shown_body(panel.raw(), r, body)))
                                    }
                                    // The renderer's label, or what the
                                    // fallback shows, as the panel draws it.
                                    (
                                        content,
                                        super::row_actions::Dispatched::Chosen {
                                            modules,
                                            resolutions,
                                            setting,
                                        },
                                    ) if content.is_dispatched() => {
                                        let formatted = |html: &std::sync::Arc<str>| {
                                            let revealed =
                                                self.spoilers_revealed(panel.raw(), r.key);
                                            self.fallback_formatted(html, revealed)
                                        };
                                        modules.choose(r, resolutions, setting).and_then(|c| {
                                            crate::module_rows::row_text(r, c, &formatted)
                                        })
                                    }
                                    _ => super::changes::deletion(r).map(|line| line.label),
                                },
                                undecryptable: r.content == RowContent::Undecryptable,
                                pinned: r.pinned,
                                pool: r.pool.map(|pool| self.pool_snap(pool)),
                                thread: None,
                                rich: Some(self.rich_snap(panel.raw(), (account, room), r, cx)),
                                readers: row_readers::at_row(rows, &places, at).len(),
                                time: r.time,
                            })
                            .collect()
                    });
                Some(ModelSnap::Thread {
                    account: account + 1,
                    account_label: model.label.clone(),
                    room: room.0,
                    room_name: model.room_name(room),
                    thread: thread.0,
                    root: info.and_then(|(root, _)| {
                        root.as_ref()
                            .map(|(who, text)| (who.name.clone(), text.clone()))
                    }),
                    rows,
                    draft_chars: self
                        .threads
                        .composers
                        .get(&panel.raw())
                        .map_or(0, |c| c.read(cx).value().chars().count()),
                    selected: self
                        .threads
                        .panels
                        .get(&panel.raw())
                        .and_then(|u| u.row)
                        .map(|k| k.0),
                    reply_to: self
                        .timeline_ui
                        .get(&panel.raw())
                        .and_then(|ui| ui.reply_to)
                        .map(|reply| reply.row.0),
                    reply_bell: self
                        .messages_at(panel)
                        .and_then(|at| super::reply_bell::bell_name(self.bell_at(at))),
                    report: self.report_snap(panel.raw(), cx),
                    confirm: self.row_confirm_snap(panel.raw(), model),
                    subscription: facts.map_or("unknown", |i| subscription_name(i.subscription)),
                    subscription_offered: facts
                        .is_some_and(|i| thread_rules::subscription_offered(i.subscription)),
                    mark: badge.map_or("none", |b| mark_name(b.mark)),
                    count: badge.map_or(0, |b| b.count),
                    mentions: badge.map_or(0, |b| b.mentions),
                    editing: self.edits.editing(panel.raw()).map(|k| k.0),
                    deletion: self.deletion_snap(panel.raw(), cx),
                    unsent: self.held_snap(panel.raw()),
                    identity: self.identity_snap(panel.raw()),
                    completion: self.completion_snap(panel.raw()).map(Box::new),
                    vim: self.vim_state(panel, cx).map(Into::into),
                    command: self.command_snap(panel, cx).map(Box::new),
                    rooms: self.rooms_snap(panel.raw(), cx).map(Box::new),
                    emoji_picker: self.emoji_picker_snap(panel.raw(), cx).map(Box::new),
                    link: self.link_snap(panel.raw()),
                    send_as: self
                        .thread_send_waiting(Reader::Tree, panel)
                        .map(|(send, text)| SendAsSnap { send, text }),
                    long_message: self.long_ask(panel.raw()).map(LongAsk::snap),
                    read_only: self.reads_only(panel),
                    paste: self.paste_question(Reader::Tree, panel),
                    put_out: self.put_out_snap(account, room),
                    attachment: self.review_snap(panel.raw(), cx).map(Box::new),
                })
            }
            PanelKind::ThreadList(account, room) => self.thread_list_model(panel, account, room),
            _ => None,
        }
    }

    /// The view model of the thread list `panel` shows, its own or at a
    /// timeline's side.
    pub(super) fn thread_list_model(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
    ) -> Option<ModelSnap> {
        let model = self.accounts.get(account)?;
        let setting = model.room_mentions(room);
        let list = self.threads.list(account, room);
        let ui = self.threads.panels.get(&panel.raw());
        let room_badge = list.map(|list| list.room_badge(setting));
        let selected = ui.and_then(|u| u.thread);
        let entries = self
            .shown_entries(panel.raw(), account, room)
            .into_iter()
            .map(|e| {
                let badge = thread_rules::thread_badge(e.info.facts(setting));
                ThreadEntrySnap {
                    thread: e.thread.0,
                    root_sender: super::people::label_of(&e.root),
                    root_text: e.root_body.clone(),
                    replies: e.replies,
                    mark: mark_name(badge.mark),
                    count: badge.count,
                    mentions: badge.mentions,
                    subscription: subscription_name(e.info.subscription),
                    participated: e.info.participated,
                    mentioned: e.info.mentioned,
                    selected: selected == Some(e.thread),
                    open: self.thread_is_open(account, room, e.thread),
                }
            })
            .collect();
        Some(ModelSnap::ThreadList {
            account: account + 1,
            account_label: model.label.clone(),
            room: room.0,
            room_name: model.room_name(room),
            filter: match ui.map_or(ThreadFilter::All, |u| u.filter) {
                ThreadFilter::All => "all",
                ThreadFilter::Mine => "mine",
            },
            paging: list.map_or("loading", paging_name),
            entries,
            selected: selected.map(|k| k.0),
            room_unread: room_badge.is_some_and(|b| b.unread),
            room_count: room_badge.map_or(0, |b| b.count),
            room_mentions: room_badge.map_or(0, |b| b.mentions),
        })
    }
}

/// How a thread list's paging stands: `loading`, `more`, `end` or
/// `failed`.
pub(super) fn paging_name(list: &ListData) -> &'static str {
    if list.failed {
        return "failed";
    }
    match list.paging {
        Paging::Loading => "loading",
        Paging::Idle { end: false } => "more",
        Paging::Idle { end: true } => "end",
    }
}

/// `messages.threads.open_in` for `profile`, the account's: `tab`, or else `split`, the
/// default, also when it cannot be read.
fn open_in_tab(profile: &str, cx: &App) -> bool {
    cx.try_global::<SettingsGlobal>().is_some_and(|settings| {
        settings
            .0
            .stack(&kyubi_settings::store::Context::Window { profile })
            .and_then(|stack| stack.get("messages.threads.open_in"))
            .is_ok_and(|r| r.value.as_str() == Some("tab"))
    })
}

/// `messages.threads.tab_replaces` for `profile`, the account's (D60): whether a thread
/// opened as a tab takes the place of its timeline's earlier thread tab.
/// The setting's default is `true`; a value that cannot be read keeps the
/// earlier behaviour, another tab, which closes nothing.
fn tab_replaces(profile: &str, cx: &App) -> bool {
    cx.try_global::<SettingsGlobal>().is_some_and(|settings| {
        settings
            .0
            .stack(&kyubi_settings::store::Context::Window { profile })
            .and_then(|stack| stack.get("messages.threads.tab_replaces"))
            .is_ok_and(|r| r.value.as_bool() == Some(true))
    })
}

#[cfg(test)]
impl ThreadsUi {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![
            ("ThreadsUi.panels", self.panels.keys().copied().collect()),
            (
                "ThreadsUi.composers",
                self.composers.keys().copied().collect(),
            ),
            ("ThreadsUi.shown", self.shown.keys().copied().collect()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use eyeball_im::VectorDiff;
    use kyubi_core::levels::everyone::RoomMentions;
    use kyubi_core::thread_rules::{
        Subscription, ThreadMark, UnreadCounts, UnreadMove, UnreadPress, UnreadWait,
    };
    use kyubi_matrix::account::rows::RoomKey;
    use kyubi_matrix::account::rows::{Person, UserKey};
    use kyubi_matrix::account::threads::{
        Counts, ListUpdate, Paging, ThreadEntry, ThreadEvent, ThreadInfo, ThreadKey,
    };

    use super::{ThreadsUi, mark_name, paging_name};
    use crate::workspace::PanelKind;

    fn counts(messages: u64, notifications: u64, mentions: u64) -> Counts {
        Counts {
            unread: UnreadCounts {
                messages,
                notifications,
                mentions,
            },
            everyone: 0,
        }
    }

    fn sender() -> Person {
        Person {
            user: UserKey(1),
            name: "Sender".to_owned(),
            id: Some("@sender:example.org".to_owned()),
            face: kyubi_matrix::account::avatars::Face::default(),
        }
    }

    fn entry(thread: u64, info: ThreadInfo) -> ThreadEntry {
        ThreadEntry {
            thread: ThreadKey(thread),
            root: sender(),
            root_body: format!("root {thread}"),
            latest: None,
            replies: 1,
            last_activity: 0,
            info,
        }
    }

    /// The actor's list events build the list the views and snapshots
    /// read: entries by diff, paging, the room's own counts and a failed
    /// page; a thread's facts keep the root once it was sent.
    #[test]
    fn thread_events_build_the_views_data() {
        let mut ui = ThreadsUi::default();
        let room = RoomKey(3);
        let quiet = ThreadInfo {
            subscription: Subscription::Unavailable,
            participated: false,
            mentioned: false,
            counts: counts(2, 0, 0),
        };
        let mine = ThreadInfo {
            participated: true,
            ..quiet
        };
        ui.apply(
            0,
            ThreadEvent::List {
                room,
                update: ListUpdate::Entries(vec![VectorDiff::Reset {
                    values: [entry(1, quiet), entry(2, mine)].into_iter().collect(),
                }]),
            },
        );
        ui.apply(
            0,
            ThreadEvent::List {
                room,
                update: ListUpdate::Main(counts(1, 1, 0)),
            },
        );
        ui.apply(
            0,
            ThreadEvent::List {
                room,
                update: ListUpdate::Paging(Paging::Idle { end: false }),
            },
        );
        let list = ui.list(0, room).expect("the list");
        assert_eq!(list.entries.len(), 2);
        assert_eq!(list.main.unread.notifications, 1);
        assert_eq!(paging_name(list), "more");
        // The core's badge for each: the quiet thread counts nothing, the
        // one the user took part in counts in full (TH-2, TH-5).
        let marks: Vec<&str> = list
            .entries
            .iter()
            .map(|e| {
                let facts = e.info.facts(RoomMentions::Mention);
                mark_name(kyubi_core::thread_rules::thread_badge(facts).mark)
            })
            .collect();
        assert_eq!(marks, ["quiet", "unread"]);
        ui.apply(
            0,
            ThreadEvent::List {
                room,
                update: ListUpdate::Failed,
            },
        );
        assert_eq!(paging_name(ui.list(0, room).expect("the list")), "failed");

        let thread = ThreadKey(1);
        ui.apply(
            0,
            ThreadEvent::Info {
                room,
                thread,
                root: Some((sender(), "root".to_owned())),
                info: quiet,
            },
        );
        ui.apply(
            0,
            ThreadEvent::Info {
                room,
                thread,
                root: None,
                info: mine,
            },
        );
        let (root, info) = ui.info(0, room, thread).expect("the facts");
        assert_eq!(root.as_ref().map(|r| r.1.as_str()), Some("root"));
        assert!(info.participated);
        assert_eq!(mark_name(ThreadMark::Mention), "mention");
    }

    /// From a thread panel the next unread thread is the core's answer
    /// (TH-13) over the room's loaded list: the nearest thread with
    /// something unread, wrapping, never the panel's own and never a quiet
    /// one; nothing when no other thread has any; and no answer while the
    /// list is not there.
    #[test]
    fn the_next_unread_thread_from_a_thread_panel() {
        let mut ui = ThreadsUi::default();
        let room = RoomKey(3);
        let quiet = ThreadInfo {
            subscription: Subscription::Unavailable,
            participated: false,
            mentioned: false,
            counts: counts(2, 0, 0),
        };
        let unread = ThreadInfo {
            participated: true,
            ..quiet
        };
        let read = ThreadInfo {
            participated: true,
            counts: counts(0, 0, 0),
            ..quiet
        };
        // What a press in a panel that shows `thread` answers, with the
        // thread it names.
        let press = |ui: &ThreadsUi, account: usize, thread: u64, step| {
            let (marks, at) =
                ui.list_marks(account, room, ThreadKey(thread), RoomMentions::Mention);
            let list = ui.list_facts(account, room);
            let press = UnreadWait::none().pressed(thread, step, list, &marks, at);
            let shown = match press {
                UnreadPress::Show(place) => ui.listed(account, room, place).map(|t| t.0),
                _ => None,
            };
            (press, shown)
        };
        let from = |ui: &ThreadsUi, thread: u64, step| press(ui, 0, thread, step);
        assert_eq!(from(&ui, 2, UnreadMove::Next), (UnreadPress::Ask, None));
        ui.apply(
            0,
            ThreadEvent::List {
                room,
                update: ListUpdate::Paging(Paging::Loading),
            },
        );
        assert_eq!(from(&ui, 2, UnreadMove::Next), (UnreadPress::Wait, None));
        ui.apply(
            0,
            ThreadEvent::List {
                room,
                update: ListUpdate::Entries(vec![VectorDiff::Reset {
                    values: [
                        entry(1, quiet),
                        entry(2, unread),
                        entry(3, read),
                        entry(4, unread),
                    ]
                    .into_iter()
                    .collect(),
                }]),
            },
        );
        // The threads are there, and their page has not ended.
        assert_eq!(from(&ui, 2, UnreadMove::Next), (UnreadPress::Wait, None));
        ui.apply(
            0,
            ThreadEvent::List {
                room,
                update: ListUpdate::Paging(Paging::Idle { end: false }),
            },
        );
        assert_eq!(from(&ui, 2, UnreadMove::Next).1, Some(4));
        assert_eq!(from(&ui, 4, UnreadMove::Next).1, Some(2));
        assert_eq!(from(&ui, 3, UnreadMove::Prev).1, Some(2));
        assert_eq!(from(&ui, 1, UnreadMove::Prev).1, Some(4));
        // A thread the list has not loaded: the first or the last unread one.
        assert_eq!(from(&ui, 9, UnreadMove::Next).1, Some(2));
        assert_eq!(from(&ui, 9, UnreadMove::Prev).1, Some(4));
        // Another account's list is not this panel's.
        assert_eq!(press(&ui, 1, 2, UnreadMove::Next), (UnreadPress::Ask, None));
        ui.apply(
            0,
            ThreadEvent::List {
                room,
                update: ListUpdate::Entries(vec![VectorDiff::Reset {
                    values: [entry(1, quiet), entry(2, unread), entry(3, read)]
                        .into_iter()
                        .collect(),
                }]),
            },
        );
        assert_eq!(from(&ui, 2, UnreadMove::Next), (UnreadPress::Nothing, None));
        assert_eq!(from(&ui, 3, UnreadMove::Prev).1, Some(2));
    }

    /// Interned contexts name their views; others name none.
    #[test]
    fn contexts_name_their_views() {
        let mut ui = ThreadsUi::default();
        ui.threads.insert(1000, (0, RoomKey(3), ThreadKey(9)));
        ui.lists.insert(1001, (1, RoomKey(4)));
        assert_eq!(
            ui.kind(1000),
            Some(PanelKind::Thread(0, RoomKey(3), ThreadKey(9)))
        );
        assert_eq!(ui.kind(1001), Some(PanelKind::ThreadList(1, RoomKey(4))));
        assert_eq!(ui.kind(1002), None);
    }
}
