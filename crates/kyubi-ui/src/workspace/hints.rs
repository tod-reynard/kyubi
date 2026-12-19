// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Hint mode ([ui-and-keyboard.md, Hint mode](../../../../docs/ui-and-keyboard.md#hint-mode)).
//!
//! Every drawn target records its bounds during prepaint through
//! [`Workspace::hint_target`], rounded to whole pixels. `f`
//! (`hint::Start`) takes the targets of the last frame, and
//! `kyubi_core::keys::hint_labels` labels them (KT-4 to KT-7). An overlay
//! with the key context `HintMode` takes focus and hands every key-down
//! event to `kyubi_core::keys::hint_narrow` with the letters typed so far
//! (KT-8). A completed label runs its target's action, and a cancel puts
//! focus back where it was. No shell code assigns or narrows a label.
//!
//! The labels are drawn from `keyboard.hint_alphabet` as the focused
//! panel's scope resolves it: the profile of the account the panel is
//! bound to (D37), or the window's for a panel bound to none.
//!
//! Targets so far: tab groups (focus) and timeline rows (select). Links
//! and mentions inside a message, navigator entries, reactions and the
//! composer are left (TODO.md, "Hint mode in the shell"), and with them
//! `hint::StartSplit`'s "open in a split" variant, which neither a group
//! nor a row has: it runs the plain action.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, Context, FocusHandle, IntoElement, KeyDownEvent, ParentElement, Pixels,
    Role, SharedString, Styled, Window, canvas, div, prelude::*,
};
use kyubi_core::keys::{HintKey, HintLabel, HintState, HintTarget, hint_labels, hint_narrow};
use kyubi_core::layout::{FilterPair, Link, NodeId, PanelId, SidebarEdit};
use kyubi_matrix::account::rows::RowKey;

use super::{Workspace, node_name};
use crate::snapshot::HintSnap;
use crate::views::ViewKind;

/// The alphabet when `keyboard.hint_alphabet` cannot be read.
const DEFAULT_ALPHABET: &str = "asdfghjkl";

/// Hint mode's actions (D25).
pub mod actions {
    gpui::actions!(
        hint,
        [
            /// Label every visible target; typing a label runs its action.
            Start,
            /// Show hints that open their target in a split: as
            /// `hint::Start`, but running a target's "open in a split"
            /// variant where it has one.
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
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum HintAction {
    /// Focus a tab group.
    Group(NodeId),
    /// Select a row of a timeline panel.
    Row(PanelId, RowKey),
}

impl HintAction {
    /// The target as the snapshot names it: no Matrix identifier.
    fn reference(self) -> String {
        match self {
            Self::Group(group) => format!("group:{}", node_name(group)),
            Self::Row(panel, row) => format!("row:{}:msg:{}", panel.raw(), row.0),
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
    typed: Vec<u32>,
    remaining: Vec<usize>,
    back: Option<FocusHandle>,
}

/// The targets of one frame, as prepaint records them.
type Seen = Rc<RefCell<Vec<(HintAction, Bounds<Pixels>)>>>;

/// Hint mode's state in the workspace.
#[derive(Default)]
pub(super) struct HintUi {
    /// The targets drawn in the last frame, as prepaint recorded them.
    seen: Seen,
    active: Option<Active>,
    focus: Option<FocusHandle>,
}

impl HintUi {
    /// Forgets the last frame's targets; this frame records its own.
    pub(super) fn begin_frame(&self) {
        self.seen.borrow_mut().clear();
    }

    /// The labels on screen, for the snapshot.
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
fn whole(value: Pixels) -> i64 {
    // Rounded and clamped first, so the cast keeps the value: a window is
    // far smaller than the clamp.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the value is rounded and clamped to plus or minus 2^24 before the cast"
    )]
    let pixels = f32::from(value).round().clamp(-16_777_216.0, 16_777_216.0) as i32;
    i64::from(pixels)
}

/// The key a key-down event is to hint mode, if it is one.
fn hint_key(event: &KeyDownEvent) -> Option<HintKey> {
    let stroke = &event.keystroke;
    match stroke.key.as_str() {
        "escape" => Some(HintKey::Escape),
        "backspace" => Some(HintKey::Backspace),
        _ => {
            let typed = stroke.key_char.as_deref().unwrap_or(stroke.key.as_str());
            let mut chars = typed.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Some(HintKey::Letter(u32::from(c))),
                _ => None,
            }
        }
    }
}

impl Workspace {
    /// An invisible element that records `action`'s bounds during prepaint.
    /// Its parent must be `relative`.
    pub(super) fn hint_target(&self, action: HintAction) -> impl IntoElement {
        let seen = Rc::clone(&self.hints.seen);
        canvas(
            move |bounds, _window, _cx| seen.borrow_mut().push((action, bounds)),
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// `keyboard.hint_alphabet` of the focused panel's scope, as code
    /// points: the setting is a profile's (configuration.md), so it is read
    /// in the profile of the account the panel is bound to (D37), or in the
    /// window's for a panel bound to none. The default when the setting
    /// cannot be read.
    fn hint_alphabet(&self, cx: &gpui::App) -> Vec<u32> {
        let profile = self
            .panel_account(self.layout.focused_panel())
            .and_then(|account| self.accounts.get(account))
            .filter(|model| !model.removed)
            .map_or(kyubi_core::settings::DEFAULT_PROFILE, |model| {
                model.profile.as_str()
            });
        let read = cx
            .try_global::<crate::settings::SettingsGlobal>()
            .and_then(|settings| {
                settings
                    .0
                    .stack(&kyubi_settings::store::Context::Window { profile })
                    .and_then(|stack| stack.group::<kyubi_settings::groups::Keyboard>())
                    .ok()
            })
            .map(|keyboard| keyboard.hint_alphabet);
        read.as_deref()
            .unwrap_or(DEFAULT_ALPHABET)
            .chars()
            .map(u32::from)
            .collect()
    }

    /// `hint::Start`, `hint::StartSplit`, `link::SetTarget` and
    /// `link::ToggleFilter`: labels the last frame's targets.
    fn start_hints(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<'_, Self>) {
        // No link names the navigator's sidebar (D94), so it is no target.
        let sidebar = self.layout.sidebar(ViewKind::Navigator.key());
        let targets: Vec<(HintAction, Bounds<Pixels>)> = self
            .hints
            .seen
            .borrow()
            .iter()
            .filter(|(action, _)| match mode {
                Mode::All | Mode::Split => true,
                Mode::Target => {
                    matches!(action, HintAction::Group(group) if Some(*group) != sidebar)
                }
                Mode::Filter => matches!(action, HintAction::Group(_)),
            })
            .copied()
            .collect();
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
                Some("Refused: keyboard.hint_alphabet needs two different letters".into());
            cx.notify();
            return;
        };
        if labels.is_empty() {
            self.status = Some("Refused: nothing to label".into());
            cx.notify();
            return;
        }
        // Started again while it runs, hint mode goes back where the first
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
        let Some(key) = hint_key(event) else {
            return;
        };
        let Some(active) = self.hints.active.as_mut() else {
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
                let chosen = usize::try_from(target)
                    .ok()
                    .and_then(|at| active.targets.get(at))
                    .map(|(action, _)| *action);
                if let Some(action) = chosen {
                    self.run_hint(active.mode, action, window, cx);
                }
                cx.notify();
            }
            HintState::Cancelled => {
                if let Some(back) = self.hints.active.take().and_then(|a| a.back) {
                    window.focus(&back, cx);
                }
                cx.notify();
            }
        }
    }

    /// Carries out a completed label.
    fn run_hint(
        &mut self,
        mode: Mode,
        action: HintAction,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match (mode, action) {
            (Mode::All | Mode::Split, HintAction::Group(group)) => {
                self.edit(window, cx, |l| l.focus_group(group));
            }
            (Mode::All | Mode::Split, HintAction::Row(panel, row)) => {
                if let Some(group) = self.layout.group_of(panel) {
                    self.edit(window, cx, |l| l.focus_group(group));
                }
                let _selected = self.select_key(panel, row, cx);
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
            (Mode::Target | Mode::Filter, HintAction::Row(..)) => {}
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
                        .aria_label(format!("hint {text}"))
                        .accessibility_id(format!("kyubi.hint.{text}"))
                        .absolute()
                        .child(crate::paint::overlay_mark())
                        .left(bounds.origin.x)
                        .top(bounds.origin.y)
                        .px(gpui::px(4.))
                        .rounded(gpui::px(3.))
                        .bg(t.hint_label_background)
                        .text_color(t.hint_label_text)
                        .font_family(crate::assets::MONO)
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_size(crate::theme::scaled(11.))
                        .child(rest)
                        .into_any_element(),
                )
            })
            .collect();
        Some(
            div()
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
                .size_full()
                .children(labels)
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
