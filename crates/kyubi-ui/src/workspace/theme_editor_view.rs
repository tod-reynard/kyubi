// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How the theme editor is drawn (`theme_editor.rs`, D889;
//! [ui-and-keyboard.md, The theme editor](../../../../docs/ui-and-keyboard.md#the-theme-editor)).
//!
//! The editor draws itself in the theme it edits, but with text and edges
//! made readable on its own surfaces ([`verdict::legible`]), so that a bad
//! choice can always be taken back.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AccessibleAction, Action, AnyElement, App, Bounds, Div, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Pixels, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled as _, Toggled, Window, canvas, div, fill, point, px, size,
};
use gpui_base::input::Input;
use kyubi_core::appearance::ThemeMode;
use kyubi_core::layout::PanelId;
use kyubi_settings::shape::Shape;
use kyubi_settings::theme::{Colour, NO_PICTURE, PICTURE, Token};
use serde_json::Value;

use super::badges::Badged as _;
use super::chrome::NOWHERE;
use super::key_tip::Words;
use super::pointing::Shows as _;
use super::theme_editor::actions::{
    Apply, Cancel, ChooseTheme, Edit, Fix, PointAt, PutAside, Reset, Save, SaveAsNew, Select, Set,
    ShowTab, Slide, SliderArg, TabArg, UndoAll,
};
use super::theme_editor::{Line, Open, SLIDERS, SettingNow, TABS, lines, number_of};
use super::{PanelKind, Workspace};
use crate::a11y::Pressable as _;
use crate::actions::ActivatePanel;
use crate::actions::appearance::{
    Contrast, Mode, OpenThemesFolder, SelectTheme, SetContrast, SetMode,
};
use crate::assets::{Icon, icon};
use crate::live_region;
use crate::scroll::scrolled;
use crate::settings_editor::choices::{ChoiceList, press};
use crate::settings_editor::{SHORT, fitting};
use crate::theme::library::{self, Wish, scheme_of};
use crate::theme::shape::{Corner, Depth as _};
use crate::theme::verdict::{self, Verdict};
use crate::theme::{
    FOCUS, MARK, OUTLINE, OnPage as _, RADIUS_CONTROL, Tokens, Wanted, fonts, scaled, spaced,
};
use crate::views::ViewKind;

/// How many patches a slider's track is painted in.
const PATCHES: u16 = 96;
/// How wide a slider's thumb is.
const THUMB: f32 = 8.;
/// How high a box that opens a list and a button with an icon are.
const LINE: f32 = 27.;
/// How high a line of what the foot says is. It has two.
const STATE: f32 = 17.;

/// The numbers of a slider.
#[derive(Clone, Copy)]
struct Range {
    now: i64,
    min: i64,
    max: i64,
}

impl Range {
    /// How far along the slider `now` is, from 0 to 1.
    fn share(self) -> f32 {
        let whole = |n: i64| f32::from(i16::try_from(n).unwrap_or(i16::MAX));
        let span = whole(self.max - self.min).max(1.);
        (whole(self.now - self.min) / span).clamp(0., 1.)
    }

    /// The number at `x`, on a track drawn at `bounds`.
    fn at(self, x: Pixels, bounds: Bounds<Pixels>) -> i64 {
        let share = ((x - bounds.left()) / bounds.size.width.max(px(1.))).clamp(0., 1.);
        let span = f32::from(i16::try_from(self.max - self.min).unwrap_or(i16::MAX));
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the share of a span that fits an i16 is rounded"
        )]
        let along = (share * span).round() as i64;
        self.min + along
    }
}

/// What a slider is, beside its numbers.
struct Sliding {
    id: String,
    label: String,
    /// The value it belongs to.
    line: Line,
    slider: Option<SliderArg>,
    /// Whether the keys move it.
    keyed: bool,
    /// The colour of its track along it, from 0 to 1.
    track: Rc<dyn Fn(f32) -> Hsla>,
}

impl Workspace {
    /// The editor's panel.
    pub(super) fn render_theme_editor(&self, panel: PanelId, cx: &App) -> AnyElement {
        let p = panel.raw();
        let t = &verdict::legible(&self.tokens);
        let editor = &self.theme_editor;
        let selected = editor.selected();
        let mut at = None;
        let mut drawn: Vec<AnyElement> = Vec::new();
        // While its field has the keys, what is typed there is spoken.
        let mut typed = None;
        for line in lines(editor.tab) {
            if line == selected {
                at = Some(drawn.len());
                typed = match line {
                    Line::Colour(token) => Some(verdict::name(token)),
                    Line::From | Line::Setting(_) => {
                        self.theme_line_setting(line, cx).map(|now| now.title)
                    }
                };
            }
            drawn.push(match line {
                Line::Colour(token) => self.render_theme_colour(p, token, t),
                Line::From | Line::Setting(_) => match self.theme_line_setting(line, cx) {
                    Some(now) => self.render_theme_setting(p, line, &now, t),
                    None => continue,
                },
            });
        }
        let drawn_count = drawn.len();
        let list = div()
            .id(SharedString::from(format!("theme-{p}-lines")))
            .role(Role::ListBox)
            .aria_label("The theme's values")
            .flex()
            .flex_col()
            .px(scaled(9.))
            .py(spaced(8.))
            .gap(scaled(1.))
            .children(drawn);
        let spoken = live_region::selection(
            "kyubi.panel.theme_editor.typed",
            typed.filter(|_| editor.open == Open::Field),
            at.unwrap_or(0),
            drawn_count,
        );
        div()
            .size_full()
            .relative()
            .keeps_the_mouse()
            .flex()
            .flex_col()
            .text_color(t.text)
            .child(self.render_theme_head(p, t, cx))
            .children(spoken)
            .child(
                scrolled(
                    format!("theme-{p}-scroll"),
                    div().flex_grow(1.).min_h_0(),
                    list,
                )
                .track(&editor.scroll)
                .follow(at),
            )
            .children(self.render_theme_note(p, t))
            .child(self.render_theme_foot(p, t, cx))
            .into_any_element()
    }

    /// A button of the editor, in its own colours, `on` where it is pressed
    /// in. What it shows is its caller's.
    fn theme_press(
        &self,
        p: u64,
        name: &str,
        label: SharedString,
        on: Option<bool>,
        actions: Vec<Box<dyn Action>>,
        t: &Tokens,
    ) -> Stateful<Div> {
        let id = format!("kyubi.panel.theme_editor.{p}.{name}");
        let named = actions.last().map(|action| action.boxed_clone());
        let places = self.focus_handles.get(&p).cloned().into_iter().collect();
        let tip = self.badge_tip_in(Words::OnButton(label.clone()), places, move |_| {
            named.iter().map(|action| action.boxed_clone()).collect()
        });
        let hover = t.border;
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label(label)
            .when_some(on, |d, on| {
                d.aria_toggled(if on { Toggled::True } else { Toggled::False })
            })
            .pressable(id, press(p, actions))
            .key_tipped(tip)
            .cursor_pointer()
            .flex_none()
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .stands_out(on == Some(true))
            .border_color(if on == Some(true) { t.link } else { t.divider })
            .bg(if on == Some(true) {
                t.selection
            } else {
                t.surface_raised
            })
            .text_color(t.text)
            .hover(move |d| d.border_color(hover))
    }

    /// A button that says what it does.
    fn theme_button(
        &self,
        p: u64,
        name: &str,
        label: impl Into<SharedString>,
        on: Option<bool>,
        actions: Vec<Box<dyn Action>>,
        t: &Tokens,
    ) -> Stateful<Div> {
        let label = label.into();
        self.theme_press(p, name, label.clone(), on, actions, t)
            .px(scaled(9.))
            .py(spaced(3.))
            .text_size(scaled(12.))
            .child(label)
    }

    /// A button that shows an icon, and says what it does when the pointer
    /// rests on it.
    fn theme_icon_button(
        &self,
        p: u64,
        (name, which, label): (&str, Icon, &'static str),
        on: Option<bool>,
        actions: Vec<Box<dyn Action>>,
        t: &Tokens,
    ) -> Stateful<Div> {
        self.theme_press(p, name, label.into(), on, actions, t)
            .size(scaled(LINE))
            .flex()
            .items_center()
            .justify_center()
            .child(icon(which, 14.).text_color(t.text))
    }

    /// The place at the end of a value for the button that takes its change
    /// back. It is there without the button too, so that nothing beside it
    /// moves when a value changes, or while it is dragged (B1571).
    fn theme_reset(&self, p: u64, line: Line, changed: bool, t: &Tokens) -> Div {
        let name = format!("reset.{}", line.name());
        let button = || {
            let select = Select {
                row: line.name().to_owned(),
            };
            self.theme_icon_button(
                p,
                (&name, Icon::Reset, "Take back the change"),
                None,
                vec![Box::new(select), Box::new(Reset)],
                t,
            )
        };
        div()
            .flex_none()
            .size(scaled(LINE))
            .children(changed.then(button))
    }

    /// Four of the colours of the theme `id`, as it is without the user's
    /// own over it.
    fn theme_swatches(&self, id: &str) -> Div {
        let (colours, _) = library::library().colours(&Wish::only(id), self.look());
        let shown = [
            Token::Background,
            Token::Surface,
            Token::Accent,
            Token::Link,
        ];
        div()
            .flex_none()
            .w(scaled(56.))
            .h(scaled(14.))
            .flex()
            .flex_row()
            .rounded(Corner::Small(3.))
            .overflow_hidden()
            .children(shown.map(|token| div().flex_1().bg(crate::theme::drawn(colours.of(token)))))
    }

    /// The box that says which theme is chosen, and the list of all of them
    /// while it is open.
    fn render_theme_chooser(&self, p: u64, t: &Tokens, cx: &App) -> AnyElement {
        let editor = &self.theme_editor;
        let wanted = Wanted::of(self.window_profile(), cx);
        let chosen = wanted.appearance.theme.as_str();
        let library = library::library();
        let name = library.named(chosen).map_or(chosen, |t| t.name.as_str());
        let open = match editor.open {
            Open::Themes(at) => Some(at),
            _ => None,
        };
        let base = format!("kyubi.panel.theme_editor.{p}");
        let id = format!("{base}.themes");
        let hover = t.text_muted;
        let shown = div()
            .id(SharedString::from(id.clone()))
            .role(Role::ComboBox)
            .aria_label("Theme")
            .aria_value(name.to_owned())
            .aria_expanded(open.is_some())
            .pressable(id, press(p, vec![Box::new(ChooseTheme)]))
            .cursor_pointer()
            .w_full()
            .h(scaled(LINE))
            .px(scaled(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .stands_out(false)
            .border_color(t.border)
            .bg(t.background)
            .text_size(scaled(13.))
            .hover(move |d| d.border_color(hover))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::emoji::text(name.to_owned())),
            )
            .child(self.theme_swatches(chosen))
            .child(icon(Icon::ChevronDown, 12.).text_color(t.text_muted));
        let list = open.map(|at| {
            let choices = self.theme_choices(cx);
            let fits = fitting(&choices, &editor.sought);
            ChoiceList {
                panel: p,
                base: base.clone(),
                title: "Theme",
                current: chosen,
                fits: fits.iter().filter_map(|i| choices.get(*i)).collect(),
                at,
                field: editor
                    .input()
                    .filter(|_| choices.len() > SHORT)
                    .map(|input| ("ThemeFind", input)),
                mark: Some(&|choice| self.theme_swatches(&choice.value).into_any_element()),
                pick: &|choice| {
                    Box::new(SelectTheme {
                        theme: choice.value.clone(),
                    })
                },
                cancel: &|| Box::new(Cancel),
            }
            .render(t, editor.window)
        });
        div()
            .relative()
            .flex_1()
            .min_w(scaled(150.))
            .child(shown)
            .children(list)
            .into_any_element()
    }

    /// The theme, light and dark, and the tabs.
    fn render_theme_head(&self, p: u64, t: &Tokens, cx: &App) -> Div {
        let mode = |name, which, label, mode, on| {
            let action = Box::new(SetMode { mode });
            self.theme_icon_button(p, (name, which, label), Some(on), vec![action], t)
        };
        let high = self.tokens.high_contrast;
        let contrast = if high {
            Contrast::Normal
        } else {
            Contrast::High
        };
        let tabs = TABS.map(|(tab, label)| self.render_theme_tab(p, tab, label, t));
        div()
            .flex_none()
            .px(scaled(12.))
            .pt(spaced(8.))
            .flex()
            .flex_col()
            .gap(scaled(4.))
            .border_b(OUTLINE)
            .border_color(t.divider)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(scaled(6.))
                    .child(self.render_theme_chooser(p, t, cx))
                    .child(mode(
                        "mode.light",
                        Icon::Sun,
                        "Light",
                        Mode::Light,
                        self.mode == ThemeMode::Light,
                    ))
                    .child(mode(
                        "mode.dark",
                        Icon::Moon,
                        "Dark",
                        Mode::Dark,
                        self.mode == ThemeMode::Dark,
                    ))
                    .child(self.theme_icon_button(
                        p,
                        ("contrast", Icon::Contrast, "High contrast"),
                        Some(high),
                        vec![Box::new(SetContrast { contrast })],
                        t,
                    ))
                    .child(self.theme_icon_button(
                        p,
                        ("point_at", Icon::Pipette, "Point at a colour"),
                        Some(self.theme_editor.pointing.is_some()),
                        vec![Box::new(PointAt)],
                        t,
                    )),
            )
            .child(
                div()
                    .id(SharedString::from(format!("theme-{p}-tabs")))
                    .role(Role::TabList)
                    .aria_label("Parts of the theme")
                    .flex()
                    .flex_row()
                    .gap(scaled(2.))
                    .children(tabs),
            )
    }

    fn render_theme_tab(
        &self,
        p: u64,
        tab: TabArg,
        label: &'static str,
        t: &Tokens,
    ) -> Stateful<Div> {
        let on = self.theme_editor.tab == tab;
        let id = format!("kyubi.panel.theme_editor.{p}.tab.{}", label.to_lowercase());
        let hover = t.hover;
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Tab)
            .aria_label(label)
            .aria_selected(on)
            .selectable(id, Some(p), Box::new(ShowTab { tab }))
            .cursor_pointer()
            .px(scaled(9.))
            .py(spaced(5.))
            .border_b(px(2.))
            .border_color(if on {
                t.link
            } else {
                gpui::transparent_black()
            })
            .text_size(scaled(12.5))
            .text_color(if on { t.text } else { t.text_muted })
            .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
            .when(!on, |d| d.hover(move |d| d.bg(hover)))
            .child(label)
    }

    /// The frame of a value: its ground, and its edge while the keys are on
    /// it.
    fn theme_line(&self, line: Line, t: &Tokens) -> Div {
        let selected = self.theme_editor.selected() == line;
        let focused =
            self.panel_kind(self.layout.focused_panel()) == PanelKind::View(ViewKind::ThemeEditor);
        div()
            .flex_none()
            .w_full()
            .on_page(self.page_width)
            .rounded(RADIUS_CONTROL)
            .border(FOCUS)
            .border_color(if selected && focused {
                t.focus_ring
            } else {
                gpui::transparent_black()
            })
            .when(selected, |d| d.bg(t.surface_raised))
    }

    /// The part of a value that a press selects.
    fn theme_option(&self, p: u64, line: Line, label: String, t: &Tokens) -> Stateful<Div> {
        let id = format!("kyubi.panel.theme_editor.{p}.value.{}", line.name());
        let selected = self.theme_editor.selected() == line;
        let hover = t.hover;
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::ListBoxOption)
            .aria_label(label)
            .selectable(
                id,
                Some(p),
                Box::new(Select {
                    row: line.name().to_owned(),
                }),
            )
            // A theme's name is of none of the values.
            .aria_selected(selected && self.theme_editor.open != Open::Name)
            // Not where a field or a list has the keys.
            .when(
                selected && self.theme_editor.open == Open::Nothing,
                StatefulInteractiveElement::aria_active_descendant,
            )
            .cursor_pointer()
            .rounded(RADIUS_CONTROL)
            .when(!selected, |d| d.hover(move |d| d.bg(hover)))
    }

    /// A colour: its swatch, its name and its text, and, while it is
    /// selected, its sliders.
    fn render_theme_colour(&self, p: u64, token: Token, t: &Tokens) -> AnyElement {
        let line = Line::Colour(token);
        let editor = &self.theme_editor;
        let of = (scheme_of(self.look()), token);
        let colour = self.colour_now(token);
        let verdict = verdict::verdict(&self.tokens, token);
        let changed = editor.draft.colour(of.0, token).is_some();
        let name = verdict::name(token);
        let note = match (verdict.is_bad(), changed) {
            (true, true) => Some("changed, hard to read"),
            (true, false) => Some("hard to read"),
            (false, true) => Some("changed"),
            (false, false) => None,
        };
        let mut label = format!("{name}, {colour}");
        if let Some(note) = note {
            label.push_str(", ");
            label.push_str(note);
        }
        let option = self
            .theme_option(p, line, label, t)
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(9.))
            .min_h(scaled(28.))
            .px(scaled(7.))
            .child(
                div()
                    .flex_none()
                    .size(scaled(18.))
                    .rounded(Corner::Small(4.))
                    .border(OUTLINE)
                    .border_color(t.border)
                    .bg(self.tokens.colour(token)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(scaled(13.))
                    .child(name),
            )
            .children(note.map(|note| {
                div()
                    .flex_none()
                    .text_size(scaled(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(note)
            }))
            .child(
                div()
                    .flex_none()
                    .font_family(fonts::code())
                    .text_size(scaled(11.5))
                    .text_color(t.text_muted)
                    .child(colour.to_string()),
            );
        let open = (editor.selected() == line).then(|| {
            let numbers = editor.numbers(of, colour);
            let parts = colour.oklch();
            let sliders = SLIDERS
                .iter()
                .zip(numbers)
                .map(|((slider, name, max), now)| {
                    let range = Range {
                        now,
                        min: 0,
                        max: *max,
                    };
                    let which = *slider;
                    let track = Rc::new(move |along: f32| patch(parts, which, along));
                    self.theme_slider(
                        p,
                        Sliding {
                            id: format!(
                                "kyubi.panel.theme_editor.{p}.slider.{}",
                                name.to_lowercase()
                            ),
                            label: format!("{name} of {}", verdict::name(token)),
                            line,
                            slider: Some(which),
                            keyed: editor.slider == which,
                            track,
                        },
                        name,
                        range,
                        now.to_string(),
                        t,
                    )
                });
            div()
                .flex()
                .flex_col()
                .gap(scaled(4.))
                .px(scaled(7.))
                .pt(spaced(2.))
                .pb(spaced(9.))
                .children(sliders)
                .child(self.render_theme_verdict(p, verdict, changed, t))
        });
        self.theme_line(line, t)
            .child(option)
            .children(open)
            .into_any_element()
    }

    /// What is said of the selected colour, with what can be done about it.
    fn render_theme_verdict(
        &self,
        p: u64,
        verdict: Verdict,
        changed: bool,
        t: &Tokens,
    ) -> AnyElement {
        let said = match verdict {
            Verdict::Free => None,
            Verdict::Held { has, needs, .. } => Some(format!(
                // Cut and not rounded: 4.49 is not 4.5.
                "Contrast {:.1} to 1 where it is lowest. It needs {needs}.",
                (has * 10.).floor() / 10.
            )),
        };
        let typing = self.theme_editor.open == Open::Field;
        let hex = match self.theme_editor.input().filter(|_| typing) {
            Some(input) => self.theme_field(p, input, "Use it", t),
            None => self
                .theme_button(p, "type", "Type it", None, vec![Box::new(Edit)], t)
                .into_any_element(),
        };
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(6.))
            .pt(spaced(3.))
            .children(said.map(|said| {
                div()
                    .id(SharedString::from(format!("theme-{p}-verdict")))
                    .role(Role::Status)
                    .aria_label(said.clone())
                    .w_full()
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child(said)
            }))
            .child(hex)
            .child(self.theme_reset(p, self.theme_editor.selected(), changed, t))
            .when(verdict.is_bad(), |d| {
                d.child(self.theme_button(p, "fix", "Fix it", None, vec![Box::new(Fix)], t))
            })
            .into_any_element()
    }

    /// A slider with its name and its number.
    fn theme_slider(
        &self,
        p: u64,
        sliding: Sliding,
        name: &'static str,
        range: Range,
        number: String,
        t: &Tokens,
    ) -> AnyElement {
        let muted = t.text_muted;
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .child(
                div()
                    .flex_none()
                    .w(scaled(104.))
                    .text_size(scaled(12.))
                    .when(sliding.keyed, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(name),
            )
            .child(self.theme_track(p, sliding, range, t))
            .child(
                div()
                    .flex_none()
                    .w(scaled(34.))
                    .text_right()
                    .font_family(fonts::code())
                    .text_size(scaled(11.5))
                    .text_color(muted)
                    .child(number),
            )
            .into_any_element()
    }

    /// The track of a slider, which a press or a drag moves.
    fn theme_track(&self, p: u64, sliding: Sliding, range: Range, t: &Tokens) -> Stateful<Div> {
        let Sliding {
            id,
            label,
            line,
            slider,
            keyed,
            track,
        } = sliding;
        let row = line.name().to_owned();
        let select = move || -> Box<dyn Action> { Box::new(Select { row: row.clone() }) };
        let slide = move |to| -> Box<dyn Action> { Box::new(Slide { to, slider }) };
        let step = |by: i64| {
            let select = select.clone();
            move |_: Option<&_>, window: &mut Window, cx: &mut App| {
                window.dispatch_action(Box::new(ActivatePanel { panel: p }), cx);
                window.dispatch_action(select(), cx);
                // From where it stands: another slider may have the keys.
                window.dispatch_action(slide(range.now + by), cx);
            }
        };
        let (more, less) = (step(1), step(-1));
        let held = Rc::clone(&self.theme_editor.held);
        let (own, pick) = (id.clone(), select.clone());
        let (thumb, edge) = (t.text, t.surface);
        let painted = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
            move |bounds, hitbox, window, _| {
                let rem = window.rem_size();
                let bar = Bounds::new(
                    point(bounds.left(), bounds.center().y - scaled(4.).to_pixels(rem)),
                    size(bounds.size.width, scaled(8.).to_pixels(rem)),
                );
                paint_track(bar, &*track, window);
                paint_thumb(bounds, range.share(), (thumb, edge), window);
                let (down, holds) = (Rc::clone(&held), own.clone());
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if !phase.bubble()
                        || event.button != MouseButton::Left
                        || !hitbox.is_hovered(window)
                    {
                        return;
                    }
                    *down.borrow_mut() = Some(holds.clone());
                    window.dispatch_action(Box::new(ActivatePanel { panel: p }), cx);
                    window.dispatch_action(pick(), cx);
                    window.dispatch_action(slide(range.at(event.position.x, bounds)), cx);
                });
                let is_held = {
                    let held = Rc::clone(&held);
                    move || held.borrow().as_ref() == Some(&own)
                };
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if !phase.capture() || !is_held() {
                        return;
                    }
                    if event.pressed_button != Some(MouseButton::Left) {
                        *held.borrow_mut() = None;
                        return;
                    }
                    let to = range.at(event.position.x, bounds);
                    if to != range.now {
                        window.dispatch_action(slide(to), cx);
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let release = Rc::clone(&self.theme_editor.held);
        let whole = |n: i64| f64::from(i32::try_from(n).unwrap_or(i32::MAX));
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Slider)
            .aria_label(label)
            .aria_numeric_value(whole(range.now))
            .aria_min_numeric_value(whole(range.min))
            .aria_max_numeric_value(whole(range.max))
            .aria_numeric_value_step(1.)
            .on_a11y_action(AccessibleAction::Increment, more)
            .on_a11y_action(AccessibleAction::Decrement, less)
            .pressable(id, {
                let select = select.clone();
                move |_, window, cx| {
                    window.dispatch_action(Box::new(ActivatePanel { panel: p }), cx);
                    window.dispatch_action(select(), cx);
                }
            })
            .capture_any_mouse_up(move |_: &MouseUpEvent, _, _| *release.borrow_mut() = None)
            .cursor_pointer()
            .relative()
            .flex_1()
            .min_w(scaled(60.))
            .h(scaled(20.))
            .rounded(RADIUS_CONTROL)
            .border(FOCUS)
            .border_color(if keyed {
                t.focus_ring
            } else {
                gpui::transparent_black()
            })
            .child(painted)
    }

    /// A setting that a theme gives, or the theme that a part comes from.
    fn render_theme_setting(&self, p: u64, line: Line, now: &SettingNow, t: &Tokens) -> AnyElement {
        let selected = self.theme_editor.selected() == line;
        let title = if line == Line::From {
            match self.theme_editor.tab {
                TabArg::Colours => "Take the colours from",
                TabArg::Shape => "Take the shape from",
                TabArg::Text => "Take the fonts from",
                TabArg::Icons => "Take the icons from",
                TabArg::Window => "Take the window from",
            }
        } else {
            now.title
        };
        let text = match &now.shape {
            Shape::Toggle if now.value == Value::Bool(true) => "On".to_owned(),
            Shape::Toggle => "Off".to_owned(),
            shape => {
                let value = shape.edit_text(&now.value);
                let choice = now.choices().iter().find(|choice| choice.value == value);
                choice.map_or_else(|| now.text(line), |choice| choice.label.clone())
            }
        };
        let mut label = format!("{title}, {text}");
        if now.changed {
            label.push_str(", changed");
        }
        let option = self
            .theme_option(p, line, label, t)
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .flex_1()
            .min_w(scaled(150.))
            .min_h(scaled(30.))
            .px(scaled(7.))
            .child(div().min_w_0().text_size(scaled(13.)).child(title));
        let typing = selected && self.theme_editor.open == Open::Field;
        let control = match (now.held, &now.shape) {
            (Some(holder), _) => div()
                .text_size(scaled(12.))
                .text_color(t.text_muted)
                .child(format!("{text}, held by {holder}"))
                .into_any_element(),
            (None, _) if line == Line::Setting(PICTURE) => {
                self.theme_picture(p, line, now, text, t)
            }
            (None, Shape::Toggle) => Self::theme_toggle(p, line, title, now, t),
            (None, Shape::Choice(_)) => self.theme_choice(p, line, title, now, text, t),
            (None, Shape::Number { min, max, .. }) if !typing => {
                let (min, max) = (min.unwrap_or(0), max.unwrap_or(100));
                let range = Range {
                    now: number_of(line, &now.value).clamp(min, max),
                    min,
                    max,
                };
                let (full, rest) = (t.link, t.divider);
                let share = range.share();
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(6.))
                    .w(scaled(230.))
                    .child(self.theme_track(
                        p,
                        Sliding {
                            id: format!("kyubi.panel.theme_editor.{p}.slider.{}", line.name()),
                            label: title.to_owned(),
                            line,
                            slider: None,
                            keyed: selected,
                            track: Rc::new(move |along| if along <= share { full } else { rest }),
                        },
                        range,
                        t,
                    ))
                    .child(
                        self.theme_button(
                            p,
                            &format!("type.{}", line.name()),
                            text,
                            None,
                            vec![
                                Box::new(Select {
                                    row: line.name().to_owned(),
                                }),
                                Box::new(Edit),
                            ],
                            t,
                        )
                        // As wide for `auto` as for a digit, or the track
                        // would change its length as it is dragged.
                        .w(scaled(54.))
                        .flex()
                        .justify_center()
                        .font_family(fonts::code()),
                    )
                    .into_any_element()
            }
            (None, _) => match self.theme_editor.input().filter(|_| typing) {
                Some(input) => self.theme_field(p, input, "Use it", t),
                None => div().child(text).into_any_element(),
            },
        };
        self.theme_line(line, t)
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(6.))
            .pr(scaled(7.))
            .py(spaced(2.))
            .child(option)
            .child(
                // Together, so that a narrow panel puts both on the next line.
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(6.))
                    .child(control)
                    .child(self.theme_reset(p, line, now.changed, t)),
            )
            .into_any_element()
    }

    /// The name of the picture behind the window, with the buttons that
    /// choose another or none.
    fn theme_picture(
        &self,
        p: u64,
        line: Line,
        now: &SettingNow,
        text: String,
        t: &Tokens,
    ) -> AnyElement {
        let row = || line.name().to_owned();
        let choose: Vec<Box<dyn Action>> = vec![Box::new(Select { row: row() }), Box::new(Edit)];
        let none = Set {
            row: row(),
            value: NO_PICTURE.to_owned(),
        };
        let has = !matches!(now.value.as_str(), None | Some("" | NO_PICTURE));
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .child(
                div()
                    .max_w(scaled(150.))
                    .truncate()
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child(crate::emoji::text(text)),
            )
            .child(self.theme_button(p, "choose-picture", "Choose a picture…", None, choose, t))
            .when(has, |d| {
                d.child(self.theme_button(
                    p,
                    "no-picture",
                    "No picture",
                    None,
                    vec![Box::new(none)],
                    t,
                ))
            })
            .into_any_element()
    }

    fn theme_toggle(
        p: u64,
        line: Line,
        title: &'static str,
        now: &SettingNow,
        t: &Tokens,
    ) -> AnyElement {
        let on = now.value == Value::Bool(true);
        let id = format!("kyubi.panel.theme_editor.{p}.toggle.{}", line.name());
        let set = Set {
            row: line.name().to_owned(),
            value: (!on).to_string(),
        };
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::CheckBox)
            .aria_label(title)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .pressable(id, press(p, vec![Box::new(set)]))
            .cursor_pointer()
            .flex_none()
            .size(scaled(17.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(Corner::Small(4.))
            .border(MARK)
            .map(|d| {
                if on {
                    d.border_color(t.link).bg(t.link)
                } else {
                    d.border_color(t.border).bg(t.background)
                }
            })
            .children(on.then(|| icon(Icon::Check, 12.).text_color(t.surface)))
            .into_any_element()
    }

    /// The box that opens the list of a value's choices, and the list.
    fn theme_choice(
        &self,
        p: u64,
        line: Line,
        title: &'static str,
        now: &SettingNow,
        text: String,
        t: &Tokens,
    ) -> AnyElement {
        let editor = &self.theme_editor;
        let open = match editor.open {
            Open::Choices(at) if editor.selected() == line => Some(at),
            _ => None,
        };
        let base = format!("kyubi.panel.theme_editor.{p}");
        let id = format!("{base}.choose.{}", line.name());
        let row = line.name();
        let hover = t.text_muted;
        let shown = div()
            .id(SharedString::from(id.clone()))
            .role(Role::ComboBox)
            .aria_label(title)
            .aria_value(text.clone())
            .aria_expanded(open.is_some())
            .pressable(
                id,
                press(
                    p,
                    vec![
                        Box::new(Select {
                            row: row.to_owned(),
                        }),
                        Box::new(Edit),
                    ],
                ),
            )
            .cursor_pointer()
            .w(scaled(230.))
            .h(scaled(27.))
            .px(scaled(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .stands_out(false)
            .border_color(t.border)
            .bg(t.background)
            .text_size(scaled(13.))
            .hover(move |d| d.border_color(hover))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(crate::emoji::text(text)),
            )
            .child(icon(Icon::ChevronDown, 12.).text_color(t.text_muted));
        let list = open.map(|at| {
            let choices = now.choices();
            let many = choices.len() > SHORT;
            let fits = fitting(choices, &editor.sought);
            ChoiceList {
                panel: p,
                base: base.clone(),
                title,
                current: now.value.as_str().unwrap_or_default(),
                fits: fits.iter().filter_map(|i| choices.get(*i)).collect(),
                at,
                field: editor
                    .input()
                    .filter(|_| many)
                    .map(|input| ("ThemeFind", input)),
                mark: None,
                pick: &|choice| {
                    Box::new(Set {
                        row: row.to_owned(),
                        value: choice.value.clone(),
                    })
                },
                cancel: &|| Box::new(Cancel),
            }
            .render(t, editor.window)
        });
        div()
            .relative()
            .flex_none()
            .child(shown)
            .children(list)
            .into_any_element()
    }

    /// Why the window is as it is, where that may surprise.
    fn window_note(&self) -> &'static str {
        let made = self.tokens.made;
        if made.has_picture() {
            "Kyubi covers more of the picture than the opacity says where text could be lost on it, \
             while text is kept readable. A theme you save gets a copy of the file as it is, with \
             whatever it says about where and when it was made."
        } else if made.is_through() {
            "Kyubi covers more than the opacity says where text could be lost on what is behind \
             the window, while text is kept readable."
        } else if self.tokens.high_contrast {
            "In high contrast the window is solid, without grain and in the theme's own accent \
             colour, until you allow them there."
        } else {
            "Something shows through only where your system can draw it. An effect of the theme \
             gives way when transparency is off in your system's settings. One you chose yourself \
             doesn't."
        }
    }

    /// What a tab says below its values.
    fn render_theme_note(&self, p: u64, t: &Tokens) -> Option<AnyElement> {
        let note = match self.theme_editor.tab {
            TabArg::Colours | TabArg::Shape => return None,
            TabArg::Text => {
                "User IDs, room addresses and server names are drawn in the code font. One that \
                 draws l, I and 1 alike, or 0 and O, makes a look-alike hard to see."
            }
            TabArg::Icons => {
                "A theme's folder can bring icons of its own. The lock, the shield and the key \
                 always come from Kyubi, so that no theme can make an unencrypted room look \
                 encrypted."
            }
            TabArg::Window => self.window_note(),
        };
        Some(
            div()
                .id(SharedString::from(format!("theme-{p}-note")))
                .role(Role::Paragraph)
                .aria_label(note)
                .flex_none()
                .px(scaled(16.))
                .py(spaced(8.))
                .text_size(scaled(12.))
                .text_color(t.text_muted)
                .child(note)
                .into_any_element(),
        )
    }

    /// The editor's field, with how it ends. `take` says what the first
    /// button does.
    fn theme_field(
        &self,
        p: u64,
        input: &gpui::Entity<gpui_base::input::InputState>,
        take: &'static str,
        t: &Tokens,
    ) -> AnyElement {
        div()
            .key_context("ThemeField")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(6.))
            .child(
                div()
                    .w(scaled(200.))
                    .h(scaled(27.))
                    .px(scaled(8.))
                    .flex()
                    .items_center()
                    .rounded(RADIUS_CONTROL)
                    .border(FOCUS)
                    .border_color(t.focus_ring)
                    .bg(t.background)
                    .text_size(scaled(13.))
                    .child(Input::new(input)),
            )
            .child(self.theme_button(p, "apply", take, None, vec![Box::new(Apply)], t))
            .child(self.theme_button(p, "cancel", "Cancel", None, vec![Box::new(Cancel)], t))
            .into_any_element()
    }

    /// What is not saved, where it would go, and the buttons for it.
    fn render_theme_foot(&self, p: u64, t: &Tokens, cx: &App) -> AnyElement {
        let editor = &self.theme_editor;
        if let (Open::Name, Some(input)) = (editor.open, editor.input()) {
            return div()
                .flex_none()
                .px(scaled(12.))
                .py(spaced(8.))
                .border_t(OUTLINE)
                .border_color(t.divider)
                .child(self.theme_field(p, input, "Save", t))
                .into_any_element();
        }
        let library = library::library();
        let unsaved = self.theme_unsaved();
        let moves = self.theme_moves(cx);
        let hard = verdict::hard_to_read(&self.tokens);
        let wanted = Wanted::of(self.window_profile(), cx);
        let shown = library.named(wanted.appearance.theme.as_str());
        let mut said = match (shown, unsaved) {
            (None, _) => "The theme is not there.".to_owned(),
            (Some(theme), 0) if moves.is_empty() => {
                if theme.own {
                    format!("{} is your own.", theme.name)
                } else {
                    format!("{} is a built-in theme. Changes show at once.", theme.name)
                }
            }
            // What the settings take from other themes is as good as unsaved:
            // whoever gets the theme gets it without that.
            (Some(theme), 0) => {
                let what = match moves.as_slice() {
                    [(taken, id)] => {
                        let other = library.named(id).map_or(id.as_str(), |t| t.name.as_str());
                        format!("take {} from {other}", taken.words())
                    }
                    several => format!("take {} parts from other themes", several.len()),
                };
                format!(
                    "Your settings {what}. Saving puts that into {}.",
                    theme.name
                )
            }
            (Some(theme), unsaved) => {
                let changes = if unsaved == 1 {
                    "1 change is".to_owned()
                } else {
                    format!("{unsaved} changes are")
                };
                if theme.own {
                    format!(
                        "{changes} not saved. Saving changes your theme {}.",
                        theme.name
                    )
                } else {
                    format!(
                        "{changes} not saved. Saving makes your own copy of {}.",
                        theme.name
                    )
                }
            }
        };
        match hard {
            0 => {}
            1 => said.push_str(" One colour is hard to read."),
            n => said = format!("{said} {n} colours are hard to read."),
        }
        let own = shown.is_some_and(|theme| theme.own);
        // One that would do nothing now is faint, and a press says why. All
        // of them are always there, so that the values above stay where they
        // are when one is changed or put back (B1571).
        let button = |name: &str, label: &'static str, action: Box<dyn Action>, can: bool| {
            self.theme_button(p, name, label, None, vec![action], t)
                .when(!can, |d| d.opacity(t.fade(NOWHERE)))
        };
        let some = unsaved > 0;
        let savable = some || !moves.is_empty();
        div()
            .flex_none()
            .px(scaled(12.))
            .py(spaced(8.))
            .flex()
            .flex_col()
            .gap(scaled(7.))
            .border_t(OUTLINE)
            .border_color(t.divider)
            .child(
                div()
                    .id(SharedString::from(format!("theme-{p}-state")))
                    .role(Role::Status)
                    .aria_label(said.clone())
                    .min_h(scaled(2. * STATE))
                    .line_height(scaled(STATE))
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child(crate::emoji::text(said)),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(6.))
                    .child(
                        button("save", "Save", Box::new(Save), savable)
                            .font_weight(FontWeight::SEMIBOLD)
                            .border_color(t.accent),
                    )
                    .child(button(
                        "save_as_new",
                        "Save as new",
                        Box::new(SaveAsNew),
                        savable,
                    ))
                    .child(button("undo_all", "Undo all", Box::new(UndoAll), some))
                    .when(own, |d| {
                        d.child(button("put_aside", "Put aside", Box::new(PutAside), !some))
                    })
                    .child(button(
                        "folder",
                        "Open folder",
                        Box::new(OpenThemesFolder),
                        true,
                    )),
            )
            .into_any_element()
    }
}

/// The colour `along` a slider of a colour of `parts`: what it would be
/// there.
fn patch([lightness, chroma, hue]: [f64; 3], slider: SliderArg, along: f32) -> Hsla {
    let along = f64::from(along);
    let colour = Colour::from_oklch(match slider {
        SliderArg::Lightness => [along, chroma, hue],
        SliderArg::Colourfulness => [lightness, along * 0.32, hue],
        // A grey shows the hues too, or the slider would be blank.
        SliderArg::Hue => [lightness.clamp(0.4, 0.85), chroma.max(0.08), along * 360.],
    });
    crate::theme::drawn(colour.into())
}

/// Paints a track in patches, each in its colour.
fn paint_track(bar: Bounds<Pixels>, colour: &dyn Fn(f32) -> Hsla, window: &mut Window) {
    let count = f32::from(PATCHES);
    let step = bar.size.width / count;
    for n in 0..PATCHES {
        let at = f32::from(n);
        // A patch overlaps the next by a little, so that no seam shows.
        let patch = Bounds::new(
            point(bar.left() + step * at, bar.top()),
            size(
                (step + px(0.75)).min(bar.right() - bar.left() - step * at),
                bar.size.height,
            ),
        );
        window.paint_quad(fill(patch, colour((at + 0.5) / count)));
    }
}

/// Paints the thumb at `share` of a slider: ink with an edge around it.
fn paint_thumb(bounds: Bounds<Pixels>, share: f32, (ink, edge): (Hsla, Hsla), window: &mut Window) {
    let width = scaled(THUMB).to_pixels(window.rem_size());
    let left = bounds.left() + (bounds.size.width - width) * share;
    let thumb = Bounds::new(point(left, bounds.top()), size(width, bounds.size.height));
    window.paint_quad(fill(thumb, edge).corner_radii(px(3.)));
    let inside = thumb.inset(px(1.5));
    window.paint_quad(fill(inside, ink).corner_radii(px(2.)));
}
