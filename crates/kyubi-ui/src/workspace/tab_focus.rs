// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the keys go when another tab is shown (D964): to the part of it
//! that had them in the tab before, so that whoever was typing types on,
//! and to its composer where nothing had them. Which part it is, is
//! [`kyubi_core::tab_keys`]'s to say (TK-1 to TK-6); here it is read from
//! GPUI's focus and given to it.
//!
//! Every way to another tab comes through [`Workspace::changing_tab`]: a
//! click, the keys that step through tabs and those that name one, the
//! list of places, and a close, which shows another. What else leads to a
//! panel, such as a link or a click on a message, says itself what has the
//! keys there.

use gpui::{Context, Focusable as _, Window};
use kyubi_core::layout::PanelId;
use kyubi_core::tab_keys::{TabKeys, TabParts, keys_given, keys_left};

use super::Workspace;

/// What had the keys before a tab was gone to, for the tab gone to next.
#[derive(Debug, Default)]
pub(super) struct CameWith {
    /// The panel gone to, by its number.
    panel: u64,
    keys: Option<TabKeys>,
}

impl Workspace {
    /// Runs `go`, by which the user shows another tab, and then gives the
    /// keys to the part of the shown one that had them before. A tab that
    /// stays the shown one, as when one behind it closes, keeps them where
    /// they are.
    pub(super) fn changing_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        go: impl FnOnce(&mut Self, &mut Window, &mut Context<'_, Self>),
    ) {
        let was = self.layout.focused_panel();
        let now = self.keys_now(was, window, cx);
        let before = self
            .came_with
            .take()
            .filter(|came| came.panel == was.raw())
            .and_then(|came| came.keys);
        let left = keys_left(now, before, self.tab_parts(was));
        go(self, window, cx);
        let shown = self.layout.focused_panel();
        self.came_with = Some(CameWith {
            panel: shown.raw(),
            keys: left,
        });
        // A dialog, or a layer over the panels, has them.
        if self.holds_the_keys() || !self.focus_target(shown, cx).is_focused(window) {
            return;
        }
        // What had them in a tab that stays the shown one has them still.
        let given = if shown == was {
            now
        } else {
            keys_given(left, Self::has_modes(cx), self.tab_parts(shown))
        };
        self.give_keys_to(shown, given, window, cx);
    }

    /// Which part of the conversation `panel` shows has the keys.
    pub(super) fn keys_now(
        &self,
        panel: PanelId,
        window: &Window,
        cx: &gpui::App,
    ) -> Option<TabKeys> {
        let at = self.messages_at(panel)?;
        let composer = self.composer_at(at);
        if let Some(composer) = composer.filter(|c| c.read(cx).focus_handle(cx).is_focused(window))
        {
            return Some(if self.vim_commands(&composer) {
                TabKeys::Commands
            } else {
                TabKeys::Typing
            });
        }
        let list = self.active_sidebar(panel.raw());
        if list.is_some_and(|list| list.contains_focused(window, cx)) {
            return Some(TabKeys::List);
        }
        let own = self.focus_handles.get(&panel.raw());
        own.is_some_and(|own| own.is_focused(window))
            .then_some(TabKeys::Messages)
    }

    /// What `panel` has of the parts that can have the keys.
    fn tab_parts(&self, panel: PanelId) -> TabParts {
        let at = self.messages_at(panel);
        let writes = at.is_some_and(|at| {
            let waits = at.thread.is_none() && self.not_joined_yet(at.account, at.room);
            !waits && !self.is_out_of(panel) && !self.read_only_by_setting(panel)
        });
        TabParts {
            messages: at.is_some(),
            composer: writes,
            list: self.sidebar_list(panel.raw()).is_some(),
        }
    }

    /// Gives the keys of `panel`, which has the focus, to `part` of it.
    fn give_keys_to(
        &mut self,
        panel: PanelId,
        part: Option<TabKeys>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match part {
            // The panel's own rule has given them already.
            None => {}
            Some(TabKeys::Messages) => {
                self.activate_sidebar(panel.raw(), false);
                self.sync_focus(window, cx);
            }
            Some(TabKeys::List) => {
                self.activate_sidebar(panel.raw(), true);
                self.sync_focus(window, cx);
            }
            Some(TabKeys::Typing) => self.focus_composer(window, cx),
            Some(TabKeys::Commands) => {
                self.focus_composer_as_left(window, cx);
                self.vim_rests(panel, window, cx);
            }
        }
        cx.notify();
    }
}
