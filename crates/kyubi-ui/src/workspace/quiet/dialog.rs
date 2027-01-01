// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The dialog of mutes, of levels and of "Does this notify?" (D340, D342,
//! D500): a title, a
//! few sentences and a column of buttons, over the window as the palette is.
//! The arrow keys, `j` and `k` go along the buttons, `enter` does what the
//! selected one says, and `escape` or a press outside closes it. It gives
//! the focus back to where it was before its button acts.

use gpui::{
    AnyElement, Context, FocusHandle, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, WeakEntity, Window, div, prelude::FluentBuilder as _,
};

use super::actions::{self, For, LevelArg};
use super::{Subject, Workspace};
use crate::a11y::Pressable as _;
use crate::assets::{Icon, icon};
use crate::snapshot::QuietDialogSnap;
use crate::theme::{
    OUTLINE, RADIUS_CONTROL, RADIUS_OVERLAY, Tokens, scaled, shape::Depth as _, spaced,
};

/// The dialog's key context.
const CONTEXT: &str = "QuietDialog";

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Run {
    /// Mute the subject for so long.
    Mute(For),
    /// Take the subject's mute off.
    Unmute,
    /// Take the mute of the subject's account off.
    UnmuteAccount,
    /// Set the subject's level.
    Level(LevelArg),
    /// Have `@room` count as the other of a mention and an ordinary message
    /// in the subject. The dialog stays open.
    RoomMentions,
    /// Ask for the subject's level.
    Levels,
    /// Turn "do not disturb" off.
    EndDoNotDisturb,
    /// Open the settings at the one with this key, on the account's tab.
    OpenSetting(&'static str),
    /// Only close the dialog.
    Close,
}

/// One button.
pub(super) struct Choice {
    /// Names it in its accessibility ID, `kyubi.quiet.choice.<id>`.
    id: &'static str,
    label: SharedString,
    /// What it means, in smaller print beside its label.
    says: Option<SharedString>,
    /// Whether it is what is set now.
    current: bool,
    /// For a checkbox, whether it is ticked.
    ticked: Option<bool>,
    run: Run,
}

impl Choice {
    pub(super) fn new(id: &'static str, label: impl Into<SharedString>, run: Run) -> Self {
        Self {
            id,
            label: label.into(),
            says: None,
            current: false,
            ticked: None,
            run,
        }
    }

    /// With what it means.
    pub(super) fn says(mut self, says: impl Into<SharedString>) -> Self {
        self.says = Some(says.into());
        self
    }

    /// Whether it is what is set now.
    pub(super) const fn current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }

    /// As a checkbox, which is ticked or not.
    pub(super) const fn ticked(mut self, ticked: bool) -> Self {
        self.ticked = Some(ticked);
        self
    }
}

/// The box of a checkbox.
fn tick_box(ticked: bool, t: &Tokens) -> gpui::Div {
    div()
        .size(scaled(14.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(scaled(3.))
        .border_1()
        .border_color(if ticked { t.accent } else { t.border })
        .when(ticked, |d| {
            d.bg(t.accent)
                .child(icon(Icon::Check, 11.).text_color(t.on_accent))
        })
}

/// The open dialog.
pub(crate) struct Dialog {
    workspace: WeakEntity<Workspace>,
    subject: Subject,
    title: SharedString,
    text: Vec<String>,
    choices: Vec<Choice>,
    selected: usize,
    tokens: Tokens,
    /// Where the focus was.
    back: Option<FocusHandle>,
    focus: FocusHandle,
    _blur: Subscription,
}

impl Dialog {
    pub(super) fn new(
        workspace: WeakEntity<Workspace>,
        subject: Subject,
        (title, text, choices): (SharedString, Vec<String>, Vec<Choice>),
        tokens: Tokens,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        // A dialog that lost the keys, to the palette or a panel, is over.
        let blur = cx.on_blur(&focus, window, |this: &mut Self, _, cx| {
            let dialog = cx.entity_id();
            let _gone = this.workspace.update(cx, |w, cx| {
                let open = w.quiet.dialog.as_ref();
                if open.is_some_and(|open| open.entity_id() == dialog) {
                    w.quiet.dialog = None;
                    w.data_revision += 1;
                    cx.notify();
                }
            });
        });
        let back = window.focused(cx);
        window.focus(&focus, cx);
        let selected = choices.iter().position(|c| c.current).unwrap_or(0);
        Self {
            workspace,
            subject,
            title,
            text,
            choices,
            selected,
            tokens,
            back,
            focus,
            _blur: blur,
        }
    }

    /// The account it is about.
    pub(super) const fn account(&self) -> usize {
        self.subject.account
    }

    /// Where the focus was before the dialog.
    pub(crate) fn back(&self) -> Option<FocusHandle> {
        self.back.clone()
    }

    /// The dialog for the snapshot.
    pub(super) fn snap(&self) -> QuietDialogSnap {
        QuietDialogSnap {
            title: self.title.to_string(),
            text: self.text.join("\n"),
            choices: self.choices.iter().map(|choice| choice.id).collect(),
            current: self.choices.iter().find(|c| c.current).map(|c| c.id),
            ticked: self
                .choices
                .iter()
                .filter(|c| c.ticked == Some(true))
                .map(|c| c.id)
                .collect(),
            selected: self.selected,
        }
    }

    /// Whether it is about `subject`.
    pub(super) fn is_about(&self, subject: Subject) -> bool {
        self.subject == subject
    }

    /// Ticks the checkbox that does `run`, or takes its tick away.
    pub(super) fn tick(&mut self, run: Run, ticked: bool, cx: &mut Context<'_, Self>) {
        for choice in self.choices.iter_mut().filter(|c| c.run == run) {
            choice.ticked = Some(ticked);
        }
        cx.notify();
    }

    fn step(&mut self, forward: bool, cx: &mut Context<'_, Self>) {
        let n = self.choices.len().max(1);
        self.selected = (self.selected + if forward { 1 } else { n - 1 }) % n;
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let (dialog, back) = (cx.entity_id(), self.back.clone());
        let _gone = self
            .workspace
            .update(cx, |w, cx| w.close_quiet(dialog, back.as_ref(), window, cx));
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let run = self
            .choices
            .get(self.selected)
            .map_or(Run::Close, |choice| choice.run);
        let subject = self.subject;
        // A checkbox changes under the pointer: more may be set here. It is
        // ticked once the account has kept the change.
        let stays = self
            .choices
            .get(self.selected)
            .is_some_and(|choice| choice.ticked.is_some());
        if !stays {
            self.close(window, cx);
        }
        let _gone = self
            .workspace
            .update(cx, |w, cx| w.run_choice(subject, run, window, cx));
    }

    fn render_choice(&self, ix: usize, choice: &Choice, cx: &Context<'_, Self>) -> AnyElement {
        let t = &self.tokens;
        let selected = ix == self.selected;
        let dialog = cx.entity().downgrade();
        // Where one is set now, each has the column of its mark.
        let mark = self.choices.iter().any(|c| c.current).then(|| {
            let column = div().flex_none().w(scaled(14.));
            match choice.ticked {
                Some(ticked) => column.child(tick_box(ticked, t)),
                None => column.when(choice.current, |d| {
                    d.child(icon(Icon::Check, 13.).text_color(t.text))
                }),
            }
        });
        div()
            .id(SharedString::from(format!("quiet-choice-{}", choice.id)))
            .role(if choice.ticked.is_some() {
                Role::CheckBox
            } else {
                Role::Button
            })
            .when_some(choice.ticked, |d, ticked| d.aria_toggled(ticked.into()))
            .aria_label(if choice.current {
                format!("{}, set now", choice.label).into()
            } else {
                choice.label.clone()
            })
            .when_some(
                choice.says.clone(),
                gpui::StatefulInteractiveElement::aria_description,
            )
            .aria_position_in_set(ix + 1)
            .aria_size_of_set(self.choices.len())
            .pressable(
                format!("kyubi.quiet.choice.{}", choice.id),
                cx.listener(move |this, _, window, cx| {
                    this.selected = ix;
                    this.confirm(window, cx);
                }),
            )
            // As the menu's entries have it, and for the same reason.
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                let _gone = dialog.update(cx, |this, cx| {
                    this.selected = ix;
                    this.confirm(window, cx);
                });
            })
            .when(
                selected,
                gpui::StatefulInteractiveElement::aria_active_descendant,
            )
            // The pointer and the keys move one selection.
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if *over && this.selected != ix {
                    this.selected = ix;
                    cx.notify();
                }
            }))
            .cursor_pointer()
            // What is no level stands apart from the levels.
            .when(choice.ticked.is_some(), |d| d.mt(scaled(5.)).mb(scaled(5.)))
            .px(scaled(9.))
            .py(spaced(5.))
            .rounded(RADIUS_CONTROL)
            .text_size(scaled(13.))
            .text_color(t.text)
            .when(selected, |d| d.bg(t.selection))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(7.))
            .children(mark)
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(choice.label.clone())
                    .children(choice.says.clone().map(|says| {
                        div()
                            .text_size(scaled(11.5))
                            .text_color(t.text_muted)
                            .child(says)
                    })),
            )
            .into_any_element()
    }
}

impl Render for Dialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let t = &self.tokens;
        let choices: Vec<AnyElement> = self
            .choices
            .iter()
            .enumerate()
            .map(|(ix, choice)| self.render_choice(ix, choice, cx))
            .collect();
        let text = self.text.iter().map(|line| {
            div()
                .text_size(scaled(12.5))
                .text_color(t.text_muted)
                .child(crate::emoji::text(line.clone()))
        });
        let dialog = div()
            .id("quiet-dialog")
            .role(Role::Dialog)
            .aria_label(self.title.clone())
            .aria_description(self.text.join(" "))
            .accessibility_id("kyubi.quiet")
            .debug_selector(|| "quiet-dialog".to_owned())
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .relative()
            .child(crate::paint::overlay_mark())
            .occlude()
            .w(scaled(380.))
            .max_w_full()
            .max_h_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(scaled(9.))
            .p(scaled(13.))
            .bg(t.overlay)
            .border(OUTLINE)
            .border_color(t.border)
            .rounded(RADIUS_OVERLAY)
            .floats()
            // A press outside closes the dialog and then acts where it
            // fell, as it does for the palette (B70).
            .on_mouse_down_out(cx.listener(|this, _, w, cx| this.close(w, cx)))
            .on_action(cx.listener(|this, _: &actions::SelectNext, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &actions::SelectPrev, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &actions::Confirm, w, cx| this.confirm(w, cx)))
            .on_action(cx.listener(|this, _: &actions::Close, w, cx| this.close(w, cx)))
            .child(
                div()
                    .text_size(scaled(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text)
                    .child(crate::emoji::text(self.title.clone())),
            )
            .children(text)
            .child(div().flex().flex_col().gap(scaled(2.)).children(choices));
        // Where the palette stands: in the middle, near the top.
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_row()
            .items_start()
            .justify_center()
            .pt(spaced(80.))
            .px(scaled(12.))
            .pb(spaced(12.))
            .child(dialog)
    }
}
