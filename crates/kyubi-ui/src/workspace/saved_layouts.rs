// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The layouts a profile keeps under a name (D480;
//! [ui-and-keyboard.md, Layout presets and saved layouts](../../../../docs/ui-and-keyboard.md#layout-presets-and-saved-layouts)):
//! saving the workspace as one, opening, renaming and deleting them, and
//! going back to the workspace the last one opened replaced.
//!
//! They are kept in the profile's entry of the sealed `session/windows.enc`
//! ([`super::session_file::SavedLayouts`]), and written with the window's own
//! layout. What a name may be, whether saving replaces a layout and which
//! layout a name means are the core's (`kyubi_core::saved_layouts`, SV-1 to
//! SV-6); this file tidies and folds the names it asks about. A layout opens
//! through the core's checked loader as a start's restore does, so its rooms
//! wait for their accounts' answers and a panel of an account that is not in
//! the profile drops out. Names are the user's text and go in no log.

use std::collections::{HashMap, HashSet};

use gpui::{Context, Entity, SharedString, Window};
use kyubi_core::layout::{
    AccountHome, AcctRef, ContextKey, Layout, LayoutDesc, PanelAccounts, PanelFacts, PanelId,
    PanelRole, ProfileRef, SessionCase,
};
use kyubi_core::room_sidebar::SidebarList;
use kyubi_core::saved_layouts::{
    LAYOUT_NAME_MAX, LAYOUTS_MAX, NameFault, Named, RenameStep, SaveStep, layout_named,
    rename_step, save_step,
};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::log_events;

use super::layout_list::{Asking, Kept, LayoutRow, RowKind};
use super::layouts::{Preset, TimelineState};
use super::page_turns::AskedBy;
use super::pinned_tabs::SavedPin;
use super::session::{SidebarLists, in_window, names_of};
use super::session_file::{
    self, Contexts, LayoutFile, Loaded, PanelFile, PanelPath, RoleFile, unavailable_facts,
};
use super::session_plan::{Saving, view_role};
use super::status::StatusLine;
use super::{PanelKind, Workspace};
use crate::actions;
use crate::views::ViewKind;

/// The name that means the workspace the last layout opened replaced.
pub(super) const PREVIOUS: &str = "previous";

/// The workspace a layout replaced (D480), kept in memory alone: its panels,
/// contexts and links as they were, with its timelines' drafts and the
/// lists at their sides. An account that leaves the profile closes its panels here too.
pub(super) struct Previous {
    pub(super) layout: Layout,
    pub(super) timelines: TimelineState,
    sidebars: Vec<(u64, SidebarList, usize, RoomKey)>,
    pub(super) loaded: Load,
}

/// What a workspace has from its load until it is gone, whether it is shown or
/// is the previous one.
#[derive(Default)]
pub(super) struct Load {
    /// Its number among the workspaces loaded in this run.
    number: u64,
    /// The contexts of the panels it was loaded with, which its undo and
    /// reopen may bring back.
    pub(super) contexts: HashSet<u64>,
    /// Its pinned panels (D963).
    pub(super) pins: Vec<PanelId>,
}

/// A panel of the workspace of one load. Panel numbers begin again with every
/// load (LT-12), so a task that waits holds this, and never the number alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PanelAt {
    load: u64,
    pub(super) panel: PanelId,
}

/// Where the user was when an account was asked what to open.
#[derive(Clone, Copy, Debug)]
pub(super) struct AskedAt {
    /// The panel, in the layout that was shown then.
    pub(super) at: PanelAt,
    /// What it showed.
    shown: PanelKind,
}

/// What the status line says of an answer that came for a panel of a workspace
/// that is not shown any more.
pub(super) const LAYOUT_CHANGED: &str = "Not done: another layout was opened meanwhile";

/// The workspace as it was when the user asked to keep it.
struct Snapshot {
    desc: LayoutDesc,
    /// The list each timeline had at its side, by path.
    sidebars: SidebarLists,
    /// Its pinned tabs, by path.
    pinned: HashSet<PanelPath>,
}

/// `name` without white space at its ends, and one space for each run of it.
pub(super) fn tidy(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The code points of a name, as it is kept.
pub(super) fn typed(name: &str) -> Vec<u32> {
    name.chars().map(u32::from).collect()
}

/// The code points two names are compared by: each character to lower case,
/// that to upper case and that to lower case again. The way through upper
/// case makes a final sigma a sigma and a sharp s two s; the first step is
/// for the capital sharp s, which has no upper case but itself.
pub(super) fn folded(name: &str) -> Vec<u32> {
    let lower = name.chars().flat_map(char::to_lowercase);
    let upper = lower.flat_map(char::to_uppercase);
    upper.flat_map(char::to_lowercase).map(u32::from).collect()
}

/// The names no saved layout may have: the presets', in their order, and then
/// `previous`.
pub(super) fn reserved() -> Vec<Vec<u32>> {
    let presets = Preset::ALL.into_iter().map(Preset::name);
    presets.chain([PREVIOUS]).map(folded).collect()
}

/// Why a name is refused.
fn fault(fault: NameFault) -> String {
    match fault {
        NameFault::Empty => "A layout needs a name".to_owned(),
        NameFault::TooLong => {
            format!("A layout's name has at most {LAYOUT_NAME_MAX} characters")
        }
        // Not reached: the name was tidied.
        NameFault::Spaces => "A layout's name has single spaces, none at its ends".to_owned(),
        NameFault::Reserved => "A layout that comes with Kyubi has that name".to_owned(),
    }
}

/// The context of the start panel in [`Without`].
const START: u64 = 1;
/// The context of the first other panel there.
const FIRST: u64 = 2;

/// Loads a kept layout apart from any workspace, to take the panels of the
/// accounts that are `gone` out of it: every panel stands for its own entry,
/// whatever it shows.
struct Without<'a> {
    gone: &'a dyn Fn(&str) -> bool,
    panels: Vec<PanelFile>,
    /// The accounts its panels name, each the core's by its place from 1.
    accounts: Vec<String>,
}

impl Without<'_> {
    fn account(&mut self, name: &str) -> PanelAccounts {
        let known = self.accounts.iter().position(|a| a == name);
        let at = known.unwrap_or_else(|| {
            self.accounts.push(name.to_owned());
            self.accounts.len() - 1
        });
        let raw = u32::try_from(at + 1);
        raw.map_or(PanelAccounts::NoAccount, |raw| {
            PanelAccounts::One(AcctRef::new(raw))
        })
    }
}

impl Contexts for Without<'_> {
    fn name(&mut self, facts: &PanelFacts) -> PanelFile {
        let at = facts.context.raw().checked_sub(FIRST);
        let at = at.and_then(|at| usize::try_from(at).ok());
        let panel = at.and_then(|at| self.panels.get(at)).cloned();
        panel.unwrap_or_else(|| PanelFile {
            view: ViewKind::Start.name().to_owned(),
            ..PanelFile::default()
        })
    }

    fn facts(&mut self, panel: &PanelFile, used_as: Option<PanelRole>) -> Loaded {
        let start = ViewKind::Start.facts();
        if panel.view == ViewKind::Start.name() {
            return Loaded::Shown(PanelFacts {
                context: ContextKey::new(START),
                ..start
            });
        }
        let of_room = panel.room.is_some() && panel.account.is_some();
        let (role, per_room) = match view_role(&panel.view) {
            Some((role, per_room)) => (role, per_room && panel.account.is_some()),
            None => match panel.role.map(RoleFile::role).or(used_as) {
                Some(PanelRole::Start) | None => (PanelRole::Other, of_room),
                Some(role) => (role, of_room),
            },
        };
        if panel.account.as_deref().is_some_and(self.gone) {
            return Loaded::Unavailable(unavailable_facts(role, per_room));
        }
        let accounts = match &panel.account {
            Some(name) => self.account(name),
            None => PanelAccounts::NoAccount,
        };
        self.panels.push(PanelFile {
            opened_by: None,
            preview_of: None,
            ..panel.clone()
        });
        let at = u64::try_from(self.panels.len() - 1).unwrap_or(u64::MAX - FIRST);
        Loaded::Shown(PanelFacts {
            context: ContextKey::new(FIRST + at),
            role,
            accounts,
            per_room,
        })
    }
}

/// `file` without the panels of the accounts that are `gone`, by the rules a
/// restore drops them by; none for a layout the core does not take as it is
/// written, which could not be opened either.
pub(super) fn without_accounts(
    file: LayoutFile,
    gone: &dyn Fn(&str) -> bool,
) -> Option<LayoutFile> {
    let (name, rooms) = (file.name.clone(), file.rooms);
    let mut loading = Without {
        gone,
        panels: Vec::new(),
        accounts: Vec::new(),
    };
    let (desc, unavailable) = session_file::to_desc(&file.window(), &mut loading);
    let profile = ProfileRef::new(0);
    let homes: Vec<AccountHome> = (1..=loading.accounts.len())
        .filter_map(|raw| u32::try_from(raw).ok())
        .map(|raw| AccountHome {
            account: AcctRef::new(raw),
            profile,
        })
        .collect();
    let (layout, report) = Layout::restore_session_within(
        &desc,
        &Preset::Classic.desc(),
        ContextKey::new(START),
        profile,
        &homes,
        &unavailable,
    );
    if report.case != SessionCase::AsWritten {
        return None;
    }
    let left = layout.describe().ok()?;
    let window = session_file::to_file(&left, None, &mut loading).ok()?;
    Some(LayoutFile::of(window, name, rooms))
}

/// `n` of a thing, in words.
fn counted(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// What the list says of a kept layout.
fn says(layout: Option<&LayoutFile>) -> String {
    let Some(layout) = layout else {
        return "Cannot be opened by this version of Kyubi".to_owned();
    };
    let panels = layout.panels();
    let rooms = panels.iter().filter(|p| p.room.is_some()).count();
    // The room list is in nearly every window, so counting it says nothing.
    let other = |p: &&&PanelFile| p.room.is_none() && p.view != ViewKind::Navigator.name();
    let views = panels.iter().filter(other).count();
    let of = |n: usize, one: &str| (n > 0).then(|| counted(n, one));
    let what = if layout.rooms {
        [of(rooms, "room"), of(views, "view")]
    } else {
        let only = "The arrangement only".to_owned();
        [Some(only), of(views, "panel")]
    };
    let what: Vec<String> = what.into_iter().flatten().collect();
    if what.is_empty() {
        "The room list alone".to_owned()
    } else {
        what.join(", ")
    }
}

impl Workspace {
    /// The folded names of the profile's layouts, in order.
    fn layout_names(&self) -> Vec<Vec<u32>> {
        let names = self.session.layouts.names().into_iter();
        names.map(|name| folded(&name)).collect()
    }

    /// What `name`, as typed, means.
    fn layout_of(&self, name: &str) -> Named {
        layout_named(&folded(&tidy(name)), &self.layout_names(), &reserved())
    }

    /// What `name` means, where the list may say which of the profile's
    /// layouts it is by its `place`: several have one name in a damaged file,
    /// and a layout may have one that came with a later version of kyubi.
    fn layout_at(&self, name: &str, place: Option<usize>) -> Named {
        self.place_named(name, place)
            .map_or_else(|| self.layout_of(name), Named::Saved)
    }

    /// `place`, if the profile's layout there is called just `name`.
    fn place_named(&self, name: &str, place: Option<usize>) -> Option<usize> {
        let names = self.session.layouts.names();
        place.filter(|at| names.get(*at).is_some_and(|n| n == name))
    }

    /// The kept layout `name` and `place` mean, or none, with the reason said.
    fn saved_layout(
        &mut self,
        name: &str,
        place: Option<usize>,
        cx: &mut Context<'_, Self>,
    ) -> Option<usize> {
        match self.layout_at(name, place) {
            Named::Saved(at) => Some(at),
            Named::Reserved(_) => {
                self.refuse_layout("That layout comes with Kyubi and stays as it is", cx);
                None
            }
            Named::Nothing => {
                self.refuse_layout("No layout has that name", cx);
                None
            }
        }
    }

    /// Says why something about a layout was not done, in the list while it
    /// is open and in the status bar.
    pub(super) fn refuse_layout(
        &mut self,
        why: impl Into<SharedString>,
        cx: &mut Context<'_, Self>,
    ) {
        let why = why.into();
        self.status = Some(StatusLine::failed(why.clone()));
        if let Some(list) = self.layout_list.clone() {
            list.update(cx, |list, cx| list.refuse(why, cx));
        }
        cx.notify();
    }

    /// The layouts the list shows: the previous one, the profile's own, and
    /// those that come with kyubi.
    pub(super) fn layout_rows(&self) -> Vec<LayoutRow> {
        let previous = self.session.previous.as_ref().map(|_| LayoutRow {
            kind: RowKind::Previous,
            name: PREVIOUS.to_owned(),
            title: "Previous layout".to_owned(),
            says: "What the last layout you opened replaced".to_owned(),
            rooms: true,
        });
        let layouts = &self.session.layouts;
        let saved = layouts.names().into_iter().enumerate().map(|(at, name)| {
            let layout = layouts.layout(at);
            LayoutRow {
                kind: RowKind::Saved(at),
                title: name.clone(),
                name,
                says: says(layout.as_ref()),
                rooms: layout.is_none_or(|l| l.rooms),
            }
        });
        let presets = Preset::ALL.into_iter().enumerate().map(|(at, preset)| {
            let (title, says) = match preset {
                Preset::Classic => ("Classic", "Comes with Kyubi. One conversation"),
                Preset::TwoChats => ("Two chats", "Comes with Kyubi. Two, side by side"),
            };
            LayoutRow {
                kind: RowKind::Preset(at),
                name: preset.name().to_owned(),
                title: title.to_owned(),
                says: says.to_owned(),
                rooms: false,
            }
        });
        previous.into_iter().chain(saved).chain(presets).collect()
    }

    /// `workspace::OpenLayout`: with a name, replaces the workspace with that
    /// layout; without one, opens the list of layouts.
    pub(super) fn open_layout(
        &mut self,
        action: &actions::OpenLayout,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(name) = action.name.as_deref() else {
            return self.toggle_layout_list(window, cx);
        };
        match self.layout_at(name, action.place) {
            Named::Reserved(at) => match Preset::ALL.get(at) {
                Some(preset) => self.apply_preset(*preset, window, cx),
                None => self.open_previous(window, cx),
            },
            Named::Saved(at) => self.open_saved(at, window, cx),
            Named::Nothing => self.refuse_layout("No layout has that name", cx),
        }
    }

    /// Swaps in `layout` for a layout the user opened, with the state its
    /// timelines had and, when it was loaded before, what it has `back` from
    /// then: the list closes, and the workspace replaced is kept as the
    /// previous one.
    pub(super) fn swap_layout(
        &mut self,
        layout: Layout,
        timelines: TimelineState,
        back: Result<Load, Vec<SavedPin>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.layout_list = None;
        self.layout_list_back = None;
        let shown = self.layout.panels().into_iter();
        let sidebars = shown
            .filter_map(|panel| match self.panel_kind(panel) {
                PanelKind::Timeline(account, room) => {
                    let list = self.sidebar_to_save(panel.raw())?;
                    Some((panel.raw(), list, account, room))
                }
                _ => None,
            })
            .collect();
        let loaded = back.unwrap_or_else(|pins| self.newly_loaded(&layout, &pins));
        let loaded = std::mem::replace(&mut self.session.loaded, loaded);
        let (layout, timelines) = self.replace_layout(layout, timelines, window, cx);
        self.session.previous = Some(Previous {
            layout,
            timelines,
            sidebars,
            loaded,
        });
        self.forget_kept();
    }

    /// What `layout`, which was just loaded, has until it is gone.
    pub(super) fn newly_loaded(&mut self, layout: &Layout, pins: &[SavedPin]) -> Load {
        self.session.loads += 1;
        Load {
            number: self.session.loads,
            contexts: Self::contexts(layout).collect(),
            pins: Self::pins_of(layout, pins),
        }
    }

    /// `panel` of the workspace shown now, for a task that waits.
    pub(super) const fn panel_at(&self, panel: PanelId) -> PanelAt {
        PanelAt {
            load: self.session.loaded.number,
            panel,
        }
    }

    /// Whether the workspace of `at` is still the one shown.
    pub(super) const fn shows(&self, at: PanelAt) -> bool {
        at.load == self.session.loaded.number
    }

    /// Whether the workspace of `at` is still the one shown; says so in the
    /// status line when it is not.
    pub(super) fn still_shows(&mut self, at: PanelAt, cx: &mut Context<'_, Self>) -> bool {
        let still = self.shows(at);
        if !still {
            self.status = Some(StatusLine::failed(LAYOUT_CHANGED));
            self.data_revision += 1;
            cx.notify();
        }
        still
    }

    /// Where an account is asked something whose answer opens a room or a
    /// message: panel `panel`, with what it shows.
    pub(super) fn asked_at(&self, panel: PanelId) -> AskedAt {
        AskedAt {
            at: self.panel_at(panel),
            shown: self.panel_kind(panel),
        }
    }

    /// Whether the user is still where they asked: the panel shows the same
    /// and has the focus, and nothing over it has the keys. Focus moves only
    /// on what the user does (D11), so an answer that comes later than that
    /// opens nothing.
    pub(super) fn still_asking(&self, asked: AskedAt) -> bool {
        self.shows(asked.at)
            && self.layout.focused_panel() == asked.at.panel
            && self.panel_kind(asked.at.panel) == asked.shown
            && !self.holds_the_keys()
    }

    /// Opens the workspace the last layout opened replaced.
    fn open_previous(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(previous) = self.session.previous.take() else {
            return self.refuse_layout("No layout has been replaced yet", cx);
        };
        let back = Ok(previous.loaded);
        self.swap_layout(previous.layout, previous.timelines, back, window, cx);
        for (panel, list, account, room) in previous.sidebars {
            if self.panel_numbered(panel).map(|p| self.panel_kind(p))
                == Some(PanelKind::Timeline(account, room))
            {
                self.show_sidebar(panel, list, account, room, cx);
            }
        }
        // The accounts stopped what no panel showed.
        for panel in self.layout.panels() {
            self.revive(panel, AskedBy::Later, cx);
        }
    }

    /// Opens the kept layout numbered `at`: one with its rooms as it was
    /// saved, through the loader a start uses; an arrangement with the room
    /// being read carried into it, as a preset opens. One the loader does not
    /// take as it is written leaves the workspace as it is.
    fn open_saved(&mut self, at: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(file) = self.session.layouts.layout(at) else {
            return self.refuse_layout("This version of Kyubi cannot open that layout", cx);
        };
        let rooms = file.rooms;
        let (profile, homes) = self.homes();
        let (desc, unavailable, pins) = self.load_desc(&file.window());
        let loaded = if rooms {
            let (layout, report) = Layout::restore_session_within(
                &desc,
                &Preset::Classic.desc(),
                ViewKind::Start.key(),
                profile,
                &homes,
                &unavailable,
            );
            let dropped = report.dropped.panels;
            (report.case == SessionCase::AsWritten).then_some((layout, dropped))
        } else {
            let applied = self.layout.apply_layout_within(&desc, &homes, &unavailable);
            applied
                .ok()
                .map(|(layout, dropped)| (layout, dropped.panels))
        };
        let Some((layout, dropped)) = loaded else {
            // What the load interned for its panels goes with them.
            self.forget_kept();
            return self.refuse_layout("That layout is damaged and cannot be opened", cx);
        };
        self.swap_layout(layout, TimelineState::default(), Err(pins), window, cx);
        let panels = self.layout.panels().len();
        tracing::info!(name: log_events::LAYOUT_OPENED, rooms, panels, dropped);
        self.ask_finds(None, cx);
    }

    /// `workspace::SaveLayout`: keeps the workspace under a name, with its
    /// rooms or without them; without a name, asks for one. A name that is
    /// taken asks first, unless the action says to replace.
    pub(super) fn save_layout_as(
        &mut self,
        action: &actions::SaveLayout,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(name) = action.name.as_deref().map(tidy) else {
            return self.open_layout_list(Asking::Save, window, cx);
        };
        if self.session.keeping.is_some() {
            return self.refuse_layout("Another layout is being saved. Try again in a moment", cx);
        }
        let Some(step) = self.may_save(&name, action, window, cx) else {
            return;
        };
        let rooms = action.rooms.unwrap_or(true);
        // What is open now is what is kept, however long the names take.
        let now = if rooms {
            self.layout.describe()
        } else {
            let shape = self.layout.shape_only();
            shape.and_then(|shape| shape.describe())
        };
        let Ok(desc) = now else {
            return self.refuse_layout("The layout could not be saved", cx);
        };
        let (sidebars, pinned) = if rooms {
            (self.sidebar_lists(), self.pinned_paths())
        } else {
            (HashMap::new(), HashSet::new())
        };
        let now = Snapshot {
            desc,
            sidebars,
            pinned,
        };
        let pending = if rooms { self.ask_names() } else { Vec::new() };
        if pending.is_empty() {
            if self.keep_layout(name, rooms, step, &now, cx) {
                self.close_layout_list(window, cx);
            }
            return;
        }
        self.session.keeping = Some(Self::contexts(&self.layout).collect());
        let (id, action) = (self.window, action.clone());
        let list = self.layout_list.as_ref().map(Entity::entity_id);
        cx.spawn(async move |this, cx| {
            let answers = names_of(pending).await;
            let _gone = in_window(&this, id, cx, |this, window, cx| {
                this.take_names(answers);
                // The kept layouts may have changed meanwhile, but a question
                // about it now would come out of nowhere.
                match this.save_step_of(&name, &action) {
                    step @ (SaveStep::Add | SaveStep::Replace(_)) if this.may_change(cx) => {
                        let kept = this.keep_layout(name, rooms, step, &now, cx);
                        let same = this.layout_list.as_ref().map(Entity::entity_id) == list;
                        if kept && same {
                            this.close_layout_list(window, cx);
                        }
                    }
                    SaveStep::Add | SaveStep::Replace(_) => {}
                    _ => this.refuse_layout("Not saved: the layouts changed meanwhile", cx),
                }
                this.session.keeping = None;
                this.forget_kept();
            });
        })
        .detach();
    }

    /// Whether the kept layouts may change; otherwise says why not.
    fn may_change(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let may = self.session.saving == Saving::On;
        if !may {
            self.refuse_layout(
                "Layouts cannot be changed: their file could not be read",
                cx,
            );
        }
        may
    }

    /// What saving the workspace as `name`, by `action`, does to the kept
    /// layouts.
    fn save_step_of(&self, name: &str, action: &actions::SaveLayout) -> SaveStep {
        if action.replace
            && let Some(at) = self.place_named(name, action.place)
        {
            return SaveStep::Replace(at);
        }
        let names = self.layout_names();
        save_step(
            &typed(name),
            &folded(name),
            &names,
            &reserved(),
            action.replace,
        )
    }

    /// Whether the workspace may be saved as `name`, and how; otherwise says
    /// why not, or asks whether to replace the layout that has the name.
    fn may_save(
        &mut self,
        name: &str,
        action: &actions::SaveLayout,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<SaveStep> {
        let step = self.save_step_of(name, action);
        match step {
            SaveStep::Refused(why) => self.refuse_layout(fault(why), cx),
            SaveStep::Full => self.refuse_layout(
                format!("A profile keeps at most {LAYOUTS_MAX} layouts. Delete one first"),
                cx,
            ),
            SaveStep::Ask(at) => {
                let asking = Asking::Replace {
                    kept: Kept {
                        name: name.to_owned(),
                        place: at,
                    },
                    rooms: action.rooms.unwrap_or(true),
                };
                self.open_layout_list(asking, window, cx);
            }
            SaveStep::Add | SaveStep::Replace(_) => {
                return self.may_change(cx).then_some(step);
            }
        }
        None
    }

    /// Keeps the workspace as it was at `now` as `name`, where `step` says.
    /// Whether it did; otherwise says why not.
    fn keep_layout(
        &mut self,
        name: String,
        rooms: bool,
        step: SaveStep,
        now: &Snapshot,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some((mut file, panels, unnamed)) = self.file_of(&now.desc) else {
            self.refuse_layout("The layout could not be saved", cx);
            return false;
        };
        if unnamed > 0 {
            self.refuse_layout(
                "Not saved: an account has not named its open rooms yet. Try again in a moment",
                cx,
            );
            return false;
        }
        Self::mark_sidebars(&mut file, &now.sidebars);
        Self::mark_pinned(&mut file, &now.pinned);
        let file = LayoutFile::of(file, name, rooms);
        let kept = match step {
            SaveStep::Replace(at) => self.session.layouts.replace(at, &file),
            _ => self.session.layouts.add(&file),
        };
        if kept.is_err() {
            self.refuse_layout("The layout could not be saved", cx);
            return false;
        }
        tracing::info!(name: log_events::LAYOUT_KEPT, rooms, panels);
        self.status = Some("Layout saved".into());
        self.save_layout(cx);
        cx.notify();
        true
    }

    /// `workspace::RenameLayout`: gives a kept layout another name; without
    /// one, asks for it.
    pub(super) fn rename_layout(
        &mut self,
        action: &actions::RenameLayout,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(at) = self.saved_layout(&action.name, action.place, cx) else {
            return;
        };
        if !self.may_change(cx) {
            return;
        }
        let Some(to) = action.to.as_deref().map(tidy) else {
            let now = self.session.layouts.names().into_iter().nth(at);
            let name = now.unwrap_or_default();
            let kept = Kept { name, place: at };
            return self.open_layout_list(Asking::Rename(kept), window, cx);
        };
        let names = self.layout_names();
        match rename_step(at, &typed(&to), &folded(&to), &names, &reserved()) {
            RenameStep::Rename => {
                self.session.layouts.rename(at, &to);
                self.layouts_changed("Layout renamed", window, cx);
            }
            RenameStep::Gone => self.refuse_layout("No layout has that name", cx),
            RenameStep::Refused(why) => self.refuse_layout(fault(why), cx),
            RenameStep::Taken(_) => self.refuse_layout("Another layout has that name", cx),
        }
    }

    /// `workspace::DeleteLayout`: forgets a kept layout. The list asks
    /// before it runs this.
    pub(super) fn delete_layout(
        &mut self,
        action: &actions::DeleteLayout,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(at) = self.saved_layout(&action.name, action.place, cx)
            && self.may_change(cx)
        {
            self.session.layouts.remove(at);
            self.layouts_changed("Layout deleted", window, cx);
        }
    }

    /// The kept layouts changed: says so, goes back to the list, if it is
    /// open, and saves.
    fn layouts_changed(
        &mut self,
        said: &'static str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(list) = self.layout_list.clone() {
            list.update(cx, |list, cx| list.done(window, cx));
        }
        self.status = Some(said.into());
        self.save_layout(cx);
        cx.notify();
    }

    /// Takes the panels of the accounts that are `gone` out of the profile's
    /// layouts. Whether any had some.
    pub(super) fn drop_from_layouts(&mut self, gone: &dyn Fn(&str) -> bool) -> bool {
        let without = |file| without_accounts(file, gone);
        self.session.layouts.drop_accounts(gone, &without)
    }

    /// The account called `acct` left the profile: no layout keeps a panel of
    /// it (D480), and no dismissed finding names it (D593).
    pub(crate) fn drop_layout_account(&mut self, acct: &str, cx: &mut Context<'_, Self>) {
        if self.drop_from_layouts(&|name| name == acct) {
            self.open_state_changed(cx);
        }
        self.drop_dismissed_account(acct, cx);
    }

    /// The account at `index` left: nothing of it stays in the previous
    /// workspace, its drafts included, nor among the kept panels.
    pub(super) fn forget_previous_account(&mut self, index: usize) {
        let raw = index.checked_add(1).and_then(|raw| u32::try_from(raw).ok());
        if let (Some(raw), Some(previous)) = (raw, &mut self.session.previous) {
            if previous.layout.close_account(AcctRef::new(raw)).is_ok() {
                let live = previous.layout.panels();
                let live: Vec<u64> = live.iter().map(PanelId::raw).collect();
                previous.timelines.keep(&live);
                previous
                    .sidebars
                    .retain(|(_, _, account, _)| *account != index);
            } else {
                self.session.previous = None;
            }
        }
        self.forget_kept_account(index);
    }
}
