// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Hint mode ([ui-and-keyboard.md, Hint mode](../../../../docs/ui-and-keyboard.md#hint-mode),
//! [D122](../../../../docs/architecture.md#decision-records)).
//!
//! Every element made pressable through `crate::a11y::Pressable` records
//! where it is drawn during prepaint, clipped to what the window shows, and
//! so does every tab group through [`Workspace::group_target`].
//! `secondary-j` (`hint::Start`) takes the targets of the last frame, and
//! `kyubi_core::keys::hint_labels` labels them (KT-4 to KT-7). An overlay
//! with the key context `HintMode` takes focus and hands every key-down
//! event to `kyubi_core::keys::hint_narrow` with the letters typed so far
//! (KT-8). A completed label does what a click on its target does: a press
//! inside a panel focuses that panel first, as the panel's own press does,
//! and then the target's click handler runs. A label whose last letter was
//! typed with `shift` runs the target's split instead, where it has one. A
//! cancel, the same start again (D1143) or a press of the mouse puts focus
//! back where it was. No shell code assigns or narrows a label.
//!
//! The labels are drawn from `controls.keyboard.hint_alphabet` as the focused
//! panel's scope resolves it: the profile of the account the panel is
//! bound to (D37), or the window's for a panel bound to none.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, FocusHandle, IntoElement, KeyDownEvent,
    KeyboardButton, KeyboardClickEvent, ParentElement, Pixels, Role, SharedString, Styled, Window,
    canvas, div, point, prelude::*, px, size,
};
use kyubi_core::keys::{HintKey, HintLabel, HintState, HintTarget, hint_labels, hint_narrow};
use kyubi_core::layout::{FilterPair, Link, NodeId, PanelId, SidebarEdit};
use kyubi_core::room_sidebar::SidebarList;

use super::{Workspace, node_name, room_sidebar};
use crate::a11y::{Pressables, Pressed};
use crate::snapshot::HintSnap;
use crate::theme::{RADIUS_SMALL, scaled};
use crate::views::ViewKind;

/// The alphabet when `controls.keyboard.hint_alphabet` cannot be read: the
/// setting's default (D122).
const DEFAULT_ALPHABET: &str = "asdfghjklqwertyuiop";

/// Hint mode's actions (D25).
pub mod actions {
    gpui::actions!(
        hint,
        [
            /// Label every visible element that can be pressed; typing a
            /// label does what a click on it does, and finishing the label
            /// with `shift` opens it in a split where it can be. Run again
            /// while the labels show, it takes them away.
            Start,
            /// Show hints that open their target in a split: as
            /// `hint::Start`, but running a target's "open in a split"
            /// variant where it has one, whatever the last letter.
            StartSplit,
        ]
    );
    gpui::actions!(
        link,
        [
            /// Label the tab groups; the chosen one becomes the focused
            /// panel's target.
            SetTarget,
            /// Label the tab groups; the chosen group's active panel's
            /// filter link to the focused panel is toggled.
            ToggleFilter,
        ]
    );
}

/// What a target does when its label is typed.
#[derive(Clone, Debug)]
pub(super) enum HintAction {
    /// Focus a tab group.
    Group(NodeId),
    /// Press an element, as a click on it does.
    Press(Pressed),
}

impl HintAction {
    /// The target as the snapshot names it, its `accessibility_id`: no
    /// Matrix identifier (D25).
    fn reference(&self) -> String {
        match self {
            Self::Group(group) => format!("kyubi.group.{}", node_name(*group)),
            Self::Press(pressed) => pressed.id.to_string(),
        }
    }
}

/// Which targets a start labels, and what completing one does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    All,
    Split,
    Target,
    Filter,
}

/// A running hint mode.
struct Active {
    mode: Mode,
    targets: Vec<(HintAction, Bounds<Pixels>)>,
    labels: Vec<HintLabel>,
    alphabet: Vec<u32>,
    typed: Vec<u32>,
    remaining: Vec<usize>,
    back: Option<FocusHandle>,
}

/// The tab groups, the panels and the member sidebars of one frame, as
/// prepaint records them.
#[derive(Default)]
struct Frame {
    groups: Vec<(NodeId, Bounds<Pixels>)>,
    panels: Vec<(PanelId, Bounds<Pixels>)>,
    sidebars: Vec<(u64, Bounds<Pixels>)>,
}

/// Hint mode's state in the workspace.
#[derive(Default)]
pub(super) struct HintUi {
    /// The tab groups and panels drawn in the last frame, as prepaint
    /// recorded them. The other targets are `crate::a11y::Pressables`'.
    seen: Rc<RefCell<Frame>>,
    active: Option<Active>,
    focus: Option<FocusHandle>,
}

impl HintUi {
    /// Forgets the last frame's targets; this frame records its own.
    pub(super) fn begin_frame(&self, window: &Window, cx: &mut gpui::App) {
        *self.seen.borrow_mut() = Frame::default();
        Pressables::begin_frame(window, cx);
    }

    /// Where the last frame drew panel `panel`.
    pub(super) fn panel_bounds(&self, panel: PanelId) -> Option<Bounds<Pixels>> {
        let seen = self.seen.borrow();
        let found = seen.panels.iter().find(|(p, _)| *p == panel);
        found.map(|(_, bounds)| *bounds)
    }

    /// The panel the last frame drew at `at`.
    pub(super) fn panel_at(&self, at: gpui::Point<Pixels>) -> Option<PanelId> {
        let seen = self.seen.borrow();
        let found = seen.panels.iter().rev().find(|(_, b)| b.contains(&at));
        found.map(|(panel, _)| *panel)
    }

    /// The labels on screen, for the snapshot.
    pub(super) fn running(&self) -> bool {
        self.active.is_some()
    }

    pub(super) fn snap(&self) -> Vec<HintSnap> {
        let Some(active) = &self.active else {
            return Vec::new();
        };
        active
            .remaining
            .iter()
            .filter_map(|&at| {
                let label = active.labels.get(at)?;
                let (action, _) = active.targets.get(label.source)?;
                Some(HintSnap {
                    label: letters(&label.label),
                    target: action.reference(),
                })
            })
            .collect()
    }
}

/// A label's letters as text.
fn letters(label: &[u32]) -> String {
    label.iter().filter_map(|&c| char::from_u32(c)).collect()
}

/// Whole pixels, as the core takes bounds.
pub(super) fn whole(value: Pixels) -> i64 {
    // Rounded and clamped first, so the cast keeps the value: a window is
    // far smaller than the clamp.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the value is rounded and clamped to plus or minus 2^24 before the cast"
    )]
    let pixels = f32::from(value).round().clamp(-16_777_216.0, 16_777_216.0) as i32;
    i64::from(pixels)
}

/// Where a tab group's label goes among every other target: a line's height
/// at the middle of the group, so that the group's tall extent neither
/// takes the place of its first tab's label nor joins every row beside it
/// into one row of reading order (KT-19).
fn group_spot(bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    let middle = bounds.center();
    Bounds::new(point(middle.x, middle.y - px(8.)), size(px(16.), px(16.)))
}

/// The area of `bounds`, to find the innermost of the panels a point is in.
fn area(bounds: &Bounds<Pixels>) -> f32 {
    f32::from(bounds.size.width) * f32::from(bounds.size.height)
}

/// The key a key-down event is to hint mode, if it is one, and whether it
/// came with `shift`. A letter matches the alphabet without regard to case
/// (D122): one the alphabet does not hold as typed is taken in lower case.
/// A chord with `ctrl`, `alt`, `cmd` or `fn` is no key of hint mode's.
fn hint_key(event: &KeyDownEvent, alphabet: &[u32]) -> Option<(HintKey, bool)> {
    let stroke = &event.keystroke;
    let held = &stroke.modifiers;
    if held.control || held.alt || held.platform || held.function {
        return None;
    }
    let key = match stroke.key.as_str() {
        "escape" => HintKey::Escape,
        "backspace" => HintKey::Backspace,
        _ => {
            let typed = stroke.key_char.as_deref().unwrap_or(stroke.key.as_str());
            let mut chars = typed.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else {
                return None;
            };
            let as_typed = u32::from(c);
            let mut lower = c.to_lowercase();
            let letter = match (lower.next(), lower.next()) {
                (Some(small), None) if !alphabet.contains(&as_typed) => u32::from(small),
                _ => as_typed,
            };
            HintKey::Letter(letter)
        }
    };
    Some((key, held.shift))
}

impl Workspace {
    /// An invisible element that records group `group`'s bounds during
    /// prepaint. Its parent is the group's own box.
    pub(super) fn group_target(&self, group: NodeId) -> impl IntoElement {
        let seen = Rc::clone(&self.hints.seen);
        canvas(
            move |bounds, _window, _cx| seen.borrow_mut().groups.push((group, bounds)),
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// An invisible element that records panel `panel`'s bounds during
    /// prepaint, so that a completed hint inside it focuses it as a press
    /// there does. Its parent is the panel's own box.
    pub(super) fn panel_area(&self, panel: PanelId) -> impl IntoElement {
        let seen = Rc::clone(&self.hints.seen);
        canvas(
            move |bounds, _window, _cx| seen.borrow_mut().panels.push((panel, bounds)),
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// An invisible element that records the bounds of timeline panel
    /// `panel`'s sidebar during prepaint, so that a completed hint
    /// inside it gives the sidebar the panel's keys, as a press there does.
    /// Its parent is the sidebar's own box.
    pub(super) fn sidebar_area(&self, panel: u64) -> impl IntoElement {
        let seen = Rc::clone(&self.hints.seen);
        canvas(
            move |bounds, _window, _cx| seen.borrow_mut().sidebars.push((panel, bounds)),
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// `controls.keyboard.hint_alphabet` of the focused panel's scope, as code
    /// points: the setting is a profile's (configuration.md), so it is read
    /// in the profile of the account the panel is bound to (D37), or in the
    /// window's for a panel bound to none. The default when the setting
    /// cannot be read.
    fn hint_alphabet(&self, cx: &gpui::App) -> Vec<u32> {
        let read = self
            .window_settings::<kyubi_settings::groups::Keyboard>(cx)
            .map(|keyboard| keyboard.hint_alphabet);
        read.as_deref()
            .unwrap_or(DEFAULT_ALPHABET)
            .chars()
            .map(u32::from)
            .collect()
    }

    /// The settings of group `G`, one a profile may hold, for the focused
    /// panel: of the profile of the account the panel is bound to (D37), or
    /// of the window's for a panel bound to none. `None` when they cannot be
    /// read.
    pub(super) fn window_settings<G: kyubi_settings::Setting>(&self, cx: &gpui::App) -> Option<G> {
        let profile = self
            .panel_account(self.layout.focused_panel())
            .and_then(|account| self.accounts.get(account))
            .filter(|model| !model.removed)
            .map_or(self.window_profile(), |model| model.profile.as_str());
        cx.try_global::<crate::settings::SettingsGlobal>()?
            .0
            .stack(&kyubi_settings::store::Context::Window { profile })
            .and_then(|stack| stack.group::<G>())
            .ok()
    }

    /// The targets a start in `mode` labels, from the last frame: the tab
    /// groups, and for `hint::Start` and `hint::StartSplit` every element
    /// that can be pressed too.
    fn hint_targets(
        &self,
        mode: Mode,
        window: &Window,
        cx: &gpui::App,
    ) -> Vec<(HintAction, Bounds<Pixels>)> {
        // No link names the navigator's sidebar (D94), so it is no target.
        let sidebar = self.layout.sidebar(ViewKind::Navigator.key());
        let groups = self.hints.seen.borrow().groups.clone();
        let groups = groups.into_iter().filter(|(group, _)| match mode {
            Mode::All | Mode::Split | Mode::Filter => true,
            Mode::Target => Some(*group) != sidebar,
        });
        match mode {
            Mode::Target | Mode::Filter => groups
                .map(|(group, bounds)| (HintAction::Group(group), bounds))
                .collect(),
            Mode::All | Mode::Split => groups
                .map(|(group, bounds)| (HintAction::Group(group), group_spot(bounds)))
                .chain(Pressables::drawn(window, cx).into_iter().map(|pressed| {
                    let bounds = pressed.bounds;
                    (HintAction::Press(pressed), bounds)
                }))
                .collect(),
        }
    }

    /// `hint::Start`, `hint::StartSplit`, `link::SetTarget` and
    /// `link::ToggleFilter`: labels the last frame's targets, or where the
    /// same start already did, ends that as `escape` does (D1143).
    fn start_hints(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<'_, Self>) {
        let running = self.hints.active.as_ref();
        if running.is_some_and(|running| running.mode == mode) {
            return self.cancel_hints(window, cx);
        }
        // Over the media viewer the labels are its own elements', and there
        // is no group to choose.
        let in_viewer = self.viewer.is_some();
        let chooses = matches!(mode, Mode::Target | Mode::Filter);
        if (chooses || self.emoji_picker.is_some()) && self.viewer_covers(cx) {
            return;
        }
        let mut targets = self.hint_targets(mode, window, cx);
        if in_viewer {
            targets.retain(|(action, _)| match action {
                HintAction::Press(pressed) => super::media_viewer::holds(&pressed.id),
                HintAction::Group(_) => false,
            });
        }
        let places: Vec<HintTarget> = targets
            .iter()
            .enumerate()
            .map(|(at, (_, bounds))| HintTarget {
                id: at as u64,
                left: whole(bounds.origin.x),
                top: whole(bounds.origin.y),
                // The row a target reads in is the core's (KT-19).
                bottom: whole(bounds.origin.y + bounds.size.height),
            })
            .collect();
        let alphabet = self.hint_alphabet(cx);
        let Ok(labels) = hint_labels(&places, &alphabet) else {
            self.status =
                Some("Refused: controls.keyboard.hint_alphabet needs two different letters".into());
            cx.notify();
            return;
        };
        if labels.is_empty() {
            self.status = Some("Refused: nothing here can be pressed".into());
            cx.notify();
            return;
        }
        // Started another way while it runs, hint mode goes back where the first
        // start came from, not to its own element, which an end stops
        // drawing (B68).
        let back = match self.hints.active.as_ref() {
            Some(running) => running.back.clone(),
            None => window.focused(cx),
        };
        let remaining = (0..labels.len()).collect();
        self.hints.active = Some(Active {
            mode,
            targets,
            labels,
            alphabet,
            typed: Vec::new(),
            remaining,
            back,
        });
        let handle = self
            .hints
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        window.focus(&handle, cx);
        cx.notify();
    }

    /// A key while hint mode runs: the core narrows the labels.
    fn hint_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.stop_propagation();
        let Some(active) = self.hints.active.as_mut() else {
            return;
        };
        let Some((key, shift)) = hint_key(event, &active.alphabet) else {
            return;
        };
        match hint_narrow(&active.labels, &active.typed, key) {
            HintState::Narrowed { typed, remaining } => {
                active.typed = typed;
                active.remaining = remaining;
                cx.notify();
            }
            HintState::Completed { target } => {
                let Some(active) = self.hints.active.take() else {
                    return;
                };
                // Focus goes back where hint mode began, as if it had not
                // run, before the target acts: the overlay that had it is
                // not drawn again.
                if let Some(back) = &active.back {
                    self.leave_hints(back, window, cx);
                }
                let chosen = usize::try_from(target)
                    .ok()
                    .and_then(|at| active.targets.get(at))
                    .map(|(action, _)| action.clone());
                if let Some(action) = chosen {
                    let split = shift || active.mode == Mode::Split;
                    self.run_hint(active.mode, action, split, window, cx);
                }
                cx.notify();
            }
            HintState::Cancelled => self.cancel_hints(window, cx),
        }
    }

    /// Ends hint mode with nothing pressed, and gives the keys back.
    fn cancel_hints(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(back) = self.hints.active.take().and_then(|a| a.back) {
            self.leave_hints(&back, window, cx);
        }
        cx.notify();
    }

    /// Gives the keys back to `back`, which had them when hint mode began.
    /// Where that is a panel's own element, the panel's rule says again who
    /// takes them: a dialog may have opened in it meanwhile (B599). So does
    /// it where `back` is no longer drawn (B569).
    fn leave_hints(&mut self, back: &FocusHandle, window: &mut Window, cx: &mut Context<'_, Self>) {
        let own = self.focus_handles.values().any(|own| own == back);
        let to = if own || !back.is_rendered(window) {
            self.focus_target(self.layout.focused_panel(), cx)
        } else {
            back.clone()
        };
        window.focus(&to, cx);
    }

    /// Carries out a completed label; `split` runs a pressed target's
    /// split where it has one.
    fn run_hint(
        &mut self,
        mode: Mode,
        action: HintAction,
        split: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match (mode, action) {
            (Mode::All | Mode::Split, HintAction::Group(group)) => {
                self.edit(window, cx, |l| l.focus_group(group));
            }
            (Mode::All | Mode::Split, HintAction::Press(pressed)) => {
                self.press(&pressed, split, window, cx);
            }
            (Mode::Target, HintAction::Group(group)) => {
                let from = self.layout.focused_panel();
                self.sidebar_edit(SidebarEdit::Target(group), window, cx, |l| {
                    l.link(Link::Target { from, to: group }, FilterPair::Supported)
                });
            }
            (Mode::Filter, HintAction::Group(group)) => {
                let to = self.layout.focused_panel();
                let from = self.layout.node(group).and_then(|view| match view {
                    kyubi_core::layout::NodeView::TabGroup { panels, active, .. } => {
                        panels.get(active).copied()
                    }
                    kyubi_core::layout::NodeView::Split { .. } => None,
                });
                let Some(from) = from else {
                    return;
                };
                let link = Link::Filter { from, to };
                if self.layout.links().contains(&link) {
                    self.edit(window, cx, |l| l.unlink(link));
                } else {
                    // No pair of the views built supports a filter link:
                    // the design's pairs have an account list drive a room
                    // list, a thread list or the notifications, and of
                    // those only the thread list is built, bound to one
                    // account, and reads no filter link (TODO.md, "Hint
                    // mode in the shell"). The core refuses the pair.
                    self.edit(window, cx, |l| l.link(link, FilterPair::Unsupported));
                }
            }
            (Mode::Target | Mode::Filter, HintAction::Press(_)) => {}
        }
    }

    /// Presses `pressed` as a click does: a press inside a panel first
    /// focuses that panel, as the panel's own handler of a press does
    /// (`render_panel`), and gives it the focus GPUI gives a pressed
    /// panel; then the element's click handler runs, or its split.
    fn press(
        &mut self,
        pressed: &Pressed,
        split: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let at = pressed.bounds.origin;
        let in_viewer = self.viewer.is_some();
        let (panel, sidebar) = {
            let seen = self.hints.seen.borrow();
            let panel = seen
                .panels
                .iter()
                .filter(|(_, bounds)| bounds.contains(&at))
                .min_by(|(_, a), (_, b)| area(a).total_cmp(&area(b)))
                .map(|(panel, _)| *panel);
            let sidebar = seen
                .sidebars
                .iter()
                .find(|(p, bounds)| {
                    Some(*p) == panel.map(|panel| panel.raw()) && bounds.contains(&at)
                })
                .map(|(p, _)| *p);
            (panel, sidebar)
        };
        // What the media viewer lies over is not pressed.
        if let Some(panel) = panel.filter(|_| !in_viewer) {
            if self.layout.focused_panel() != panel {
                self.activate_panel(panel.raw(), window, cx);
            }
            // GPUI focuses what is pressed: the sidebar, which takes the
            // panel's keys then (`sidebar_box`), or else the panel.
            let focus = match sidebar {
                Some(p) => {
                    self.activate_sidebar(p, true);
                    self.active_sidebar(p).cloned()
                }
                None => None,
            };
            let focus = focus.unwrap_or_else(|| self.handle_for(panel, cx));
            // A header's button of a sidebar's list leaves the keys where
            // they are, as a click on it does (`keeps_keys`).
            let lists = [SidebarList::Members, SidebarList::Threads];
            let of_list = |list| pressed.id == room_sidebar::button_id(panel.raw(), list);
            if !lists.into_iter().any(of_list) {
                window.focus(&focus, cx);
                cx.defer_in(window, move |this, w, cx| this.after_press(panel, w, cx));
            }
        }
        if let Some(split) = pressed.split.clone().filter(|_| split) {
            window.defer(cx, move |window, cx| split(window, cx));
        } else {
            let press = Rc::clone(&pressed.press);
            let event = ClickEvent::Keyboard(KeyboardClickEvent {
                button: KeyboardButton::Enter,
                bounds: pressed.bounds,
            });
            window.defer(cx, move |window, cx| press(&event, window, cx));
        }
    }

    /// The overlay while hint mode runs: each remaining label at its
    /// target, with key context `HintMode`.
    pub(super) fn render_hints(&mut self, cx: &mut Context<'_, Self>) -> Option<AnyElement> {
        let active = self.hints.active.as_ref()?;
        let handle = self.hints.focus.clone()?;
        let t = &self.tokens;
        let typed = active.typed.len();
        let labels: Vec<AnyElement> = active
            .remaining
            .iter()
            .filter_map(|&at| {
                let label = active.labels.get(at)?;
                let (_, bounds) = active.targets.get(label.source)?;
                let text = letters(&label.label);
                let rest: String = text.chars().skip(typed).collect();
                Some(
                    div()
                        .id(SharedString::from(format!("hint-{at}")))
                        .role(Role::Label)
                        // The platforms name a `Label` by its value alone.
                        .aria_label(format!("hint {text}"))
                        .aria_value(format!("hint {text}"))
                        .accessibility_id(format!("kyubi.hint.{text}"))
                        .absolute()
                        .child(crate::paint::overlay_mark())
                        .left(bounds.origin.x)
                        .top(bounds.origin.y)
                        .px(scaled(4.))
                        .rounded(RADIUS_SMALL)
                        .bg(t.hint_label_background)
                        .text_color(t.hint_label_text)
                        .font_family(crate::theme::fonts::code())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_size(scaled(11.))
                        // What holds the labels has no size, so a text that
                        // may wrap would after each letter (B1430).
                        .whitespace_nowrap()
                        .debug_selector(|| format!("hint-{text}"))
                        .child(rest)
                        .into_any_element(),
                )
            })
            .collect();
        // The element with the keys has no size: GPUI gives the keys to what
        // is pressed, and a press goes to what lies under the labels (B569).
        let keys = div()
            .id("hint-mode")
            .role(Role::Group)
            .aria_label("Hint mode")
            .accessibility_id("kyubi.hint_mode")
            .key_context("HintMode")
            .track_focus(&handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.hint_key_down(event, window, cx);
            }))
            .absolute()
            .top_0()
            .left_0()
            .size_0()
            .children(labels);
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                // A press chooses without a label, so it ends the hints, and
                // then does what it does without them.
                .capture_any_mouse_down(cx.listener(|this, _, window, cx| {
                    if let Some(back) = this.hints.active.take().and_then(|a| a.back) {
                        this.leave_hints(&back, window, cx);
                    }
                    cx.notify();
                }))
                .child(keys)
                .into_any_element(),
        )
    }

    /// The workspace's listeners for hint mode's actions.
    pub(super) fn on_hint_action(
        &mut self,
        mode: HintStart,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let mode = match mode {
            HintStart::All => Mode::All,
            HintStart::Split => Mode::Split,
            HintStart::Target => Mode::Target,
            HintStart::Filter => Mode::Filter,
        };
        self.start_hints(mode, window, cx);
    }
}

/// Which action started hint mode.
#[derive(Clone, Copy, Debug)]
pub(super) enum HintStart {
    All,
    Split,
    Target,
    Filter,
}
