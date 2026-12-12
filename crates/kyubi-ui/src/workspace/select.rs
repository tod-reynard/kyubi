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
//! elements then carry as `aria_keyshortcuts`.

use std::collections::HashMap;

use gpui::{App, Context, SharedString, Window};
use kyubi_core::layout::NodeView;
use kyubi_matrix::account::actor::Tab;

use super::{PanelKind, Workspace};
use crate::a11y::shortcut;
use crate::accounts::{self, navigator};
use crate::views::ViewKind;

/// The shortcuts of the bound elements a frame draws, read at the start of
/// `render` (the views below it have no window). Every element's action
/// that a key binding can reach is here; the absolute actions of
/// `select_handler` take arguments no default binding names.
#[derive(Default)]
pub(super) struct FrameKeys {
    /// A navigator panel's rail marker `n` (from 1):
    /// `navigator::BrowseAccount { account: n }`'s binding.
    rail: HashMap<(u64, usize), SharedString>,
    /// A timeline panel's copy-source button: `timeline::CopySource`'s.
    copy_source: HashMap<u64, SharedString>,
    /// A start panel's accounts button: `workspace::OpenAccountManager`'s.
    start_accounts: HashMap<u64, SharedString>,
}

impl FrameKeys {
    /// The shortcut of rail marker `n` of navigator panel `panel`.
    pub(super) fn rail(&self, panel: u64, n: usize) -> Option<SharedString> {
        self.rail.get(&(panel, n)).cloned()
    }

    /// The shortcut of timeline panel `panel`'s copy-source button.
    pub(super) fn copy_source(&self, panel: u64) -> Option<SharedString> {
        self.copy_source.get(&panel).cloned()
    }

    /// The shortcut of start panel `panel`'s accounts button.
    pub(super) fn start_accounts(&self, panel: u64) -> Option<SharedString> {
        self.start_accounts.get(&panel).cloned()
    }
}

impl Workspace {
    /// Reads the bindings in force for the bound elements this frame will
    /// draw, each from its panel's element in the last frame.
    pub(super) fn read_frame_keys(&mut self, window: &Window, cx: &App) {
        let mut keys = FrameKeys::default();
        for panel in self.layout.panels() {
            let p = panel.raw();
            let Some(handle) = self.focus_handles.get(&p) else {
                continue;
            };
            match self.panel_kind(panel) {
                PanelKind::View(ViewKind::Navigator) => {
                    for n in 1..=self.accounts.len() {
                        let action = navigator::BrowseAccount { account: n };
                        if let Some(text) = shortcut(&action, handle, window, cx) {
                            keys.rail.insert((p, n), text);
                        }
                    }
                }
                PanelKind::Timeline(..) => {
                    if let Some(text) = shortcut(&accounts::CopySource, handle, window, cx) {
                        keys.copy_source.insert(p, text);
                    }
                }
                PanelKind::View(ViewKind::Start) => {
                    let action = crate::actions::OpenAccountManager;
                    if let Some(text) = shortcut(&action, handle, window, cx) {
                        keys.start_accounts.insert(p, text);
                    }
                }
                _ => {}
            }
        }
        self.frame_keys = keys;
    }

    /// `tab_group::ActivatePanel`: focuses the panel's group and makes the
    /// panel its active tab, by the core's `focus_group` and `activate`.
    /// A panel that is already its group's active tab is only focused:
    /// `activate` on a focused group ends the panel's preview, which
    /// selecting a row or an entry inside the panel must not do, as `j`
    /// and `k` do not.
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
                l.focus_group(group)?;
                l.activate(group, at)
            });
        }
    }

    /// `navigator::ShowTab`: shows the browsed account's tab named `tab`,
    /// `outside` or a space's interned key, as `]` and `[` do.
    pub(super) fn show_tab(&mut self, tab: &str, cx: &mut Context<'_, Self>) {
        let found = self.nav_tabs().into_iter().find(|t| match t {
            Tab::Outside => tab == "outside",
            Tab::Space(key) => tab == key.0.to_string(),
        });
        let Some(found) = found else {
            self.status = Some("Refused: the browsed account has no such tab".into());
            cx.notify();
            return;
        };
        self.browse_tab(found, cx);
    }

    /// `navigator::Select`: selects the entry whose interned context key is
    /// `entry`, as `j` and `k` move the selection.
    pub(super) fn select_entry(&mut self, entry: u64, cx: &mut Context<'_, Self>) {
        let account = self.nav.account;
        let at = self
            .nav_rooms()
            .iter()
            .position(|(room, _)| self.interned_context(account, *room) == Some(entry));
        match at {
            Some(at) => {
                self.nav.selection = at;
                self.status = None;
                self.data_revision += 1;
            }
            None => self.status = Some("Refused: the navigator lists no such entry".into()),
        }
        cx.notify();
    }
}
