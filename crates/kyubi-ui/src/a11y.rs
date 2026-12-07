// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the accessibility tree needs beyond roles and labels
//! ([ui-and-keyboard.md](../../docs/ui-and-keyboard.md#accessibility)):
//! the binding in force for an element's action, as its
//! `aria_keyshortcuts`, and the accessibility Click handler behind an
//! element with a selected state.
//!
//! AccessKit turns UIA `SelectionItem.Select` (and AT-SPI's `click`) on
//! such an element into its Click action (`accesskit_windows` 0.34
//! `set_selected`). Without a handler of its own GPUI turns that into a
//! mouse click at the node's centre, which does nothing on an element with
//! no click handler; [`select_handler`] makes it dispatch a named action
//! instead (D25).

use gpui::{Action, App, FocusHandle, SharedString, Window};

use crate::actions::ActivatePanel;

/// The binding in force for `action` where `focus` is focused, as a screen
/// reader says it ("ctrl-w v"), or none when no binding reaches the action
/// there.
///
/// Not `Window::keystroke_text_for`: that answers the action's name for an
/// action no binding reaches, and it reads the context stack left at the
/// end of the last frame, which matched no context-bound binding (seen
/// 2026-12-06 with `tab_group::Close`). This reads the stack of `focus`'s
/// element in the last frame, as the automation endpoint's action list
/// does, so it is empty until that element has been drawn once.
pub fn shortcut(
    action: &dyn Action,
    focus: &FocusHandle,
    window: &Window,
    cx: &App,
) -> Option<SharedString> {
    let binding = window.highest_precedence_binding_for_action_in(action, focus)?;
    let os = cx.platform_info().os;
    let strokes: Vec<String> = binding
        .keystrokes()
        .iter()
        .map(|k| k.display(os).to_string())
        .collect();
    Some(strokes.join(" ").into())
}

/// The accessibility Click handler of an element with a selected state: it
/// brings `panel` forward with `tab_group::ActivatePanel`, where the
/// element is inside one, then dispatches `action`, each through the
/// window as a key binding would. Both are deferred and run in order; the
/// handler decides nothing.
pub fn select_handler(
    panel: Option<u64>,
    action: Box<dyn Action>,
) -> impl FnMut(Option<&accesskit::ActionData>, &mut Window, &mut App) + 'static {
    move |_, window, cx| {
        if let Some(panel) = panel {
            window.dispatch_action(Box::new(ActivatePanel { panel }), cx);
        }
        window.dispatch_action(action.boxed_clone(), cx);
    }
}
