// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keeping a preview (D99), and going back to panels: the one closed last
//! (LT-34) and the ones that had focus before (LT-35)
//! ([ui-and-keyboard.md, Layout edit operations](../../../../docs/ui-and-keyboard.md#layout-edit-operations)).
//!
//! The core keeps both lists and says which panel comes back and where. The
//! accounts' actors stop what no panel shows, so a panel that comes back
//! has its own account's actor, and no other (D11), asked for it again.

use gpui::{Context, Window};
use kyubi_core::layout::{EditError, Layout, PanelId, Region};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::threads::ThreadCommand;

use super::{PanelKind, Workspace};
use crate::views::ViewKind;

impl Workspace {
    /// `panel::KeepOpen`: keeps the preview numbered `raw`, or else the
    /// focused one, or from the navigator the preview it shows.
    pub(super) fn keep_open(&mut self, raw: Option<u64>, cx: &mut Context<'_, Self>) {
        match self.preview_to_keep(raw) {
            Some(panel) => {
                self.status = None;
                self.keep_preview(panel.raw(), cx);
            }
            None => self.status = Some("Refused: there is no preview to keep".into()),
        }
        cx.notify();
    }

    /// The panel [`Self::keep_open`] keeps.
    pub(super) fn preview_to_keep(&self, raw: Option<u64>) -> Option<PanelId> {
        let focused = self.layout.focused_panel();
        match raw {
            Some(raw) => self.panel_numbered(raw),
            None if self.layout.is_preview(focused) => Some(focused),
            None if self.panel_kind(focused) == PanelKind::View(ViewKind::Navigator) => self
                .layout
                .panels()
                .into_iter()
                .find(|p| self.layout.is_preview(*p)),
            None => None,
        }
    }

    /// Makes the preview numbered `raw` an ordinary tab. Any other panel
    /// stays as it is. Focus does not move, so a draft being typed is not
    /// interrupted.
    pub(super) fn keep_preview(&mut self, raw: u64, cx: &mut Context<'_, Self>) {
        let preview = self
            .panel_numbered(raw)
            .filter(|p| self.layout.is_preview(*p));
        if let Some(panel) = preview
            && self.layout.pin_preview(panel).is_ok()
        {
            self.layout_changed(cx);
            cx.notify();
        }
    }

    /// `workspace::ReopenClosed`.
    pub(super) fn reopen_closed(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.bring_back(window, cx, |l| l.reopen_closed().map(Some));
    }

    /// `workspace::JumpBack` and `JumpForward`.
    pub(super) fn jump(&mut self, back: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.bring_back(window, cx, |l| l.jump(back));
    }

    /// Runs an edit that focuses a panel or makes it again, and has a panel
    /// made again show what it showed.
    fn bring_back(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        f: impl FnOnce(&mut Layout) -> Result<Option<PanelId>, EditError>,
    ) {
        let before = self.layout.panels();
        let mut answer = None;
        self.edit(window, cx, |l| {
            answer = Some(f(l)?);
            Ok(())
        });
        match answer {
            Some(Some(panel)) if !before.contains(&panel) => self.revive(panel, cx),
            Some(None) => {
                self.status = Some("Refused: there is no panel that way to go to".into());
                cx.notify();
            }
            // Focused, or the core refused and the status line says why.
            _ => {}
        }
    }

    /// Asks for what `panel`, which came back, shows.
    pub(super) fn revive(&mut self, panel: PanelId, cx: &mut Context<'_, Self>) {
        let Some(context) = self.layout.facts(panel).map(|f| f.context.raw()) else {
            return;
        };
        // A restored panel that waits for its account and came back (undo,
        // reopen) after the account answered is asked about again (D110).
        if let Some(account) = self
            .session
            .kept
            .get(&context)
            .filter(|k| k.why == super::session_plan::Held::Waiting)
            .and_then(|k| k.account)
        {
            return self.ask_finds(Some(account), cx);
        }
        // An event panel and a space browser are forgotten when they close,
        // so they are made again from what is kept of them.
        self.revive_focused(context, cx);
        self.revive_browser(context, cx);
        // What a module shows is asked for only while the module is on for
        // the account, as when the panel was opened.
        if let PanelKind::Thread(account, ..) | PanelKind::ThreadList(account, _) =
            self.panel_kind(panel)
            && self
                .features
                .account_active(account, super::timeline_view::THREADS)
                != Some(true)
        {
            return self.refuse("Refused: threads are not on for this account", cx);
        }
        let thread = |command| Command::Threads(command);
        let (account, command) = match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => return self.ask_timeline(account, room, cx),
            PanelKind::Members(account, room) => return self.follow_members(account, room, cx),
            PanelKind::Thread(account, room, key) => {
                (account, thread(ThreadCommand::Open { room, thread: key }))
            }
            PanelKind::ThreadList(account, room) => {
                (account, thread(ThreadCommand::OpenList { room }))
            }
            _ => return,
        };
        if let Some(model) = self.accounts.get(account) {
            let _sent = model.handle.command(command);
        }
    }

    /// Asks `account`'s actor, and no other, to stream `room` (D11, D38).
    pub(super) fn ask_timeline(
        &mut self,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        // A room the account has yet to join shows its invitation.
        if self.timeline_waits(account, room) {
            return;
        }
        if let Some(model) = self.accounts.get(account) {
            self.features
                .open_timeline(account, &model.handle, room, cx);
        }
    }

    /// `workspace::FocusGroup`: focuses the centre's group at place `nth`,
    /// from 1, in reading order.
    pub(super) fn focus_nth_group(
        &mut self,
        nth: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let groups = self.layout.reading_order(Region::Centre);
        let Some(group) = nth.checked_sub(1).and_then(|i| groups.get(i)).copied() else {
            self.status = Some("Refused: no group has that place".into());
            cx.notify();
            return;
        };
        self.edit(window, cx, |l| l.focus_group(group));
    }

    /// `tab_group::ActivateTab`: brings forward the focused group's tab at
    /// place `nth`, from 1. The core's `activate` refuses a place the group
    /// does not have, 0 included (LT-2).
    pub(super) fn activate_nth_tab(
        &mut self,
        nth: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let group = self.layout.focus();
        let index = nth.checked_sub(1).unwrap_or(usize::MAX);
        self.edit(window, cx, |l| l.activate(group, index));
    }
}
