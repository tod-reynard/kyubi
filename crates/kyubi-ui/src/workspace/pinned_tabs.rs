// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pinned tabs (D963, [ui-and-keyboard.md, Pinned
//! tabs](../../../../docs/ui-and-keyboard.md#pinned-tabs)): which panels of
//! the shown layout are pinned, and what closes leave them.
//!
//! The layout itself knows no pins. They are kept beside it, with what the
//! layout has from its load on ([`super::saved_layouts::Load`]), since
//! another layout numbers its panels anew. The core puts pinned tabs first
//! and closes the others (component 169); this file hands it the pins.

use gpui::{Context, InteractiveElement as _, ParentElement as _, Styled as _, Window, div};
use kyubi_core::layout::{Closing, EditError, Layout, NodeView, PanelId, SidebarEdit};

use super::status::StatusLine;
use super::{PanelKind, Workspace};
use crate::assets::{Icon, icon};
use crate::views::ViewKind;

/// What the status line says when the user closes a pinned tab by the key or
/// a middle click.
const PINNED: &str = "This tab is pinned. Unpin it, or close it from its menu";

/// A pinned panel as a saved layout names it: the number a load gives it,
/// and its context, which tells whether that load did.
pub(super) type SavedPin = (u64, u64);

impl Workspace {
    /// Whether `panel` is a pinned tab.
    pub(super) fn is_pinned(&self, panel: PanelId) -> bool {
        self.layout.is_pinned(&self.session.loaded.pins, panel)
    }

    /// Whether `panel` may be pinned: it is a tab of the centre and not the
    /// start panel, which is what the core takes for pinned (TO-4).
    pub(super) fn may_pin(&self, panel: PanelId) -> bool {
        self.layout.is_pinned(&[panel], panel)
    }

    /// Puts the pinned tabs first, and forgets those that closed. After
    /// every change of the layout.
    pub(super) fn settle_pins(&mut self) {
        let open = self.layout.panels();
        self.session.loaded.pins.retain(|p| open.contains(p));
        self.layout.settle_pins(&self.session.loaded.pins);
    }

    /// `panel::TogglePin`: pins the tab numbered `raw`, or the focused one,
    /// or unpins it. A preview is kept open by it.
    pub(super) fn toggle_pin(&mut self, raw: Option<u64>, cx: &mut Context<'_, Self>) {
        let panel = match raw {
            Some(raw) => self.panel_numbered(raw),
            None => Some(self.layout.focused_panel()),
        };
        let Some(panel) = panel.filter(|p| self.may_pin(*p)) else {
            self.status = Some("Refused: only a tab of the centre can be pinned".into());
            cx.notify();
            return;
        };
        let pins = &mut self.session.loaded.pins;
        let count = pins.len();
        pins.retain(|p| *p != panel);
        if pins.len() == count {
            pins.push(panel);
        }
        self.status = None;
        self.layout_changed(cx);
        cx.notify();
    }

    /// An edit that makes another panel in the place of `panel`, which is
    /// then pinned as that one was.
    pub(super) fn edited_in_place(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        edit: impl FnOnce(&mut Layout) -> Result<PanelId, EditError>,
    ) -> Option<PanelId> {
        let pinned = self.session.loaded.pins.contains(&panel);
        let new = self.edited(window, cx, edit)?;
        if pinned && !self.session.loaded.pins.contains(&new) {
            self.session.loaded.pins.push(new);
            self.layout_changed(cx);
        }
        Some(new)
    }

    /// Closes the panels that `what` names, but for the pinned ones, and
    /// says so where only those were left.
    pub(super) fn close_unpinned(
        &mut self,
        what: Closing,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let stays = self.pinned_among(what);
        self.close_or_send_home(what, false, window, cx, |this, window, cx| {
            let pins = this.session.loaded.pins.clone();
            let close = move |l: &mut Layout| l.close_unpinned(what, &pins);
            match what {
                Closing::Panel(p) => {
                    this.sidebar_edit(SidebarEdit::Close(p), window, cx, close);
                }
                Closing::Group(g) => {
                    this.sidebar_edit(SidebarEdit::CloseGroup(g), window, cx, close);
                }
                Closing::OtherTabs(_) | Closing::OtherGroups(_) => {
                    this.edit(window, cx, close);
                }
            }
        });
        if self.status.is_none() {
            self.status = match (what, stays) {
                (_, 0) => None,
                (Closing::Panel(_), _) => Some(PINNED.into()),
                (_, 1) => Some("1 pinned tab stays open".into()),
                (_, count) => Some(StatusLine::from(format!("{count} pinned tabs stay open"))),
            };
        }
        cx.notify();
    }

    /// How many pinned tabs are among the panels that `what` names.
    fn pinned_among(&self, what: Closing) -> usize {
        let count = |panels: Vec<PanelId>| panels.iter().filter(|p| self.is_pinned(**p)).count();
        let group = |g| match self.layout.node(g) {
            Some(NodeView::TabGroup { panels, active, .. }) => (panels, active),
            _ => (Vec::new(), 0),
        };
        match what {
            Closing::Panel(p) => count(vec![p]),
            Closing::Group(g) => count(group(g).0),
            Closing::OtherTabs(g) => {
                let (mut panels, active) = group(g);
                if active < panels.len() {
                    panels.remove(active);
                }
                count(panels)
            }
            Closing::OtherGroups(g) => count(self.layout.panels()) - count(group(g).0),
        }
    }

    /// A middle click on the tab of `panel`: it closes unless it is pinned.
    pub(super) fn say_pinned(&mut self, cx: &mut Context<'_, Self>) {
        self.status = Some(PINNED.into());
        cx.notify();
    }

    /// The panels of `layout`, which was loaded, that were saved as `pins`.
    /// A load numbers the panels of the centre in the order of its
    /// description; a region it did not take has other panels there.
    pub(super) fn pins_of(layout: &Layout, pins: &[SavedPin]) -> Vec<PanelId> {
        let mut panels = layout.panels();
        panels.retain(|p| {
            layout
                .facts(*p)
                .is_some_and(|facts| pins.contains(&(p.raw(), facts.context.raw())))
        });
        panels
    }

    /// What the tab of `panel` leads with where it has no avatar: the icon of
    /// the button that opens the same view, where there is one. Named after
    /// `of` for the tests.
    pub(super) fn tab_icon(&self, of: &str, panel: PanelId) -> gpui::Div {
        let sign = match self.panel_kind(panel) {
            PanelKind::View(kind) => match kind {
                ViewKind::Start | ViewKind::Features => Icon::Kamon,
                ViewKind::Navigator => Icon::Sidebar,
                ViewKind::AccountManager => Icon::Members,
                ViewKind::Settings => Icon::Settings,
                ViewKind::Log => Icon::Log,
                ViewKind::NewTab => Icon::Plus,
                ViewKind::Notifications => Icon::Inbox,
                ViewKind::PrivacyDashboard => Icon::Shield,
                ViewKind::Tasks => Icon::Tasks,
                ViewKind::NetworkMap => Icon::Globe,
                ViewKind::ThemeEditor => Icon::Pencil,
            },
            PanelKind::Settings(_) | PanelKind::Manage(..) | PanelKind::Several(..) => {
                Icon::Settings
            }
            PanelKind::SpaceBrowser(_) => Icon::Home,
            PanelKind::Thread(..) | PanelKind::ThreadList(..) => Icon::Thread,
            PanelKind::Members(..) | PanelKind::Person(..) => Icon::Members,
            PanelKind::Search(..) => Icon::Search,
            PanelKind::Verification(_) => Icon::ShieldCheck,
            PanelKind::Source(..) => Icon::Source,
            PanelKind::RoomInfo(..) => Icon::Info,
            PanelKind::Timeline(..) | PanelKind::Event(..) | PanelKind::Kept(_) => Icon::Chat,
        };
        let name = format!("{of}-icon");
        div()
            .flex_none()
            .child(icon(sign, 14.).text_color(self.tokens.text_muted))
            .debug_selector(|| name)
    }

    /// The docks that views belong in, and the pinned panels, for
    /// [`Layout::close_plan`]: none for a close `asked` for in the tab's own
    /// menu, which closes a pinned one too.
    pub(super) fn close_plan(&self, what: Closing, asked: bool) -> kyubi_core::layout::ClosePlan {
        let pins: &[PanelId] = if asked {
            &[]
        } else {
            &self.session.loaded.pins
        };
        self.layout.close_plan(what, &ViewKind::homes(), pins)
    }
}
