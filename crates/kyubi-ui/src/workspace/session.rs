// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Saving the window's layout after every edit, when the window closes and
//! when kyubi quits, and restoring it once the accounts are listed (D110;
//! [ui-and-keyboard.md, Persistence](../../../../docs/ui-and-keyboard.md#persistence)).
//!
//! A save describes the workspace (`Layout::describe`, the core's say of
//! what a save holds), names each panel's context through
//! [`session_file`]'s converter, by `acct-id` and by the room and thread
//! IDs the panel's own account's actor gives (`Command::Saved`), and has
//! the account manager's one writer seal and write the file, in the order
//! the saves were asked. The timer and the write are async; what is written
//! is decided between them, synchronously (D18).
//!
//! A restore runs in the turn the registry is listed, before any actor
//! answers: the file is converted into a description and handed to the
//! core's checked loader with the registry's homes, which drops the panels
//! of an account not at home in the window's profile. Every room and
//! thread panel loads as a placeholder ([`Kept`]) with its view's role and
//! its account, holding its file entry. Then each account's actor, and no
//! other, is asked which of its rooms it still has (D11); each answer is
//! taken on its own, as it comes: the panels whose room the account has
//! are shown under the same panel and context, with nothing asked of the
//! core and focus left where it is, and those whose room it no longer has
//! are closed through the core's `close`. Which panel is shown, kept,
//! waits or is dropped is [`session_plan`]'s, and what is well formed the
//! core's (D15). The log names counts only (D22).
//!
//! The file holds one entry per profile (D118): a window reads its own
//! profile's entry, writes over it alone, and writes the others back as it
//! read them. Beside the layout an entry keeps what is open in the window:
//! the list at each timeline panel's side, which comes back when its panel is
//! shown again, and each account's navigator, its folds and the space it
//! browsed, named by room ID through the same `Name` and `Find` questions
//! and restored when the account answers. What the file names that the
//! account no longer has is dropped then. The commands that had not ended are
//! kept in it too, and written at each of their steps (`tasks/kept.rs`, D682).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AsyncApp, Context, Task, WeakEntity, Window};
use kyubi_core::layout::{
    AccountHome, AcctRef, ContextKey, Layout, LayoutDesc, NodeView, PanelAccounts, PanelFacts,
    PanelId, PanelRef, PanelRole, ProfileRef, Region, SessionCase,
};
use kyubi_core::room_sidebar::SidebarList;
use kyubi_core::timeline::DiffKind;
use kyubi_matrix::account::actor::{Command, Tab};
use kyubi_matrix::account::manager::{Manager, WindowsRead};
use kyubi_matrix::account::person::PersonIn;
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::account::saved::{Found, Names, SavedCommand, SavedId};
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::log_events;
use kyubi_matrix::storage::AcctId;
use kyubi_matrix::storage::DEFAULT_PROFILE;
use tokio::sync::oneshot;

use super::layouts::{Preset, TimelineState};
use super::page_turns::AskedBy;
use super::pinned_tabs::SavedPin;
use super::privacy::account_number;
use super::saved_layouts::{Load, Previous};
use super::session_file::{
    self, Contexts, Dismissals, Extra, GeometryFile, Homes, Id, Loaded, NavFile, NodeFile,
    PanelFile, PanelPath, RegionName, RoleFile, SavedLayouts, WindowFile, Windows, WindowsFile,
    unavailable_facts,
};
use super::session_plan::{
    self, AccountIs, Held, PanelIn, Plan, ROOM_SETTINGS_VIEW, Revive, RoomView, SPACE_BROWSER_VIEW,
    Saving, SavingAction, SavingEvent, TIMELINE_VIEW,
};
use super::{
    PanelKind, SettingsOf, Workspace, focused, manage, members, nav_tab, person, room_info, search,
    source, threads, verification, window_geometry,
};
use crate::accounts::AccountsGlobal;
use crate::views::ViewKind;

/// How long after the last edit the layout is saved.
pub(super) const DEBOUNCE: Duration = Duration::from_secs(1);

/// The view name of a kept panel, in snapshots and accessibility IDs; the
/// file keeps the view name it was written with.
pub(super) const KEPT_VIEW: &str = "unavailable";

/// A saved panel kept as it was written, with the account it names, if
/// that account is here.
pub(super) struct Kept {
    /// The entry as it was read, its unknown fields included; its marks
    /// are the core's, and a save writes them from the workspace.
    pub(super) file: PanelFile,
    pub(super) account: Option<usize>,
    pub(super) why: Held,
    /// For a room or thread panel, its view: it is shown again once its
    /// account answers that it still has the room.
    pub(super) room: Option<RoomView>,
    /// What the account answered for a panel that waits for threads.
    found: Option<(RoomKey, Option<ThreadKey>)>,
    /// For a person view, whom the account answered its file names.
    found_user: Option<UserKey>,
}

/// The window's saving and the names its saves use.
#[derive(Default)]
pub(super) struct SessionUi {
    pub(super) saving: Saving,
    /// The save waiting for its debounce, dropped (and so cancelled) by
    /// the next edit.
    pub(super) timer: Option<Task<()>>,
    /// The room IDs the actors gave, or the file named for a panel shown
    /// again, by (account, room).
    rooms: HashMap<(usize, RoomKey), SavedId>,
    /// The threads' room IDs and roots, by (account, thread), from the
    /// same places.
    threads: HashMap<(usize, ThreadKey), (SavedId, SavedId)>,
    /// The user IDs of the people person views show, by (account, person),
    /// from the same places.
    people: HashMap<(usize, UserKey), SavedId>,
    /// The window's profile, whose entry of the file it reads and writes;
    /// none for the default (D118).
    pub(super) profile: Option<String>,
    /// The profiles other than the default, interned: a `ProfileRef` is
    /// the place here plus one, and 0 is the default.
    profiles: Vec<String>,
    /// The kept panels, by context key. Placeholders of one room, view and
    /// account share one key and one entry, as a room split in two panels
    /// shares its key.
    pub(super) kept: HashMap<u64, Kept>,
    /// The fields this build does not read of every other restored panel,
    /// by context key, written back with it: a panel shown again takes
    /// them from its placeholder.
    extras: HashMap<u64, Extra>,
    /// The file as this process holds it, shared by the workspaces of every
    /// active profile (D240): a save puts this one's entry in it and writes
    /// it whole.
    pub(super) windows: Rc<RefCell<Windows>>,
    /// The layouts the profile keeps under a name (D480), which every save
    /// writes.
    pub(super) layouts: SavedLayouts,
    /// The workspace the last layout opened replaced (D480).
    pub(super) previous: Option<Previous>,
    /// What tells the workspace shown from those loaded before it.
    pub(super) loaded: Load,
    /// How many workspaces were loaded.
    pub(super) loads: u64,
    /// The contexts of the workspace being saved as a layout, while the
    /// accounts name its rooms (D480).
    pub(super) keeping: Option<HashSet<u64>>,
    /// The accounts asked which rooms they still have, whose answer has
    /// not come.
    pub(super) asking: HashSet<usize>,
    /// The folds a restore read for each account here, by room ID, until
    /// the account answers which of them it still has (D118); a save
    /// writes them back as read until then.
    nav_folds: HashMap<usize, Vec<Id>>,
    /// The browsing a restore read, until its account answers.
    browse: Option<SavedBrowse>,
    /// The window's state and restored bounds a save writes (D121): what
    /// its profile's entry held when the window opened, then what the
    /// window was last seen with while it was shown.
    pub(super) geometry: Option<GeometryFile>,
    /// Whether the window keeps its geometry up to date: it opened
    /// `Shown`. An automation window keeps the default size and writes the
    /// saved geometry back as it was read (D121).
    pub(super) tracks_window: bool,
}

/// The navigator's browsing as a restore read it (D118).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SavedBrowse {
    /// The account it browsed.
    pub(super) account: usize,
    /// Whether it browsed the tab of direct messages (D176).
    pub(super) direct: bool,
    /// The space tab it browsed, by room ID; none for a pinned tab.
    pub(super) space: Option<Id>,
    /// What the navigator browsed when the restore was made: the browsing
    /// is restored only while it still browses that, so an answer never
    /// undoes what the user chose meanwhile.
    pub(super) from: (usize, Tab),
    /// The space, once the account has answered that it still has it, while
    /// the account's spaces have not come (D490).
    pub(super) found: Option<RoomKey>,
}

impl SessionUi {
    /// The profile `name` as the core knows it.
    pub(super) fn profile_ref(&mut self, name: &str) -> ProfileRef {
        if name == DEFAULT_PROFILE {
            return ProfileRef::new(0);
        }
        let at = self
            .profiles
            .iter()
            .position(|p| p == name)
            .unwrap_or_else(|| {
                self.profiles.push(name.to_owned());
                self.profiles.len() - 1
            });
        ProfileRef::new(u32::try_from(at + 1).unwrap_or(u32::MAX))
    }

    /// The ID of account `account`'s room, where it is known.
    pub(super) fn room_name(&self, account: usize, room: RoomKey) -> Option<&SavedId> {
        self.rooms.get(&(account, room))
    }

    /// The user ID of somebody account `account` sees, where it is known.
    pub(super) fn person_name(&self, account: usize, user: UserKey) -> Option<&SavedId> {
        self.people.get(&(account, user))
    }

    /// Notes the ID of a room, as the file named it.
    pub(super) fn room_is(&mut self, account: usize, room: RoomKey, id: SavedId) {
        self.rooms.insert((account, room), id);
    }

    /// Notes the user ID of somebody, as the file named them.
    pub(super) fn person_is(&mut self, account: usize, user: UserKey, id: SavedId) {
        self.people.insert((account, user), id);
    }

    /// Takes an actor's names for account `account`'s `rooms`, `threads`
    /// and `people`, in the order asked.
    pub(super) fn named(
        &mut self,
        account: usize,
        rooms: &[RoomKey],
        threads: &[ThreadKey],
        people: &[UserKey],
        names: Names,
    ) -> bool {
        let named = |names: &[Option<SavedId>]| names.iter().any(Option::is_some);
        let any = named(&names.rooms)
            || named(&names.people)
            || names.threads.iter().any(Option::is_some);
        for (room, name) in rooms.iter().zip(names.rooms) {
            if let Some(name) = name {
                self.rooms.insert((account, *room), name);
            }
        }
        for (thread, name) in threads.iter().zip(names.threads) {
            if let Some(name) = name {
                self.threads.insert((account, *thread), name);
            }
        }
        for (user, name) in people.iter().zip(names.people) {
            if let Some(name) = name {
                self.people.insert((account, *user), name);
            }
        }
        any
    }
}

/// What one account's actor is asked for a restore: the rooms, the threads
/// and the people its waiting panels name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FindAsk {
    pub(super) account: usize,
    pub(super) rooms: Vec<SavedId>,
    pub(super) threads: Vec<(SavedId, SavedId)>,
    pub(super) people: Vec<SavedId>,
}

impl FindAsk {
    /// Account `account` asked for nothing yet.
    const fn of(account: usize) -> Self {
        Self {
            account,
            rooms: Vec::new(),
            threads: Vec::new(),
            people: Vec::new(),
        }
    }
}

/// One account's names asked for a save.
pub(super) struct NameAsk {
    account: usize,
    rooms: Vec<RoomKey>,
    threads: Vec<ThreadKey>,
    people: Vec<UserKey>,
}

impl NameAsk {
    /// The account that is asked.
    pub(super) const fn account(&self) -> usize {
        self.account
    }
}

/// The answers to the questions sent, each as it comes; an actor gone
/// names nothing.
pub(super) async fn names_of(
    pending: Vec<(NameAsk, oneshot::Receiver<Names>)>,
) -> Vec<(NameAsk, Names)> {
    let mut answers = Vec::with_capacity(pending.len());
    for (ask, answer) in pending {
        answers.push((ask, answer.await.unwrap_or_default()));
    }
    answers
}

/// Account `account`'s entry in `asks`, made on first use.
fn name_ask(asks: &mut HashMap<usize, NameAsk>, account: usize) -> &mut NameAsk {
    asks.entry(account).or_insert_with(|| NameAsk {
        account,
        rooms: Vec::new(),
        threads: Vec::new(),
        people: Vec::new(),
    })
}

/// What a restore's report says, in counts, for the log and the tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Restored {
    pub(super) case: SessionCase,
    pub(super) rejected: usize,
    pub(super) unavailable: usize,
    pub(super) dropped_panels: usize,
    pub(super) dropped_links: usize,
    /// The room and thread panels waiting for their account's answer.
    pub(super) waiting: usize,
    /// The other panels kept as they were written.
    pub(super) kept: usize,
}

impl Restored {
    /// Whether the file loaded as it was written
    /// ([`session_plan::as_written`]): otherwise it is set aside before the
    /// first save.
    pub(super) fn as_written(self) -> bool {
        session_plan::as_written(self.case, self.dropped_panels, self.unavailable)
    }
}

/// What one account's answer did, in counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct FoundCounts {
    pub(super) revived: usize,
    pub(super) closed: usize,
    pub(super) waiting: usize,
}

fn case_name(case: SessionCase) -> &'static str {
    match case {
        SessionCase::AsWritten => "as_written",
        SessionCase::Merged => "merged",
        SessionCase::Plain => "plain",
        SessionCase::Fallback => "fallback",
        SessionCase::Start => "start",
    }
}

pub(super) fn manager(cx: &App) -> Option<Arc<Manager>> {
    cx.try_global::<AccountsGlobal>().map(|g| Arc::clone(&g.0))
}

/// Runs `f` on the workspace with its window, from a task.
pub(super) fn in_window<R>(
    this: &WeakEntity<Workspace>,
    window: gpui::WindowId,
    cx: &mut AsyncApp,
    f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<'_, Workspace>) -> R,
) -> Option<R> {
    let handle = cx.update(|app| app.windows().into_iter().find(|w| w.window_id() == window))?;
    handle
        .update(cx, |_, window, app| {
            this.update(app, |ws, cx| ws.keeping_focus(window, cx, f))
                .ok()
        })
        .ok()
        .flatten()
}

/// Names a workspace's panels for a save, from the names the actors gave.
struct Naming<'a> {
    ws: &'a Workspace,
    panels: usize,
    unnamed: usize,
}

impl Naming<'_> {
    fn account(&self, a: usize) -> Option<String> {
        self.ws.accounts.get(a).map(|m| m.acct.to_string())
    }

    fn with_room(&mut self, view: &str, a: usize, room: RoomKey) -> PanelFile {
        let room = self
            .ws
            .session
            .rooms
            .get(&(a, room))
            .map(|id| Id(id.as_str().to_owned()));
        if room.is_none() {
            self.unnamed += 1;
        }
        PanelFile {
            view: view.to_owned(),
            account: self.account(a),
            room,
            ..PanelFile::default()
        }
    }
}

impl Naming<'_> {
    /// What a save writes of a panel that shows `kind`, its unknown fields
    /// aside.
    fn file_of(&mut self, kind: PanelKind) -> PanelFile {
        let view = |name: &str| PanelFile {
            view: name.to_owned(),
            ..PanelFile::default()
        };
        match kind {
            // Written back as it was read, its unknown fields included;
            // the converter gives its role and marks.
            PanelKind::Kept(context) => {
                self.ws
                    .session
                    .kept
                    .get(&context)
                    .map_or_else(PanelFile::default, |k| PanelFile {
                        opened_by: None,
                        preview_of: None,
                        ..k.file.clone()
                    })
            }
            PanelKind::View(kind) => view(kind.name()),
            PanelKind::Settings(SettingsOf::Window) => view(ViewKind::Settings.name()),
            PanelKind::Settings(SettingsOf::Room(a, room)) => {
                self.with_room(ROOM_SETTINGS_VIEW, a, room)
            }
            PanelKind::Verification(a) => PanelFile {
                account: self.account(a),
                ..view(verification::VERIFICATION_VIEW)
            },
            PanelKind::Timeline(a, room) => self.with_room(TIMELINE_VIEW, a, room),
            PanelKind::Members(a, room) => self.with_room(members::MEMBERS_VIEW, a, room),
            PanelKind::Manage(a, room) => self.with_room(manage::MANAGE_VIEW, a, room),
            PanelKind::ThreadList(a, room) => self.with_room(threads::THREAD_LIST_VIEW, a, room),
            PanelKind::RoomInfo(a, room) => self.with_room(room_info::ROOM_INFO_VIEW, a, room),
            PanelKind::Search(a, Some(room)) => self.with_room(search::SEARCH_VIEW, a, room),
            PanelKind::Person(a, shown) => {
                let user = self
                    .ws
                    .session
                    .people
                    .get(&(a, shown.user))
                    .map(|id| Id(id.as_str().to_owned()));
                let file = self.with_room(person::PERSON_VIEW, a, shown.room);
                if user.is_none() && file.room.is_some() {
                    self.unnamed += 1;
                }
                PanelFile { user, ..file }
            }
            PanelKind::Search(a, None) => PanelFile {
                account: self.account(a),
                ..view(search::SEARCH_VIEW)
            },
            PanelKind::Thread(a, _, thread) => {
                let named = self
                    .ws
                    .session
                    .threads
                    .get(&(a, thread))
                    .map(|(room, root)| {
                        (Id(room.as_str().to_owned()), Id(root.as_str().to_owned()))
                    });
                if named.is_none() {
                    self.unnamed += 1;
                }
                let (room, thread) = named.unzip();
                PanelFile {
                    account: self.account(a),
                    room,
                    thread,
                    ..view(threads::THREAD_VIEW)
                }
            }
            PanelKind::SpaceBrowser(context) => match self.ws.browsed_space(context) {
                Some((a, Some(space))) => self.with_room(SPACE_BROWSER_VIEW, a, space),
                // Of a space the account is not in: it has no name to save.
                browsed => PanelFile {
                    account: browsed.and_then(|(a, _)| self.account(a)),
                    ..view(SPACE_BROWSER_VIEW)
                },
            },
            // An event panel and a source panel name what only this run
            // knows (a row): they are saved by their view and account, and a
            // restore leaves them out (D268).
            PanelKind::Event(a, ..) => PanelFile {
                account: self.account(a),
                ..view(focused::EVENT_VIEW)
            },
            PanelKind::Source(a, ..) => PanelFile {
                account: self.account(a),
                ..view(source::SOURCE_VIEW)
            },
            // So is a page for several rooms: which they are was a passing
            // choice, and what waited to be changed is not kept.
            PanelKind::Several(a, _) => PanelFile {
                account: self.account(a),
                ..view(super::several::SEVERAL_VIEW)
            },
        }
    }
}

impl Contexts for Naming<'_> {
    fn name(&mut self, facts: &PanelFacts) -> PanelFile {
        self.panels += 1;
        let kind = self.ws.context_kind(facts.context);
        let kept = matches!(kind, PanelKind::Kept(_));
        let mut file = self.file_of(kind);
        // A restored panel writes back the fields this build does not read,
        // as a placeholder does.
        if !kept && let Some(rest) = self.ws.session.extras.get(&facts.context.raw()) {
            file.rest = rest.clone();
        }
        file
    }

    fn facts(&mut self, _panel: &PanelFile, _used_as: Option<PanelRole>) -> Loaded {
        Loaded::Unavailable(unavailable_facts(PanelRole::Other, false))
    }
}

/// Gives the panels of a saved layout their facts in this workspace,
/// interning each context, as [`session_plan::classify`] says.
struct Loading<'a> {
    ws: &'a mut Workspace,
    /// Whether a panel with the window's settings was made, and then
    /// whether it was an account's when it was saved.
    settings: Option<bool>,
    /// How many panels it was asked about, which is the number the core
    /// gives the next, and the pinned ones among them.
    asked: u64,
    pins: Vec<SavedPin>,
}

impl Contexts for Loading<'_> {
    fn name(&mut self, _facts: &PanelFacts) -> PanelFile {
        PanelFile::default()
    }

    fn facts(&mut self, panel: &PanelFile, used_as: Option<PanelRole>) -> Loaded {
        let number = self.asked;
        self.asked += 1;
        let account = match &panel.account {
            None => AccountIs::NoneNamed,
            Some(acct) => self
                .ws
                .account_named(acct)
                .map_or(AccountIs::Gone, AccountIs::Here),
        };
        let plan = session_plan::classify(&PanelIn {
            view: &panel.view,
            account,
            room: panel.room.is_some(),
            thread: panel.thread.is_some(),
            user: panel.user.is_some(),
            written: panel.role.map(RoleFile::role),
            used_as,
        });
        // Accounts' settings, saved before there was one editor for the
        // window (D660), come back as that one.
        let settings = plan == Plan::View(ViewKind::Settings);
        let account = panel.account.is_some();
        if settings && self.settings.is_some_and(|first| first || account) {
            return Loaded::Unavailable(unavailable_facts(PanelRole::Other, false));
        }
        if settings {
            self.settings = Some(account);
        }
        let loaded = self.ws.load_plan(plan, panel);
        // A panel made as it is keeps the fields this build does not read
        // for its save; a placeholder keeps them in its entry.
        if let Loaded::Shown(facts) = &loaded {
            let context = facts.context.raw();
            if !panel.rest.0.is_empty() && !self.ws.session.kept.contains_key(&context) {
                self.ws
                    .session
                    .extras
                    .entry(context)
                    .or_insert_with(|| panel.rest.clone());
            }
            if panel.pinned {
                self.pins.push((number, context));
            }
        }
        loaded
    }
}

/// The list each timeline panel has at its side, by the panel's path in the
/// file form.
pub(super) type SidebarLists = HashMap<PanelPath, Option<SidebarList>>;

impl Workspace {
    /// Every change to the layout comes through here: the revision moves,
    /// and, once the saved layout was restored, a save is due
    /// [`DEBOUNCE`] after the last change.
    pub(super) fn layout_changed(&mut self, cx: &mut Context<'_, Self>) {
        self.settle_pins();
        self.revision += 1;
        self.save_soon(cx);
    }

    /// What is open in the window changed, not its layout (D118): the user
    /// folded or unfolded a space, browsed another account or space, or
    /// showed or hid the list at a timeline's side. A save is due as after an
    /// edit, so the spaces it names are named before it; the layout's
    /// revision stays.
    pub(super) fn open_state_changed(&mut self, cx: &mut Context<'_, Self>) {
        self.save_soon(cx);
    }

    /// Once the saved layout was restored, a save is due [`DEBOUNCE`] after
    /// the last change.
    fn save_soon(&mut self, cx: &mut Context<'_, Self>) {
        if self.session.saving != Saving::On {
            return;
        }
        let window = self.window;
        // The task this replaces is dropped, and with it its timer. The
        // window's geometry is read when the timer ends, once a move or a
        // minimize has settled (D121).
        self.session.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let _seen = in_window(&this, window, cx, |this, window, cx| {
                this.see_window(window, cx);
            });
            let _saved = this.update(cx, Self::save_layout);
        }));
    }

    /// The window moved, was resized, or changed state (D121): a save is
    /// due, which reads the window's geometry when it is made.
    pub(super) fn window_bounds_changed(&mut self, cx: &mut Context<'_, Self>) {
        // The window's place is the shown workspace's (D240).
        if self.shown {
            self.save_soon(cx);
        }
    }

    /// The window opened, `tracks` whether it keeps its geometry (it was
    /// `Shown`), with `saved` the geometry its profile's entry held: what a
    /// save writes until the window is seen (D121).
    pub(crate) fn window_opened(&mut self, saved: Option<GeometryFile>, tracks: bool) {
        self.session.geometry = saved;
        self.session.tracks_window = tracks;
    }

    /// Reads the window's geometry for the next save (D121): kept only
    /// while the window tracks it and is shown, so that a minimized window
    /// saves the state it had before ([`session_plan::window_seen`]).
    pub(crate) fn see_window(&mut self, window: &Window, cx: &App) {
        if !self.shown {
            return;
        }
        let (seen, visible) = window_geometry::read(window, cx);
        self.window_seen(seen, visible);
    }

    /// Takes the window's geometry as it was read, `visible` whether the
    /// window was shown then.
    pub(super) fn window_seen(&mut self, seen: GeometryFile, visible: bool) {
        self.session.geometry = session_plan::window_seen(
            self.session.tracks_window,
            visible,
            seen,
            self.session.geometry.take(),
        );
    }

    /// Reads the window's geometry from outside its window, as the save
    /// at quit must; nothing when the window is gone.
    pub(super) fn see_window_from_app(&mut self, cx: &mut Context<'_, Self>) {
        if !self.shown {
            return;
        }
        let window = self.window;
        let Some(handle) = cx.windows().into_iter().find(|w| w.window_id() == window) else {
            return;
        };
        if let Ok((seen, visible)) =
            handle.update(cx, |_, window, cx| window_geometry::read(window, cx))
        {
            self.window_seen(seen, visible);
        }
    }

    /// Carries out `plan` for the saved panel `file`: its facts, its
    /// context interned.
    fn load_plan(&mut self, plan: Plan, file: &PanelFile) -> Loaded {
        let fallback = session_plan::view_role(&file.view).unwrap_or((PanelRole::Other, false));
        let not_rebuilt = |ws: &mut Self, account| {
            Loaded::Shown(ws.keep(file, account, Held::NotRebuilt, None, fallback))
        };
        match plan {
            Plan::Drop { role, per_room } => Loaded::Unavailable(unavailable_facts(role, per_room)),
            // A new-tab panel comes back with a context of its own, as
            // `workspace::NewTab` makes one (D112).
            Plan::View(ViewKind::NewTab) => Loaded::Shown(self.new_tab_facts()),
            Plan::View(kind) => Loaded::Shown(kind.facts()),
            Plan::Verification(a) => match self.verification_facts(a) {
                Some(facts) => Loaded::Shown(facts),
                None => not_rebuilt(self, Some(a)),
            },
            Plan::Search(a) => match self.search_facts(a, None) {
                Some(facts) => Loaded::Shown(facts),
                None => not_rebuilt(self, Some(a)),
            },
            Plan::Wait { view, account } => Loaded::Shown(self.keep(
                file,
                Some(account),
                Held::Waiting,
                Some(view),
                (view.role(), true),
            )),
            Plan::Keep {
                why,
                account,
                role,
                per_room,
            } => Loaded::Shown(self.keep(file, account, why, None, (role, per_room))),
        }
    }

    /// Interns a saved panel kept as it was written, and gives its facts:
    /// the role of its view, and its account, if that account is here, so
    /// that its marks and links hold and the account's removal or move
    /// closes it as it closes the account's other panels.
    fn keep(
        &mut self,
        file: &PanelFile,
        account: Option<usize>,
        why: Held,
        room: Option<RoomView>,
        (role, per_room): (PanelRole, bool),
    ) -> PanelFacts {
        // Equal contexts get equal keys: a placeholder of the room, view and
        // account another placeholder waits for takes that one's key, as
        // the panels of a room split in two share theirs.
        let same = |k: &Kept| {
            k.why == Held::Waiting
                && k.room.is_some()
                && k.room == room
                && k.account == account
                && k.file.view == file.view
                && k.file.room == file.room
                && k.file.thread == file.thread
                && k.file.user == file.user
                && k.file.sidebar() == file.sidebar()
        };
        let shared = if why == Held::Waiting && room.is_some() {
            self.session
                .kept
                .iter()
                .filter(|(_, k)| same(k))
                .map(|(key, _)| *key)
                .min()
        } else {
            None
        };
        let key = shared.unwrap_or_else(|| {
            let key = self.next_context;
            self.next_context += 1;
            self.session.kept.insert(
                key,
                Kept {
                    file: PanelFile {
                        opened_by: None,
                        preview_of: None,
                        ..file.clone()
                    },
                    account,
                    why,
                    room,
                    found: None,
                    found_user: None,
                },
            );
            key
        });
        let accounts = account
            .and_then(|a| u32::try_from(a + 1).ok())
            .map_or(PanelAccounts::NoAccount, |raw| {
                PanelAccounts::One(AcctRef::new(raw))
            });
        PanelFacts {
            context: ContextKey::new(key),
            role,
            accounts,
            per_room,
        }
    }

    /// What the kept panel of context `context` says.
    pub(super) fn kept_lines(&self, context: u64) -> &'static [&'static str] {
        self.session
            .kept
            .get(&context)
            .map_or(Held::UnknownView, |k| k.why)
            .lines()
    }

    /// The account the kept panel of context `context` names, if it is
    /// here.
    pub(super) fn kept_account(&self, context: u64) -> Option<usize> {
        self.session.kept.get(&context).and_then(|k| k.account)
    }

    /// The description `file` makes in this workspace, with the panels it
    /// cannot show listed for the core to drop; the panels it keeps as
    /// written are interned.
    pub(super) fn load_desc(
        &mut self,
        file: &WindowFile,
    ) -> (LayoutDesc, Vec<PanelRef>, Vec<SavedPin>) {
        let mut loading = Loading {
            ws: self,
            settings: None,
            asked: 0,
            pins: Vec::new(),
        };
        let (desc, unavailable) = session_file::to_desc(file, &mut loading);
        (desc, unavailable, loading.pins)
    }

    /// What a save writes of the panel of `facts`.
    #[cfg(test)]
    pub(super) fn name_panel(&self, facts: &PanelFacts) -> PanelFile {
        let mut naming = Naming {
            ws: self,
            panels: 0,
            unnamed: 0,
        };
        naming.name(facts)
    }

    /// The index of the account whose `acct-id` is `acct`, if it is here.
    fn account_named(&self, acct: &str) -> Option<usize> {
        self.accounts
            .iter()
            .position(|m| !m.removed && m.acct.to_string() == acct)
    }

    /// The rooms, threads and people shown whose names no actor has given yet, by
    /// account.
    fn unnamed(&self) -> Vec<NameAsk> {
        let mut asks: HashMap<usize, NameAsk> = HashMap::new();
        for panel in self.layout.panels() {
            if let PanelKind::Person(a, shown) = self.panel_kind(panel) {
                if !self.session.people.contains_key(&(a, shown.user)) {
                    let people = &mut name_ask(&mut asks, a).people;
                    if !people.contains(&shown.user) {
                        people.push(shown.user);
                    }
                }
                if !self.session.rooms.contains_key(&(a, shown.room)) {
                    let rooms = &mut name_ask(&mut asks, a).rooms;
                    if !rooms.contains(&shown.room) {
                        rooms.push(shown.room);
                    }
                }
            }
            match self.panel_kind(panel) {
                PanelKind::Timeline(a, room)
                | PanelKind::Members(a, room)
                | PanelKind::Manage(a, room)
                | PanelKind::Search(a, Some(room))
                | PanelKind::RoomInfo(a, room)
                | PanelKind::ThreadList(a, room)
                | PanelKind::Settings(SettingsOf::Room(a, room))
                    if !self.session.rooms.contains_key(&(a, room)) =>
                {
                    let rooms = &mut name_ask(&mut asks, a).rooms;
                    if !rooms.contains(&room) {
                        rooms.push(room);
                    }
                }
                PanelKind::Thread(a, _, thread)
                    if !self.session.threads.contains_key(&(a, thread)) =>
                {
                    let threads = &mut name_ask(&mut asks, a).threads;
                    if !threads.contains(&thread) {
                        threads.push(thread);
                    }
                }
                PanelKind::SpaceBrowser(context) => {
                    if let Some((a, Some(space))) = self.browsed_space(context)
                        && !self.session.rooms.contains_key(&(a, space))
                    {
                        let rooms = &mut name_ask(&mut asks, a).rooms;
                        if !rooms.contains(&space) {
                            rooms.push(space);
                        }
                    }
                }
                _ => {}
            }
        }
        // The navigator's folds and browsed space, of each account it saves.
        for a in self.nav_accounts() {
            let mut spaces: Vec<RoomKey> = self
                .navigator
                .folds(a)
                .iter()
                .map(|s| RoomKey(*s))
                .collect();
            if self.nav.account == a
                && let Tab::Space(space) = self.nav.tab
            {
                spaces.push(space);
            }
            for space in spaces {
                if self.session.rooms.contains_key(&(a, space)) {
                    continue;
                }
                let rooms = &mut name_ask(&mut asks, a).rooms;
                if !rooms.contains(&space) {
                    rooms.push(space);
                }
            }
        }
        for own in self.unnamed_in_tasks() {
            let ask = name_ask(&mut asks, own.account);
            for room in own.rooms {
                if !ask.rooms.contains(&room) {
                    ask.rooms.push(room);
                }
            }
            for user in own.people {
                if !ask.people.contains(&user) {
                    ask.people.push(user);
                }
            }
        }
        let mut asks: Vec<NameAsk> = asks.into_values().collect();
        asks.sort_by_key(|a| a.account);
        asks
    }

    /// The rooms and the people of the commands that are kept (D682) which no
    /// save has named yet, by account.
    pub(super) fn unnamed_in_tasks(&self) -> Vec<NameAsk> {
        let mut asks: HashMap<usize, NameAsk> = HashMap::new();
        for (a, mut in_rooms, mut whom) in self.tasks.keys() {
            in_rooms.retain(|room| self.session.room_name(a, *room).is_none());
            whom.retain(|user| self.session.person_name(a, *user).is_none());
            if in_rooms.is_empty() && whom.is_empty() {
                continue;
            }
            let ask = name_ask(&mut asks, a);
            // Two commands can be about the same ones.
            in_rooms.retain(|room| !ask.rooms.contains(room));
            whom.retain(|user| !ask.people.contains(user));
            ask.rooms.extend(in_rooms);
            ask.people.extend(whom);
        }
        asks.into_values().collect()
    }

    /// The rooms each account is asked to name for a save, by account.
    #[cfg(test)]
    pub(super) fn name_asks(&self) -> Vec<(usize, Vec<RoomKey>)> {
        self.unnamed()
            .into_iter()
            .map(|ask| (ask.account, ask.rooms))
            .collect()
    }

    /// The accounts whose navigator a save keeps: those here, at home in
    /// the window's profile (D118).
    pub(super) fn nav_accounts(&self) -> Vec<usize> {
        let profile = self.session.profile.as_deref();
        self.accounts
            .iter()
            .enumerate()
            .filter(|(_, m)| !m.removed && session_file::names_profile(Some(&m.profile), profile))
            .map(|(a, _)| a)
            .collect()
    }

    /// The name a save gives space `space` of account `a`, if an actor
    /// gave one.
    fn space_id(&self, a: usize, space: RoomKey) -> Option<Id> {
        self.session
            .rooms
            .get(&(a, space))
            .map(|id| Id(id.as_str().to_owned()))
    }

    /// What a save writes of each account's navigator (D118): its folds,
    /// those a restore read and no answer settled yet included, and for the
    /// account it browses, the space it browses. A restored browsing still
    /// waiting for its account is written as read. An account with nothing
    /// to say has no entry.
    fn nav_files(&self) -> Vec<NavFile> {
        let pending = self
            .session
            .browse
            .as_ref()
            .filter(|b| b.from == (self.nav.account, self.nav.tab));
        let mut files = Vec::new();
        for a in self.nav_accounts() {
            let Some(model) = self.accounts.get(a) else {
                continue;
            };
            let mut folded: Vec<Id> = self
                .navigator
                .folds(a)
                .iter()
                .filter_map(|s| self.space_id(a, RoomKey(*s)))
                .collect();
            for id in self.session.nav_folds.get(&a).into_iter().flatten() {
                if !folded.contains(id) {
                    folded.push(id.clone());
                }
            }
            let (browsed, direct, space) = match pending {
                Some(b) => (
                    b.account == a,
                    b.direct && b.account == a,
                    b.space.clone().filter(|_| b.account == a),
                ),
                None => (
                    self.nav.account == a,
                    self.nav.account == a && self.nav.tab == Tab::Direct,
                    match self.nav.tab {
                        Tab::Space(space) if self.nav.account == a => self.space_id(a, space),
                        _ => None,
                    },
                ),
            };
            if folded.is_empty() && !browsed {
                continue;
            }
            files.push(NavFile {
                account: model.acct.to_string(),
                folded,
                browsed,
                direct,
                space,
            });
        }
        files
    }

    /// Each panel of the workspace by its path in the file form. A save's
    /// description is the workspace up to a renumbering of its nodes and
    /// panels (LT-54), with the same trees, children and tabs in the same
    /// order, so a path names the same panel in both.
    fn panel_paths(&self) -> HashMap<PanelPath, PanelId> {
        let mut paths = HashMap::new();
        for (region, name) in [
            (Region::Centre, RegionName::Centre),
            (Region::Left, RegionName::Left),
            (Region::Right, RegionName::Right),
            (Region::Bottom, RegionName::Bottom),
        ] {
            let Some(root) = self.layout.root(region) else {
                continue;
            };
            let mut stack = vec![(root, Vec::new())];
            while let Some((node, path)) = stack.pop() {
                match self.layout.node(node) {
                    Some(NodeView::Split { children, .. }) => {
                        for (i, child) in children.into_iter().enumerate() {
                            let mut under = path.clone();
                            under.push(i);
                            stack.push((child, under));
                        }
                    }
                    Some(NodeView::TabGroup { panels, .. }) => {
                        for (tab, panel) in panels.into_iter().enumerate() {
                            paths.insert(PanelPath(name, path.clone(), tab), panel);
                        }
                    }
                    None => {}
                }
            }
        }
        paths
    }

    /// The list each timeline panel has at its side (D118, D610), by its
    /// path in the file form.
    pub(super) fn sidebar_lists(&self) -> SidebarLists {
        let paths = self.panel_paths().into_iter();
        paths
            .filter(|(_, id)| matches!(self.panel_kind(*id), PanelKind::Timeline(..)))
            .map(|(path, id)| (path, self.sidebar_to_save(id.raw())))
            .collect()
    }

    /// Notes in the timeline panels of `w` the list each has at its side, as
    /// `shown` has them. A placeholder keeps what its file entry said.
    pub(super) fn mark_sidebars(w: &mut WindowFile, shown: &SidebarLists) {
        Self::each_panel(w, |path, panel| {
            if let Some(shown) = shown.get(path) {
                panel.set_sidebar(*shown);
            }
        });
    }

    /// The pinned tabs (D963), by their paths in the file form.
    pub(super) fn pinned_paths(&self) -> HashSet<PanelPath> {
        let paths = self.panel_paths().into_iter();
        paths
            .filter(|(_, id)| self.is_pinned(*id))
            .map(|(path, _)| path)
            .collect()
    }

    /// Notes in the panels of `w` which of them are the tabs `pinned`.
    pub(super) fn mark_pinned(w: &mut WindowFile, pinned: &HashSet<PanelPath>) {
        Self::each_panel(w, |path, panel| panel.pinned = pinned.contains(path));
    }

    /// Calls `each` with every panel of `w` and its path.
    fn each_panel(w: &mut WindowFile, mut each: impl FnMut(&PanelPath, &mut PanelFile)) {
        for (name, region) in [
            (RegionName::Centre, &mut w.regions.centre),
            (RegionName::Left, &mut w.regions.left),
            (RegionName::Right, &mut w.regions.right),
            (RegionName::Bottom, &mut w.regions.bottom),
        ] {
            let Some(root) = region.root.as_mut() else {
                continue;
            };
            let mut stack: Vec<(&mut NodeFile, Vec<usize>)> = vec![(root, Vec::new())];
            while let Some((node, path)) = stack.pop() {
                match node {
                    NodeFile::Split(split) => {
                        for (i, child) in split.children.iter_mut().enumerate() {
                            let mut under = path.clone();
                            under.push(i);
                            stack.push((&mut child.node, under));
                        }
                    }
                    NodeFile::Tabs(tabs) => {
                        for (tab, panel) in tabs.panels.iter_mut().enumerate() {
                            each(&PanelPath(name, path.clone(), tab), panel);
                        }
                    }
                }
            }
        }
    }

    /// The file a save writes now, its first window this one, with how
    /// many panels it holds and how many of them could not be named; none,
    /// logged, when the core refuses to describe the workspace.
    pub(super) fn session_file(&self) -> Option<(WindowsFile, usize, usize)> {
        let (mut window, panels, unnamed) = self.window_file(&self.layout)?;
        Self::mark_sidebars(&mut window, &self.sidebar_lists());
        Self::mark_pinned(&mut window, &self.pinned_paths());
        window.navigator = self.nav_files();
        window.tasks = self.kept_tasks();
        window.window.clone_from(&self.session.geometry);
        window.layouts.clone_from(&self.session.layouts);
        window.dismissed = Dismissals::of(&self.privacy.dismissed);
        window.link_browser.clone_from(&self.links.last);
        window.homes = Homes::of(&self.privacy.homes.0);
        window.own_words.clone_from(&self.spelling.own);
        let file = WindowsFile {
            version: session_file::VERSION,
            windows: vec![window],
        };
        Some((file, panels, unnamed))
    }

    /// The file form of `layout`, a workspace of this window's panels, with
    /// how many panels it holds and how many of them could not be named;
    /// none, logged, when the core refuses to describe it.
    pub(super) fn window_file(&self, layout: &Layout) -> Option<(WindowFile, usize, usize)> {
        let Ok(desc) = layout.describe() else {
            tracing::warn!(name: log_events::LAYOUT_SAVE_SKIPPED, reason = "describe");
            return None;
        };
        self.file_of(&desc)
    }

    /// The file form of `desc`, a description of a workspace of this window's
    /// panels, as [`Self::window_file`] gives it.
    pub(super) fn file_of(&self, desc: &LayoutDesc) -> Option<(WindowFile, usize, usize)> {
        let mut naming = Naming {
            ws: self,
            panels: 0,
            unnamed: 0,
        };
        let Ok(window) = session_file::to_file(desc, self.session.profile.clone(), &mut naming)
        else {
            tracing::warn!(name: log_events::LAYOUT_SAVE_SKIPPED, reason = "shape");
            return None;
        };
        Some((window, naming.panels, naming.unnamed))
    }

    /// The plaintext a save writes now: this window's entry, in its
    /// profile's place, with the other profiles' entries as they were read
    /// or last saved (D118).
    pub(super) fn session_bytes(&self) -> Option<Vec<u8>> {
        let (file, panels, unnamed) = self.session_file()?;
        tracing::debug!(name: log_events::LAYOUT_SAVE_PREPARED, panels, unnamed);
        let window = file.windows.first()?;
        let mut windows = self.session.windows.borrow_mut();
        windows.put(window).ok()?;
        windows.bytes().ok()
    }

    /// Saves the layout: asks the actors for the names it lacks, then
    /// writes.
    pub(super) fn save_layout(&mut self, cx: &mut Context<'_, Self>) {
        self.session.timer = None;
        if self.session.saving != Saving::On || manager(cx).is_none() {
            return;
        }
        let pending = self.ask_names();
        if pending.is_empty() {
            return self.write_layout(cx);
        }
        cx.spawn(async move |this, cx| {
            let answers = names_of(pending).await;
            let _written = this.update(cx, |this, cx| {
                this.take_names(answers);
                this.write_layout(cx);
            });
        })
        .detach();
    }

    /// Asks each actor for the names a save lacks, and answers the
    /// questions sent.
    pub(super) fn ask_names(&self) -> Vec<(NameAsk, oneshot::Receiver<Names>)> {
        self.send_asks(self.unnamed())
    }

    /// Sends `asks` to their actors, and answers those that were taken.
    pub(super) fn send_asks(&self, asks: Vec<NameAsk>) -> Vec<(NameAsk, oneshot::Receiver<Names>)> {
        let mut pending = Vec::with_capacity(asks.len());
        for ask in asks {
            let Some(model) = self.accounts.get(ask.account) else {
                continue;
            };
            let (done, answer) = oneshot::channel();
            let command = Command::Saved(SavedCommand::Name {
                rooms: ask.rooms.clone(),
                threads: ask.threads.clone(),
                people: ask.people.clone(),
                done,
            });
            if model.handle.command(command).is_ok() {
                pending.push((ask, answer));
            }
        }
        pending
    }

    /// Takes the names the actors gave. Whether there was one.
    pub(super) fn take_names(&mut self, answers: Vec<(NameAsk, Names)>) -> bool {
        let mut any = false;
        for (ask, names) in answers {
            any |= self
                .session
                .named(ask.account, &ask.rooms, &ask.threads, &ask.people, names);
        }
        any
    }

    /// Writes the layout as it is now, with the names at hand.
    fn write_layout(&mut self, cx: &mut Context<'_, Self>) {
        drop(self.save_now(cx));
    }

    /// Hands the layout as it is now, with the names at hand, to the
    /// manager's writer, after every write asked before it: at an edit's
    /// save, when the window closes, and at quit. Answers whether it is
    /// written, or none when nothing was asked.
    pub(crate) fn save_now(&mut self, cx: &App) -> Option<oneshot::Receiver<bool>> {
        self.session.timer = None;
        if self.session.saving != Saving::On {
            return None;
        }
        // The stage's other workspaces read it from memory, written or not.
        let bytes = self.session_bytes()?;
        let manager = manager(cx)?;
        Some(manager.save_window_layouts(bytes))
    }

    /// The save when the window closes: the layout, and the drafts, which
    /// the accounts write. The workspace is gone before kyubi quits, so the
    /// app waits for the drafts itself.
    pub(crate) fn save_at_close(&mut self, cx: &mut Context<'_, Self>) {
        self.cut_tasks(cx);
        drop(self.save_now(cx));
        let mut drafts = Some(self.save_drafts_now(cx));
        App::on_app_quit(cx, move |_| super::drafts::all_written(drafts.take())).detach();
    }

    /// The save at quit: the layout as it is, with the names at hand and
    /// the window's geometry read once more, written before the app ends
    /// if GPUI waits long enough.
    pub(super) fn save_at_quit(
        &mut self,
        cx: &mut Context<'_, Self>,
    ) -> impl Future<Output = ()> + use<> {
        self.see_window_from_app(cx);
        self.media.abandon();
        self.cut_tasks(cx);
        let written = self.save_now(cx);
        let drafts = self.save_drafts_now(cx);
        async move {
            if let Some(written) = written {
                let _done = written.await;
            }
            super::drafts::all_written(Some(drafts)).await;
        }
    }

    /// Takes what reading the file gave, in the turn the registry was
    /// listed: `None` when it was not. Restores the window, has saving
    /// start or stay off, and asks each account with a waiting panel which
    /// of its rooms it still has. Answers the restore, if one was made.
    pub(super) fn layout_read(
        &mut self,
        read: Option<WindowsRead>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Restored> {
        let mut restored = None;
        let event = match read {
            None | Some(WindowsRead::NoRegistry) => SavingEvent::NotListed,
            Some(WindowsRead::None) => SavingEvent::Nothing,
            Some(WindowsRead::SetAside) => SavingEvent::SetAsideAtRead,
            Some(WindowsRead::Failed) => SavingEvent::ReadFailed,
            Some(WindowsRead::Read(bytes)) => {
                // The stage read the file for all of its workspaces, and may
                // hold newer entries of the others' by now.
                if self.stage.is_none() {
                    *self.session.windows.borrow_mut() = Windows::parse(&bytes);
                }
                let own = self.session.profile.as_deref();
                let layouts = self.session.windows.borrow().layouts(own);
                self.session.layouts = layouts;
                self.privacy.dismissed = self.session.windows.borrow().dismissed(own);
                self.links.last = self.session.windows.borrow().link_browser(own);
                self.privacy.homes.0 = self.session.windows.borrow().homes(own);
                let words = self.session.windows.borrow().own_words(own);
                self.spelling.own_words_read(words);
                // An account can have left while no window of the profile was
                // open (D480).
                let here = self.nav_accounts().into_iter();
                let here: HashSet<String> = here.filter_map(|a| self.acct_name(a)).collect();
                let gone = |text: &str| AcctId::parse(text).is_ok() && !here.contains(text);
                self.drop_from_layouts(&gone);
                let here: HashSet<u64> = here.iter().map(|acct| account_number(acct)).collect();
                self.privacy.drop_dismissals(&|id| !here.contains(&id));
                self.privacy_changed(cx);
                let own = self.session.profile.as_deref();
                let tasks = self.session.windows.borrow().tasks(own);
                self.tasks_read(tasks, cx);
                match session_file::parse_profile(&bytes, self.session.profile.as_deref()) {
                    // The other profiles' entries are written back around
                    // the entry the save makes (D118).
                    Err(_unparsed) => SavingEvent::Unparsed,
                    // No entry of this profile: it starts from the default
                    // layout, and its first save adds its entry.
                    Ok((None, _others)) => SavingEvent::Nothing,
                    Ok((Some(file), others)) => {
                        // A later entry of the profile is not written back,
                        // so the file is set aside first, with it.
                        let duplicates = others.duplicates();
                        let done = self.restore_window(&file, window, cx);
                        restored = Some(done);
                        SavingEvent::Restored {
                            as_written: done.as_written() && duplicates == 0,
                        }
                    }
                }
            }
        };
        self.saving_event(event, cx);
        if restored.is_some() || self.tasks.waits_for_rooms() {
            self.ask_finds(None, cx);
        }
        restored
    }

    /// Steps saving by `event` and carries out what it asks.
    pub(super) fn saving_event(&mut self, event: SavingEvent, cx: &mut Context<'_, Self>) {
        let before = self.session.saving;
        let (state, action) = session_plan::saving_step(before, event);
        self.session.saving = state;
        if state == Saving::Off && before != Saving::Off {
            let reason = match event {
                SavingEvent::NotListed => "not_listed",
                SavingEvent::SetAsideFailed => "set_aside_failed",
                _ => "not_read",
            };
            tracing::warn!(name: log_events::LAYOUT_SAVE_SKIPPED, reason);
        }
        if let Some(SavingAction::SetAsideThenSave(reason)) = action {
            self.set_aside_then_save(reason, cx);
        }
    }

    /// Has the file set aside, then saves. Both go to the manager's one
    /// writer in this turn, the set-aside first, so no save, the one at
    /// quit included, can land before it; should it fail, the writer
    /// refuses every save after it and saving stops.
    fn set_aside_then_save(&mut self, reason: &'static str, cx: &mut Context<'_, Self>) {
        let Some(manager) = manager(cx) else {
            return self.saving_event(SavingEvent::SetAsideFailed, cx);
        };
        let moved = manager.set_window_layouts_aside(reason);
        self.save_layout(cx);
        cx.spawn(async move |this, cx| {
            if !moved.await.unwrap_or(false) {
                let _stopped = this.update(cx, |this, cx| {
                    this.saving_event(SavingEvent::SetAsideFailed, cx);
                });
            }
        })
        .detach();
    }

    /// Every account that is not removed, with the profile it is at home in,
    /// for an edit that opens a panel in the window's profile (LT-44).
    pub(super) fn account_homes(&mut self) -> Vec<AccountHome> {
        let mut homes = Vec::new();
        for at in 0..self.accounts.len() {
            let Some(model) = self.accounts.get(at).filter(|m| !m.removed) else {
                continue;
            };
            let Ok(raw) = u32::try_from(at + 1) else {
                continue;
            };
            let name = model.profile.clone();
            homes.push(AccountHome {
                account: AcctRef::new(raw),
                profile: self.session.profile_ref(&name),
            });
        }
        homes
    }

    /// Loads `file` through the core's checked loader, which never
    /// refuses, and swaps it in. Every room and thread panel is a
    /// placeholder that waits for its account.
    pub(super) fn restore_window(
        &mut self,
        file: &WindowFile,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Restored {
        let own = self.session.profile.clone();
        let profile = self
            .session
            .profile_ref(own.as_deref().unwrap_or(DEFAULT_PROFILE));
        let homes = self.account_homes();
        let (desc, unavailable, pins) = self.load_desc(file);
        let fallback = Preset::Classic.desc();
        let (layout, report) = Layout::restore_session_within(
            &desc,
            &fallback,
            ViewKind::Start.key(),
            profile,
            &homes,
            &unavailable,
        );
        let none = TimelineState::default();
        self.session.loaded = self.newly_loaded(&layout, &pins);
        drop(self.replace_layout(layout, none, window, cx));
        self.read_navigator(file);
        self.forget_kept();
        let waiting = self
            .session
            .kept
            .values()
            .filter(|k| k.why == Held::Waiting)
            .count();
        let restored = Restored {
            case: report.case,
            rejected: report.rejected.len(),
            unavailable: unavailable.len(),
            dropped_panels: report.dropped.panels,
            dropped_links: report.dropped_links.len(),
            waiting,
            kept: self.session.kept.len() - waiting,
        };
        tracing::info!(
            name: log_events::LAYOUT_RESTORED,
            case = case_name(restored.case),
            rejected = restored.rejected,
            dropped_panels = restored.dropped_panels,
            dropped_links = restored.dropped_links,
            waiting = restored.waiting,
            kept = restored.kept
        );
        restored
    }

    /// The window's profile as the core knows it, and each account's home.
    pub(super) fn homes(&mut self) -> (ProfileRef, Vec<AccountHome>) {
        let own = self.session.profile.clone();
        let profile = self
            .session
            .profile_ref(own.as_deref().unwrap_or(DEFAULT_PROFILE));
        (profile, self.account_homes())
    }

    /// The contexts of `layout`'s panels.
    pub(super) fn contexts(layout: &Layout) -> impl Iterator<Item = u64> + '_ {
        let panels = layout.panels().into_iter();
        panels.filter_map(|p| layout.facts(p).map(|f| f.context.raw()))
    }

    /// Forgets the kept entries of panels that are in no layout: those a load
    /// did not keep (a region the fallback replaced, a panel dropped), and
    /// those of a workspace that is gone. A panel that closed since its
    /// workspace was loaded can come back (undo, reopen), so its entry stays
    /// as long as the workspace does.
    pub(super) fn forget_kept(&mut self) {
        let session = &self.session;
        let previous = session.previous.as_ref();
        let mut live: HashSet<u64> = Self::contexts(&self.layout)
            .chain(previous.into_iter().flat_map(|p| Self::contexts(&p.layout)))
            .collect();
        live.extend(&session.loaded.contexts);
        live.extend(previous.into_iter().flat_map(|p| &p.loaded.contexts));
        live.extend(session.keeping.iter().flatten());
        self.session
            .kept
            .retain(|context, _| live.contains(context));
    }

    /// Forgets the kept entries of the account at `index`, which left, but
    /// for those of panels still open.
    pub(super) fn forget_kept_account(&mut self, index: usize) {
        let live: HashSet<u64> = Self::contexts(&self.layout).collect();
        self.session
            .kept
            .retain(|context, kept| kept.account != Some(index) || live.contains(context));
    }

    /// The `acct-id` of the account at `a`.
    pub(super) fn acct_name(&self, a: usize) -> Option<String> {
        self.accounts.get(a).map(|m| m.acct.to_string())
    }

    /// What each account is asked about the rooms and threads its waiting
    /// panels show.
    pub(super) fn find_asks(&self) -> Vec<FindAsk> {
        let mut asks: Vec<FindAsk> = Vec::new();
        // Not those of the previous layout, which are asked about when it
        // comes back.
        let away: HashSet<u64> = match &self.session.previous {
            Some(previous) => {
                let shown: HashSet<u64> = Self::contexts(&self.layout).collect();
                Self::contexts(&previous.layout)
                    .filter(|c| !shown.contains(c))
                    .collect()
            }
            None => HashSet::new(),
        };
        let kept = self.session.kept.iter();
        let mut kept: Vec<(&u64, &Kept)> = kept.filter(|(c, _)| !away.contains(c)).collect();
        kept.sort_by_key(|(context, _)| **context);
        for (_, k) in kept {
            let (Held::Waiting, Some(view), Some(account), Some(room)) =
                (k.why, k.room, k.account, k.file.room.as_ref())
            else {
                continue;
            };
            let at = asks
                .iter()
                .position(|a| a.account == account)
                .unwrap_or_else(|| {
                    asks.push(FindAsk::of(account));
                    asks.len() - 1
                });
            let Some(ask) = asks.get_mut(at) else {
                continue;
            };
            let room = SavedId::new(room.0.clone());
            match (view, k.file.thread.as_ref()) {
                (RoomView::Thread, Some(root)) => {
                    let pair = (room, SavedId::new(root.0.clone()));
                    if !ask.threads.contains(&pair) {
                        ask.threads.push(pair);
                    }
                }
                (RoomView::Thread, None) => {}
                (RoomView::Person, _) => {
                    if let Some(user) = &k.file.user {
                        let user = SavedId::new(user.0.clone());
                        if !ask.people.contains(&user) {
                            ask.people.push(user);
                        }
                    }
                    if !ask.rooms.contains(&room) {
                        ask.rooms.push(room);
                    }
                }
                _ => {
                    if !ask.rooms.contains(&room) {
                        ask.rooms.push(room);
                    }
                }
            }
        }
        // The spaces of each account's navigator a restore read (D118).
        let mut navs: Vec<(usize, Vec<&Id>)> = self
            .session
            .nav_folds
            .iter()
            .map(|(a, ids)| (*a, ids.iter().collect()))
            .collect();
        // A space the account has answered for waits for its spaces alone.
        if let Some(browse) = self.session.browse.as_ref().filter(|b| b.found.is_none()) {
            match navs.iter_mut().find(|(a, _)| *a == browse.account) {
                Some((_, ids)) => ids.extend(browse.space.iter()),
                None => navs.push((browse.account, browse.space.iter().collect())),
            }
        }
        navs.sort_by_key(|(a, _)| *a);
        for (account, ids) in navs {
            let at = asks
                .iter()
                .position(|a| a.account == account)
                .unwrap_or_else(|| {
                    asks.push(FindAsk::of(account));
                    asks.len() - 1
                });
            let Some(ask) = asks.get_mut(at) else {
                continue;
            };
            for id in ids {
                let room = SavedId::new(id.0.clone());
                if !ask.rooms.contains(&room) {
                    ask.rooms.push(room);
                }
            }
        }
        // The rooms and the people of the commands that were cut off (D682).
        for (account, rooms, people) in self.tasks.finds() {
            let at = asks
                .iter()
                .position(|a| a.account == account)
                .unwrap_or_else(|| {
                    asks.push(FindAsk::of(account));
                    asks.len() - 1
                });
            let Some(ask) = asks.get_mut(at) else {
                continue;
            };
            for room in rooms {
                if !ask.rooms.contains(&room) {
                    ask.rooms.push(room);
                }
            }
            for user in people {
                if !ask.people.contains(&user) {
                    ask.people.push(user);
                }
            }
        }
        asks.sort_by_key(|a| a.account);
        asks
    }

    /// Takes the navigator's state from a restored entry (D118): the folds
    /// and browsing of the accounts here, at home in the window's profile,
    /// held until each answers. An account not here takes its entry along.
    fn read_navigator(&mut self, file: &WindowFile) {
        self.session.nav_folds.clear();
        self.session.browse = None;
        let here = self.nav_accounts();
        for nav in &file.navigator {
            let Some(a) = self
                .account_named(&nav.account)
                .filter(|a| here.contains(a))
            else {
                continue;
            };
            if !nav.folded.is_empty() {
                let folds = self.session.nav_folds.entry(a).or_default();
                for id in &nav.folded {
                    if !folds.contains(id) {
                        folds.push(id.clone());
                    }
                }
            }
            if nav.browsed && self.session.browse.is_none() {
                self.session.browse = Some(SavedBrowse {
                    account: a,
                    direct: nav.direct,
                    space: nav.space.clone(),
                    from: (self.nav.account, self.nav.tab),
                    found: None,
                });
            }
        }
    }

    /// Account `a`'s answer for the navigator (D118): the folds it still
    /// has are folded again, and the browsing is restored, its space if
    /// the account still has it, unless the navigator was moved since the
    /// restore. A space it no longer has is dropped: unfolded, and not
    /// browsed. A space the question did not name has no answer, and waits.
    fn navigator_found(
        &mut self,
        a: usize,
        rooms: &HashMap<&str, Option<RoomKey>>,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ids) = self.session.nav_folds.remove(&a) {
            let mut fold = Vec::new();
            let mut waiting = Vec::new();
            for id in ids {
                match rooms.get(id.0.as_str()) {
                    Some(Some(space)) => {
                        self.session
                            .rooms
                            .insert((a, *space), SavedId::new(id.0.clone()));
                        fold.push(*space);
                    }
                    Some(None) => {}
                    None => waiting.push(id),
                }
            }
            self.navigator.fold_too(a, &fold);
            if !waiting.is_empty() {
                self.session.nav_folds.insert(a, waiting);
            }
        }
        let Some(browse) = self.session.browse.take_if(|b| b.account == a) else {
            return;
        };
        // None for no space; `Some(None)` for a space with no answer yet.
        let looked = browse
            .space
            .as_ref()
            .map(|id| rooms.get(id.0.as_str()).copied());
        let space = match looked {
            None => None,
            Some(Some(found)) => found,
            Some(None) => {
                self.session.browse = Some(browse);
                return;
            }
        };
        if browse.from != (self.nav.account, self.nav.tab) {
            return;
        }
        if let (Some(space), Some(id)) = (space, &browse.space) {
            self.session
                .rooms
                .insert((a, space), SavedId::new(id.0.clone()));
        }
        if self.nav.account != a {
            self.browse_account(a, cx);
        }
        // A browse refused (the account went away) browses no tab, which
        // would go to the account the navigator is still on.
        if self.nav.account != a {
            return;
        }
        let Some(space) = space else {
            if browse.direct && self.nav.tab != Tab::Direct {
                self.browse_tab(Tab::Direct, cx);
            }
            return;
        };
        // The answer can come before the account's spaces, which are then
        // empty, as a clear leaves them: the space waits for them.
        self.session.browse = Some(SavedBrowse {
            from: (a, self.nav.tab),
            found: Some(space),
            ..browse
        });
        let come = self.accounts.get(a).is_some_and(|m| !m.spaces.is_empty());
        let last = if come {
            DiffKind::Append
        } else {
            DiffKind::Clear
        };
        self.browse_found(a, &[last], cx);
    }

    /// Browses the space a restore waits to browse as account `a`, once the
    /// account's spaces are there: after `batch`, the last changes to them,
    /// the core says whether to wait on, and whether the space is still one
    /// of the account's tabs (RL-14, RL-16). One that is not, such as a
    /// space that became a subspace, leaves the navigator where it is.
    pub(super) fn browse_found(
        &mut self,
        a: usize,
        batch: &[DiffKind],
        cx: &mut Context<'_, Self>,
    ) {
        let held = self.session.browse.as_ref().filter(|b| b.account == a);
        let Some((space, from)) = held.and_then(|b| Some((b.found?, b.from))) else {
            return;
        };
        if from != (self.nav.account, self.nav.tab) {
            self.session.browse = None;
            return;
        }
        let spaces: Vec<RoomKey> = self.accounts.get(a).map_or_else(Vec::new, |model| {
            model.spaces.iter().map(|s| s.space).collect()
        });
        let Some(tab) = nav_tab::restored_tab(space, batch, &spaces) else {
            return;
        };
        self.session.browse = None;
        if tab != self.nav.tab {
            self.browse_tab(tab, cx);
        }
    }

    /// Drops a browsing of the last run that still waits for its space: the
    /// navigator has gone elsewhere since.
    pub(super) fn forget_browsing(&mut self) {
        self.session.browse = None;
    }

    /// Asks each account with a waiting panel, or account `only`, which of
    /// their rooms it still has, unless it was asked and has not answered.
    /// Each answer is taken on its own as it comes (D11). An actor holds
    /// the question until its room list is complete in this run, so an
    /// answer never calls a room gone that a sync has not listed yet; one
    /// that drops the question (paused, locked, stopped) is asked again
    /// when it next syncs.
    pub(super) fn ask_finds(&mut self, only: Option<usize>, cx: &mut Context<'_, Self>) {
        for ask in self.find_asks() {
            if only.is_some_and(|a| a != ask.account) || self.session.asking.contains(&ask.account)
            {
                continue;
            }
            let Some(model) = self.accounts.get(ask.account).filter(|m| !m.removed) else {
                continue;
            };
            let (done, answer) = oneshot::channel();
            let command = Command::Saved(SavedCommand::Find {
                rooms: ask.rooms.clone(),
                threads: ask.threads.clone(),
                people: ask.people.clone(),
                done,
            });
            if model.handle.command(command).is_err() {
                continue;
            }
            self.session.asking.insert(ask.account);
            let window = self.window;
            cx.spawn(async move |this, cx| {
                let found = answer.await.ok();
                let _taken = in_window(&this, window, cx, |this, window, cx| {
                    this.session.asking.remove(&ask.account);
                    if let Some(found) = found {
                        this.account_found(&ask, &found, window, cx);
                        // A layout opened meanwhile (D480) has panels this
                        // question did not name.
                        let more = this.find_asks().into_iter().any(|next| {
                            next.account == ask.account
                                && (next.rooms.iter().any(|r| !ask.rooms.contains(r))
                                    || next.threads.iter().any(|t| !ask.threads.contains(t)))
                        });
                        if more {
                            this.ask_finds(Some(ask.account), cx);
                        }
                    }
                });
            })
            .detach();
        }
    }

    /// Account `ask.account`'s answer: each of its waiting panels whose
    /// room it has is shown, under the same panel and context, with
    /// nothing asked of the core; a thread panel waits on while threads
    /// are off; each whose room it no longer has is closed through the
    /// core's `close` (D110). Focus moves only when the focused panel
    /// closes.
    pub(super) fn account_found(
        &mut self,
        ask: &FindAsk,
        found: &Found,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> FoundCounts {
        let a = ask.account;
        // An answer names its rooms in the order asked; a room it leaves
        // out has no answer, so its panels wait on, never closed for it.
        let rooms: HashMap<&str, Option<RoomKey>> = ask
            .rooms
            .iter()
            .map(SavedId::as_str)
            .zip(found.rooms.iter().copied())
            .collect();
        let threads: HashMap<(&str, &str), Option<(RoomKey, ThreadKey)>> = ask
            .threads
            .iter()
            .map(|(room, root)| (room.as_str(), root.as_str()))
            .zip(found.threads.iter().copied())
            .collect();
        let people: HashMap<&str, Option<UserKey>> = ask
            .people
            .iter()
            .map(SavedId::as_str)
            .zip(found.people.iter().copied())
            .collect();
        let mut counts = FoundCounts::default();
        let mut show: Vec<u64> = Vec::new();
        let mut close = Vec::new();
        // A context shared by two panels (a split) is decided at its first
        // panel; its other panels follow that decision.
        let mut closing: HashSet<u64> = HashSet::new();
        let mut holding: HashSet<u64> = HashSet::new();
        for panel in self.layout.panels() {
            let Some(context) = self.layout.facts(panel).map(|f| f.context.raw()) else {
                continue;
            };
            if closing.contains(&context) {
                close.push(panel);
                continue;
            }
            if holding.contains(&context) {
                counts.waiting += 1;
                continue;
            }
            let Some(kept) = self.session.kept.get_mut(&context) else {
                continue;
            };
            let (Held::Waiting, Some(view), Some(room)) =
                (kept.why, kept.room, kept.file.room.as_ref())
            else {
                continue;
            };
            if kept.account != Some(a) {
                continue;
            }
            // A room the question did not name has no answer here.
            let keys = match (view, kept.file.thread.as_ref()) {
                (RoomView::Thread, Some(root)) => threads
                    .get(&(room.0.as_str(), root.0.as_str()))
                    .map(|k| k.map(|(r, t)| (r, Some(t)))),
                (RoomView::Thread, None) => None,
                (RoomView::Person, _) => {
                    let user = kept.file.user.as_ref();
                    let user = user.and_then(|user| people.get(user.0.as_str()).copied());
                    kept.found_user = user.flatten();
                    // Somebody whose ID does not parse is nobody's.
                    let room = rooms.get(room.0.as_str());
                    user.zip(room)
                        .map(|(user, room)| user.and(*room).map(|r| (r, None)))
                }
                _ => rooms.get(room.0.as_str()).map(|k| k.map(|r| (r, None))),
            };
            let Some(keys) = keys else {
                continue;
            };
            kept.found = keys;
            let on = view
                .needs()
                .and_then(|m| self.features.account_active(a, m));
            match session_plan::revive_plan(view, keys.is_some(), on) {
                Revive::Show => {
                    if !show.contains(&context) {
                        show.push(context);
                    }
                }
                Revive::Close => {
                    kept.why = Held::Gone;
                    closing.insert(context);
                    close.push(panel);
                }
                Revive::WaitForModule(why) => {
                    kept.why = why;
                    holding.insert(context);
                    counts.waiting += 1;
                }
            }
        }
        counts.revived = self.show_contexts(show, cx);
        self.navigator_found(a, &rooms, cx);
        self.tasks_found(a, &rooms, &people);
        let focused = self.layout.focused_panel();
        for panel in close {
            if self.layout.close(panel).is_ok() {
                counts.closed += 1;
            }
        }
        if counts.closed > 0 {
            self.layout_changed(cx);
        }
        if self.layout.focused_panel() != focused {
            self.sync_focus(window, cx);
        }
        tracing::debug!(
            name: log_events::LAYOUT_ACCOUNT_FOUND,
            revived = counts.revived,
            closed = counts.closed,
            waiting = counts.waiting
        );
        self.data_revision += 1;
        cx.notify();
        counts
    }

    /// Shows the panels of each kept context of `contexts` as what their
    /// account answered they show, and asks for what each shows. Answers
    /// how many panels were shown.
    fn show_contexts(&mut self, contexts: Vec<u64>, cx: &mut Context<'_, Self>) -> usize {
        let mut shown = 0;
        for context in contexts {
            // A timeline saved with a list at its side has it again (D118).
            let sidebar = self
                .session
                .kept
                .get(&context)
                .filter(|k| k.room == Some(RoomView::Timeline))
                .and_then(|k| Some((k.file.sidebar()?, k.account?, k.found?.0)));
            if !self.show_kept(context) {
                continue;
            }
            let panels: Vec<PanelId> = self
                .layout
                .panels()
                .into_iter()
                .filter(|p| {
                    self.layout
                        .facts(*p)
                        .is_some_and(|f| f.context.raw() == context)
                })
                .collect();
            for panel in panels {
                self.revive(panel, AskedBy::Later, cx);
                if let Some((list, account, room)) = sidebar {
                    self.show_sidebar(panel.raw(), list, account, room, cx);
                }
                shown += 1;
            }
        }
        shown
    }

    /// Shows the kept `context` as what its account answered it shows: it
    /// becomes that view's context, the names its save needs are the
    /// file's, and so are the fields this build does not read. The core is
    /// not asked: its panels, their facts and focus stay as they are. The
    /// key stays the placeholder's; a lookup of the room goes to the key a
    /// panel shows ([`Workspace::pick_key`]).
    fn show_kept(&mut self, context: u64) -> bool {
        let Some(kept) = self.session.kept.remove(&context) else {
            return false;
        };
        let room_id = kept.file.room.as_ref().map(|r| SavedId::new(r.0.clone()));
        let root_id = kept.file.thread.as_ref().map(|r| SavedId::new(r.0.clone()));
        let (Some(view), Some(a), Some((room, thread)), Some(room_id)) =
            (kept.room, kept.account, kept.found, room_id)
        else {
            self.session.kept.insert(context, kept);
            return false;
        };
        match (view, thread, root_id) {
            (RoomView::Thread, Some(thread), Some(root)) => {
                self.adopt_thread_context(context, a, room, thread);
                self.session.threads.insert((a, thread), (room_id, root));
            }
            (RoomView::Thread, ..) => {
                self.session.kept.insert(context, kept);
                return false;
            }
            (RoomView::Timeline, ..) => {
                self.timeline_contexts.insert(context, (a, room));
                self.session.rooms.insert((a, room), room_id);
            }
            (RoomView::Members, ..) => {
                self.adopt_members_context(context, a, room);
                self.session.rooms.insert((a, room), room_id);
            }
            (RoomView::Manage, ..) => {
                self.adopt_manage_context(context, a, room);
                self.session.rooms.insert((a, room), room_id);
            }
            (RoomView::Settings, ..) => {
                self.settings_contexts
                    .insert(context, SettingsOf::Room(a, room));
                self.session.rooms.insert((a, room), room_id);
            }
            (RoomView::Search, ..) => {
                self.adopt_search_context(context, a, room);
                self.session.rooms.insert((a, room), room_id);
            }
            (RoomView::RoomInfo, ..) => {
                self.adopt_room_info_context(context, a, room);
                self.session.rooms.insert((a, room), room_id);
            }
            (RoomView::Person, ..) => {
                let named = kept.found_user.zip(kept.file.user.as_ref());
                let Some((user, id)) = named else {
                    self.session.kept.insert(context, kept);
                    return false;
                };
                let id = SavedId::new(id.0.clone());
                self.adopt_person_context(context, a, PersonIn { room, user });
                self.session.rooms.insert((a, room), room_id);
                self.session.people.insert((a, user), id);
            }
            (RoomView::ThreadList, ..) => {
                self.adopt_thread_list_context(context, a, room);
                self.session.rooms.insert((a, room), room_id);
            }
            (RoomView::SpaceBrowser, ..) => {
                self.adopt_browser_context(context, a, room);
                self.session.rooms.insert((a, room), room_id);
            }
        }
        if !kept.file.rest.0.is_empty() {
            self.session.extras.insert(context, kept.file.rest);
        }
        true
    }

    /// Account `a` synced: its waiting panels are asked about again, if
    /// it gave no answer before.
    pub(super) fn account_synced(&mut self, a: usize, cx: &mut Context<'_, Self>) {
        self.ask_finds(Some(a), cx);
    }

    /// Account `a`'s features were resolved again: its panels that waited
    /// for the module that shows them, threads or spaces, are shown once it
    /// is on for the account.
    pub(super) fn modules_resolved(&mut self, a: usize, cx: &mut Context<'_, Self>) {
        let mut waiting: Vec<u64> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| self.layout.facts(p).map(|f| f.context.raw()))
            .filter(|context| {
                self.session.kept.get(context).is_some_and(|k| {
                    matches!(k.why, Held::ThreadsOff | Held::NoHierarchy)
                        && k.account == Some(a)
                        && k.room.and_then(RoomView::needs).is_some_and(|module| {
                            self.features.account_active(a, module) == Some(true)
                        })
                })
            })
            .collect();
        waiting.sort_unstable();
        waiting.dedup();
        let shown = self.show_contexts(waiting, cx);
        if shown > 0 {
            tracing::debug!(
                name: log_events::LAYOUT_ACCOUNT_FOUND,
                revived = shown,
                closed = 0usize,
                waiting = 0usize
            );
            cx.notify();
        }
    }
}
