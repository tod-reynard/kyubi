// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Closing a panel whose view belongs in a dock, which sends it back there
//! (D780, [ui-and-keyboard.md, Regions](../../../../docs/ui-and-keyboard.md#regions)).
//!
//! The core says which panels go back and whether the edit that closes
//! still runs (component 148). This file moves them with the layout's own
//! edits, so that the dock and the focus are left as a close leaves them.

use gpui::{Context, SharedString, Window};
use kyubi_core::layout::{
    ClosePlan, Closing, Dest, EditError, GoesBack, Layout, NodeView, Region, Visibility,
};

use super::{Workspace, context_menu};
use crate::actions;
use crate::views::ViewKind;

impl Workspace {
    /// Runs `close`, the edit that closes what `what` names, after sending
    /// home the panels that the core says go back to their dock (D780), or
    /// only sends them home when nothing else would close. A pinned tab is
    /// among them only where the user `asked` for that very one (D963). Every action by
    /// which the user closes panels comes through here.
    pub(super) fn close_or_send_home(
        &mut self,
        what: Closing,
        asked: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        close: impl FnOnce(&mut Self, &mut Window, &mut Context<'_, Self>),
    ) {
        let ClosePlan { back, closes } = self.close_plan(what, asked);
        // Asked before the focus moves to a panel no frame has drawn yet.
        let keys = back.first().and_then(|b| dock_keys(b.dock, window, cx));
        for goes in &back {
            if self.edited(window, cx, |l| send_home(l, *goes)).is_none() {
                return;
            }
        }
        if closes {
            self.changing_tab(window, cx, close);
        }
        if let Some(first) = back.first()
            && self.status.is_none()
            && !self.dock_is_drawn(first.dock)
        {
            let names: Vec<&str> = back
                .iter()
                .filter_map(|b| self.layout.facts(b.panel))
                .filter_map(|facts| ViewKind::from_key(facts.context))
                .map(ViewKind::title)
                .collect();
            let shows = keys.map_or_else(
                || "its button in the window bar shows it".to_owned(),
                |keys| format!("{keys} shows it"),
            );
            let said = format!(
                "{} {} back in the {}; {shows}",
                names.join(" and "),
                if names.len() == 1 { "is" } else { "are" },
                first.dock
            );
            self.status = Some(said.into());
        }
    }
}

/// The keys that show or hide `dock`, where they are bound.
pub(super) fn dock_keys(
    dock: Region,
    window: &Window,
    cx: &Context<'_, Workspace>,
) -> Option<SharedString> {
    let side = context_menu::side_of(dock)?;
    let focus = window.focused(cx)?;
    crate::a11y::shortcut(&actions::ToggleDock { side }, &focus, window, cx)
}

/// Moves a panel to its dock, after the tab in front there, which stays in
/// front. The dock stays shown or hidden, and the focus and the zoom are as
/// after closing the panel.
fn send_home(l: &mut Layout, goes: GoesBack) -> Result<(), EditError> {
    let GoesBack { panel, dock } = goes;
    let (focus, zoomed, shown) = (l.focus(), l.zoomed(), l.dock_visibility(dock));
    l.move_panel(panel, Dest::Region(dock))?;
    if let Some(group) = l.group_of(panel)
        && let Some(NodeView::TabGroup { active, .. }) = l.node(group)
        && let Some(front) = active.checked_sub(1)
    {
        l.activate(group, front)?;
    }
    // Hiding the dock, which the move focused, gives the focus to the
    // centre's most recent group.
    l.set_dock_visibility(dock, Visibility::Hidden)?;
    l.set_dock_visibility(dock, shown)?;
    if l.focus() != focus && l.node(focus).is_some() {
        l.focus_group(focus)?;
    }
    if let Some(group) = zoomed
        && l.zoomed().is_none()
        && l.node(group).is_some()
    {
        l.toggle_zoom(group)?;
    }
    Ok(())
}
