// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `ctrl-c` in the place of `escape`
//! ([ui-and-keyboard.md, Ctrl+C for Escape](../../../../docs/ui-and-keyboard.md#ctrlc-for-escape),
//! D569): `app::Escape` presses `escape` where the keyboard is, so that
//! whatever `escape` does there, kyubi's or a library's, the easier key does
//! too. Where `ctrl-c` copies, it still copies what there is to copy.

use gpui::{Context, OperatingSystem, Window};
use gpui_base::TextSelection;

use super::{PanelKind, Workspace, held_keys, text_select};

impl Workspace {
    /// `app::Escape`.
    pub(crate) fn press_escape(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        {
            let held = self.held_keys.borrow();
            // One press is one `escape`, and one that broke off a sequence
            // has done what it was for.
            if held.repeats() || held.went_astray(None) {
                return;
            }
        }
        // macOS copies with `cmd-c`.
        let copies = cx.platform_info().os != OperatingSystem::Mac
            && if Self::has_modes(cx) {
                text_select::selecting(window, cx)
            } else {
                self.has_copy(window, cx)
            };
        if copies {
            if Self::has_modes(cx) {
                // The next press is `escape`.
                window.defer(cx, TextSelection::clear);
            }
            // The binding below this one is the copy's.
            cx.propagate();
            return;
        }
        held_keys::press_escape(&self.held_keys, window, cx);
    }

    /// Whether the window's copy has something to copy: selected text, or the
    /// selected message where the keys act on messages.
    pub(super) fn has_copy(&self, window: &mut Window, cx: &mut gpui::App) -> bool {
        text_select::selecting(window, cx) || self.on_a_message() || self.viewer.is_some()
    }

    /// Whether the keys act on a selected message.
    pub(super) fn on_a_message(&self) -> bool {
        let panel = self.layout.focused_panel();
        self.selection_shown(panel.raw())
            && matches!(self.panel_kind(panel), PanelKind::Timeline(..))
    }
}
