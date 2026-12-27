// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How the background tasks are drawn (`tasks.rs`, D680;
//! [ui-and-keyboard.md, Background tasks](../../../../docs/ui-and-keyboard.md#background-tasks)),
//! and what a question says while its command goes on.

use std::ops::Range;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, Context, Div, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, div, px,
    relative, transparent_black, uniform_list,
};
use kyubi_core::appearance::RowMark;
use kyubi_core::layout::PanelId;
use kyubi_core::tasks::{Item, Over, Phase, Summary};

use super::badges::Badged as _;
use super::context_menu::HasMenu as _;
use super::context_menu::actions::Subject;
use super::identity::Element;
use super::key_tip::Words;
use super::keys_mark::wedge;
use super::navigator_view::id_text;
use super::questions::Answer;
use super::tasks::actions::{
    Cancel, Clear, ClearFinished, Fold, Open, Select, ToBackground, Toggle, TogglePause,
    TogglePauseAll, TryAgain, Unfold,
};
use super::tasks::{Row, StepName, Task};
use super::{PanelKind, Workspace};
use crate::a11y::{Pressable as _, click_handler};
use crate::accounts::Reader;
use crate::assets::{Icon, icon};
use crate::scroll::scroll_bar;
use crate::theme::{OUTLINE, PILL, RADIUS_CONTROL, fonts, scaled, spaced};
use crate::views::ViewKind;

/// The height of a row, in design pixels.
const ROW: f32 = 28.;
/// The height of the head.
const HEAD: f32 = 34.;
/// How far a step stands in from its task.
const INDENT: f32 = 26.;
/// The width of a task's progress bar.
const BAR: f32 = 72.;
/// What stands where nothing is listed.
const NOTHING: &str = "No background tasks";

/// What the button that cancels a task says.
const CANCEL: &str = "Cancel; what is done stays done";

/// How many tasks go on, inside a sentence.
fn going_on(active: usize) -> String {
    match active {
        0 => "nothing goes on".to_owned(),
        1 => "1 task goes on".to_owned(),
        n => format!("{n} tasks go on"),
    }
}

/// What the status bar's button says to a screen reader.
pub(super) fn button_label(summary: Summary) -> String {
    let missed = match summary.missed {
        0 => String::new(),
        1 => ", 1 ended with a part not done".to_owned(),
        n => format!(", {n} ended with a part not done"),
    };
    format!("Background tasks, {}{missed}", going_on(summary.active))
}

impl Workspace {
    /// The background tasks: a head with what is about all of them, and a
    /// row for each, with its steps under it where they are unfolded.
    pub(super) fn render_tasks(&self, panel: PanelId, cx: &Context<'_, Self>) -> AnyElement {
        let p = panel.raw();
        let t = &self.tokens;
        let count = self.tasks.rows().len();
        self.tasks.on_screen.set(true);
        let list = uniform_list(
            SharedString::from(format!("tasks-{p}-rows")),
            count,
            cx.processor(move |this: &mut Self, range: Range<usize>, _window, _cx| {
                range
                    .filter_map(|i| this.render_task_row(p, i))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.tasks.scroll)
        .flex_grow(1.)
        .min_h(px(0.));
        let empty = div()
            .id(SharedString::from(format!("tasks-{p}-empty")))
            .role(Role::Status)
            .aria_label(NOTHING)
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(scaled(8.))
            .text_size(scaled(13.))
            .text_color(t.text_muted)
            .child(icon(Icon::Tasks, 22.).text_color(t.text_muted))
            .child(NOTHING);
        div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .children((count > 0).then(|| self.render_tasks_head(p)))
            .child(
                div()
                    .id(SharedString::from(format!("tasks-{p}")))
                    .role(Role::ListBox)
                    .aria_label("Background tasks")
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .py(spaced(3.))
                    .map(|d| {
                        if count == 0 {
                            d.child(empty)
                        } else {
                            d.child(list).child(scroll_bar(&self.tasks.scroll))
                        }
                    }),
            )
            .into_any_element()
    }

    /// How many tasks go on, and the buttons that are about all of them.
    fn render_tasks_head(&self, p: u64) -> Div {
        let t = &self.tokens;
        let active = self.tasks.summary().active;
        let says = match (active, self.tasks.paused()) {
            (0, _) => "Nothing goes on".to_owned(),
            (1, 1) => "1 task, paused".to_owned(),
            (n, 0) => going_on(n),
            (n, held) if n == held => format!("{n} tasks, all paused"),
            (n, held) => format!("{n} tasks, {held} of them paused"),
        };
        let (pauses, goes_on, clears) = self.tasks.offered();
        let base = format!("kyubi.panel.tasks.{p}");
        let mut buttons = Vec::new();
        if pauses || goes_on {
            let label = if pauses {
                "Pause all"
            } else {
                "Go on with all"
            };
            buttons.push(self.text_button(
                p,
                format!("{base}.pause_all"),
                label,
                false,
                Box::new(TogglePauseAll),
            ));
        }
        if clears {
            buttons.push(self.text_button(
                p,
                format!("{base}.clear_finished"),
                "Clear finished",
                false,
                Box::new(ClearFinished),
            ));
        }
        div()
            .flex_none()
            .h(scaled(HEAD))
            .px(scaled(12.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .border_b(OUTLINE)
            .border_color(t.divider)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child(says),
            )
            .children(buttons)
    }

    /// Row `i`: a task, or one of its steps.
    fn render_task_row(&self, p: u64, i: usize) -> Option<AnyElement> {
        let row = self.tasks.rows().get(i).copied()?;
        let task = self.tasks.task(row.task)?;
        let count = self.tasks.rows().len();
        let id = match row.step {
            None => format!("task.{}", row.task),
            Some(at) => format!("task.{}.step.{at}", row.task),
        };
        let selected = self.tasks.selected() == Some(i);
        let focused =
            self.panel_kind(self.layout.focused_panel()) == PanelKind::View(ViewKind::Tasks);
        let keys = self.row_mark(focused, selected);
        let t = &self.tokens;
        let (label, body) = match row.step {
            None => self.task_line(p, row, task),
            Some(at) => self.task_step_line(task, at)?,
        };
        let select = Select {
            task: row.task,
            step: row.step,
        };
        let entry = div()
            .id(SharedString::from(format!("tasks-{p}-{id}")))
            .role(Role::ListBoxOption)
            .aria_label(label)
            .aria_selected(selected)
            .when(row.step.is_none() && task.folds(), |d| {
                d.aria_expanded(task.is_open())
            })
            .aria_position_in_set(i + 1)
            .aria_size_of_set(count)
            .selectable(
                format!("kyubi.panel.tasks.{p}.{id}"),
                Some(p),
                Box::new(select),
            )
            .menu_of(Subject::Task {
                task: row.task,
                step: row.step,
            })
            // The keys move the selection while the focus stays on the
            // panel, so the selected row is its active descendant.
            .when(
                selected,
                gpui::StatefulInteractiveElement::aria_active_descendant,
            )
            .cursor_pointer()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(scaled(6.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(7.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(if keys == RowMark::Outline {
                t.focus_ring
            } else {
                transparent_black()
            })
            .when(selected, |d| d.bg(t.hover))
            .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
            .children(body)
            .when(keys == RowMark::Wedge, |d| {
                d.child(wedge(t, false).debug_selector(|| format!("tasks-{p}-keys-{id}")))
            });
        Some(
            div()
                .w_full()
                .h(scaled(ROW))
                .px(scaled(5.))
                .flex()
                .flex_row()
                .when(row.step.is_some(), |d| d.pl(scaled(5. + INDENT)))
                .child(entry)
                .into_any_element(),
        )
    }

    /// What a task's row says to a screen reader, and what it draws.
    fn task_line(&self, p: u64, row: Row, task: &Task) -> (String, Vec<AnyElement>) {
        let t = &self.tokens;
        let title = self.task_title(task);
        let words = self.task_words(task);
        let account = task
            .account()
            .and_then(|at| Some((at, self.accounts.get(at)?)));
        let mut said = vec![title.clone(), words.clone()];
        said.extend(account.map(|(_, model)| model.label.clone()));
        let base = format!("kyubi.panel.tasks.{p}.task.{}", row.task);
        let mut body = vec![self.task_fold(p, &base, row, task)];
        if self.live_accounts().len() > 1
            && let Some((at, model)) = account
        {
            let whom = Self::marker_text(Reader::Eye, model);
            let whom = Words::naming(&whom, model.user_id.as_deref().as_slice());
            body.push(
                self.account_avatar(at, 14., Element::TabAccountAvatar)
                    .id(SharedString::from(format!(
                        "tasks-{p}-account-{}",
                        row.task
                    )))
                    .tooltip(self.key_tip_for(whom, None, |_| Vec::new()))
                    .into_any_element(),
            );
        }
        let phase = task.phase();
        let over = matches!(phase, Phase::Over(_));
        body.push(
            div()
                .flex_none()
                .max_w(relative(0.5))
                .truncate()
                .text_size(scaled(13.))
                .text_color(if over { t.text_muted } else { t.text })
                .child(crate::emoji::text(title))
                .into_any_element(),
        );
        body.push(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(scaled(12.))
                .text_color(match phase {
                    Phase::Over(Over::Missed | Over::Cut) => t.warning,
                    _ => t.text_muted,
                })
                .child(words)
                .into_any_element(),
        );
        if task.folds() && !over {
            body.push(self.task_bar(task).into_any_element());
        }
        body.extend(self.task_buttons(p, &base, row.task));
        (said.join(", "), body)
    }

    /// The arrow that lists a task's steps, or its place where the task has
    /// one step alone.
    fn task_fold(&self, p: u64, base: &str, row: Row, task: &Task) -> AnyElement {
        if !task.folds() {
            return div().flex_none().size(scaled(18.)).into_any_element();
        }
        let (label, mark, then): (_, _, Box<dyn Action>) = if task.is_open() {
            ("Hide the steps", Icon::ChevronDown, Box::new(Fold))
        } else {
            ("Show the steps", Icon::ChevronRight, Box::new(Unfold))
        };
        let select = Select {
            task: row.task,
            step: None,
        };
        self.row_button(
            p,
            format!("{base}.fold"),
            label,
            mark,
            vec![Box::new(select), then],
        )
    }

    /// How much of a task has its answer.
    fn task_bar(&self, task: &Task) -> Div {
        let t = &self.tokens;
        let tally = task.tally();
        let told = tally.done + tally.refused + tally.failed + tally.unclear + tally.not_sent;
        let all = told + tally.waiting + tally.out;
        #[expect(clippy::cast_precision_loss, reason = "a bar of 72 pixels")]
        let share = told as f32 / all.max(1) as f32;
        div()
            .flex_none()
            .w(scaled(BAR))
            .h(scaled(4.))
            .rounded(PILL)
            .bg(t.surface_raised)
            .child(div().h_full().w(relative(share)).rounded(PILL).bg(
                if task.phase() == Phase::Running {
                    t.accent
                } else {
                    t.text_muted
                },
            ))
    }

    /// The buttons of a task's row: what it offers now.
    fn task_buttons(&self, p: u64, base: &str, id: u64) -> Vec<AnyElement> {
        let Some((offers, clears)) = self.task_offers(Some(id)) else {
            return Vec::new();
        };
        let task = Some(id);
        let mut buttons = Vec::new();
        let mut offer = |name: &str, label, mark, action: Box<dyn Action>| {
            buttons.push(self.row_button(p, format!("{base}.{name}"), label, mark, vec![action]));
        };
        if offers.hold {
            offer(
                "pause",
                "Pause",
                Icon::Pause,
                Box::new(TogglePause { task }),
            );
        }
        if offers.go_on {
            offer("go_on", "Go on", Icon::Play, Box::new(TogglePause { task }));
        }
        if offers.again {
            let label = self.again_words(id);
            offer(
                "try_again",
                label,
                Icon::Refresh,
                Box::new(TryAgain { task }),
            );
        }
        if offers.end {
            offer("cancel", CANCEL, Icon::Close, Box::new(Cancel { task }));
        }
        if clears {
            let label = "Take off the list";
            offer("clear", label, Icon::Close, Box::new(Clear { task }));
        }
        buttons
    }

    /// What asking again about task `id` is called: going on where the user
    /// or a stop ended it, and trying again where a part failed.
    pub(super) fn again_words(&self, id: u64) -> &'static str {
        match self.tasks.task(id).map(Task::phase) {
            Some(Phase::Over(Over::Stopped | Over::Cut)) => "Go on with the rest",
            _ => "Try again",
        }
    }

    /// A small button of a row, which acts without choosing the row unless
    /// its first action does.
    fn row_button(
        &self,
        p: u64,
        id: String,
        label: &'static str,
        mark: Icon,
        actions: Vec<Box<dyn Action>>,
    ) -> AnyElement {
        let t = &self.tokens;
        let named = actions.last().map(|action| action.boxed_clone());
        let tip = self.key_tip_for(Words::say(label), Some(p), move |_| {
            named.iter().map(|action| action.boxed_clone()).collect()
        });
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label(label)
            .debug_selector(|| id.clone())
            .pressable(id, move |_, window, cx| {
                // The row under it is not pressed too.
                cx.stop_propagation();
                for action in &actions {
                    window.dispatch_action(action.boxed_clone(), cx);
                }
            })
            .tooltip(tip)
            .cursor_pointer()
            .flex_none()
            .size(scaled(20.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_CONTROL)
            .hover(|d| d.bg(t.surface_raised))
            .child(icon(mark, 13.).text_color(t.text_muted))
            .into_any_element()
    }

    /// What a step's row says to a screen reader, and what it draws.
    fn task_step_line(&self, task: &Task, at: usize) -> Option<(String, Vec<AnyElement>)> {
        let t = &self.tokens;
        let item = task.step(at)?;
        let words = task.step_words(at)?;
        let StepName { label, drawn, id } = self.step_name(task, at);
        let label = format!("{label}, {words}");
        let name = drawn.map(|name| {
            div()
                .flex_none()
                .max_w(relative(0.4))
                .truncate()
                .text_size(scaled(12.5))
                .text_color(t.text)
                .child(crate::emoji::text(name))
                .into_any_element()
        });
        let mut body: Vec<AnyElement> = name.into_iter().collect();
        body.extend(id.map(|id| {
            div()
                .flex_shrink(1.)
                .min_w_0()
                .truncate()
                .font_family(fonts::code())
                .text_size(scaled(11.))
                .text_color(t.text_muted)
                .child(id_text(id.clone(), &[id.as_str()]))
                .into_any_element()
        }));
        body.push(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_right()
                .text_size(scaled(12.))
                .text_color(match item {
                    Item::Refused | Item::Failed => t.danger,
                    Item::Unclear => t.warning,
                    _ => t.text_muted,
                })
                .child(words)
                .into_any_element(),
        );
        Some((label, body))
    }

    /// The status bar's button, which shows the background tasks and puts
    /// them away again: how many go on, and whether one ended with a part
    /// not done since they were last on screen.
    pub(super) fn render_tasks_button(&self) -> AnyElement {
        let t = &self.tokens;
        let summary = self.tasks.summary();
        let tip = if summary.missed > 0 {
            "Background tasks; not everything was done"
        } else {
            "Background tasks"
        };
        let ink = if summary.active > 0 {
            t.text
        } else {
            t.text_muted
        };
        let shown = self.goes_away(ViewKind::Tasks);
        // The key that opens the view too, while a press does the same.
        let tip = self.badge_tip_for(Words::say(tip), None, move |_| {
            let open: Option<Box<dyn Action>> = (!shown).then(|| Box::new(Open) as _);
            let toggle: Box<dyn Action> = Box::new(Toggle);
            [toggle].into_iter().chain(open).collect()
        });
        let press = click_handler(None, Box::new(Toggle));
        self.status_button("tasks", button_label(summary), press)
            .aria_toggled(shown.into())
            .when(shown, |d| d.bg(t.selection))
            .key_tipped(tip)
            .child(icon(Icon::Tasks, 13.).text_color(ink))
            .when(summary.active > 0, |d| {
                d.child(self.count_pill(summary.active as u64, false))
            })
            .when(summary.missed > 0, |d| {
                d.child(icon(Icon::Warning, 12.).text_color(t.warning))
            })
            .into_any_element()
    }

    /// The button that pauses background task `task` or goes on with it, for
    /// the question it came from.
    pub(super) fn pause_answer(&self, task: u64) -> Option<Answer> {
        let (offers, _) = self.task_offers(Some(task))?;
        let label = match (offers.hold, offers.go_on) {
            (true, _) => "Pause",
            (_, true) => "Go on",
            _ => return None,
        };
        let action = TogglePause { task: None };
        Some(Answer::plain("pause", label.to_owned(), action))
    }

    /// What the question of background task `task` offers beside stopping it.
    pub(super) fn task_answers(&self, task: u64) -> Vec<Answer> {
        let text = "Continue in background".to_owned();
        let background = Answer::plain("background", text, ToBackground);
        self.pause_answer(task)
            .into_iter()
            .chain([background])
            .collect()
    }
}
