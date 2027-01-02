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
//!
//! It also holds what makes an element pressable, [`Pressable`]: its
//! `accessibility_id`, its click handler and a hint target that records
//! where the element is drawn, so that hint mode and the accessibility
//! contract describe the same set of elements
//! ([D122](../../docs/architecture.md#decision-records)). A control made
//! pressable through it gets a hint with no further work.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    Action, App, BorderStyle, Bounds, ClickEvent, Entity, FocusHandle, Focusable, Global, Hsla,
    IntoElement, KeybindingKeystroke, OperatingSystem, ParentElement, Pixels, SharedString,
    StatefulInteractiveElement, Styled, Window, WindowId, canvas, outline, px,
};

use crate::accounts::CopyPlain;
use crate::actions::ActivatePanel;
use crate::theme::shape::{second_line, sunken_edges};
use crate::theme::{FOCUS, OUTLINE, RADIUS_CONTROL, Tokens, scaled};

/// What pressing an element does: what its click handler does.
pub type Press = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// An element's alternative to a press, which hint mode runs for a label
/// whose last letter is typed with `shift` (D122): opening in a split.
pub type Alternative = Rc<dyn Fn(&mut Window, &mut App)>;

/// One pressable element as the last frame drew it.
#[derive(Clone)]
pub struct Pressed {
    /// Its `accessibility_id`, which names no Matrix identifier (D25).
    pub id: SharedString,
    /// The part of it the window shows, in window pixels.
    pub bounds: Bounds<Pixels>,
    /// What a click on it does.
    pub press: Press,
    /// What it does in a split, where it has a split.
    pub split: Option<Alternative>,
}

impl std::fmt::Debug for Pressed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pressed")
            .field("id", &self.id)
            .field("bounds", &self.bounds)
            .field("split", &self.split.is_some())
            .finish_non_exhaustive()
    }
}

/// The pressable elements each window drew in its last frame: hint mode's
/// targets (D122). A frame's first render clears its window's list, and
/// each element adds itself during prepaint.
#[derive(Default)]
pub struct Pressables(HashMap<WindowId, Vec<Pressed>>);

impl Global for Pressables {}

impl Pressables {
    /// Forgets `window`'s last frame; this frame records its own.
    pub fn begin_frame(window: &Window, cx: &mut App) {
        let id = window.window_handle().window_id();
        cx.default_global::<Self>().0.insert(id, Vec::new());
    }

    /// The pressable elements `window`'s last frame drew, in the order it
    /// drew them.
    pub fn drawn(window: &Window, cx: &App) -> Vec<Pressed> {
        let id = window.window_handle().window_id();
        cx.try_global::<Self>()
            .and_then(|all| all.0.get(&id))
            .cloned()
            .unwrap_or_default()
    }

    /// Records `pressed` with the part of its bounds the window shows
    /// where it is drawn, as the content mask clips it: nothing when a
    /// scrolled list or a panel's edge hides all of it.
    pub fn record(window: &Window, cx: &mut App, mut pressed: Pressed) {
        let shown = pressed.bounds.intersect(&window.content_mask().bounds);
        if shown.size.width <= px(0.) || shown.size.height <= px(0.) {
            return;
        }
        pressed.bounds = shown;
        let id = window.window_handle().window_id();
        cx.default_global::<Self>()
            .0
            .entry(id)
            .or_default()
            .push(pressed);
    }
}

/// An invisible element that records its parent as a pressable element
/// during prepaint, with the parent's bounds: the parent's first child or
/// its last, as it suits, since it takes no room.
pub fn hint_target(
    id: impl Into<SharedString>,
    press: Press,
    split: Option<Alternative>,
) -> impl IntoElement {
    let id = id.into();
    canvas(
        move |bounds, window, cx| {
            Pressables::record(
                window,
                cx,
                Pressed {
                    id,
                    bounds,
                    press,
                    split,
                },
            );
        },
        |_bounds, (), _window, _cx| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A hint target for a text field: a press focuses `focus`, as a click in
/// the field does. Its parent is the field's own box.
pub fn field_target(id: impl Into<SharedString>, focus: FocusHandle) -> impl IntoElement {
    let press: Press = Rc::new(move |_, window, cx| window.focus(&focus, cx));
    hint_target(id, press, None)
}

/// The border of a text field, with the edges of one that is sunk in where
/// the theme raises those of buttons: while the field has the keys the theme's
/// `ring`, as every other field has it, which is quiet where the mouse put
/// the focus there (D495), else a quiet line. Its parent is the field's own box,
/// which draws no border itself, since GPUI would draw that one over it.
/// It is painted by where the focus is then, so the box needs no state.
pub fn field_border<F: Focusable>(field: &Entity<F>, t: &Tokens) -> impl IntoElement {
    let field = field.clone();
    let (idle, focus) = (t.divider, t.focus_ring);
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let keyed = field.read(cx).focus_handle(cx).is_focused(window);
            let ring = gpui_component::Theme::global(cx).colors.ring;
            let color = if keyed { ring } else { idle };
            // No rounder than the field is high, as GPUI holds an element's own.
            let corners = gpui::Corners::all(RADIUS_CONTROL.to_pixels(window.rem_size()))
                .clamp_radii_for_quad_size(bounds.size);
            let line = if color == focus { FOCUS } else { OUTLINE }.thick();
            window.paint_inset_shadows(bounds, corners, &sunken_edges());
            window.paint_quad(
                outline(bounds, color, BorderStyle::Solid)
                    .corner_radii(corners)
                    .border_widths(line),
            );
            if let Some(ink) = second_line().filter(|_| color == focus) {
                let inside = bounds.inset(line);
                let corners = gpui::Corners::all((corners.top_left - line).max(px(0.)));
                window.paint_quad(
                    outline(inside, ink, BorderStyle::Solid)
                        .corner_radii(corners.clamp_radii_for_quad_size(inside.size))
                        .border_widths(px(1.)),
                );
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The focus ring of a control that is no text field, a little way outside
/// it: drawn in `color` while `keys` has the focus and the last input was a
/// key, as after `tab`. The control draws no other outline that could be
/// taken for it. The ring's parent is the control itself, positioned
/// `relative`.
pub fn ring_around(keys: &FocusHandle, color: Hsla) -> impl IntoElement {
    let keys = keys.clone();
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            if !keys.is_focused(window) || !window.last_input_was_keyboard() {
                return;
            }
            let rem = window.rem_size();
            let around = scaled(3.).to_pixels(rem);
            let corners = RADIUS_CONTROL.to_pixels(rem) + around;
            window.paint_quad(
                outline(bounds.dilate(around), color, BorderStyle::Solid)
                    .corner_radii(corners)
                    .border_widths(scaled(1.5).to_pixels(rem)),
            );
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// What makes an element pressable (D25, D122): its `accessibility_id`, a
/// click handler, and a hint target that runs the same handler. The role
/// and the label stay the element's own calls.
pub trait Pressable: StatefulInteractiveElement + ParentElement + Sized {
    /// `id` names the element to accessibility clients and to hint mode;
    /// `press` is what a click and a completed hint do.
    #[must_use]
    fn pressable(
        self,
        id: impl Into<SharedString>,
        press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.pressed_as(id.into(), Rc::new(press), None)
    }

    /// As [`Pressable::pressable`], with what the element does in a split,
    /// which hint mode runs for a label finished with `shift`.
    #[must_use]
    fn pressable_or_split(
        self,
        id: impl Into<SharedString>,
        press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        split: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.pressed_as(id.into(), Rc::new(press), Some(Rc::new(split)))
    }

    /// An element with a selected state that a press selects: the
    /// accessibility Click ([`select_handler`]), a click
    /// ([`click_handler`]) and a hint all bring `panel` forward and then
    /// dispatch `action`.
    #[must_use]
    fn selectable(
        self,
        id: impl Into<SharedString>,
        panel: Option<u64>,
        action: Box<dyn Action>,
    ) -> Self {
        self.on_a11y_action(
            gpui::AccessibleAction::Click,
            select_handler(panel, action.boxed_clone()),
        )
        .pressable(id, click_handler(panel, action))
    }

    /// Whether the keys are on this element of a list whose container keeps
    /// the focus: its selected state, and, when `chosen`, the claim to be
    /// the focused element (`aria_active_descendant`), without which a
    /// screen reader says nothing as the selection moves (B341). One
    /// element of a window may claim it in a frame; GPUI panics on a second
    /// in debug builds.
    #[must_use]
    fn keys_on(self, chosen: bool) -> Self {
        let this = self.aria_selected(chosen);
        if chosen {
            this.aria_active_descendant()
        } else {
            this
        }
    }

    /// The parts [`Pressable::pressable`] and its siblings share.
    #[must_use]
    fn pressed_as(self, id: SharedString, press: Press, split: Option<Alternative>) -> Self {
        let click = Rc::clone(&press);
        self.accessibility_id(id.clone())
            .on_click(move |event, window, cx| click(event, window, cx))
            .child(hint_target(id, press, split))
    }
}

impl<E: StatefulInteractiveElement + ParentElement> Pressable for E {}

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
    // The menus and the palette copy the selected message plain, which the key
    // does too while the message is what the keys are on.
    let key = CopyPlain::default();
    let message = action.partial_eq(&CopyPlain { message: true });
    let action = if message { &key } else { action };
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
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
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

    /// The files under `dir`, with their paths relative to `src/` written
    /// with `/`.
    fn sources(dir: &std::path::Path, under: &str, out: &mut Vec<(String, String)>) {
        let entries = std::fs::read_dir(dir).expect("the source directory");
        for entry in entries {
            let path = entry.expect("a directory entry").path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_owned();
            let relative = if under.is_empty() {
                name.clone()
            } else {
                format!("{under}/{name}")
            };
            if path.is_dir() {
                sources(&path, &relative, out);
            } else if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
            {
                let text = std::fs::read_to_string(&path).expect("a source file");
                out.push((relative, text));
            }
        }
    }

    /// An element drawn faint asks the theme how faint
    /// ([`crate::theme::Tokens::fade`]), so that a high-contrast theme draws
    /// it whole (D400): no other number is given to an element's `opacity`,
    /// but for what a drag leaves behind in its place.
    #[test]
    fn a_faded_element_asks_the_theme() {
        // Split, so that this file does not hold it.
        let needle = ["d.opa", "city("].concat();
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut all = Vec::new();
        sources(&src, "", &mut all);
        let mut seen = 0;
        for (path, text) in all {
            for (at, _) in text.match_indices(&needle) {
                let given = text.get(at + needle.len()..).unwrap_or_default();
                assert!(
                    given.starts_with("t.fade(")
                        || given.starts_with("SOURCE_OPACITY")
                        || given.starts_with("drag::SOURCE_OPACITY"),
                    "{path} fades an element in every theme"
                );
                seen += 1;
            }
        }
        assert!(seen >= 4, "the faded elements were read: {seen}");
    }

    /// Every click handler of `kyubi-ui` goes through `Pressable`, which
    /// makes its element a target of hint mode (D122): a raw `on_click`
    /// outside the tests is in the list below, with how many and why. A
    /// click on a stretch of a message's text is no element's
    /// (`workspace/rich_rows.rs`, `text_clicks`), and records its target
    /// itself.
    #[test]
    fn every_click_handler_is_a_hint_target() {
        const LISTED: [(&str, usize, &str); 7] = [
            ("a11y.rs", 1, "Pressable itself"),
            (
                "workspace/timeline_view.rs",
                2,
                "the lone room's grip, whose double click keeps a preview and which has no role; \
                 and a sender's avatar and name, which open the profile as `u` does",
            ),
            ("workspace/chrome.rs", 1, "the lone view's grip, likewise"),
            (
                "workspace/tick.rs",
                1,
                "the box of a list's row, which the keys tick too: a second label on every row \
                 would hide the first",
            ),
            (
                "workspace/dividers.rs",
                1,
                "a divider's handle, whose double click evens the split as `workspace::Equalize` does",
            ),
            (
                "workspace/manage_view.rs",
                1,
                "what stands around a line's controls, each of which is a target itself",
            ),
            (
                "workspace/several_view.rs",
                2,
                "likewise: a line's controls stand beside its name, or under it",
            ),
        ];
        // Split, so that this file does not hold it.
        let needle = [".on_", "click("].concat();
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut all = Vec::new();
        sources(&src, "", &mut all);
        assert!(all.len() > 50, "the sources were read: {}", all.len());
        for (path, text) in all {
            if path.ends_with("_tests.rs") || path.contains("tests/") || path.ends_with("tests.rs")
            {
                continue;
            }
            let found = text.matches(needle.as_str()).count();
            let listed = LISTED.iter().find(|(listed, ..)| *listed == path);
            let allowed = listed.map_or(0, |(_, count, _)| *count);
            assert_eq!(
                found, allowed,
                "{path}: a click handler outside `Pressable`"
            );
        }
    }
    /// GPUI draws an icon in the colour set on the icon itself and draws
    /// nothing without one: it takes none from what it stands in (B822). So
    /// each place that makes one names its colour there.
    #[test]
    fn every_icon_has_a_colour() {
        // Split, so that this file does not hold it.
        let needle = ["icon", "("].concat();
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut all = Vec::new();
        sources(&src, "", &mut all);
        let mut seen = 0;
        for (path, text) in all {
            if path.ends_with("tests.rs") || path.contains("tests/") || path == "assets.rs" {
                continue;
            }
            // A file's own tests draw nothing.
            let text = text
                .split("#[cfg(test)]\nmod tests {")
                .next()
                .unwrap_or_default();
            for (at, _) in text.match_indices(needle.as_str()) {
                let (before, call) = text.split_at(at);
                let line = before.lines().last().unwrap_or_default();
                let before = before.trim_end_matches("assets::");
                let own = before.ends_with(|c: char| c.is_alphanumeric() || "_.".contains(c));
                if own || before.ends_with("fn ") || line.trim_start().starts_with("//") {
                    continue;
                }
                seen += 1;
                // The calls on the icon, up to what is not one.
                let mut coloured = false;
                let mut rest = after_brackets(call);
                while let Some(call) = rest.trim_start().strip_prefix('.') {
                    coloured |= call.starts_with("text_color(");
                    rest = after_brackets(call);
                }
                let line = before.matches('\n').count() + 1;
                assert!(coloured, "{path}:{line}: an icon without a colour");
            }
        }
        assert!(seen > 50, "the icons were read: {seen}");
    }

    /// What follows the first brackets in `text` and all that is in them.
    fn after_brackets(text: &str) -> &str {
        let mut open = 0_usize;
        let end = text.find(|c: char| match c {
            '(' => {
                open += 1;
                false
            }
            ')' => {
                open = open.saturating_sub(1);
                open == 0
            }
            _ => false,
        });
        text.split_at(end.expect("brackets that close"))
            .1
            .strip_prefix(')')
            .unwrap_or_default()
    }
}
