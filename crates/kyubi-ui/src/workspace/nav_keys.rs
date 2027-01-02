// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The navigator's actions that the `kyubi` preset's app chords run
//! ([D119](../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, The kyubi preset](../../../docs/ui-and-keyboard.md#the-kyubi-preset)):
//! finding a room from anywhere (`navigator::FindRoom`, in the palette since D370),
//! and the strip's tabs counted by space (`navigator::ShowNthSpace`,
//! `ShowLastSpace`) or the tab of rooms outside any space
//! (`navigator::ShowOutside`).
//!
//! Each carries out the navigator's own steps. The strip is the core's
//! `nav_tabs` (RL-10), whose space tabs are the account's spaces in order;
//! as `navigator::ShowNthTab` does, the n-th of them is read from that
//! list, here from its space tabs alone.

use gpui::{Context, Window};
use kyubi_matrix::account::actor::Tab;

use super::Workspace;
use crate::views::ViewKind;

impl Workspace {
    /// `navigator::FindRoom`: opens the navigator as
    /// `workspace::OpenNavigator` does, which focuses an open one and
    /// shows its dock (LT-19), makes its filter field if it is drawn for
    /// the first time, and puts focus in that field. Where no navigator
    /// can be focused, focus stays where the open left it.
    pub(super) fn find_room(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        // An open list would keep the workspace from moving the keys on from
        // the filter (B1791), as from a search's field (B1351).
        if self.palette.is_some() {
            self.close_palette(window, cx);
        }
        self.close_layout_list(window, cx);
        self.open_view(ViewKind::Navigator, window, cx);
        self.reconcile_navigator(window, cx);
        self.focus_nav_filter(window, cx);
        cx.notify();
    }

    /// The strip's space tabs for the browsed account, in its order.
    pub(super) fn nav_spaces(&self) -> impl Iterator<Item = Tab> {
        self.nav_tabs()
            .into_iter()
            .filter(|tab| matches!(tab, Tab::Space(_)))
    }

    /// `navigator::ShowNthSpace`: shows the strip's space at place `nth`,
    /// from 1, among its spaces.
    pub(super) fn show_nth_space(&mut self, nth: usize, cx: &mut Context<'_, Self>) {
        let tab = nth.checked_sub(1).and_then(|at| self.nav_spaces().nth(at));
        self.show_space(tab, "Refused: the navigator has no space at that place", cx);
    }

    /// `navigator::ShowLastSpace`: shows the strip's last space.
    pub(super) fn show_last_space(&mut self, cx: &mut Context<'_, Self>) {
        let tab = self.nav_spaces().last();
        self.show_space(tab, "Refused: the navigator's account has no space", cx);
    }

    /// `navigator::ShowOutside`: shows the tab of rooms outside any space.
    pub(super) fn show_outside(&mut self, cx: &mut Context<'_, Self>) {
        self.show_space(Some(Tab::Outside), "", cx);
    }

    /// `navigator::ShowDirect`: shows the tab of direct chats (D176).
    pub(super) fn show_direct(&mut self, cx: &mut Context<'_, Self>) {
        self.show_space(Some(Tab::Direct), "", cx);
    }

    /// Browses `tab` unless it is browsed already, or says `refused` when
    /// there is none, as `navigator::ShowNthTab` does.
    fn show_space(&mut self, tab: Option<Tab>, refused: &'static str, cx: &mut Context<'_, Self>) {
        let Some(tab) = tab else {
            self.status = Some(refused.into());
            cx.notify();
            return;
        };
        self.status = None;
        if tab != self.nav.tab {
            self.browse_tab(tab, cx);
        }
        cx.notify();
    }
}
