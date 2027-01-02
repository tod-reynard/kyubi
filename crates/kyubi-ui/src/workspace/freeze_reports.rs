// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The list of the reports of freezes and crashes (D1160;
//! [ui-and-keyboard.md, `LogViewer`](../../../../docs/ui-and-keyboard.md#logviewer)):
//! which there are, the newest first, and the selected one's text, to read,
//! copy or delete. It lies over the window as the palette does, and opens
//! from the log view, its menu and the palette (`log::OpenReports`).
//!
//! `kyubi` reads and deletes the files ([`crate::reports`]), off the window's
//! thread. A report names no account, person, room or address, so its text
//! has a role and can be heard. A long one is a list whose lines are drawn
//! as they come into view: what shows a freeze must not make one.

use std::sync::Arc;

use gpui::{
    AnyElement, AppContext as _, Context, Entity, FocusHandle, FontWeight, InteractiveElement as _,
    IntoElement, ListAlignment, ListState, ParentElement as _, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, WeakEntity, Window, div,
    list, prelude::FluentBuilder as _, px,
};

use super::key_tip::{ButtonLook as _, key_cap};
use super::status::StatusLine;
use super::{Workspace, labels};
use crate::a11y::Pressable as _;
use crate::reports::{Report, ReportKind, Reports, ReportsGlobal};
use crate::scroll::list_scroll_bar;
use crate::theme::fonts;
use crate::theme::{
    OUTLINE, RADIUS_CONTROL, RADIUS_OVERLAY, Tokens, scaled, shape::Depth as _, spaced,
};

/// The dialog's actions (D25).
pub mod actions {
    gpui::actions!(
        freeze_reports,
        [
            /// Show the next report.
            SelectNext,
            /// Show the previous report.
            SelectPrev,
            /// Move the report's text down by most of what is seen of it.
            PageDown,
            /// Move the report's text up by most of what is seen of it.
            PageUp,
            /// Copy the report's text.
            Copy,
            /// Delete the report, after a question.
            Delete,
            /// Delete the report that the question is about.
            Confirm,
            /// Leave the question, or close the reports.
            Close,
        ]
    );
}

/// The dialog's key context. It is the same while it asks before a report is
/// deleted: a button's keys are looked up in the context of the frame before,
/// so a new one would draw the buttons without keys and then move them.
const CONTEXT: &str = "FreezeReports";

const TITLE: &str = "Freezes and crashes";
const ABOUT: &str = "When Kyubi does not respond for 5 seconds, or a part of it fails, it keeps a \
                     report here. Reports are encrypted on this computer and never sent. They \
                     name no account, person, room or address.";
const NONE: &str = "There are no reports";
const READING: &str = "Reading the reports";
const UNREAD: &str = "The reports could not be read";
const NOT_DELETED: &str = "The report could not be deleted";

/// How tall a line is taken to be before it is drawn.
const LINE: f32 = 16.;

/// What the dialog knows of the reports.
enum Listed {
    Reading,
    Unread,
    Read(Vec<Report>),
}

/// The open dialog.
pub(crate) struct FreezeReports {
    workspace: WeakEntity<Workspace>,
    /// What reads the files; none in a window without a recorder.
    reports: Option<Arc<dyn Reports>>,
    listed: Listed,
    selected: usize,
    /// The lines of the selected report's text, and how they are scrolled.
    lines: Vec<SharedString>,
    scroll: ListState,
    /// Whether it asks before the selected report is deleted.
    asking: bool,
    refused: Option<&'static str>,
    tokens: Tokens,
    /// Where the focus was.
    back: Option<FocusHandle>,
    focus: FocusHandle,
    work: Task<()>,
    _blur: Subscription,
}

/// What a row says of a report: what it is of, and when it was.
fn words(report: &Report) -> (SharedString, SharedString) {
    let what = match report.kind {
        ReportKind::Freeze { seconds: Some(s) } => format!("Did not respond for {s} seconds"),
        ReportKind::Freeze { seconds: None } => "Did not respond until it ended".to_owned(),
        ReportKind::Panic => "A part of Kyubi failed".to_owned(),
        ReportKind::Unreadable => "Cannot be read".to_owned(),
    };
    let when = report.at_ms.and_then(|ms| {
        let time = labels::log_time(ms)?;
        let to_the_second = time.split('.').next()?;
        Some(format!("{}, {to_the_second}", labels::day(ms)?))
    });
    (
        what.into(),
        when.unwrap_or_else(|| "at an unknown time".to_owned())
            .into(),
    )
}

impl FreezeReports {
    fn new(
        workspace: WeakEntity<Workspace>,
        tokens: Tokens,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        // One that lost the keys, to the palette or a panel, is over.
        let blur = cx.on_blur(&focus, window, |this: &mut Self, _, cx| {
            let dialog = cx.entity_id();
            let _gone = this.workspace.update(cx, |w, cx| {
                let open = w.freeze_reports.as_ref();
                if open.is_some_and(|open| open.entity_id() == dialog) {
                    w.freeze_reports = None;
                    cx.notify();
                }
            });
        });
        let back = window.focused(cx);
        window.focus(&focus, cx);
        let reports = cx
            .try_global::<ReportsGlobal>()
            .map(|all| Arc::clone(&all.0));
        let mut this = Self {
            workspace,
            reports,
            listed: Listed::Read(Vec::new()),
            selected: 0,
            lines: Vec::new(),
            scroll: ListState::new(0, ListAlignment::Top, px(400.)),
            asking: false,
            refused: None,
            tokens,
            back,
            focus,
            work: Task::ready(()),
            _blur: blur,
        };
        this.read(cx);
        this
    }

    /// Where the focus was before the dialog.
    pub(super) fn back(&self) -> Option<FocusHandle> {
        self.back.clone()
    }

    /// Reads the reports, and then again when there is a new one. Those shown
    /// stay until it has.
    fn read(&mut self, cx: &mut Context<'_, Self>) {
        let Some(reports) = self.reports.clone() else {
            return;
        };
        if self.all().is_empty() {
            self.listed = Listed::Reading;
        }
        let all = cx.background_spawn(async move { reports.all() });
        self.work = cx.spawn(async move |this, cx| {
            let all = all.await;
            let _gone = this.update(cx, |this, cx| this.took(all, cx));
        });
    }

    /// Takes the reports as they were read. The one selected stays selected,
    /// and a question about it open.
    fn took(&mut self, all: Option<Vec<Report>>, cx: &mut Context<'_, Self>) {
        let before = self.chosen().cloned();
        self.listed = all.map_or(Listed::Unread, Listed::Read);
        let found = before.and_then(|b| self.all().iter().position(|r| *r == b));
        match found {
            Some(at) => {
                self.selected = at;
                cx.notify();
            }
            None => self.select(self.selected, cx),
        }
    }

    fn all(&self) -> &[Report] {
        match &self.listed {
            Listed::Read(all) => all,
            Listed::Reading | Listed::Unread => &[],
        }
    }

    fn chosen(&self) -> Option<&Report> {
        self.all().get(self.selected)
    }

    /// Shows the report at `at`, or the last one.
    fn select(&mut self, at: usize, cx: &mut Context<'_, Self>) {
        self.selected = at.min(self.all().len().saturating_sub(1));
        let text = self.chosen().map(|report| report.text.as_str());
        self.lines = text
            .unwrap_or_default()
            .lines()
            .map(|line| SharedString::from(line.to_owned()))
            .collect();
        self.scroll.reset(self.lines.len());
        self.asking = false;
        cx.notify();
    }

    fn step(&mut self, forward: bool, cx: &mut Context<'_, Self>) {
        let n = self.all().len();
        if n > 0 && !self.asking {
            self.refused = None;
            self.select((self.selected + if forward { 1 } else { n - 1 }) % n, cx);
        }
    }

    fn page(&self, down: bool, cx: &mut Context<'_, Self>) {
        let page = self.scroll.viewport_bounds().size.height * 0.9;
        self.scroll.scroll_by(if down { page } else { -page });
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<'_, Self>) {
        if self.asking {
            return;
        }
        let Some(text) = self.chosen().map(|report| report.text.clone()) else {
            return;
        };
        let said = StatusLine::copied("Report", crate::clipboard::copy(&text, None, cx));
        let _gone = self.workspace.update(cx, |w, cx| w.say(said, cx));
    }

    /// Asks before the selected report is deleted.
    fn ask(&mut self, cx: &mut Context<'_, Self>) {
        self.asking = self.chosen().is_some();
        self.refused = None;
        cx.notify();
    }

    /// Deletes the report that the question is about.
    fn delete(&mut self, cx: &mut Context<'_, Self>) {
        let (Some(reports), Some(name), true) = (
            self.reports.clone(),
            self.chosen().map(|report| report.name.clone()),
            self.asking,
        ) else {
            return;
        };
        self.asking = false;
        let gone = cx.background_spawn(async move { (reports.delete(&name), reports.all()) });
        self.work = cx.spawn(async move |this, cx| {
            let (gone, all) = gone.await;
            let _closed = this.update(cx, |this, cx| {
                this.refused = (!gone).then_some(NOT_DELETED);
                this.took(all, cx);
            });
        });
        cx.notify();
    }

    /// Leaves the question, or else closes the dialog.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.asking {
            self.asking = false;
            return cx.notify();
        }
        self.close(window, cx);
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let (dialog, back) = (cx.entity_id(), self.back.clone());
        let _gone = self.workspace.update(cx, |w, cx| {
            w.close_freeze_reports(dialog, back.as_ref(), window, cx);
        });
    }

    fn render_row(&self, at: usize, report: &Report, cx: &Context<'_, Self>) -> AnyElement {
        let t = &self.tokens;
        let selected = at == self.selected;
        let (what, when) = words(report);
        let dialog = cx.entity().downgrade();
        div()
            .id(("freeze-report", at))
            .role(Role::ListBoxOption)
            .aria_label(format!("{what}. {when}"))
            .aria_selected(selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(self.all().len())
            .debug_selector(|| format!("freeze-report-{at}"))
            .pressable(
                format!("kyubi.freeze_reports.item.{at}"),
                cx.listener(move |this, _, _, cx| {
                    this.refused = None;
                    this.select(at, cx);
                }),
            )
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, _, cx| {
                let _gone = dialog.update(cx, |this, cx| {
                    this.refused = None;
                    this.select(at, cx);
                });
            })
            .when(
                selected,
                gpui::StatefulInteractiveElement::aria_active_descendant,
            )
            .flex_none()
            .flex()
            .flex_row()
            .justify_between()
            .gap(scaled(12.))
            .px(scaled(9.))
            .py(spaced(4.))
            .rounded(RADIUS_CONTROL)
            .cursor_pointer()
            .text_size(scaled(13.))
            .when(selected, |d| d.bg(t.selection))
            .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
            .child(div().min_w_0().truncate().child(what))
            .child(div().flex_none().text_color(t.text_muted).child(when))
            .into_any_element()
    }

    /// The selected report's text.
    fn render_text(&self, window: &Window, cx: &Context<'_, Self>) -> AnyElement {
        let t = &self.tokens;
        let dialog = cx.entity().downgrade();
        let lines = list(self.scroll.clone(), move |at, _, cx| {
            let line = div()
                .id(("freeze-report-line", at))
                .w_full()
                .pr(scaled(14.));
            let text = dialog
                .read_with(cx, |this, _| this.lines.get(at).cloned())
                .ok()
                .flatten()
                .unwrap_or_default();
            if text.is_empty() {
                line.h(scaled(LINE / 2.)).into_any_element()
            } else {
                line.role(Role::Paragraph)
                    .aria_label(text.clone())
                    .child(text)
                    .into_any_element()
            }
        })
        .size_full();
        div()
            .id("freeze-report-text")
            .role(Role::Document)
            .aria_label("Report")
            .accessibility_id("kyubi.freeze_reports.text")
            .debug_selector(|| "freeze-report-text".to_owned())
            .relative()
            .flex_1()
            .min_h(scaled(60.))
            .px(scaled(9.))
            .py(spaced(6.))
            .rounded(RADIUS_CONTROL)
            .bg(t.background)
            .font_family(fonts::code())
            .text_size(scaled(11.5))
            .child(lines)
            .child(list_scroll_bar(
                &self.scroll,
                scaled(LINE).to_pixels(window.rem_size()),
            ))
            .into_any_element()
    }

    /// The buttons: of the question, or of the report.
    fn render_buttons(&self, window: &Window, cx: &Context<'_, Self>) -> AnyElement {
        let t = &self.tokens;
        let button =
            |id: &'static str, label: &'static str, strong: bool, action: Box<dyn gpui::Action>| {
                let keys = crate::a11y::shortcut(action.as_ref(), &self.focus, window, cx);
                let dialog = self.focus.clone();
                div()
                    .id(SharedString::from(format!("freeze-reports-{id}")))
                    .role(Role::Button)
                    .aria_label(label)
                    .when_some(
                        keys.clone(),
                        gpui::StatefulInteractiveElement::aria_keyshortcuts,
                    )
                    .debug_selector(|| format!("freeze-reports-{id}"))
                    .pressable(
                        format!("kyubi.freeze_reports.{id}"),
                        move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                            dialog.dispatch_action(action.as_ref(), window, cx);
                        },
                    )
                    .cursor_pointer()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(7.))
                    .px(scaled(12.))
                    .py(spaced(5.))
                    .rounded(RADIUS_CONTROL)
                    .button_look(t, strong)
                    .child(label)
                    .children(keys.map(|keys| key_cap(t, &keys)))
            };
        let row = div()
            .flex_none()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(scaled(8.));
        if self.asking {
            return row
                .child(button("yes", "Delete", true, Box::new(actions::Confirm)))
                .child(button("keep", "Keep", false, Box::new(actions::Close)))
                .into_any_element();
        }
        row.when(self.chosen().is_some(), |row| {
            row.child(button("copy", "Copy", false, Box::new(actions::Copy)))
                .child(button("delete", "Delete", false, Box::new(actions::Delete)))
        })
        .child(button("close", "Close", false, Box::new(actions::Close)))
        .into_any_element()
    }

    /// What is said in the place of the reports, or beside the question.
    pub(super) fn note(&self) -> Option<&'static str> {
        if self.asking {
            return Some("Delete this report? It cannot be brought back.");
        }
        self.refused.or(match &self.listed {
            Listed::Reading => Some(READING),
            Listed::Unread => Some(UNREAD),
            Listed::Read(all) if all.is_empty() => Some(NONE),
            Listed::Read(_) => None,
        })
    }
}

impl Render for FreezeReports {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let t = &self.tokens;
        let rows: Vec<AnyElement> = self
            .all()
            .iter()
            .enumerate()
            .map(|(at, report)| self.render_row(at, report, cx))
            .collect();
        let chosen = self.chosen().is_some();
        let note = self.note().map(|note| {
            div()
                .id("freeze-reports-note")
                .role(Role::Status)
                .aria_label(note)
                .accessibility_id("kyubi.freeze_reports.note")
                .flex_none()
                .text_size(scaled(12.5))
                .text_color(if self.refused.is_some() && !self.asking {
                    t.danger
                } else {
                    t.text
                })
                .child(note)
        });
        let view = window.viewport_size();
        let dialog = div()
            .id("freeze-reports")
            .role(Role::Dialog)
            .aria_label(TITLE)
            .aria_description(ABOUT)
            .accessibility_id("kyubi.freeze_reports")
            .debug_selector(|| "freeze-reports".to_owned())
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .relative()
            .child(crate::paint::overlay_mark())
            .occlude()
            .w(scaled(760.))
            .max_w_full()
            .max_h_full()
            .when(chosen, |d| d.h(view.height))
            .flex()
            .flex_col()
            .gap(scaled(9.))
            .p(scaled(13.))
            .bg(t.overlay)
            .text_color(t.text)
            .border(OUTLINE)
            .border_color(t.border)
            .rounded(RADIUS_OVERLAY)
            .floats()
            .on_mouse_down_out(cx.listener(|this, _, w, cx| this.close(w, cx)))
            .on_action(cx.listener(|this, _: &actions::SelectNext, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &actions::SelectPrev, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &actions::PageDown, _, cx| this.page(true, cx)))
            .on_action(cx.listener(|this, _: &actions::PageUp, _, cx| this.page(false, cx)))
            .on_action(cx.listener(|this, _: &actions::Copy, _, cx| this.copy(cx)))
            .on_action(cx.listener(|this, _: &actions::Delete, _, cx| this.ask(cx)))
            .on_action(cx.listener(|this, _: &actions::Confirm, _, cx| this.delete(cx)))
            .on_action(cx.listener(|this, _: &actions::Close, w, cx| this.leave(w, cx)))
            .child(
                div()
                    .flex_none()
                    .text_size(scaled(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(TITLE),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(scaled(12.5))
                    .text_color(t.text_muted)
                    .child(ABOUT),
            )
            .when(chosen, |d| {
                d.child(
                    div()
                        .id("freeze-reports-list")
                        .role(Role::ListBox)
                        .aria_label("Reports")
                        .max_h(scaled(150.))
                        .min_h(scaled(30.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(scaled(2.))
                        .children(rows),
                )
                .child(self.render_text(window, cx))
            })
            .children(note)
            .child(self.render_buttons(window, cx));
        // Where the palette stands: in the middle, near the top.
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_row()
            .items_start()
            .justify_center()
            .pt(spaced(40.))
            .px(scaled(12.))
            .pb(spaced(24.))
            .child(dialog)
    }
}

#[cfg(test)]
impl FreezeReports {
    /// The lines of the report shown, and whether it asks before it goes.
    pub(super) fn shown(&self) -> (String, bool) {
        (self.lines.join("\n"), self.asking)
    }
}

impl Workspace {
    /// Says in the status line that there is a new report, and has the list
    /// show it if it is open.
    pub fn say_report(&mut self, text: impl Into<SharedString>, cx: &mut Context<'_, Self>) {
        self.say_failed(text, cx);
        if let Some(open) = self.freeze_reports.clone() {
            open.update(cx, |open, cx| open.read(cx));
        }
    }

    /// `log::OpenReports`: shows the reports of freezes and crashes, or puts
    /// them away while they are shown.
    pub(super) fn toggle_freeze_reports(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(open) = self.freeze_reports.clone() {
            // Not through the dialog's own `close`, which updates the
            // workspace that is being updated here.
            let back = open.read(cx).back();
            return self.close_freeze_reports(open.entity_id(), back.as_ref(), window, cx);
        }
        if self.palette.is_some() {
            self.close_palette(window, cx);
        }
        self.close_layout_list(window, cx);
        self.close_viewer(window, cx);
        self.leave_overlay(window, cx);
        let (workspace, tokens) = (cx.weak_entity(), self.tokens());
        self.freeze_reports = Some(cx.new(|cx| FreezeReports::new(workspace, tokens, window, cx)));
        cx.notify();
    }

    fn close_freeze_reports(
        &mut self,
        dialog: gpui::EntityId,
        back: Option<&FocusHandle>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let open = self.freeze_reports.as_ref().map(Entity::entity_id);
        if open != Some(dialog) {
            return;
        }
        self.freeze_reports = None;
        match back {
            Some(back) if back.is_rendered(window) => window.focus(back, cx),
            _ => self.sync_focus(window, cx),
        }
        cx.notify();
    }
}
