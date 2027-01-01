// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Key badges ([ui-and-keyboard.md, Key badges](../../../../docs/ui-and-keyboard.md#key-badges),
//! [D861](../../../../docs/architecture.md#decision-records)): while a
//! modifier is held, everything on screen with a key for it shows the rest
//! of that key.
//!
//! An element says what key it has with [`Badged::key_badge`], or with
//! [`Badged::key_tipped`], which gives it its tooltip too. While badges are
//! on screen each such element notes where it is drawn during prepaint, and
//! the last child of the workspace draws the badges over them in the same
//! frame, so that a list that scrolls takes its badges along.
//!
//! `kyubi_core::keys` decides: `badge_step` when badges are on screen, from
//! what the window hears of keys, the mouse and its own activation, and
//! `key_badge` which key an element shows (component 154).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Context, DispatchPhase, FocusHandle, Global,
    IntoElement, KeyBinding, KeybindingKeystroke, Modifiers, MouseDownEvent, ParentElement, Pixels,
    ScrollEvent, StatefulInteractiveElement, Styled, Subscription, Task, Window, WindowId, canvas,
    div, point, px,
};
use kyubi_core::keys::{
    BadgeEvent, BadgeState, Chord, ChordKey, HeldModifiers, badge_step, key_badge,
};
use kyubi_settings::groups::Keyboard;

use super::Workspace;
use super::key_tip::{Acts, KeyTip};
use crate::a11y::Pressables;
use crate::snapshot::HintSnap;
use crate::theme::{OUTLINE, RADIUS_SMALL, Tokens, scaled};

/// An element that has a key, as this frame draws it.
#[derive(Clone)]
struct Keyed {
    bounds: Bounds<Pixels>,
    places: Rc<[FocusHandle]>,
    acts: Rc<dyn Fn(&App) -> Acts>,
    spot: Spot,
}

/// Where on its element a badge goes.
#[derive(Clone, Copy)]
enum Spot {
    /// Over the picture at the start of a tab or a row.
    Start,
    /// On the lower right corner of a button.
    Corner,
}

/// The elements with a key that each window with badges on screen draws in
/// this frame. A window without badges has no entry, and nothing is noted.
#[derive(Default)]
struct KeyedElements(HashMap<WindowId, Vec<Keyed>>);

impl Global for KeyedElements {}

/// A window's key badges.
#[derive(Default)]
pub(super) struct BadgeUi {
    state: State,
    /// The modifiers the window last heard are held.
    held: Modifiers,
    /// The delay, while it runs: dropping it ends it.
    delay: Option<Task<()>>,
    /// The badges the last frame drew, for the snapshot.
    drawn: Rc<RefCell<Vec<HintSnap>>>,
    heard: Vec<Subscription>,
}

/// [`BadgeState`], idle at the start.
struct State(BadgeState);

impl Default for State {
    fn default() -> Self {
        Self(BadgeState::Idle)
    }
}

impl BadgeUi {
    /// Whether badges are on screen.
    fn shown(&self) -> bool {
        self.state.0 == BadgeState::Shown
    }

    /// Makes this frame's elements note their keys, if badges are shown.
    pub(super) fn begin_frame(&self, window: &Window, cx: &mut App) {
        let id = window.window_handle().window_id();
        if self.shown() {
            cx.default_global::<KeyedElements>()
                .0
                .insert(id, Vec::new());
        } else {
            self.drawn.borrow_mut().clear();
            if cx.has_global::<KeyedElements>() {
                cx.global_mut::<KeyedElements>().0.remove(&id);
            }
        }
    }

    /// The badges on screen, for the snapshot.
    pub(super) fn snap(&self) -> Vec<HintSnap> {
        self.drawn.borrow().clone()
    }
}

/// The modifiers as the core takes them.
fn modifiers(held: Modifiers) -> HeldModifiers {
    HeldModifiers {
        control: held.control,
        alt: held.alt,
        shift: held.shift,
        platform: held.platform,
        function: held.function,
    }
}

/// A keystroke of a binding as the core takes it. Only a key that is one
/// character matters to a badge; any other is `Other`.
fn chord(stroke: &KeybindingKeystroke) -> Chord {
    let held = stroke.modifiers();
    let mut chars = stroke.key().chars();
    let key = match (chars.next(), chars.next()) {
        (Some(c), None) => ChordKey::Char(c),
        _ => ChordKey::Other,
    };
    Chord {
        control: held.control,
        alt: held.alt,
        shift: held.shift,
        platform: held.platform,
        function: held.function,
        key,
    }
}

/// The arrow of an arrow key, and any other key's own name.
fn short(key: &str) -> &str {
    match key {
        "left" => "←",
        "right" => "→",
        "up" => "↑",
        "down" => "↓",
        other => other,
    }
}

/// What a badge says of `binding`: the first key without its modifiers, or
/// the `digit` it stands for, and the keys that follow as the key map
/// writes them, with a sign for `shift` before a dim one.
fn words(binding: &KeyBinding, bright: bool, digit: Option<char>, cx: &App) -> String {
    let os = cx.platform_info().os;
    let mut strokes = binding.keystrokes().iter();
    let first = strokes.next().map(|stroke| {
        let key = digit.map_or_else(|| short(stroke.key()).to_owned(), String::from);
        if bright { key } else { format!("⇧{key}") }
    });
    first
        .into_iter()
        .chain(strokes.map(|stroke| stroke.unparse(os)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A badge as it is drawn over `keyed`: its words, and whether it is
/// bright. `None` where the element has none.
fn badge_of(
    keyed: &Keyed,
    held: Modifiers,
    focus: &FocusHandle,
    window: &Window,
    cx: &App,
) -> Option<(String, bool)> {
    let here = keyed.places.iter().any(|p| p.contains_focused(window, cx));
    if !here {
        return None;
    }
    // The last binding is the one to show among equals, so the action to
    // name first comes last.
    let bindings: Vec<KeyBinding> = (keyed.acts)(cx)
        .iter()
        .rev()
        .flat_map(|act| window.bindings_for_action_in(&**act, focus))
        .filter(|binding| !binding.keystrokes().is_empty())
        .collect();
    let chords: Vec<Chord> = bindings
        .iter()
        .filter_map(|binding| binding.keystrokes().first().map(chord))
        .collect();
    let badge = key_badge(modifiers(held), here, &chords)?;
    let binding = bindings.get(badge.binding)?;
    Some((words(binding, badge.bright, badge.digit, cx), badge.bright))
}

/// How a badge is drawn.
fn draw(tokens: &Tokens, words: String, bright: bool) -> AnyElement {
    let (back, text) = if bright {
        (tokens.hint_label_background, tokens.hint_label_text)
    } else {
        (tokens.surface_raised, tokens.text_muted)
    };
    div()
        .child(crate::paint::overlay_mark())
        .px(scaled(4.))
        .rounded(RADIUS_SMALL)
        .border(OUTLINE)
        .border_color(if bright { back } else { tokens.divider })
        .bg(back)
        .text_color(text)
        .font_family(crate::theme::fonts::code())
        .font_weight(gpui::FontWeight::BOLD)
        .text_size(scaled(10.5))
        .whitespace_nowrap()
        .child(words)
        .into_any_element()
}

/// Where the badge of `size` on `keyed` goes. It stays inside `window`.
fn place(
    keyed: &Keyed,
    size: gpui::Size<Pixels>,
    window: gpui::Size<Pixels>,
) -> gpui::Point<Pixels> {
    let over = keyed.bounds;
    let corner = over.bottom_right();
    let at = match keyed.spot {
        Spot::Start => point(over.origin.x + px(4.), over.center().y - size.height / 2.),
        Spot::Corner => point(
            corner.x - size.width + px(2.),
            corner.y - size.height + px(2.),
        ),
    };
    let inside = |at: Pixels, size: Pixels, room: Pixels| at.min(room - size).max(px(0.));
    point(
        inside(at.x, size.width, window.width),
        inside(at.y, size.height, window.height),
    )
}

/// Notes the parent as an element with a key, while badges are shown.
fn note(places: Rc<[FocusHandle]>, acts: Rc<dyn Fn(&App) -> Acts>, spot: Spot) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let id = window.window_handle().window_id();
            if !cx
                .try_global::<KeyedElements>()
                .is_some_and(|all| all.0.contains_key(&id))
            {
                return;
            }
            let bounds = bounds.intersect(&window.content_mask().bounds);
            if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
                return;
            }
            if let Some(noted) = cx.global_mut::<KeyedElements>().0.get_mut(&id) {
                noted.push(Keyed {
                    bounds,
                    places,
                    acts,
                    spot,
                });
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// What gives an element its key badge.
pub(super) trait Badged: ParentElement + Sized {
    /// The tab or row does what `acts` do, the one to name first in front, and
    /// shows a key of theirs while the focus is in one of `places`.
    #[must_use]
    fn key_badge(self, places: Vec<FocusHandle>, acts: impl Fn(&App) -> Acts + 'static) -> Self {
        self.child(note(places.into(), Rc::new(acts), Spot::Start))
    }

    /// The element's tooltip, and the badge of the key it names.
    #[must_use]
    fn key_tipped(self, tip: KeyTip) -> Self
    where
        Self: StatefulInteractiveElement,
    {
        let KeyTip { tip, places, acts } = tip;
        self.tooltip(move |window, cx| tip(window, cx))
            .child(note(places, acts, Spot::Corner))
    }
}

impl<E: ParentElement> Badged for E {}

/// Whether `key` is a modifier's own, which GPUI makes up when one pressed
/// alone is let go.
fn is_modifier(key: &str) -> bool {
    matches!(
        key,
        "control"
            | "ctrl"
            | "alt"
            | "shift"
            | "platform"
            | "cmd"
            | "super"
            | "win"
            | "function"
            | "fn"
    )
}

impl Workspace {
    /// Listens to what brings the badges and ends them, but for the mouse,
    /// which [`Self::render_badges`] hears. A key also ends a scroll that
    /// glides (D1040).
    pub(super) fn listen_for_badges(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let id = window.window_handle().window_id();
        let this = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle().window_id() != id {
                return;
            }
            let this = this.clone();
            if is_modifier(&event.keystroke.key) {
                // A keymap that binds a modifier alone keeps its release
                // from the listeners of modifiers.
                window.defer(cx, move |window, cx| {
                    let _gone = this.update(cx, |this, cx| {
                        let held = window.modifiers();
                        this.modifiers_heard(held, window, cx);
                    });
                });
                return;
            }
            let _gone = this.update(cx, |this, cx| {
                this.stop_glide();
                this.badge_event(BadgeEvent::KeyPressed, window, cx);
            });
        });
        let active = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                // A modifier held while the window comes forward, as after
                // `alt-tab`, was meant for another: it counts as used.
                let held = window.modifiers();
                this.modifiers_heard(held, window, cx);
                this.badge_event(BadgeEvent::KeyPressed, window, cx);
            } else {
                this.badges.held = Modifiers::default();
                this.badge_event(BadgeEvent::WindowInactive, window, cx);
            }
        });
        self.badges.heard = vec![keys, active];
    }

    /// The modifiers held are `held` now.
    pub(super) fn modifiers_heard(
        &mut self,
        held: Modifiers,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.badges.shown() && self.badges.held != held {
            cx.notify();
        }
        self.badges.held = held;
        self.badge_event(BadgeEvent::Modifiers(modifiers(held)), window, cx);
    }

    /// Asks the core what `event` does to the badges, and does it.
    fn badge_event(&mut self, event: BadgeEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let settings = self.window_settings::<Keyboard>(cx).unwrap_or_default();
        let delay = settings.key_badges_delay_ms.get();
        let shown = self.badges.shown();
        let step = badge_step(self.badges.state.0, event, settings.key_badges, delay == 0);
        self.badges.state = State(step.state);
        if step.state != BadgeState::Waiting {
            self.badges.delay = None;
        }
        if step.start_delay {
            // EX-4: the timer waits; the core decides when it fires.
            let delay = Duration::from_millis(u64::from(delay));
            self.badges.delay = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(delay).await;
                let _gone = this.update_in(cx, |this, window, cx| {
                    this.badge_event(BadgeEvent::DelayOver, window, cx);
                });
            }));
        }
        if self.badges.shown() != shown {
            cx.notify();
        }
    }

    /// The focused panel's place, for an element whose key acts on the
    /// window or on the focused panel wherever in the window the focus is,
    /// but not behind a dialog.
    pub(super) fn focused_place(&self) -> Vec<FocusHandle> {
        let focused = self.layout.focused_panel().raw();
        self.focus_handles
            .get(&focused)
            .cloned()
            .into_iter()
            .collect()
    }

    /// The badges, drawn over everything drawn before them, and what hears
    /// the mouse for them: the workspace's last child.
    pub(super) fn render_badges(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let shown = self.badges.shown();
        let held = self.badges.held;
        let tokens = self.tokens.clone();
        let drawn = Rc::clone(&self.badges.drawn);
        let this = cx.weak_entity();
        canvas(
            move |_, window, cx| {
                if shown {
                    lay_out(&tokens, held, &drawn, window, cx)
                } else {
                    Vec::new()
                }
            },
            move |_, badges, window, cx| {
                for mut badge in badges {
                    badge.paint(window, cx);
                }
                let used = move |phase, window: &mut Window, cx: &mut App| {
                    if phase == DispatchPhase::Capture {
                        let _gone = this.update(cx, |this, cx| {
                            this.badge_event(BadgeEvent::MousePressed, window, cx);
                        });
                    }
                };
                let pressed = used.clone();
                window.on_mouse_event(move |_: &MouseDownEvent, phase, window, cx| {
                    pressed(phase, window, cx);
                });
                window.on_mouse_event(move |_: &ScrollEvent, phase, window, cx| {
                    used(phase, window, cx);
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

/// Lays out the badge of each element this frame has noted, and says in
/// `drawn` what they are, each with the pressable element it is on.
fn lay_out(
    tokens: &Tokens,
    held: Modifiers,
    drawn: &RefCell<Vec<HintSnap>>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let id = window.window_handle().window_id();
    let noted = cx
        .try_global::<KeyedElements>()
        .and_then(|all| all.0.get(&id))
        .cloned()
        .unwrap_or_default();
    let mut said = Vec::new();
    let mut badges = Vec::new();
    if let Some(focus) = window.focused(cx) {
        let pressable = Pressables::drawn(window, cx);
        let room = window.viewport_size();
        for keyed in &noted {
            let Some((words, bright)) = badge_of(keyed, held, &focus, window, cx) else {
                continue;
            };
            let on = pressable.iter().rev().find(|p| p.bounds == keyed.bounds);
            said.push(HintSnap {
                label: words.clone(),
                target: on.map_or_else(String::new, |p| p.id.to_string()),
            });
            let mut badge = draw(tokens, words, bright);
            let size = badge.layout_as_root(AvailableSpace::min_size(), window, cx);
            badge.prepaint_at(place(keyed, size, room), window, cx);
            badges.push(badge);
        }
    }
    *drawn.borrow_mut() = said;
    badges
}
