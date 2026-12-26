// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Counts outside text (D563): `3 j` moves three rows on. In the `vim`
//! preset a digit that no binding takes is kept, and the next key is carried
//! out as often as it says if it moves. Any other key drops it, and so does
//! a press of a button. How the digits add up and how often is often enough
//! is `kyubi_core::vim`'s (VI-21).

use gpui::{Context, KeyDownEvent, KeystrokeEvent, Window};
use kyubi_core::vim;

use super::super::Workspace;

/// The actions that move, by their names without the namespace: each list
/// has its own.
const MOVES: [&str; 13] = [
    "SelectNext",
    "SelectPrev",
    "SelectNextRow",
    "SelectPrevRow",
    "ScrollDown",
    "ScrollUp",
    "HalfPageDown",
    "HalfPageUp",
    "PageDown",
    "PageUp",
    "PrevTab",
    "JumpBack",
    "JumpForward",
];

impl Workspace {
    /// A key that no binding took, wherever the focus is. Whether it is a
    /// digit of a count.
    pub(in crate::workspace) fn count_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let key = &event.keystroke;
        let m = &key.modifiers;
        if !Self::has_modes(cx) || m.control || m.alt || m.platform || m.function {
            return false;
        }
        let typed = key.key_char.as_deref().unwrap_or(&key.key);
        let mut chars = typed.chars();
        let (Some(digit), None) = (chars.next().and_then(|c| c.to_digit(10)), chars.next()) else {
            return false;
        };
        // In a text field it is typed.
        if window.context_stack().iter().any(|c| c.contains("Input")) {
            return false;
        }
        let count = vim::list_count(self.vim.count, digit);
        if count.is_none() {
            return false;
        }
        self.vim.count = count;
        cx.notify();
        true
    }

    /// A key was carried out, by `event.action` if a binding took it: with a
    /// count, one that moves is carried out as often as it says.
    pub(in crate::workspace) fn count_ends(
        &mut self,
        event: &KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // `shift` alone is a key too where a digit needs it.
        if self.vim.count.is_none() || event.keystroke.is_modifier_key() {
            return;
        }
        let count = self.vim.count.take();
        cx.notify();
        let Some(action) = &event.action else {
            return;
        };
        let name = action.name().rsplit("::").next().unwrap_or_default();
        if MOVES.contains(&name) {
            // The actions run in turn once this one is over.
            self.vim.counting = true;
            for _ in 1..vim::list_repeats(count) {
                window.dispatch_action(action.boxed_clone(), cx);
            }
            cx.defer_in(window, |this, _, _| this.vim.counting = false);
        }
    }

    /// The count, for a key that takes it as a place and not as how often:
    /// `3 g t` goes to the third tab.
    pub(in crate::workspace) fn count_as_place(&mut self) -> Option<usize> {
        usize::try_from(self.vim.count.take()?).ok()
    }

    /// Drops the count, as something else was done.
    pub(in crate::workspace) fn drop_count(&mut self) {
        self.vim.count = None;
    }
}
