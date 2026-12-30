// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Selecting by name (D25;
//! [ui-and-keyboard.md, Accessibility](../../../docs/ui-and-keyboard.md#accessibility)).
//! Every element with a selected state has an accessibility Click handler
//! (`crate::a11y::select_handler`), which UIA `SelectionItem.Select`
//! reaches: it brings the element's panel forward with
//! `tab_group::ActivatePanel` and dispatches the absolute action that
//! selects the element, as `kyubi-ctl do` would. These are the actions'
//! handlers. Each looks up the element its argument names and sets the
//! same state the relative actions (`j`, `k`, `]`, `[`) step; none of them
//! decides anything the relative ones do not.
//!
//! The frame's shortcuts are read here too: `render` reads, with the window
//! at hand, the binding in force for each bound element's action, which the
//! elements then carry as `aria_keyshortcuts`. GPUI answers from the last
//! frame, so an element that frame did not draw, or drew in another key
//! context, gets the wrong keys: after each frame `render` reads them again
//! and, where they differ, asks for one more frame (bug B66).

use std::collections::HashMap;

use gpui::{App, Context, Entity, Focusable as _, SharedString, Window};
use gpui_base::input::InputState;
use kyubi_core::appearance::LastInput;
use kyubi_core::layout::NodeView;
use kyubi_core::room_sidebar::SidebarList;

use super::keys_mark::last_input;
use super::members::actions as member_actions;
use super::status_bar::Lead;
use super::timeline_view::RowButton;
use super::{PanelKind, Workspace};
use crate::a11y::shortcut;
use crate::accounts::{self, navigator as nav_actions};
use crate::views::ViewKind;

/// The shortcuts of the bound elements a frame draws, read at the start of
/// `render` (the views below it have no window). Every element's action
/// that a key binding can reach is here; the absolute actions of
/// `select_handler` take arguments no default binding names.
#[derive(Default, PartialEq)]
pub(super) struct FrameKeys {
    /// What was used last in the window.
    pub(super) last_input: Option<LastInput>,
    /// The place `n` (from 1) of a navigator panel's account rail:
    /// `navigator::BrowseNthAccount { place: n }`'s binding.
    rail: HashMap<(u64, usize), SharedString>,
    /// Whether the element where the open palette's entries will run is
    /// drawn: the palette reads the keys it names there itself.
    palette_target: bool,
    /// A source panel's copy button: `timeline::CopySource`'s.
    copy_source: HashMap<u64, SharedString>,
    /// A start panel's buttons, by name: the keys of each one's action
    /// (`start::StartStep`).
    start_steps: HashMap<(u64, &'static str), SharedString>,
    /// A navigator panel's filter field: `navigator::FocusFilter`'s.
    nav_filter: HashMap<u64, SharedString>,
    /// The shortcut of each members view's filter field, by panel ID.
    member_filter: HashMap<u64, SharedString>,
    /// A settings editor's search field: `settings_editor::FocusSearch`'s.
    settings_search: HashMap<u64, SharedString>,
    /// The settings editor whose search field has the keyboard focus.
    settings_searching: Option<u64>,
    /// The window bar's palette field: `palette::Open`'s, where the focused
    /// panel is.
    palette: Option<SharedString>,
    /// Its switcher field: `switcher::Open`'s, likewise.
    switcher: Option<SharedString>,
    /// The buttons of a timeline's selected message, by name: the keys of
    /// each one's action (`timeline_view::RowButton`).
    row_buttons: HashMap<(u64, &'static str), SharedString>,
    /// The answers of what the focused panel asks, by their actions' names.
    answers: super::questions::AnswerKeys,
    /// The keys the status bar names, each with what it leads to.
    hints: Vec<(SharedString, Lead)>,
    /// The mode and the keys that wait, with Vim's keys.
    vim: super::vim::Shown,
}

impl FrameKeys {
    /// The shortcut of rail marker `n` of navigator panel `panel`.
    pub(super) fn rail(&self, panel: u64, n: usize) -> Option<SharedString> {
        self.rail.get(&(panel, n)).cloned()
    }

    /// The shortcut of source panel `panel`'s copy button.
    pub(super) fn copy_source(&self, panel: u64) -> Option<SharedString> {
        self.copy_source.get(&panel).cloned()
    }

    /// The shortcut of start panel `panel`'s button `name`.
    pub(super) fn start_step(&self, panel: u64, name: &'static str) -> Option<SharedString> {
        self.start_steps.get(&(panel, name)).cloned()
    }

    /// The shortcut of navigator panel `panel`'s filter field.
    pub(super) fn nav_filter(&self, panel: u64) -> Option<SharedString> {
        self.nav_filter.get(&panel).cloned()
    }

    /// The shortcut of members view `panel`'s filter field.
    pub(super) fn member_filter(&self, panel: u64) -> Option<SharedString> {
        self.member_filter.get(&panel).cloned()
    }

    /// The shortcut of settings editor `panel`'s search field.
    pub(super) fn settings_search(&self, panel: u64) -> Option<SharedString> {
        self.settings_search.get(&panel).cloned()
    }

    /// Whether settings editor `panel`'s search field has the focus.
    pub(super) fn settings_searching(&self, panel: u64) -> bool {
        self.settings_searching == Some(panel)
    }

    /// The shortcut of button `name` of timeline panel `panel`'s selected
    /// message.
    pub(super) fn row_button(&self, panel: u64, name: &'static str) -> Option<SharedString> {
        self.row_buttons.get(&(panel, name)).cloned()
    }

    /// The key that gives the answer `action` to what the focused panel
    /// asks.
    pub(super) fn answer(&self, action: &str) -> Option<SharedString> {
        self.answers.get(action).cloned()
    }

    /// The shortcut of the window bar's palette field.
    pub(super) fn palette(&self) -> Option<SharedString> {
        self.palette.clone()
    }

    /// The shortcut of the window bar's switcher field.
    pub(super) fn switcher(&self) -> Option<SharedString> {
        self.switcher.clone()
    }

    /// What the status bar shows of Vim's modes.
    pub(super) fn vim(&self) -> &super::vim::Shown {
        &self.vim
    }

    /// The keys the status bar names, each with what it leads to.
    pub(super) fn hints(&self) -> &[(SharedString, Lead)] {
        &self.hints
    }
}

impl Workspace {
    /// The bindings in force for the bound elements a frame draws, each
    /// read from its panel's element in the last frame drawn.
    pub(super) fn frame_keys_now(&self, window: &Window, cx: &App) -> FrameKeys {
        let palette_target = self.palette.as_ref().is_some_and(|palette| {
            let at = palette.read(cx).runs_at();
            at.is_some_and(|at| at.is_rendered(window))
        });
        let mut keys = FrameKeys {
            last_input: Some(last_input(window)),
            palette_target,
            ..FrameKeys::default()
        };
        let typing =
            |field: &Entity<InputState>| field.read(cx).focus_handle(cx).is_focused(window);
        for panel in self.layout.panels() {
            let p = panel.raw();
            let Some(handle) = self.focus_handles.get(&p) else {
                continue;
            };
            match self.panel_kind(panel) {
                PanelKind::View(ViewKind::Navigator) => {
                    for n in 1..=self.accounts.len() {
                        let action = nav_actions::BrowseNthAccount { place: n };
                        if let Some(text) = shortcut(&action, handle, window, cx) {
                            keys.rail.insert((p, n), text);
                        }
                    }
                    // A filter being typed in needs no key to reach it.
                    let field = self.navigator.filter.as_ref().map(|f| &f.input);
                    if !field.is_some_and(typing)
                        && let Some(text) = shortcut(&nav_actions::FocusFilter, handle, window, cx)
                    {
                        keys.nav_filter.insert(p, text);
                    }
                }
                PanelKind::Members(..) => {
                    let field = self.members.filters.get(&p).map(|f| &f.input);
                    if !field.is_some_and(typing)
                        && let Some(text) =
                            shortcut(&member_actions::FocusFilter, handle, window, cx)
                    {
                        keys.member_filter.insert(p, text);
                    }
                }
                PanelKind::Timeline(..) => {
                    // Its members have the keys only while they are active.
                    if self.active_list(p) == Some(SidebarList::Members)
                        && let Some(sidebar) = self.active_sidebar(p)
                        && !self
                            .members
                            .filters
                            .get(&p)
                            .is_some_and(|f| typing(&f.input))
                        && let Some(text) =
                            shortcut(&member_actions::FocusFilter, sidebar, window, cx)
                    {
                        keys.member_filter.insert(p, text);
                    }
                    for (name, button) in RowButton::ALL {
                        let keys_of = button
                            .action(cx)
                            .and_then(|action| shortcut(&*action, handle, window, cx));
                        if let Some(text) = keys_of {
                            keys.row_buttons.insert((p, name), text);
                        }
                    }
                }
                PanelKind::Thread(..) => {
                    for (name, button) in RowButton::ALL {
                        let keys_of = button
                            .action(cx)
                            .and_then(|action| shortcut(&*action, handle, window, cx));
                        if let Some(text) = keys_of {
                            keys.row_buttons.insert((p, name), text);
                        }
                    }
                }
                PanelKind::Settings(_) => {
                    let action = crate::settings_editor::FocusSearch;
                    if let Some(text) = shortcut(&action, handle, window, cx) {
                        keys.settings_search.insert(p, text);
                    }
                    let focused = |e: &crate::settings_editor::EditorState| {
                        e.search.read(cx).focus_handle(cx).is_focused(window)
                    };
                    if self.editors.get(&p).is_some_and(focused) {
                        keys.settings_searching = Some(p);
                    }
                }
                PanelKind::Source(..) => {
                    if let Some(text) = shortcut(&accounts::CopySource, handle, window, cx) {
                        keys.copy_source.insert(p, text);
                    }
                }
                PanelKind::View(ViewKind::Start) => {
                    for step in super::start::StartStep::ALL {
                        if let Some(text) = shortcut(&*step.action(), handle, window, cx) {
                            keys.start_steps.insert((p, step.name()), text);
                        }
                    }
                }
                _ => {}
            }
        }
        keys.answers = self.answer_keys(window, cx);
        if let Some(handle) = self.focus_handles.get(&self.layout.focused_panel().raw()) {
            keys.palette = shortcut(&crate::actions::palette::Open, handle, window, cx);
            keys.switcher = shortcut(&crate::actions::switcher::Open, handle, window, cx);
        }
        keys.hints = self.leads_now(window, cx);
        keys.vim = self.vim_shown(window, cx);
        keys
    }

    /// Keeps the keys an open palette names those of the focused panel,
    /// where the chosen action runs. The element the palette was opened
    /// from may be gone, or in a panel that has lost the focus since
    /// (B239).
    fn palette_follows(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        let Some(palette) = self.palette.clone() else {
            return;
        };
        let panel = self.layout.focused_panel();
        let own = self.handle_for(panel, cx);
        let runs_at = palette.read(cx).runs_at();
        if runs_at.is_some_and(|at| *at == own || own.contains(at, window)) {
            return;
        }
        let target = self.focus_target(panel, cx);
        palette.update(cx, |palette, _| palette.run_at(target));
    }

    /// Reads the frame's bindings, and once the frame is drawn, reads them
    /// again from it: keys that differ were read from a frame that lacked
    /// their element or drew it elsewhere, and the next frame shows the
    /// right ones (B66). Drawn again, the keys agree, so this asks once.
    pub(super) fn read_frame_keys(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        self.palette_follows(window, cx);
        self.outline_fields(window, cx);
        self.frame_keys = self.frame_keys_now(window, cx);
        cx.defer_in(window, |this, window, cx| {
            if this.frame_keys_now(window, cx) != this.frame_keys {
                cx.notify();
            }
        });
    }

    /// `tab_group::ActivatePanel`: focuses the panel's group and makes the
    /// panel its active tab, by the core's `focus_group` and `activate`.
    /// A panel that is already its group's active tab is only focused.
    /// Neither edit keeps a preview (D99).
    pub(super) fn activate_panel(
        &mut self,
        raw: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.panels().into_iter().find(|p| p.raw() == raw);
        let group = panel.and_then(|p| self.layout.group_of(p));
        let place = group.and_then(|g| match self.layout.node(g) {
            Some(NodeView::TabGroup { panels, active, .. }) => panels
                .iter()
                .position(|p| Some(*p) == panel)
                .map(|at| (at, at == active)),
            _ => None,
        });
        let (Some(group), Some((at, active))) = (group, place) else {
            self.status = Some("Refused: no panel has that number".into());
            cx.notify();
            return;
        };
        if active {
            self.edit(window, cx, |l| l.focus_group(group));
        } else {
            self.edit(window, cx, |l| {
                // First the tab: a focus move records the panel in front in
                // the jump list, which is the one chosen only then (B278).
                l.activate(group, at)?;
                l.focus_group(group)
            });
        }
    }

    /// `navigator::ShowTab`: shows the browsed account's tab named `tab`,
    /// `outside`, `direct` or a space's interned key, as `]` and `[` do.
    pub(super) fn show_tab(&mut self, tab: &str, cx: &mut Context<'_, Self>) {
        let found = self
            .nav_tabs()
            .into_iter()
            .find(|t| super::navigator::tab_key(*t) == tab);
        let Some(found) = found else {
            self.status = Some("Refused: the browsed account has no such tab".into());
            cx.notify();
            return;
        };
        self.browse_tab(found, cx);
    }

    /// `navigator::Select`: selects the entry whose interned context key is
    /// `entry`, as `j` and `k` move the selection: the one under the
    /// subspace `under` names, or the room's first.
    pub(super) fn select_entry(
        &mut self,
        entry: u64,
        under: Option<u64>,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let account = self.nav.account;
        let key = |room| self.interned_context(account, room);
        let at = self.nav_rows().iter().position(|row| {
            key(row.room) == Some(entry) && (under.is_none() || row.parent.and_then(key) == under)
        });
        match at {
            Some(at) => {
                self.select_nav_row(at, cx);
                self.status = None;
            }
            None => self.status = Some("Refused: the navigator lists no such entry".into()),
        }
        cx.notify();
        at.is_some()
    }
}
