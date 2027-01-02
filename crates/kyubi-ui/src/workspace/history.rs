// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keeping a preview (D99), and going back to panels: the one closed last
//! (LT-34) and the ones that had focus before (LT-35)
//! ([ui-and-keyboard.md, Layout edit operations](../../../../docs/ui-and-keyboard.md#layout-edit-operations)).
//!
//! The core keeps both lists and says which panel comes back and where. The
//! accounts' actors stop what no panel shows, so a panel that comes back
//! has its own account's actor, and no other (D11), asked for it again.

use gpui::{
    Context, IntoElement, MouseButton, MouseDownEvent, NavigationDirection, Styled as _, Window,
    canvas,
};
use kyubi_core::layout::{EditError, Layout, Link, NodeId, NodeView, OpenTarget, PanelId, Region};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::threads::ThreadCommand;

use super::page_turns::AskedBy;
use super::{PanelKind, Workspace};
use crate::settings_editor::EditorState;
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
            None if self.is_not_kept(focused) => Some(focused),
            None if self.panel_kind(focused) == PanelKind::View(ViewKind::Navigator) => self
                .layout
                .panels()
                .into_iter()
                .find(|p| self.layout.is_preview(*p)),
            None => None,
        }
    }

    /// Makes the preview numbered `raw`, or the view beside a room that
    /// would make way for the next, an ordinary tab, since the user asked
    /// for that; what they do in it asks [`Self::keep_used`]. Any
    /// other panel stays as it is. Focus does not move, so a draft being
    /// typed is not interrupted.
    pub(super) fn keep_preview(&mut self, raw: u64, cx: &mut Context<'_, Self>) {
        let preview = self.panel_numbered(raw).filter(|p| self.is_not_kept(*p));
        if let Some(panel) = preview
            && self.layout.pin_preview(panel).is_ok()
        {
            self.layout_changed(cx);
            cx.notify();
        }
    }

    /// `workspace::ReopenClosed`.
    pub(super) fn reopen_closed(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let _back = self.bring_back(window, cx, |l| l.reopen_closed().map(Some));
    }

    /// `workspace::JumpBack` and `JumpForward`. Whoever was typing can type
    /// on where the jump leads (D494).
    pub(super) fn jump(&mut self, back: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.holds_the_keys() {
            self.status = Some("Refused: finish what is open here first".into());
            cx.notify();
            return;
        }
        // First back to the message a jump in this room was made from (D521).
        if back && self.back_to_message(cx) {
            return;
        }
        let typing = self.composer_has_keys(self.layout.focused_panel(), window, cx);
        if self.go(back, window, cx) && typing {
            self.focus_composer_as_left(window, cx);
        }
    }

    /// Goes back or forward in the core's list. Where only asking makes a
    /// tab, a view that belongs beside a room comes back there (D961).
    fn go(&mut self, back: bool, window: &mut Window, cx: &mut Context<'_, Self>) -> bool {
        match self.place_of_jump(back, cx) {
            Some(place) => self.bring_back(window, cx, |l| l.jump_beside(back, place)),
            None => self.bring_back(window, cx, |l| l.jump(back)),
        }
    }

    /// The mouse's back button, or its forward button (D205). A room arrived
    /// at is ready to type in, as after a click on it; a jump that leads
    /// nowhere leaves the keys where they are.
    fn jump_by_mouse(&mut self, back: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.holds_the_keys() || (back && self.back_to_message(cx)) {
            return;
        }
        if self.go(back, window, cx) {
            self.focus_composer_as_left(window, cx);
        }
    }

    /// Whether something over the panels has the keys, or the focused panel
    /// has a dialog open. A jump would send what is typed on to a room, and
    /// drop the dialog of a preview it replaces. The account manager's
    /// dialogs are not counted: what is typed in them does not keep that
    /// view in place (D205).
    pub(super) fn holds_the_keys(&self) -> bool {
        self.has_over(self.layout.focused_panel().raw())
    }

    /// Whether something lies over all the panels, or over panel `panel`.
    pub(super) fn has_over(&self, panel: u64) -> bool {
        self.palette.is_some()
            || self.menu.is_some()
            || self.links.panel.is_some()
            || self.viewer.is_some()
            || self.quiet.dialog.is_some()
            || self.freeze_reports.is_some()
            || self.room_picker.is_some()
            || self.layout_list.is_some()
            || self.broadcasts.takes_keys()
            || self.hints.running()
            || self.navigator.create.is_some()
            || self.editors.get(&panel).is_some_and(EditorState::choosing)
            || self.asks_room_reset(panel)
            || self.reports.is_open(panel)
            || self.invites.is_open(panel)
            || self.poll_dialogs.is_open(panel)
            || self.buttons.forms.contains_key(&panel)
            || self.review_dialogs.dialogs.contains_key(&panel)
            || self.text_dialogs.is_open(panel)
            || self.own_words_dialogs.is_open(panel)
            || self.membership.question(panel).is_some()
            || self.room_commands.asks(panel)
            || self.acting.question(panel).is_some()
            || self.deleting.question(panel).is_some()
            || self.knocking.question(panel).is_some()
            || self.share_history.question(panel).is_some()
            || self.identity_asking(panel)
            || self.manage.busy(panel)
            || self.several_asks(self.layout.focused_panel())
            || (self.inbox.asking.is_some()
                && self.panel_kind(self.layout.focused_panel())
                    == PanelKind::View(ViewKind::Notifications))
            || self.edits.is_asking(panel)
            || self.emoji_picker.is_some()
            || self.quiet.dialog.is_some()
            || self.freeze_reports.is_some()
    }

    /// An element without size that has the mouse's side buttons go back and
    /// forward wherever in the window the pointer is (D205). It must be the
    /// first the window draws: its listener then hears the press before the
    /// panel under the pointer, which a press focuses, and stops it, since
    /// focusing a room there would write it into the jump list first.
    pub(super) fn side_buttons(cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let me = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    let MouseButton::Navigate(way) = event.button else {
                        return;
                    };
                    if !phase.capture() {
                        return;
                    }
                    cx.stop_propagation();
                    let back = matches!(way, NavigationDirection::Back);
                    let _gone = me.update(cx, |ws, cx| ws.jump_by_mouse(back, window, cx));
                });
            },
        )
        .absolute()
        .size_0()
    }

    /// Runs an edit that focuses a panel or makes it again, and has a panel
    /// made again show what it showed. Whether it led to a panel.
    fn bring_back(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        f: impl FnOnce(&mut Layout) -> Result<Option<PanelId>, EditError>,
    ) -> bool {
        let before = self.layout.panels();
        let mut answer = None;
        self.edit(window, cx, |l| {
            answer = Some(f(l)?);
            Ok(())
        });
        match answer {
            Some(Some(panel)) if !before.contains(&panel) => {
                self.revive(panel, AskedBy::Press, cx);
            }
            Some(None) => {
                self.status = Some("Refused: there is no panel that way to go to".into());
                cx.notify();
            }
            // Focused, or the core refused and the status line says why.
            _ => {}
        }
        matches!(answer, Some(Some(_)))
    }

    /// Asks for what `panel`, which came back, shows. `by` says when the
    /// homeserver is asked for a timeline (`page_turns.rs`).
    pub(super) fn revive(&mut self, panel: PanelId, by: AskedBy, cx: &mut Context<'_, Self>) {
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
            PanelKind::Timeline(account, room) => {
                return self.ask_timeline_by(account, room, by, cx);
            }
            PanelKind::Members(account, room) => return self.follow_members(account, room, cx),
            PanelKind::Manage(account, room) => return self.follow_manage(account, room),
            PanelKind::Thread(account, room, key) => {
                (account, thread(ThreadCommand::Open { room, thread: key }))
            }
            PanelKind::ThreadList(account, room) => return self.ask_thread_list(account, room),
            _ => return,
        };
        if let Some(model) = self.accounts.get(account) {
            let _sent = model.handle.command(command);
        }
    }

    /// `ask_timeline_by` for what no press asks for: the homeserver is
    /// asked in the account's turn.
    pub(super) fn ask_timeline(
        &mut self,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        self.ask_timeline_by(account, room, AskedBy::Later, cx);
    }

    /// Asks `account`'s actor, and no other, to stream `room` (D11, D38):
    /// what its store holds at once, and what the homeserver is asked for by
    /// `by` (`page_turns.rs`).
    pub(super) fn ask_timeline_by(
        &mut self,
        account: usize,
        room: RoomKey,
        by: AskedBy,
        cx: &mut Context<'_, Self>,
    ) {
        // A room the account has yet to join shows its invitation.
        if self.timeline_waits(account, room) {
            return;
        }
        if let Some(model) = self.accounts.get(account) {
            self.features
                .open_timeline(account, &model.handle, room, cx);
            match by {
                AskedBy::Press => self.fetch_at_press(account, cx),
                AskedBy::Later => self.timelines_changed(account, cx),
            }
        }
        self.read_rights(account, room, cx);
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

    /// The tab group whose tabs the tab keys choose among: the focused one,
    /// or from the navigator, which is alone in its dock (D94), the one its
    /// rooms open in (D860).
    pub(super) fn group_of_tabs(&self) -> NodeId {
        let panel = self.layout.focused_panel();
        (self.panel_kind(panel) == PanelKind::View(ViewKind::Navigator))
            .then(|| self.opens_in(panel))
            .flatten()
            .unwrap_or_else(|| self.layout.focus())
    }

    /// The tab group a room opened from `panel` goes to: the one its target
    /// link names, else the default one (D17).
    fn opens_in(&self, panel: PanelId) -> Option<NodeId> {
        let linked = self.layout.links().into_iter().find_map(|link| match link {
            Link::Target { from, to } if from == panel => Some(to),
            _ => None,
        });
        linked.or_else(|| match self.layout.default_target(panel)? {
            OpenTarget::Group(group) | OpenTarget::RightOf(group) => Some(group),
        })
    }

    /// The panel in front in the group of [`Self::opens_in`].
    pub(super) fn panel_beside(&self, panel: PanelId) -> Option<PanelId> {
        match self.layout.node(self.opens_in(panel)?)? {
            NodeView::TabGroup { panels, active, .. } => panels.get(active).copied(),
            NodeView::Split { .. } => None,
        }
    }

    /// `tab_group::NextTab` and `PrevTab`: brings forward the tab after or
    /// before the active one of [`Self::group_of_tabs`], and focuses it.
    pub(super) fn step_tab_in_view(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let group = self.group_of_tabs();
        self.changing_tab(window, cx, |this, window, cx| {
            this.edit(window, cx, |l| {
                l.activate_relative(group, forward)?;
                l.focus_group(group)
            });
        });
    }

    /// `tab_group::ActivateTab`: brings forward the tab at place `nth`, from
    /// 1, of [`Self::group_of_tabs`], and focuses it. The core's `activate`
    /// refuses a place the group does not have, 0 included (LT-2).
    pub(super) fn activate_nth_tab(
        &mut self,
        nth: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let group = self.group_of_tabs();
        let index = nth.checked_sub(1).unwrap_or(usize::MAX);
        self.changing_tab(window, cx, |this, window, cx| {
            this.edit(window, cx, |l| {
                l.activate(group, index)?;
                l.focus_group(group)
            });
        });
    }

    /// `tab_group::LastTab`: brings forward the last tab of
    /// [`Self::group_of_tabs`], and focuses it.
    pub(super) fn activate_last_tab(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let tabs = match self.layout.node(self.group_of_tabs()) {
            Some(NodeView::TabGroup { panels, .. }) => panels.len(),
            _ => 0,
        };
        self.activate_nth_tab(tabs, window, cx);
    }
}
