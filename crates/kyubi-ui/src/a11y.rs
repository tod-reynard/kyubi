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

use gpui::{Action, App, FocusHandle, KeybindingKeystroke, OperatingSystem, SharedString, Window};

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
    Some(keys_text(binding.keystrokes(), cx.platform_info().os).into())
}

/// Keystrokes as the key map and the documentation write them, `ctrl-w v`,
/// on every OS. Not GPUI's `display`, which writes a letter as its key cap
/// does (`ctrl-W`) and, on macOS, a modifier or a named key as its symbol
/// (`^H`, `⌘T`, `↑`): the start panel named `^H J K L` there while the
/// automation endpoint's action list said `ctrl-h` (bug B16).
fn keys_text(strokes: &[KeybindingKeystroke], os: OperatingSystem) -> String {
    strokes
        .iter()
        .map(|k| k.unparse(os))
        .collect::<Vec<_>>()
        .join(" ")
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

/// The mouse's counterpart of [`select_handler`]: a click dispatches the
/// same named actions, in the same order, and decides nothing (D25).
pub fn click_handler(
    panel: Option<u64>,
    action: Box<dyn Action>,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| {
        if let Some(panel) = panel {
            window.dispatch_action(Box::new(ActivatePanel { panel }), cx);
        }
        window.dispatch_action(action.boxed_clone(), cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui::{KeybindingKeystroke, Keystroke, OperatingSystem};

    use super::keys_text;

    /// Keys are written as the key map writes them, whatever the OS: a
    /// letter in lower case, a modifier and a named key by name.
    #[test]
    fn keys_are_written_as_the_key_map_writes_them() {
        let os_list = [
            OperatingSystem::Mac,
            OperatingSystem::Windows,
            OperatingSystem::Linux,
        ];
        for (keys, written) in [
            (&["ctrl-w", "v"][..], "ctrl-w v"),
            (&["ctrl-h"][..], "ctrl-h"),
            (&["shift-s"][..], "shift-s"),
            (&["alt-up"][..], "alt-up"),
            (&["enter"][..], "enter"),
            (&["ctrl--"][..], "ctrl--"),
            (&["]"][..], "]"),
        ] {
            let strokes: Vec<KeybindingKeystroke> = keys
                .iter()
                .map(|&k| {
                    KeybindingKeystroke::from_keystroke(Keystroke::parse(k).expect("a keystroke"))
                })
                .collect();
            for os in os_list {
                assert_eq!(keys_text(&strokes, os), written, "{os:?}");
            }
        }
        let command = Keystroke::parse("cmd-t").expect("a keystroke");
        let command = [KeybindingKeystroke::from_keystroke(command)];
        assert_eq!(keys_text(&command, OperatingSystem::Mac), "cmd-t");
    }
}
