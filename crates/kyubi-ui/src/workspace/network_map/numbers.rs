// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The numbers in the controls of the network map (D1293): the people
//! limits and the forces. Each can be typed, dragged, stepped with − and +,
//! which go on while they are held, and given its usual value again, with
//! the mouse or with the keys alone.
//!
//! How far a step goes, what a place on a slider stands for and what becomes
//! of a typed number is the core's (`kyubi_core::map_controls`, component
//! 215). Here is what each number is, where it goes, and how its row looks.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, AppContext as _, ClickEvent, Context, CursorStyle, Div, Entity,
    FocusHandle, Focusable as _, FontWeight, InteractiveElement, IntoElement as _, MouseButton,
    ParentElement as _, Role, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _,
    Subscription, Task, Window, div,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};
use kyubi_core::layout::PanelId;
use kyubi_core::map_controls::{kept_within, number_at, place_of, stepped};
use kyubi_core::navigator::Step;

use super::actions::{
    ApplyNumber, CancelNumber, ClearFilter, EditNumber, LeaveNumbers, NextNumber, NumberArg,
    PrevNumber, ResetForces, ResetLimits, ResetNumber, SelectNumber, SetNumber, StepNumber,
};
use super::filter::USUAL_STEPS;
use super::sim::ForceConfig;
use crate::a11y::Pressable as _;
use crate::actions::ActivatePanel;
use crate::assets::{Icon, icon};
use crate::theme::{FOCUS, OUTLINE, RADIUS_SMALL, fonts, scaled, spaced};
use crate::views::ViewKind;
use crate::workspace::slider::{self, Slider};
use crate::workspace::timeline_view::click_all;
use crate::workspace::{PanelKind, Workspace, move_in};

/// How long − or + is held before it goes on by itself.
const HOLD_WAIT: Duration = Duration::from_millis(400);
/// How long between its steps then.
const HOLD_EVERY: Duration = Duration::from_millis(60);
/// How often the graph is made again while a people limit moves.
const MOVING_EVERY: Duration = Duration::from_millis(150);

/// What a number is measured in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Unit {
    People,
    Percent,
    Pixels,
    Steps,
}

/// What a number of the controls is.
struct Facts {
    title: &'static str,
    /// Its name in accessibility IDs.
    slug: &'static str,
    least: u32,
    most: u32,
    /// Whether the slider gives more room to small numbers.
    curved: bool,
    unit: Unit,
}

impl NumberArg {
    /// The numbers, in the order of the controls.
    pub(super) const ALL: [Self; 8] = [
        Self::Connections,
        Self::PeoplePerRoom,
        Self::PeopleTotal,
        Self::CenterForce,
        Self::RepelForce,
        Self::LinkForce,
        Self::LinkDistance,
        Self::NodeSpacing,
    ];
    const FILTER: [Self; 1] = [Self::Connections];
    const LIMITS: [Self; 2] = [Self::PeoplePerRoom, Self::PeopleTotal];
    const FORCES: [Self; 5] = [
        Self::CenterForce,
        Self::RepelForce,
        Self::LinkForce,
        Self::LinkDistance,
        Self::NodeSpacing,
    ];

    const fn facts(self) -> Facts {
        let (title, slug, [least, most], unit) = match self {
            Self::Connections => ("Connections", "filter.steps", [0, 5], Unit::Steps),
            Self::PeoplePerRoom => ("Per room", "cap.room", [0, 5000], Unit::People),
            Self::PeopleTotal => ("Total shown", "cap.total", [0, 20_000], Unit::People),
            Self::CenterForce => ("Center force", "force.center", [0, 600], Unit::Percent),
            Self::RepelForce => ("Repel force", "force.repel", [20, 300], Unit::Percent),
            Self::LinkForce => (
                "Link force",
                "force.link_strength",
                [20, 300],
                Unit::Percent,
            ),
            Self::LinkDistance => (
                "Link distance",
                "force.link_distance",
                [40, 240],
                Unit::Percent,
            ),
            Self::NodeSpacing => ("Node spacing", "force.spacing", [0, 20], Unit::Pixels),
        };
        Facts {
            title,
            slug,
            least,
            most,
            curved: matches!(unit, Unit::People),
            unit,
        }
    }

    /// `n` of this, as the controls write it.
    fn text(self, n: u32) -> String {
        match self.facts().unit {
            Unit::People | Unit::Steps => n.to_string(),
            Unit::Percent => format!("{n}%"),
            Unit::Pixels => format!("{n} px"),
        }
    }
}

/// The number that `text` is, with its unit or without. Its thousands may be
/// apart, by a comma or a space.
fn read(text: &str, unit: Unit) -> Option<u32> {
    let text = text.trim();
    let text = match unit {
        Unit::People | Unit::Steps => Some(text),
        Unit::Percent => text.strip_suffix('%'),
        Unit::Pixels => text.strip_suffix("px"),
    }
    .unwrap_or(text)
    .trim_end();
    let groups: Vec<&str> = text.split([',', ' ']).collect();
    let all_digits = groups
        .iter()
        .all(|group| !group.is_empty() && group.chars().all(|c| c.is_ascii_digit()));
    let thousands = groups.first().is_some_and(|first| first.len() <= 3)
        && groups.iter().skip(1).all(|group| group.len() == 3);
    if !all_digits || (groups.len() > 1 && !thousands) {
        return None;
    }
    // More digits than fit are more than any number here may be.
    Some(groups.concat().parse().unwrap_or(u32::MAX))
}

/// `to` percent of `usual`.
fn of_usual(to: u32, usual: f32) -> f32 {
    f32::from(u16::try_from(to).unwrap_or(u16::MAX)) / 100. * usual
}

/// A strength as percent of the usual, or a length as whole pixels where
/// `usual` is 100.
fn in_percent(now: f32, usual: f32) -> u32 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a strength the simulation keeps between 0 and a few times the usual"
    )]
    let percent = (now / usual * 100.).round().max(0.) as u32;
    percent
}

/// The field a number is typed in.
struct Typing {
    input: Entity<InputState>,
    _heard: Subscription,
}

/// What the window keeps of the numbers, beside their values.
#[derive(Default)]
pub(in super::super) struct NumbersUi {
    /// The number the keys are on.
    at: Option<NumberArg>,
    /// Whether that one is being typed.
    typed: bool,
    typing: Option<Typing>,
    /// The slider the mouse holds.
    held: slider::Held,
    /// Whether the button that is held has gone on by itself, so that letting
    /// it go is no press.
    went_on: Rc<Cell<bool>>,
    /// Steps while − or + is held: of which number, and which of the two.
    holding: Option<((NumberArg, i32), Task<()>)>,
    /// Makes the graph again while a limit moves.
    due: Option<Task<()>>,
}

impl NumbersUi {
    /// Whether the keys are on a number.
    pub(super) const fn has_keys(&self) -> bool {
        self.at.is_some()
    }

    /// The number being typed.
    #[cfg(test)]
    pub(in super::super) fn typed(&self) -> Option<NumberArg> {
        self.at.filter(|_| self.typed)
    }
}

/// Registers the handlers of the numbers' actions.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, a: &SetNumber, window, cx| {
        this.apply_map_number(false, window, cx);
        this.set_map_number(a.number, a.to, cx);
    }))
    .on_action(cx.listener(|this, a: &StepNumber, window, cx| {
        this.apply_map_number(false, window, cx);
        if let Some(number) = a.number.or(this.network_map.numbers.at) {
            this.step_map_number(number, a.by, cx);
        }
    }))
    .on_action(cx.listener(|this, a: &SelectNumber, window, cx| {
        this.select_map_number(Some(a.number), window, cx);
    }))
    .on_action(cx.listener(|this, a: &EditNumber, window, cx| {
        this.edit_map_number(a.number, window, cx);
    }))
    .on_action(cx.listener(|this, _: &NextNumber, window, cx| {
        this.turn_map_number(Step::Next, window, cx);
    }))
    .on_action(cx.listener(|this, _: &PrevNumber, window, cx| {
        this.turn_map_number(Step::Prev, window, cx);
    }))
    .on_action(cx.listener(|this, _: &LeaveNumbers, window, cx| {
        this.select_map_number(None, window, cx);
    }))
    .on_action(cx.listener(|this, _: &ApplyNumber, window, cx| {
        this.apply_map_number(true, window, cx);
    }))
    .on_action(cx.listener(|this, _: &CancelNumber, window, cx| {
        this.shut_map_field(window, cx);
    }))
    .on_action(cx.listener(|this, _: &ResetNumber, _, cx| {
        if let Some(number) = this.network_map.numbers.at {
            this.reset_map_numbers(&[number], cx);
        }
    }))
    .on_action(cx.listener(|this, _: &ResetLimits, window, cx| {
        this.apply_map_number(false, window, cx);
        this.reset_map_numbers(&NumberArg::LIMITS, cx);
    }))
    .on_action(cx.listener(|this, _: &ResetForces, window, cx| {
        this.apply_map_number(false, window, cx);
        this.reset_map_numbers(&NumberArg::FORCES, cx);
    }))
}

impl Workspace {
    /// What `number` is now.
    pub(in super::super) fn map_number(&self, number: NumberArg) -> u32 {
        let nm = &self.network_map;
        let (now, usual) = (nm.force_config(), ForceConfig::default());
        let people = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        match number {
            NumberArg::Connections => nm.choice.steps,
            NumberArg::PeoplePerRoom => people(nm.max_people_per_room),
            NumberArg::PeopleTotal => people(nm.max_people_total),
            NumberArg::CenterForce => in_percent(now.center_strength, usual.center_strength),
            NumberArg::RepelForce => in_percent(now.repel_strength, usual.repel_strength),
            NumberArg::LinkForce => in_percent(now.link_strength, usual.link_strength),
            NumberArg::LinkDistance => in_percent(now.link_distance, usual.link_distance),
            NumberArg::NodeSpacing => in_percent(now.collide_padding, 100.),
        }
    }

    /// What `number` is unless the user changed it here: a limit's setting,
    /// and the strength the forces were made for.
    fn usual_map_number(&self, number: NumberArg, cx: &App) -> u32 {
        match number {
            NumberArg::Connections => USUAL_STEPS,
            NumberArg::PeoplePerRoom => self.network_map_settings(cx).max_people_per_room.get(),
            NumberArg::PeopleTotal => self.network_map_settings(cx).max_people_total.get(),
            NumberArg::NodeSpacing => in_percent(ForceConfig::default().collide_padding, 100.),
            NumberArg::CenterForce
            | NumberArg::RepelForce
            | NumberArg::LinkForce
            | NumberArg::LinkDistance => 100,
        }
    }

    /// Gives `number` the value `to`, or the end of its range that `to` is
    /// beyond, and has the map follow.
    fn set_map_number(&mut self, number: NumberArg, to: u32, cx: &mut Context<'_, Self>) {
        let Facts { least, most, .. } = number.facts();
        let to = kept_within(to, least, most);
        if to == self.map_number(number) {
            return;
        }
        let people = usize::try_from(to).unwrap_or(usize::MAX);
        let usual = ForceConfig::default();
        let mut forces = self.network_map.force_config();
        match number {
            NumberArg::Connections => self.network_map.choice.steps = to,
            NumberArg::PeoplePerRoom => self.network_map.max_people_per_room = people,
            NumberArg::PeopleTotal => self.network_map.max_people_total = people,
            NumberArg::CenterForce => forces.center_strength = of_usual(to, usual.center_strength),
            NumberArg::RepelForce => forces.repel_strength = of_usual(to, usual.repel_strength),
            NumberArg::LinkForce => forces.link_strength = of_usual(to, usual.link_strength),
            NumberArg::LinkDistance => forces.link_distance = of_usual(to, usual.link_distance),
            NumberArg::NodeSpacing => forces.collide_padding = of_usual(to, 100.),
        }
        if NumberArg::LIMITS.contains(&number) || NumberArg::FILTER.contains(&number) {
            self.map_limit_changed(cx);
        } else {
            self.network_map.sim.set_force_config(forces);
            self.settle_or_animate_network(cx);
        }
        self.network_map_acted(cx);
    }

    /// Makes the graph again for a changed limit: at once, or now and then
    /// while the mouse still moves it, as it takes a while for many people.
    fn map_limit_changed(&mut self, cx: &mut Context<'_, Self>) {
        let numbers = &mut self.network_map.numbers;
        let moving = numbers.held.borrow().is_some() || numbers.went_on.get();
        if !moving {
            numbers.due = None;
            self.rebuild_network_map_graph(cx);
        } else if numbers.due.is_none() {
            numbers.due = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(MOVING_EVERY).await;
                let _gone = this.update(cx, |this, cx| {
                    this.network_map.numbers.due = None;
                    this.rebuild_network_map_graph(cx);
                });
            }));
        }
    }

    /// Moves `number` by `by` steps, and gives whether it moved.
    fn step_map_number(&mut self, number: NumberArg, by: i32, cx: &mut Context<'_, Self>) -> bool {
        let Facts { least, most, .. } = number.facts();
        let was = self.map_number(number);
        let mut now = was;
        for _ in 0..by.unsigned_abs() {
            let next = stepped(now, least, most, by > 0);
            if next == now {
                break;
            }
            now = next;
        }
        self.set_map_number(number, now, cx);
        now != was
    }

    /// Gives `numbers` their usual values again.
    fn reset_map_numbers(&mut self, numbers: &[NumberArg], cx: &mut Context<'_, Self>) {
        for number in numbers {
            let usual = self.usual_map_number(*number, cx);
            self.set_map_number(*number, usual, cx);
        }
    }

    /// Puts the keys on `number`, or off the numbers.
    pub(super) fn select_map_number(
        &mut self,
        number: Option<NumberArg>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // What is typed in another one is taken, as by a click elsewhere.
        self.apply_map_number(false, window, cx);
        self.network_map.numbers.at = number;
        if number.is_some() {
            self.network_map.controls_open = true;
        }
        self.network_map_acted(cx);
    }

    /// Puts the keys on the next number, or the one before.
    fn turn_map_number(&mut self, step: Step, window: &mut Window, cx: &mut Context<'_, Self>) {
        let all = NumberArg::ALL;
        let now = self.network_map.numbers.at;
        let at = now.and_then(|now| all.iter().position(|number| *number == now));
        let to = move_in(at, all.len(), step).and_then(|to| all.get(to).copied());
        self.select_map_number(to.or(now), window, cx);
    }

    /// Opens the field of `number`, or of the one the keys are on, with its
    /// value selected.
    fn edit_map_number(
        &mut self,
        number: Option<NumberArg>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(number) = number.or(self.network_map.numbers.at) else {
            return;
        };
        self.select_map_number(Some(number), window, cx);
        let now = self.map_number(number).to_string();
        let input = self.map_number_input(window, cx);
        input.update(cx, |input, cx| {
            let label = format!("New value for {}", number.facts().title);
            input.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some(label.into()))
                    .with_accessibility_id(Some("kyubi.network_map.number.field".into())),
            );
            input.set_value(now, window, cx);
            input.select_all(window, cx);
        });
        self.network_map.numbers.typed = true;
        self.sync_focus(window, cx);
        self.network_map_acted(cx);
    }

    /// The one field of the numbers, made when it is first asked for.
    fn map_number_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<InputState> {
        if let Some(typing) = &self.network_map.numbers.typing {
            return typing.input.clone();
        }
        let input = cx.new(|cx| InputState::new(window, cx));
        let heard = cx.subscribe_in(&input, window, |this: &mut Self, _, event, window, cx| {
            // A click elsewhere takes what was typed.
            if matches!(event, InputEvent::Blur) {
                this.apply_map_number(false, window, cx);
            }
        });
        self.network_map.numbers.typing = Some(Typing {
            input: input.clone(),
            _heard: heard,
        });
        input
    }

    /// Takes what is typed. What is no number is refused, and the field stays
    /// where the user asked for it (`asked`).
    fn apply_map_number(&mut self, asked: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        let numbers = &self.network_map.numbers;
        let (true, Some(number), Some(typing)) = (numbers.typed, numbers.at, &numbers.typing)
        else {
            return;
        };
        let typed = read(&typing.input.read(cx).value(), number.facts().unit);
        if let Some(to) = typed {
            self.set_map_number(number, to, cx);
        } else if asked {
            let now = number.text(self.map_number(number));
            self.status = Some(format!("Refused: type a whole number, such as {now}").into());
            self.network_map_acted(cx);
            return;
        }
        self.shut_map_field(window, cx);
    }

    /// Closes the field, and gives the map the keys back.
    fn shut_map_field(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if std::mem::take(&mut self.network_map.numbers.typed) {
            self.sync_focus(window, cx);
            self.network_map_acted(cx);
        }
    }

    /// The field that has the keys while the map in `panel` has the focus.
    pub(in super::super) fn map_field_handle(
        &self,
        panel: PanelId,
        cx: &App,
    ) -> Option<FocusHandle> {
        if self.panel_kind(panel) != PanelKind::View(ViewKind::NetworkMap) {
            return None;
        }
        if let Some(find) = self.map_find_handle(cx) {
            return Some(find);
        }
        let numbers = &self.network_map.numbers;
        if !numbers.typed || !self.network_map.controls_open {
            return None;
        }
        Some(numbers.typing.as_ref()?.input.read(cx).focus_handle(cx))
    }

    /// Goes on stepping `number` while its button is held.
    fn hold_map_number(
        &mut self,
        number: NumberArg,
        by: i32,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.apply_map_number(false, window, cx);
        self.network_map.numbers.went_on.set(false);
        let steps = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(HOLD_WAIT).await;
            loop {
                let moved = this.update(cx, |this, cx| {
                    this.network_map.numbers.went_on.set(true);
                    this.network_map.controls_open && this.step_map_number(number, by, cx)
                });
                if !matches!(moved, Ok(true)) {
                    return;
                }
                cx.background_executor().timer(HOLD_EVERY).await;
            }
        });
        self.network_map.numbers.holding = Some(((number, by), steps));
    }

    /// The people limits and the forces, each with its heading.
    pub(super) fn render_map_numbers(
        &self,
        p: u64,
        base: &str,
        cx: &Context<'_, Self>,
    ) -> [AnyElement; 3] {
        [
            (
                "Filter",
                "filter",
                &NumberArg::FILTER[..],
                Box::new(ClearFilter) as Box<dyn Action>,
            ),
            (
                "People limits",
                "limits",
                &NumberArg::LIMITS[..],
                Box::new(ResetLimits) as Box<dyn Action>,
            ),
            (
                "Forces",
                "forces",
                &NumberArg::FORCES[..],
                Box::new(ResetForces) as Box<dyn Action>,
            ),
        ]
        .map(|(title, slug, numbers, reset)| {
            let changed = numbers
                .iter()
                .any(|number| self.map_number(*number) != self.usual_map_number(*number, cx))
                || (slug == "filter" && self.network_map.choice.narrows());
            let rows: Vec<_> = numbers
                .iter()
                .map(|number| self.render_map_number(p, base, *number, cx))
                .collect();
            div()
                .flex()
                .flex_col()
                .gap(scaled(6.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(self.controls_section_title(title))
                        .child(self.render_map_reset(p, base, (slug, title), changed, reset)),
                )
                .children(rows)
                .into_any_element()
        })
    }

    /// The button that gives a group its usual values again. It keeps its
    /// place while there is nothing to reset, so that nothing moves.
    fn render_map_reset(
        &self,
        p: u64,
        base: &str,
        (slug, title): (&'static str, &'static str),
        changed: bool,
        reset: Box<dyn Action>,
    ) -> Stateful<Div> {
        let t = &self.tokens;
        let id = format!("{base}.reset_{slug}");
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label(format!("Reset {}", title.to_lowercase()))
            .when(!changed, |d| {
                d.aria_description("They have their usual values")
            })
            .pressable(id, click_all(p, vec![reset]))
            .px(scaled(6.))
            .py(spaced(1.))
            .rounded(RADIUS_SMALL)
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(4.))
            .text_size(scaled(11.))
            .text_color(if changed { t.text } else { t.text_muted })
            .when(changed, |d| d.cursor_pointer().hover(|d| d.bg(t.hover)))
            .when(!changed, |d| d.opacity(t.fade(0.55)))
            .child(icon(Icon::Reset, 11.).text_color(if changed { t.text } else { t.text_muted }))
            .child("Reset")
    }

    /// One number: its name and value, and −, a slider and + below.
    fn render_map_number(
        &self,
        p: u64,
        base: &str,
        number: NumberArg,
        cx: &Context<'_, Self>,
    ) -> Div {
        let t = &self.tokens;
        let facts = number.facts();
        let now = self.map_number(number);
        let keyed = self.network_map.numbers.at == Some(number);
        let id = format!("{base}.{}", facts.slug);
        let Facts {
            least,
            most,
            curved,
            ..
        } = facts;
        let act = move |action: Box<dyn Action>, window: &mut Window, cx: &mut App| {
            window.dispatch_action(Box::new(ActivatePanel { panel: p }), cx);
            window.dispatch_action(action, cx);
        };
        let track = slider::slider(
            Slider {
                id: format!("{id}.slider"),
                label: facts.title.into(),
                numbers: [now, least, most],
                place: place_of(now, least, most, curved),
                value: number.text(now).into(),
                keyed,
                held: Rc::clone(&self.network_map.numbers.held),
                placed: Rc::new(move |place, window, cx| {
                    let to = number_at(place, least, most, curved);
                    if to != now {
                        act(Box::new(SetNumber { number, to }), window, cx);
                    }
                }),
                stepped: Rc::new(move |up, window, cx| {
                    let by = if up { 1 } else { -1 };
                    let number = Some(number);
                    act(Box::new(StepNumber { number, by }), window, cx);
                }),
                picked: Rc::new(move |window, cx| {
                    act(Box::new(SelectNumber { number }), window, cx);
                }),
            },
            t,
        );
        div()
            .flex()
            .flex_col()
            .gap(scaled(2.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(scaled(11.5))
                            .when(keyed, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .text_color(t.text)
                            .child(facts.title),
                    )
                    .child(self.render_map_value(p, &id, number, now)),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(6.))
                    .child(self.render_map_step(p, &id, number, (now > least, -1), cx))
                    .child(track)
                    .child(self.render_map_step(p, &id, number, (now < most, 1), cx)),
            )
    }

    /// The value of a number: a press makes it a field of the same size.
    fn render_map_value(&self, p: u64, id: &str, number: NumberArg, now: u32) -> AnyElement {
        let t = &self.tokens;
        let numbers = &self.network_map.numbers;
        let shape = div()
            .w(scaled(68.))
            .h(scaled(22.))
            .px(scaled(6.))
            .flex()
            .flex_row()
            .items_center()
            .rounded(RADIUS_SMALL)
            .font_family(fonts::code())
            .text_size(scaled(11.))
            .text_color(t.text);
        if numbers.typed
            && numbers.at == Some(number)
            && let Some(typing) = &numbers.typing
        {
            return shape
                .key_context("MapNumber")
                .border(FOCUS)
                .border_color(t.focus_ring)
                .bg(t.background)
                .child(Input::new(&typing.input))
                .into_any_element();
        }
        let (id, text) = (format!("{id}.value"), number.text(now));
        let edit = EditNumber {
            number: Some(number),
        };
        shape
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label(format!("{}, {text}", number.facts().title))
            .aria_description("Type a value")
            .pressable(id, click_all(p, vec![Box::new(edit)]))
            .cursor(CursorStyle::IBeam)
            .justify_end()
            .border(OUTLINE)
            .border_color(t.divider)
            .hover(|d| d.border_color(t.border))
            .child(text)
            .into_any_element()
    }

    /// − or +, which goes on while it is held. `can` says whether there is a
    /// step left.
    fn render_map_step(
        &self,
        p: u64,
        id: &str,
        number: NumberArg,
        (can, by): (bool, i32),
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        let t = &self.tokens;
        let title = number.facts().title;
        let (id, label, sign) = if by < 0 {
            (format!("{id}.dec"), format!("Less {title}"), Icon::Minus)
        } else {
            (format!("{id}.inc"), format!("More {title}"), Icon::Plus)
        };
        let went_on = Rc::clone(&self.network_map.numbers.went_on);
        let step = StepNumber {
            number: Some(number),
            by,
        };
        let press = click_all(p, vec![Box::new(step)]);
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label(label)
            .pressable(id, move |event: &ClickEvent, window, cx| {
                if !went_on.replace(false) {
                    press(event, window, cx);
                }
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.hold_map_number(number, by, window, cx);
                }),
            )
            // Before the click, which has the last word on the event.
            .capture_any_mouse_up(cx.listener(move |this, _, _, _| {
                let own = |held: &mut (_, _)| held.0 == (number, by);
                let _stopped = this.network_map.numbers.holding.take_if(own);
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| {
                    // Every button hears of it, not only the one let go of.
                    let numbers = &mut this.network_map.numbers;
                    let own = |held: &mut (_, _)| held.0 == (number, by);
                    if numbers.holding.take_if(own).is_some() {
                        numbers.went_on.set(false);
                    }
                }),
            )
            .flex_none()
            .size(scaled(22.))
            .rounded(RADIUS_SMALL)
            .bg(t.surface_raised)
            .border(OUTLINE)
            .border_color(t.divider)
            .flex()
            .items_center()
            .justify_center()
            .when(can, |d| d.cursor_pointer().hover(|d| d.bg(t.hover)))
            .child(icon(sign, 11.).text_color(if can { t.text } else { t.text_muted }))
    }
}

#[cfg(test)]
mod tests {
    use super::{NumberArg, Unit, read};

    #[test]
    fn a_typed_number_may_have_its_unit_and_separators() {
        for (text, unit, number) in [
            ("50", Unit::People, Some(50)),
            (" 1,500 ", Unit::People, Some(1500)),
            ("12 000", Unit::People, Some(12_000)),
            ("120%", Unit::Percent, Some(120)),
            ("120 %", Unit::Percent, Some(120)),
            ("8 px", Unit::Pixels, Some(8)),
            ("99999999999", Unit::People, Some(u32::MAX)),
            ("", Unit::People, None),
            ("-5", Unit::People, None),
            ("1.5", Unit::People, None),
            ("1,5", Unit::People, None),
            ("1 5", Unit::People, None),
            ("1000,000", Unit::People, None),
            ("50%", Unit::People, None),
            ("8 px", Unit::Percent, None),
            ("many", Unit::People, None),
        ] {
            assert_eq!(read(text, unit), number, "{text}");
        }
        for number in NumberArg::ALL {
            assert_eq!(read(&number.text(40), number.facts().unit), Some(40));
        }
    }
}
