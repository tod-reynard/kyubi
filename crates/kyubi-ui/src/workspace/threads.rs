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
//! the actor's [`ThreadInfo`] into the core's facts and draws the answer.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use eyeball_im::Vector;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, Global,
    InteractiveElement as _, IntoElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, WindowId, div,
};
use gpui_base::input::{InputAccessibility, Textarea, TextareaState};
use kyubi_core::layout::{
    AcctRef, ContextKey, FilterPair, Link, OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole,
};
use kyubi_core::navigator::Step;
use kyubi_core::send::{PrivacyRead, receipt_public};
use kyubi_core::thread_rules::{
    self, RoomBadge, Subscription, ThreadBadge, ThreadFilter, ThreadMark, UnreadCounts, UnreadMove,
};
use kyubi_feature_api::actions::ActionCx;
use kyubi_feature_api::host::{
    HeldSend, HostError, HostRequest, PanelPlace, ViewHost, ViewHostGlobal,
};
use kyubi_matrix::account::actor::{Command, SendError};
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowKey, RowPool, SendState, TimelineRow};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::threads::{
    ListUpdate, Paging, ThreadCommand, ThreadEntry, ThreadError, ThreadEvent, ThreadInfo,
    ThreadKey, subscription_name,
};

use super::row_actions::Act;
use super::send_as::{PendingSend, SEND_WAITS, hold_in};
use super::{PanelKind, Workspace, move_in};
use crate::settings::SettingsGlobal;
use crate::snapshot::{ModelSnap, RowSnap, SendAsSnap, ThreadEntrySnap};

/// The key-context and view names of the two views.
pub(super) const THREAD_VIEW: &str = "thread";
pub(super) const THREAD_LIST_VIEW: &str = "thread_list";

/// An open thread's root (sender, text), once loaded, and its facts.
type Header = (Option<(String, String)>, ThreadInfo);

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
struct ListData {
    entries: Vector<ThreadEntry>,
    paging: Paging,
    failed: bool,
    /// The room's main-timeline counts: the room badge's other input.
    main: UnreadCounts,
}

impl Default for ListData {
    fn default() -> Self {
        Self {
            entries: Vector::new(),
            paging: Paging::Loading,
            failed: false,
            main: UnreadCounts {
                messages: 0,
                notifications: 0,
                mentions: 0,
            },
        }
    }
}

/// A thread panel's or thread list's own state.
struct PanelUi {
    /// A thread panel's selected row.
    row: Option<RowKey>,
    /// A thread panel's draft, sent and waiting for the actor's answer;
    /// the draft stays in the composer until it is queued.
    sending: bool,
    /// A thread panel's send that `composer.confirm_send` asks about,
    /// waiting for `send_as::Confirm` or `send_as::Cancel`: its reply, as
    /// `PendingSend::Text` without a reply target, or a module's send held
    /// in it, such as a poll vote (`PendingSend::Module`).
    send_confirm: Option<PendingSend>,
    /// A thread list's selected thread.
    thread: Option<ThreadKey>,
    /// A thread list's filter.
    filter: ThreadFilter,
}

impl Default for PanelUi {
    fn default() -> Self {
        Self {
            row: None,
            sending: false,
            send_confirm: None,
            thread: None,
            filter: ThreadFilter::All,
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
}

impl ThreadsUi {
    /// Forgets every panel's state and composer, for a newly loaded
    /// workspace whose panel numbers mean other panels (`layouts.rs`).
    pub(super) fn forget_panels(&mut self) {
        self.panels.clear();
        self.composers.clear();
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

    /// Takes an actor's thread event for account `index`.
    pub(super) fn apply(&mut self, index: usize, event: ThreadEvent) {
        let data = self.data.entry(index).or_default();
        match event {
            ThreadEvent::Timeline {
                room,
                thread,
                diffs,
            } => {
                let rows = data.timelines.entry((room, thread)).or_default();
                for diff in diffs {
                    diff.apply(rows);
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
                    ListUpdate::Entries(diffs) => {
                        for diff in diffs {
                            diff.apply(&mut list.entries);
                        }
                    }
                    ListUpdate::Paging(paging) => {
                        list.paging = paging;
                        if paging == Paging::Loading {
                            list.failed = false;
                        }
                    }
                    ListUpdate::Main(counts) => list.main = counts,
                    ListUpdate::Failed => list.failed = true,
                }
            }
        }
    }

    fn list(&self, account: usize, room: RoomKey) -> Option<&ListData> {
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

    fn info(&self, account: usize, room: RoomKey, thread: ThreadKey) -> Option<&Header> {
        self.data.get(&account)?.info.get(&(room, thread))
    }

    /// The thread `threads::NextUnread` or `PrevUnread` goes to from a
    /// panel that shows `thread`: the core's `next_unread` (TH-13) over the
    /// room's loaded thread list, in its order, with each thread's mark. A
    /// thread panel has no filter, so every listed thread counts.
    fn unread_from(
        &self,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
        step: UnreadMove,
    ) -> UnreadFrom {
        let Some(list) = self.list(account, room) else {
            return UnreadFrom::NotLoaded;
        };
        if list.entries.is_empty() && list.paging == Paging::Loading {
            return UnreadFrom::Loading;
        }
        let marks: Vec<ThreadMark> = list
            .entries
            .iter()
            .map(|e| thread_rules::thread_badge(e.info.facts()).mark)
            .collect();
        let at = list.entries.iter().position(|e| e.thread == thread);
        thread_rules::next_unread(&marks, at, step)
            .and_then(|i| list.entries.get(i))
            .map_or(UnreadFrom::Nothing, |entry| {
                UnreadFrom::Thread(entry.thread)
            })
    }
}

/// What a move to the next unread thread finds from a thread panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UnreadFrom {
    /// The room's thread list is not open.
    NotLoaded,
    /// Its first page has not arrived.
    Loading,
    /// No other listed thread has something unread.
    Nothing,
    /// The thread to show.
    Thread(ThreadKey),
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
        ThreadMark::Mention => format!("{} unread, {} mentions", badge.count, badge.mentions),
    }
}

fn room_badge_text(badge: RoomBadge) -> String {
    if badge.unread {
        format!("{} unread, {} mentions", badge.count, badge.mentions)
    } else {
        "nothing unread".to_owned()
    }
}

/// The row's text, for the rows a thread panel draws.
fn row_text(row: &TimelineRow) -> Option<String> {
    match &row.content {
        RowContent::Message { body } => Some(body.clone()),
        RowContent::Undecryptable => Some(super::row_actions::UNDECRYPTABLE_TEXT.to_owned()),
        _ => None,
    }
}

/// Whether the core counts a thread's badge as something to go to: it
/// makes its room unread (TH-7).
fn wants_reading(badge: ThreadBadge) -> bool {
    matches!(badge.mark, ThreadMark::Unread | ThreadMark::Mention)
}

/// The view host: the workspace of each window.
#[derive(Default)]
pub(crate) struct Hosts(HashMap<WindowId, WeakEntity<Workspace>>);

impl Global for Hosts {}

struct Host;

/// The workspace of `window`, which hosts its modules' views.
fn workspace_of(window: &Window, app: &App) -> Result<Entity<Workspace>, HostError> {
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
            ws.status = Some(text.into());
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
    /// The context key of a thread, interned on first use.
    fn thread_context(&mut self, account: usize, room: RoomKey, thread: ThreadKey) -> ContextKey {
        if let Some((key, _)) = self
            .threads
            .threads
            .iter()
            .find(|(_, v)| **v == (account, room, thread))
        {
            return ContextKey::new(*key);
        }
        let key = self.next_context;
        self.next_context += 1;
        self.threads.threads.insert(key, (account, room, thread));
        ContextKey::new(key)
    }

    /// The context key of a room's thread list, interned on first use.
    fn thread_list_context(&mut self, account: usize, room: RoomKey) -> ContextKey {
        if let Some((key, _)) = self
            .threads
            .lists
            .iter()
            .find(|(_, v)| **v == (account, room))
        {
            return ContextKey::new(*key);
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
        let mut shown_threads = Vec::new();
        let mut shown_lists = Vec::new();
        for panel in panels {
            match self.panel_kind(panel) {
                PanelKind::Thread(account, room, thread) => {
                    shown_threads.push((account, room, thread));
                    // A thread panel keeps its room's thread list once
                    // one is loaded, for `threads::NextUnread`.
                    shown_lists.push((account, room));
                    if let std::collections::hash_map::Entry::Vacant(slot) =
                        self.threads.composers.entry(panel.raw())
                    {
                        slot.insert(cx.new(|cx| TextareaState::new(window, cx)));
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
                _ => {}
            }
        }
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
        let kind = self.panel_kind(panel);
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
                let entries = self.shown_entries(panel.raw(), account, room);
                let marks: Vec<ThreadMark> = entries
                    .iter()
                    .map(|e| thread_rules::thread_badge(e.info.facts()).mark)
                    .collect();
                let ui = self.threads.panels.entry(panel.raw()).or_default();
                let at = ui
                    .thread
                    .and_then(|t| entries.iter().position(|e| e.thread == t));
                match thread_rules::next_unread(&marks, at, step).and_then(|i| entries.get(i)) {
                    Some(entry) => ui.thread = Some(entry.thread),
                    None => self.notice = Some("No other unread thread".into()),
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
                match self.threads.unread_from(account, room, thread, step) {
                    UnreadFrom::Thread(next) => {
                        self.show_thread_in_place(panel, account, room, next, window, cx);
                    }
                    UnreadFrom::Nothing => self.notice = Some("No other unread thread".into()),
                    UnreadFrom::Loading => {
                        self.notice = Some("The room's threads are still loading".into());
                    }
                    // No list of the room is loaded: it is asked for now,
                    // on the user's move and through the panel's own
                    // account, and the user is told to ask again.
                    UnreadFrom::NotLoaded => {
                        self.keep_thread_list(account, room);
                        self.notice = Some("Loading the room's threads".into());
                    }
                }
                Ok(())
            }
            // The pins and reporting modules' requests (`pins.rs`,
            // `reporting.rs`).
            (
                HostRequest::PinSelected | HostRequest::UnpinSelected,
                PanelKind::Timeline(account, room),
            ) => self.pin_request(
                request == HostRequest::PinSelected,
                panel.raw(),
                account,
                room,
                cx,
            ),
            (
                HostRequest::ReportRoom
                | HostRequest::ReportSelectedEvent
                | HostRequest::ReportSelectedSender,
                PanelKind::Timeline(account, room),
            ) => self.open_report(request, panel.raw(), account, room, window, cx),
            (HostRequest::ReportRoom, PanelKind::View(crate::views::ViewKind::Navigator)) => {
                self.open_navigator_report(panel.raw(), window, cx)
            }
            (HostRequest::ReportSelectedSender, PanelKind::Members(account, room)) => {
                self.open_member_report(panel.raw(), account, room, window, cx)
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
            setting: self
                .features
                .unsupported_events(account, room, &model.acct.to_string(), cx),
        }
    }

    /// A thread panel's row a module's renderer or the fallback draws, in
    /// panel `p`; `None` for the rows the panel draws itself.
    fn thread_module_row(
        &self,
        row: &TimelineRow,
        dispatched: super::row_actions::Dispatched<'_>,
        p: u64,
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
        crate::module_rows::prepare_in(THREAD_VIEW, row, choice, setting, &self.tokens, p)
    }

    /// The thread list's entries its filter shows, in the actor's order:
    /// the core's `listed` (TH-10).
    fn shown_entries(&self, panel: u64, account: usize, room: RoomKey) -> Vec<ThreadEntry> {
        let filter = self
            .threads
            .panels
            .get(&panel)
            .map_or(ThreadFilter::All, |u| u.filter);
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
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Some(thread)) = answer.await else {
                let _updated = this.update(cx, |this, cx| {
                    this.status = Some("Refused: that row has no thread".into());
                    cx.notify();
                });
                return;
            };
            let _updated = this.update_in(cx, |this, window, cx| {
                if confirmed {
                    this.threads.confirmed_roots.insert((account, room, thread));
                }
                this.open_thread(panel, account, room, thread, window, cx);
            });
        })
        .detach();
        Ok(())
    }

    /// Opens a thread panel from `from` and asks the account's actor, and no
    /// other, to stream it (D11). From a timeline it lands in the
    /// timeline's thread place as `threads.open_in` says; from anywhere
    /// else in the default target.
    pub(super) fn open_thread(
        &mut self,
        from: PanelId,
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
        let from_timeline = matches!(self.panel_kind(from), PanelKind::Timeline(..));
        let in_tab = open_in_tab(cx);
        let had_place = self
            .layout
            .links()
            .iter()
            .any(|l| matches!(l, Link::Target { from: f, .. } if *f == from));
        match (from_timeline, in_tab) {
            // `tab` with `threads.tab_replaces` (D60): the core's thread-tab
            // open, which puts the thread in the timeline's own group in
            // place of its earlier thread tab (LT-43).
            (true, true) if tab_replaces(cx) => {
                self.edit(window, cx, |l| l.open_thread_tab(from, facts));
            }
            // `tab` without it: another tab in the timeline's own group, and
            // no thread place.
            (true, true) => match self.layout.group_of(from) {
                Some(group) => {
                    let index = match self.layout.node(group) {
                        Some(kyubi_core::layout::NodeView::TabGroup { panels, .. }) => panels.len(),
                        _ => 0,
                    };
                    self.edit(window, cx, |l| l.insert(facts, group, index));
                }
                None => return,
            },
            (true, false) => {
                self.edit(window, cx, |l| l.open(from, facts, OpenKind::Thread));
                // `split`: the group the first thread opened in becomes
                // the timeline's thread place.
                if !had_place
                    && let Some(group) = self.layout.group_of(self.layout.focused_panel())
                    && Some(group) != self.layout.group_of(from)
                {
                    let link = Link::Target { from, to: group };
                    let _linked = self.layout.link(link, FilterPair::Supported);
                }
            }
            (false, _) => self.edit(window, cx, |l| l.open(from, facts, OpenKind::Target)),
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
        if self.threads.list(account, room).is_some() {
            return;
        }
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        if model
            .handle
            .command(Command::Threads(ThreadCommand::OpenList { room }))
            .is_ok()
        {
            self.threads
                .data
                .entry(account)
                .or_default()
                .lists
                .entry(room)
                .or_default();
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
        self.edit(window, cx, |l| l.replace_context(panel, facts));
        if let Some(model) = self.accounts.get(account) {
            let _sent = model
                .handle
                .command(Command::Threads(ThreadCommand::Open { room, thread }));
        }
    }

    /// Opens the room's thread list in the default target and asks the
    /// account's actor to page it.
    fn open_thread_list(
        &mut self,
        from: PanelId,
        account: usize,
        room: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let context = self.thread_list_context(account, room);
        let Ok(raw) = u32::try_from(account + 1) else {
            return;
        };
        let facts = PanelFacts {
            context,
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        self.edit(window, cx, |l| l.open(from, facts, OpenKind::Target));
        if let Some(model) = self.accounts.get(account) {
            let _sent = model
                .handle
                .command(Command::Threads(ThreadCommand::OpenList { room }));
        }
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
        self.edit(window, cx, |l| l.open(from, facts, OpenKind::Target));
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
                    this.status = Some("The thread subscription could not be changed".into());
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    /// Sends a threaded read receipt for the thread, public or private as
    /// `privacy.receipts.public` resolves for the account (MSC3771). The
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
        let acct = model.acct.to_string();
        // What reading `privacy.receipts.public` gave, as it is: whether
        // the receipt is public is the core's answer (SA-9).
        let read = cx
            .try_global::<SettingsGlobal>()
            .map_or(PrivacyRead::Absent, |settings| {
                settings
                    .0
                    .stack(&kyubi_settings::store::Context::Account {
                        account: &acct,
                        place: kyubi_settings::store::Place::Account,
                    })
                    .and_then(|stack| stack.group::<kyubi_settings::groups::Receipts>())
                    .map_or(PrivacyRead::Failed, |r| PrivacyRead::Value(r.public))
            });
        let public = receipt_public(read);
        let (done, answer) = kyubi_matrix::account::threads::reply();
        let _sent = model
            .handle
            .command(Command::Threads(ThreadCommand::MarkRead {
                room,
                thread,
                public,
                done,
            }));
        cx.spawn(async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                if !matches!(outcome, Ok(Ok(()))) {
                    this.status = Some("The thread could not be marked read".into());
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
        if self
            .threads
            .panels
            .get(&panel.raw())
            .is_some_and(|u| u.sending)
        {
            return true;
        }
        let body = composer.read(cx).value().to_string();
        if body.trim().is_empty() {
            return true;
        }
        let body = match self.compose(account, room, &body, window, cx) {
            super::slash::Composed::Send(text) => text,
            super::slash::Composed::Command(ran) => {
                if ran {
                    composer.update(cx, |state, cx| state.set_value("", window, cx));
                }
                return true;
            }
        };
        self.dispatch_thread_send(panel, body, false, window, cx);
        true
    }

    /// Sends `body` in the thread of the thread panel `panel`, as the
    /// panel's account and with the panel's context as the reply's
    /// (`send_as.rs`); with `confirmed`, carrying the user's confirmation
    /// for that account.
    pub(super) fn dispatch_thread_send(
        &mut self,
        panel: PanelId,
        body: String,
        confirmed: bool,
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
        let root_confirmed = self
            .threads
            .confirmed_roots
            .contains(&(account, room, thread));
        let (done, answer) = kyubi_matrix::account::threads::reply();
        if model
            .handle
            .command(Command::Threads(ThreadCommand::Send {
                send_as: SendAs {
                    acct,
                    confirmed_for: confirmed.then_some(acct),
                },
                target: Target { acct, room },
                room,
                thread,
                body: body.clone(),
                confirmed: root_confirmed,
                done,
            }))
            .is_err()
        {
            self.status = Some("Refused: the account has stopped".into());
            cx.notify();
            return;
        }
        self.threads.panels.entry(panel.raw()).or_default().sending = true;
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await.unwrap_or(Err(ThreadError::Gone));
            let _updated = this.update_in(cx, |this, window, cx| {
                this.thread_sent(panel, body, outcome, window, cx);
            });
        })
        .detach();
    }

    /// Carries out the actor's answer to a thread reply: clears the draft
    /// once it is queued, keeps the reply for the confirmation
    /// `composer.confirm_send` asks for unless another send waits there
    /// (the core's `hold_send`, D70), and otherwise says it failed. A reply
    /// refused or failed keeps its draft.
    fn thread_sent(
        &mut self,
        panel: PanelId,
        body: String,
        outcome: Result<(), ThreadError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.threads.panels.entry(panel.raw()).or_default().sending = false;
        match outcome {
            Ok(()) => {
                if let Some(composer) = self.thread_composer(panel)
                    && super::slash::sent_from(composer.read(cx).value().as_ref(), &body)
                {
                    composer.update(cx, |state, cx| state.set_value("", window, cx));
                }
            }
            Err(ThreadError::SendAs(SendError::ConfirmSend)) => {
                let slot = &mut self
                    .threads
                    .panels
                    .entry(panel.raw())
                    .or_default()
                    .send_confirm;
                let arriving = PendingSend::Text { body, reply: None };
                if hold_in(slot, arriving).is_some() {
                    self.status = Some(SEND_WAITS.into());
                }
                // The dialog takes the keys: focus leaves the composer for
                // the panel.
                self.sync_focus(window, cx);
            }
            // A thread panel opened other than from its root's row (the
            // thread list, a move to the next unread thread) carries no
            // confirmation for a pooled root: the actor refuses, and the
            // way to confirm is `threads::Open` on the row.
            Err(ThreadError::NeedsConfirmation) => {
                self.status = Some(
                    "Refused: the thread's root was decrypted with another account's keys; open the thread from its row to confirm"
                        .into(),
                );
            }
            Err(e) => self.status = Some(format!("Send failed: {e}").into()),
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
    /// `thread_reply`, or the module's kind of a send held in it.
    fn thread_send_waiting(&self, panel: u64) -> Option<&'static str> {
        match self.threads.panels.get(&panel)?.send_confirm.as_ref()? {
            PendingSend::Module { kind, .. } => Some(*kind),
            PendingSend::Text { .. }
            | PendingSend::React { .. }
            | PendingSend::Attachment { .. } => Some("thread_reply"),
        }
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
        let arriving = PendingSend::Module {
            kind: held.kind,
            held: Rc::new(RefCell::new(Some(held))),
        };
        match hold_in(slot, arriving) {
            None => Ok(()),
            Some(_refused) => {
                self.status = Some(SEND_WAITS.into());
                Err(HostError::SendWaits)
            }
        }
    }

    /// `send_as::Confirm` in a thread panel: sends its waiting reply again
    /// with the user's confirmation for the panel's account, or has the
    /// module send its held send again, confirmed.
    pub(super) fn thread_send_confirm_continue(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(pending) = self
            .threads
            .panels
            .get_mut(&panel.raw())
            .and_then(|u| u.send_confirm.take())
        else {
            return;
        };
        match pending {
            PendingSend::Text { body, .. } => {
                self.dispatch_thread_send(panel, body, true, window, cx);
            }
            PendingSend::Module { held, .. } => {
                let taken = held.borrow_mut().take();
                if let Some(held) = taken {
                    (held.resend)(window, cx);
                }
            }
            // A thread panel holds no reaction and no attachment.
            PendingSend::React { .. } | PendingSend::Attachment { .. } => {}
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `send_as::Cancel` in a thread panel: drops its waiting reply; the
    /// draft stays in the composer.
    pub(super) fn thread_send_confirm_cancel(&mut self, panel: PanelId) {
        if let Some(ui) = self.threads.panels.get_mut(&panel.raw()) {
            ui.send_confirm = None;
        }
    }

    /// A thread panel's title.
    pub(super) fn thread_title(&self, account: usize, room: RoomKey) -> String {
        self.accounts.get(account).map_or_else(
            || "Thread".to_owned(),
            |a| format!("Thread in {} - {}", a.room_name(room), a.label),
        )
    }

    /// A thread list's title.
    pub(super) fn thread_list_title(&self, account: usize, room: RoomKey) -> String {
        self.accounts.get(account).map_or_else(
            || "Threads".to_owned(),
            |a| format!("Threads of {} - {}", a.room_name(room), a.label),
        )
    }

    /// Draws a thread panel: a header naming the room, the root and the
    /// account, the thread's badge and subscription, its rows and its
    /// composer.
    pub(super) fn render_thread(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
        cx: &App,
    ) -> AnyElement {
        let t = self.tokens.clone();
        let p = panel.raw();
        let Some(model) = self.accounts.get(account) else {
            return div().into_any_element();
        };
        let room_name = model.room_name(room);
        let (root, info) = self
            .threads
            .info(account, room, thread)
            .map_or((None, None), |(root, info)| (root.clone(), Some(*info)));
        let badge = info.map(|i| thread_rules::thread_badge(i.facts()));
        let offered = info.is_some_and(|i| thread_rules::subscription_offered(i.subscription));
        let selected = self.threads.panels.get(&p).and_then(|u| u.row);
        // A module's rows, such as a poll in the thread, are drawn by the
        // renderer the core chooses, as in the room's timeline.
        let modules = super::row_actions::modules_or_none(cx);
        let dispatched = self.thread_dispatched(&modules, account, room, cx);
        let rows: Vec<AnyElement> =
            self.threads
                .rows(account, room, thread)
                .map_or_else(Vec::new, |rows| {
                    let listed = super::row_actions::listed(rows, dispatched);
                    let loaded = listed.len();
                    listed
                        .into_iter()
                        .enumerate()
                        .filter_map(|(at, r)| {
                            if let Some(drawn) = self.thread_module_row(r, dispatched, p) {
                                let is_selected = selected == Some(r.key);
                                return Some(
                                    div()
                                        .id(SharedString::from(format!(
                                            "thread-row-{p}-{}",
                                            r.key.0
                                        )))
                                        .role(Role::Article)
                                        .aria_label(drawn.label)
                                        .aria_selected(is_selected)
                                        .aria_position_in_set(at + 1)
                                        .aria_size_of_set(loaded)
                                        .accessibility_id(format!(
                                            "kyubi.panel.{THREAD_VIEW}.{p}.row.{}",
                                            r.key.0
                                        ))
                                        .flex()
                                        .flex_col()
                                        .when(is_selected, |d| d.bg(t.accent_bg))
                                        .child(drawn.body)
                                        .into_any_element(),
                                );
                            }
                            let text = row_text(r)?;
                            let is_selected = selected == Some(r.key);
                            // A row the key pool shows from another
                            // account's keys carries the shared-key badge,
                            // as in the room's timeline (D46).
                            let badge = match r.pool {
                                Some(RowPool::Shown { by, .. }) => {
                                    let (_, by_label) = self.decrypter(by);
                                    Some(super::row_actions::badge_text(&by_label))
                                }
                                _ => None,
                            };
                            let mut label = format!("{}, {text}", r.sender_name);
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
                            Some(
                                div()
                                    .id(SharedString::from(format!("thread-row-{p}-{}", r.key.0)))
                                    .role(Role::Article)
                                    .aria_label(label)
                                    .aria_selected(is_selected)
                                    .aria_position_in_set(at + 1)
                                    .aria_size_of_set(loaded)
                                    .accessibility_id(format!(
                                        "kyubi.panel.{THREAD_VIEW}.{p}.row.{}",
                                        r.key.0
                                    ))
                                    .flex()
                                    .flex_row()
                                    .gap_2()
                                    .when(is_selected, |d| d.bg(t.accent_bg))
                                    .child(div().text_color(t.accent).child(r.sender_name.clone()))
                                    .child(text)
                                    .children(badge.map(|b| div().text_color(t.muted).child(b)))
                                    .into_any_element(),
                            )
                        })
                        .collect()
                });
        let header_text = match &root {
            Some((sender, text)) => format!("Thread in {room_name}: {sender}, {text}"),
            None => format!("Thread in {room_name}"),
        };
        let status = {
            let mut parts = Vec::new();
            if let Some(b) = badge {
                parts.push(badge_text(b));
            }
            match info.map(|i| i.subscription) {
                Some(s) if offered => parts.push(format!("subscription: {}", subscription_name(s))),
                _ => {}
            }
            parts.join(", ")
        };
        // The confirmation `composer.confirm_send` asks for, naming the
        // account the reply goes out as.
        let send_confirm = self.thread_send_confirming(p).then(|| {
            let text = super::send_as::confirm_text(&model.label);
            div()
                .id(SharedString::from(format!("thread-send-confirm-{p}")))
                .role(Role::AlertDialog)
                .aria_label(text.clone())
                .accessibility_id(format!("kyubi.panel.{THREAD_VIEW}.{p}.send_confirm"))
                .border_1()
                .border_color(t.border)
                .p_1()
                .flex()
                .flex_col()
                .gap_1()
                .child(text)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .text_color(t.muted)
                        .child(format!("enter: send as {}", model.label))
                        .child("escape: cancel"),
                )
        });
        let composer = self.threads.composers.get(&p).map(|state| {
            div()
                .id(SharedString::from(format!("thread-composer-{p}")))
                .role(Role::Group)
                .aria_label(format!("Composer, replying in thread as {}", model.label))
                .key_context("Composer")
                .border_t_1()
                .border_color(t.border)
                .pt_1()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .text_color(t.muted)
                        .child("Replying in thread as")
                        .child(self.marker(&model.marker, &model.label, true)),
                )
                .child(Textarea::new(state))
        });
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .id(SharedString::from(format!("thread-header-{p}")))
                    .role(Role::Heading)
                    .aria_label(format!("{header_text}, as {}", model.label))
                    .accessibility_id(format!("kyubi.panel.{THREAD_VIEW}.{p}.header"))
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(self.marker(&model.marker, &model.label, true))
                    .child(div().text_color(t.muted).child(header_text)),
            )
            .child(
                div()
                    .id(SharedString::from(format!("thread-status-{p}")))
                    .role(Role::Status)
                    .aria_label(if status.is_empty() {
                        "No facts yet".to_owned()
                    } else {
                        status.clone()
                    })
                    .accessibility_id(format!("kyubi.panel.{THREAD_VIEW}.{p}.badge"))
                    .text_sm()
                    .text_color(t.muted)
                    .child(status),
            )
            .child(
                div()
                    .id(SharedString::from(format!("thread-rows-{p}")))
                    .role(Role::Feed)
                    .aria_label(format!("Replies in the thread in {room_name}"))
                    .flex()
                    .flex_col()
                    .flex_grow(1.)
                    .justify_end()
                    .overflow_hidden()
                    .children(rows),
            )
            .children(send_confirm)
            .children(composer)
            .into_any_element()
    }

    /// Draws a thread list: its room's badge, its filter and paging, and one
    /// row per thread its filter shows, with the thread's badge.
    pub(super) fn render_thread_list(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
    ) -> AnyElement {
        let t = self.tokens.clone();
        let p = panel.raw();
        let Some(model) = self.accounts.get(account) else {
            return div().into_any_element();
        };
        let room_name = model.room_name(room);
        let ui = self.threads.panels.get(&p);
        let filter = ui.map_or(ThreadFilter::All, |u| u.filter);
        let selected = ui.and_then(|u| u.thread);
        let list = self.threads.list(account, room);
        let entries = self.shown_entries(p, account, room);
        let room_badge = list.map(|l| {
            let facts: Vec<_> = l.entries.iter().map(|e| e.info.facts()).collect();
            thread_rules::room_badge(l.main, &facts)
        });
        let paging = list.map_or("loading", |l| paging_name(l));
        let count = entries.len();
        let rows: Vec<AnyElement> = entries
            .iter()
            .enumerate()
            .map(|(at, e)| {
                let badge = thread_rules::thread_badge(e.info.facts());
                let is_selected = selected == Some(e.thread);
                let mut label = format!(
                    "{}: {}, {} replies, {}",
                    e.root_sender,
                    e.root_body,
                    e.replies,
                    badge_text(badge)
                );
                if thread_rules::subscription_offered(e.info.subscription) {
                    label.push_str(", ");
                    label.push_str(subscription_name(e.info.subscription));
                }
                div()
                    .id(SharedString::from(format!(
                        "thread-entry-{p}-{}",
                        e.thread.0
                    )))
                    .role(Role::ListItem)
                    .aria_label(label)
                    .aria_selected(is_selected)
                    .aria_position_in_set(at + 1)
                    .aria_size_of_set(count)
                    .accessibility_id(format!(
                        "kyubi.panel.{THREAD_LIST_VIEW}.{p}.entry.{}",
                        e.thread.0
                    ))
                    .flex()
                    .flex_row()
                    .gap_2()
                    .when(is_selected, |d| d.bg(t.accent_bg))
                    .when(
                        badge.mark == ThreadMark::None || badge.mark == ThreadMark::Quiet,
                        |d| d.text_color(t.muted),
                    )
                    .child(div().text_color(t.accent).child(e.root_sender.clone()))
                    .child(e.root_body.clone())
                    .child(
                        div()
                            .text_color(t.muted)
                            .child(format!("{} replies", e.replies)),
                    )
                    .when(wants_reading(badge), |d| {
                        d.child(div().text_color(t.accent).child(format!("{}", badge.count)))
                    })
                    .into_any_element()
            })
            .collect();
        let filter_text = match filter {
            ThreadFilter::All => "Showing every thread",
            ThreadFilter::Mine => "Showing your threads",
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .id(SharedString::from(format!("thread-list-header-{p}")))
                    .role(Role::Heading)
                    .aria_label(format!("Threads of {room_name}, as {}", model.label))
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(self.marker(&model.marker, &model.label, true))
                    .child(
                        div()
                            .text_color(t.muted)
                            .child(format!("Threads of {room_name}")),
                    ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("thread-list-badge-{p}")))
                    .role(Role::Status)
                    .aria_label(format!(
                        "Room: {}; {filter_text}; {paging}",
                        room_badge.map_or_else(|| "not loaded".to_owned(), room_badge_text)
                    ))
                    .accessibility_id(format!("kyubi.panel.{THREAD_LIST_VIEW}.{p}.filter"))
                    .text_sm()
                    .text_color(t.muted)
                    .child(format!(
                        "{filter_text} ({paging}); room {}",
                        room_badge.map_or_else(|| "not loaded".to_owned(), room_badge_text)
                    )),
            )
            .child(
                div()
                    .id(SharedString::from(format!("thread-list-entries-{p}")))
                    .role(Role::List)
                    .aria_label(format!("Threads of {room_name}"))
                    .flex()
                    .flex_col()
                    .flex_grow(1.)
                    .overflow_hidden()
                    .children(rows),
            )
            .into_any_element()
    }

    /// A thread panel's or thread list's view model.
    pub(super) fn thread_model(&self, panel: PanelId, cx: &App) -> Option<ModelSnap> {
        match self.panel_kind(panel) {
            PanelKind::Thread(account, room, thread) => {
                let model = self.accounts.get(account)?;
                let info = self.threads.info(account, room, thread);
                let facts = info.map(|(_, i)| *i);
                let badge = facts.map(|i| thread_rules::thread_badge(i.facts()));
                let modules = super::row_actions::modules_or_none(cx);
                let dispatched = self.thread_dispatched(&modules, account, room, cx);
                let rows = self
                    .threads
                    .rows(account, room, thread)
                    .map_or_else(Vec::new, |rows| {
                        super::row_actions::listed(rows, dispatched)
                            .into_iter()
                            .map(|r| RowSnap {
                                key: r.key.0,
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
                                text: match &r.content {
                                    RowContent::Message { body } => Some(body.clone()),
                                    _ => None,
                                },
                                undecryptable: r.content == RowContent::Undecryptable,
                                pinned: false,
                                pool: r.pool.map(|pool| self.pool_snap(pool)),
                                thread: None,
                            })
                            .collect()
                    });
                Some(ModelSnap::Thread {
                    account: account + 1,
                    account_label: model.label.clone(),
                    room: room.0,
                    room_name: model.room_name(room),
                    thread: thread.0,
                    root: info.and_then(|(root, _)| root.clone()),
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
                    subscription: facts.map_or("unknown", |i| subscription_name(i.subscription)),
                    subscription_offered: facts
                        .is_some_and(|i| thread_rules::subscription_offered(i.subscription)),
                    mark: badge.map_or("none", |b| mark_name(b.mark)),
                    count: badge.map_or(0, |b| b.count),
                    mentions: badge.map_or(0, |b| b.mentions),
                    send_as: self
                        .thread_send_waiting(panel.raw())
                        .map(|send| SendAsSnap {
                            send,
                            text: super::send_as::confirm_text(&model.label),
                        }),
                })
            }
            PanelKind::ThreadList(account, room) => {
                let model = self.accounts.get(account)?;
                let list = self.threads.list(account, room);
                let ui = self.threads.panels.get(&panel.raw());
                let room_badge = list.map(|l| {
                    let facts: Vec<_> = l.entries.iter().map(|e| e.info.facts()).collect();
                    thread_rules::room_badge(l.main, &facts)
                });
                let selected = ui.and_then(|u| u.thread);
                let entries = self
                    .shown_entries(panel.raw(), account, room)
                    .into_iter()
                    .map(|e| {
                        let badge = thread_rules::thread_badge(e.info.facts());
                        ThreadEntrySnap {
                            thread: e.thread.0,
                            root_sender: e.root_sender.clone(),
                            root_text: e.root_body.clone(),
                            replies: e.replies,
                            mark: mark_name(badge.mark),
                            count: badge.count,
                            mentions: badge.mentions,
                            subscription: subscription_name(e.info.subscription),
                            participated: e.info.participated,
                            mentioned: e.info.mentioned,
                            selected: selected == Some(e.thread),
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
            _ => None,
        }
    }
}

/// How a thread list's paging stands: `loading`, `more`, `end` or
/// `failed`.
fn paging_name(list: &ListData) -> &'static str {
    if list.failed {
        return "failed";
    }
    match list.paging {
        Paging::Loading => "loading",
        Paging::Idle { end: false } => "more",
        Paging::Idle { end: true } => "end",
    }
}

/// `threads.open_in` for the window's profile: `tab`, or else `split`, the
/// default, also when it cannot be read.
fn open_in_tab(cx: &App) -> bool {
    cx.try_global::<SettingsGlobal>().is_some_and(|settings| {
        settings
            .0
            .stack(&kyubi_settings::store::Context::Window {
                profile: kyubi_core::settings::DEFAULT_PROFILE,
            })
            .and_then(|stack| stack.get("threads.open_in"))
            .is_ok_and(|r| r.value.as_str() == Some("tab"))
    })
}

/// `threads.tab_replaces` for the window's profile (D60): whether a thread
/// opened as a tab takes the place of its timeline's earlier thread tab.
/// The setting's default is `true`; a value that cannot be read keeps the
/// earlier behaviour, another tab, which closes nothing.
fn tab_replaces(cx: &App) -> bool {
    cx.try_global::<SettingsGlobal>().is_some_and(|settings| {
        settings
            .0
            .stack(&kyubi_settings::store::Context::Window {
                profile: kyubi_core::settings::DEFAULT_PROFILE,
            })
            .and_then(|stack| stack.get("threads.tab_replaces"))
            .is_ok_and(|r| r.value.as_bool() == Some(true))
    })
}

#[cfg(test)]
mod tests {
    use eyeball_im::VectorDiff;
    use kyubi_core::thread_rules::{Subscription, ThreadMark, UnreadCounts, UnreadMove};
    use kyubi_matrix::account::rows::RoomKey;
    use kyubi_matrix::account::threads::{
        ListUpdate, Paging, ThreadEntry, ThreadEvent, ThreadInfo, ThreadKey,
    };

    use super::{ThreadsUi, UnreadFrom, mark_name, paging_name};
    use crate::workspace::PanelKind;

    fn counts(messages: u64, notifications: u64, mentions: u64) -> UnreadCounts {
        UnreadCounts {
            messages,
            notifications,
            mentions,
        }
    }

    fn entry(thread: u64, info: ThreadInfo) -> ThreadEntry {
        ThreadEntry {
            thread: ThreadKey(thread),
            root_sender: "Sender".to_owned(),
            root_body: format!("root {thread}"),
            latest_sender: None,
            latest_body: None,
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
        assert_eq!(list.main.notifications, 1);
        assert_eq!(paging_name(list), "more");
        // The core's badge for each: the quiet thread counts nothing, the
        // one the user took part in counts in full (TH-2, TH-5).
        let marks: Vec<&str> = list
            .entries
            .iter()
            .map(|e| mark_name(kyubi_core::thread_rules::thread_badge(e.info.facts()).mark))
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
                root: Some(("Sender".to_owned(), "root".to_owned())),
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
        let from =
            |ui: &ThreadsUi, thread: u64, step| ui.unread_from(0, room, ThreadKey(thread), step);
        assert_eq!(from(&ui, 2, UnreadMove::Next), UnreadFrom::NotLoaded);
        ui.apply(
            0,
            ThreadEvent::List {
                room,
                update: ListUpdate::Paging(Paging::Loading),
            },
        );
        assert_eq!(from(&ui, 2, UnreadMove::Next), UnreadFrom::Loading);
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
        let found = |thread| UnreadFrom::Thread(ThreadKey(thread));
        assert_eq!(from(&ui, 2, UnreadMove::Next), found(4));
        assert_eq!(from(&ui, 4, UnreadMove::Next), found(2));
        assert_eq!(from(&ui, 3, UnreadMove::Prev), found(2));
        assert_eq!(from(&ui, 1, UnreadMove::Prev), found(4));
        // A thread the list has not loaded: the first or the last unread one.
        assert_eq!(from(&ui, 9, UnreadMove::Next), found(2));
        assert_eq!(from(&ui, 9, UnreadMove::Prev), found(4));
        // Another account's list is not this panel's.
        assert_eq!(
            ui.unread_from(1, room, ThreadKey(2), UnreadMove::Next),
            UnreadFrom::NotLoaded
        );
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
        assert_eq!(from(&ui, 2, UnreadMove::Next), UnreadFrom::Nothing);
        assert_eq!(from(&ui, 3, UnreadMove::Prev), found(2));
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
