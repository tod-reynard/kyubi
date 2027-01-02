// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a workspace does because it is one of several behind one window
//! (D240, `crate::stage`): it comes forward and steps back, and while it is
//! behind, or the profile switcher is open over it, it takes nothing of the
//! window's: not the focus, the theme, the title, the capture exclusion or
//! the window's place.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, AsyncWindowContext, Context, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    WeakEntity, Window, div,
};
use kyubi_matrix::account::actor::AccountHandle;
use kyubi_matrix::storage::AcctId;

use super::session_file::Windows;
use super::status::StatusLine;
use super::{Workspace, threads};
use crate::at_rest::LastTouch;
use crate::emoji::faces::EmojiFaces as _;
use crate::stage::Stage;

/// Where a workspace stands.
pub(crate) struct Seat {
    /// The stage that holds it; none in a test of one workspace alone.
    pub(crate) stage: Option<WeakEntity<Stage>>,
    /// Its profile; none for the default.
    pub(crate) profile: Option<String>,
    /// The profile's number.
    pub(crate) number: u32,
    /// Whether it is what the window shows while no profile is active: it
    /// has no account, and its bar alone is drawn.
    pub(crate) resting: bool,
    /// The windows' file, which it saves its own entry in.
    pub(crate) windows: Rc<RefCell<Windows>>,
    /// When the window was last touched, which the stage hears of.
    pub(crate) touched: LastTouch,
}

impl Seat {
    /// The seat of a workspace that has the window to itself.
    pub(super) fn alone() -> Self {
        Self {
            stage: None,
            profile: None,
            number: 0,
            resting: false,
            windows: Rc::default(),
            touched: LastTouch::default(),
        }
    }
}

/// Runs an update from a task of a workspace, which may have stepped back
/// since the task began.
pub(super) trait InPlace {
    /// As `WeakEntity::update_in`, but a workspace that is behind another
    /// leaves the window's focus where it is. Every task of a workspace that
    /// needs its window goes through here.
    fn in_place<R>(
        &self,
        cx: &mut AsyncWindowContext,
        f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<'_, Workspace>) -> R,
    ) -> gpui::Result<R>;
}

impl InPlace for WeakEntity<Workspace> {
    fn in_place<R>(
        &self,
        cx: &mut AsyncWindowContext,
        f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<'_, Workspace>) -> R,
    ) -> gpui::Result<R> {
        self.update_in(cx, |this, window, cx| this.keeping_focus(window, cx, f))
    }
}

impl Workspace {
    /// Runs `f`, and gives the focus back to what had it if this workspace
    /// may not take it.
    pub(crate) fn keeping_focus<R>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        f: impl FnOnce(&mut Self, &mut Window, &mut Context<'_, Self>) -> R,
    ) -> R {
        let had = window.focused(cx);
        let done = f(self, window, cx);
        if !self.has_the_window()
            && let Some(had) = had
            && window.focused(cx).as_ref() != Some(&had)
        {
            window.focus(&had, cx);
        }
        done
    }

    /// The stage that holds it.
    pub(crate) fn stage(&self) -> Option<WeakEntity<Stage>> {
        self.stage.clone()
    }

    /// Whether the keys are this workspace's to give: it is the one shown,
    /// with no switcher open over it.
    pub(super) const fn has_the_window(&self) -> bool {
        self.shown && !self.covered
    }

    /// The profile switcher opened over the workspace, or closed.
    pub(crate) fn cover(&mut self, covered: bool) {
        self.covered = covered;
    }

    /// Whether the window is to be hidden from screen capture while this
    /// workspace is shown.
    pub(crate) fn capture_excluded(&self, cx: &gpui::App) -> bool {
        kyubi_core::capture::capture_exclusion(self.capture_read(cx))
    }

    /// `key` was let go in the window.
    pub(crate) fn key_released(&self, key: &gpui::Keystroke) {
        self.held_keys.borrow_mut().released(key);
    }

    /// The modifiers held in the window changed.
    pub(crate) fn key_modifiers_changed(&self) {
        self.held_keys.borrow_mut().modifiers_changed();
    }

    /// Gives the focus to the focused panel.
    pub(crate) fn give_focus(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.sync_focus(window, cx);
    }

    /// The workspace is the one the window shows from now on: it takes the
    /// window's theme, module host and focus. Capture exclusion waits
    /// for the stage, which knows what is still on screen.
    pub(crate) fn come_forward(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.shown = true;
        self.covered = false;
        self.held_keys.borrow_mut().forget();
        threads::register_host(window, cx.entity().downgrade(), cx);
        self.apply_appearance(window, cx);
        self.sync_focus(window, cx);
        self.open_state_changed(cx);
        self.window_activity(window, cx);
        self.network_map_come_forward(cx);
        cx.notify();
    }

    /// Another workspace takes the window. What was open over this one
    /// closes, its typing notice ends, its sound is paused, and its layout is
    /// saved with the window's place as it is now.
    pub(crate) fn step_back(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.see_window(window, cx);
        self.end_presence();
        self.leave_room();
        self.hand_back_first_hidden(cx);
        self.palette = None;
        let _ticks = self.end_list();
        self.menu = None;
        self.room_picker = None;
        self.emoji_picker = None;
        self.freeze_reports = None;
        self.layout_list = None;
        self.layout_list_back = None;
        self.viewer = None;
        self.pause_sound();
        drop(self.save_now(cx));
        self.quotes.step_back();
        self.motions.close();
        self.shown = false;
        self.covered = false;
        self.hide_addresses(cx);
        self.reconcile_circuits(cx);
        self.network_map_step_back(cx);
        self.follow_focus(cx);
        cx.notify();
    }

    /// The profile is being disconnected: its last layout is saved, and its
    /// accounts are handed over to be stopped.
    pub(crate) fn retire(&mut self, cx: &mut Context<'_, Self>) -> Vec<Arc<dyn AccountHandle>> {
        // Its accounts can be stopped a while from now.
        self.cut_tasks(cx);
        drop(self.save_now(cx));
        drop(self.save_drafts_now(cx));
        // Nothing of it is saved after this: its accounts stop, and what
        // they no longer answer must not read as gone from the layout.
        self.session.saving = super::session_plan::Saving::Off;
        self.rests.leave();
        self.viewer = None;
        self.media.sound = None;
        self.accounts
            .iter()
            .filter(|a| !a.removed)
            .map(|a| Arc::clone(&a.handle))
            .collect()
    }

    /// The account `profile::MoveAccount` means by `number`, by its index:
    /// that one, or the one selected in the focused account manager, or the
    /// one browsed.
    pub(crate) fn account_to_move(&self, number: Option<usize>) -> Option<usize> {
        let index = match number {
            Some(number) => number.checked_sub(1),
            None => self
                .manager_selection(self.layout.focused_panel().raw())
                .or(Some(self.nav.account)),
        };
        index.filter(|i| self.accounts.get(*i).is_some_and(|a| !a.removed))
    }

    /// What the switcher calls account `index`.
    pub(crate) fn account_title(&self, index: usize) -> crate::accounts::Text {
        crate::accounts::Text::new(|reader| {
            self.accounts
                .get(index)
                .map_or_else(String::new, |a| a.name(reader).to_owned())
        })
    }

    /// What the switcher calls account `acct`, while it is here.
    pub(crate) fn title_of_account(&self, acct: AcctId) -> Option<crate::accounts::Text> {
        let at = |a: &crate::accounts::AccountModel| !a.removed && a.acct == acct;
        self.accounts
            .iter()
            .position(at)
            .map(|index| self.account_title(index))
    }

    /// Lets go of account `index`, which moves to another profile (D242):
    /// its panels close, its slot is emptied as a removal empties it, and its
    /// handle is answered, for the actor to be stopped, with its network
    /// policy.
    pub(crate) fn part_with(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<(Arc<dyn AccountHandle>, kyubi_core::egress::NetworkPolicy)> {
        let raw = u32::try_from(index.checked_add(1)?).ok()?;
        let model = self.accounts.get(index).filter(|a| !a.removed)?;
        let parted = (Arc::clone(&model.handle), model.policy);
        // The other profile's workspace reads them from the account.
        drop(self.save_drafts_now(cx));
        self.layout
            .close_account(kyubi_core::layout::AcctRef::new(raw))
            .ok()?;
        self.close_quiet_of(index, window, cx);
        self.empty_slot(index, cx);
        self.layout_changed(cx);
        self.sync_focus(window, cx);
        drop(self.save_now(cx));
        self.data_revision += 1;
        cx.notify();
        Some(parted)
    }

    /// Whether an account of it is being added, read, reconnected or
    /// removed, which
    /// disconnecting it would leave running or half done.
    pub(crate) fn changes_accounts(&self) -> bool {
        self.pending_logins > 0 || self.removal.pending > 0 || self.reroutes.any()
    }

    /// Whether account `acct` can be signed out and removed now: nothing
    /// else is asked about it or done with it that would refuse that.
    pub(crate) fn may_leave(&self, acct: AcctId) -> bool {
        let at = |a: &crate::accounts::AccountModel| !a.removed && a.acct == acct;
        self.accounts
            .iter()
            .position(at)
            .is_some_and(|index| !self.reroutes.runs(index) && !self.deed_of(index))
    }

    /// The theme's colours it draws with.
    pub(crate) fn tokens(&self) -> crate::theme::Tokens {
        self.tokens.clone()
    }

    /// What the window shows while no profile is active: its bar, over
    /// nothing. The stage lays the list of profiles over it.
    pub(super) fn render_resting(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        self.frames = self.frames.wrapping_add(1);
        self.window_units = super::window_units(window);
        self.hints.begin_frame(window, cx);
        self.read_frame_keys(window, cx);
        let t = self.tokens.clone();
        div()
            .id("workspace")
            .role(Role::Application)
            .aria_label("Kyubi")
            .size_full()
            .flex()
            .flex_col()
            .bg(t.background)
            .text_color(t.text)
            .font_family(crate::theme::fonts::interface())
            .emoji_faces()
            .text_size(crate::theme::scaled(crate::theme::TEXT))
            .child(self.render_window_bar(window, cx))
            .into_any_element()
    }

    /// The unread messages of its accounts that notify, as the window's title
    /// counts them: one that several accounts are in once (D1240).
    pub(crate) fn mentions(&self) -> u64 {
        self.unread_total()
    }

    /// What the stage has to say, in the status line: that something
    /// `failed`, a refusal by its first word, or neither.
    pub(crate) fn stage_says(
        &mut self,
        text: SharedString,
        failed: bool,
        cx: &mut Context<'_, Self>,
    ) {
        self.status = Some(if failed {
            StatusLine::failed(text)
        } else {
            text.into()
        });
        self.data_revision += 1;
        cx.notify();
    }

    /// Another workspace of the window wrote a setting, which may be one of
    /// every profile's: what does not touch the window is read again, and the
    /// accounts read theirs. The rest is read when the workspace comes
    /// forward. A view that writes a setting of the accounts alone calls it
    /// too.
    pub(crate) fn settings_written_elsewhere(&mut self, cx: &mut Context<'_, Self>) {
        self.refresh_markers(cx);
        self.notifications_settings_changed(cx);
        self.refresh_features(cx);
        self.network_map_settings_changed(cx);
    }
}
