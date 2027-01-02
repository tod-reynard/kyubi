// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The report dialog of a timeline or a thread panel, or the navigator
//! ([features-and-mscs.md, Reporting](../../../../docs/features-and-mscs.md#reporting);
//! [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#timelineevent)).
//!
//! The reporting module's actions (`reporting::ReportRoom`, `ReportEvent`,
//! `ReportUser`), installed only where the core resolves the module active
//! for the panel's room, hand their request to [`Workspace::open_report`].
//! It opens the dialog in the panel, under the rows like the pooled-row
//! confirmation, with a field for the reason, and focuses the field. In the
//! navigator `reporting::ReportRoom` reports the selected room through the
//! browsed account ([`Workspace::open_navigator_report`]), with the
//! module's handlers installed where the core resolves it active for that
//! account. Nothing
//! leaves the machine until the user sends it: `enter`
//! (`report_dialog::Send`) sends the report through the panel's account to
//! its own homeserver, and `escape` (`report_dialog::Cancel`) drops it. The
//! status line then says whether the homeserver took it.
//!
//! The reason is the user's text and leaves the machine (D16): it is never
//! logged, and the snapshot gives only its length.

use std::collections::HashMap;

use gpui::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, IntoElement as _,
    ParentElement as _, Role, Window,
};
use gpui_base::input::{InputAccessibility, InputState};
use kyubi_feature_api::host::{HostError, HostRequest};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::reporting::{ReportCommand, ReportError, Subject, report_reply};
use kyubi_matrix::account::rows::{RoomKey, RowKey};

use super::Workspace;
use super::message_tasks::{Begun, OnMessages};
use super::messages_at::MessagesAt;
use super::questions::Answer;
use super::row_actions::Act;
use super::status::StatusLine;
use crate::snapshot::ReportSnap;

/// The dialog's actions, bound in `ReportDialog > Input`.
pub mod actions {
    gpui::actions!(
        report_dialog,
        [
            /// Send the report to your homeserver.
            Send,
            /// Close the report dialog without sending.
            Cancel,
        ]
    );
}

/// The reporting module's ID, whose actions the navigator takes.
const MODULE: &str = "reporting";

/// One panel's open dialog.
pub(super) struct ReportDialog {
    /// The panel's view in accessibility IDs: `timeline` or `navigator`.
    view: &'static str,
    account: usize,
    room: RoomKey,
    subject: Subject,
    /// The messages of a report of several (D1011), the subject's among
    /// them; none for any other.
    several: Vec<RowKey>,
    /// Whether the user confirmed reporting by a row the key pool decrypted
    /// (D56).
    confirmed: bool,
    input: Entity<InputState>,
}

/// The open report dialogs, by `PanelId`.
#[derive(Default)]
pub(super) struct ReportsUi {
    dialogs: HashMap<u64, ReportDialog>,
}

impl ReportsUi {
    /// Whether panel `panel` has a report dialog open.
    pub(super) fn is_open(&self, panel: u64) -> bool {
        self.dialogs.contains_key(&panel)
    }

    /// Drops the dialog of panel `panel`.
    pub(super) fn close(&mut self, panel: u64) {
        self.dialogs.remove(&panel);
    }

    /// Moves the dialogs that report a row of (`account`, `room`), or its
    /// sender, to the row that now stands for its event, where `carried`
    /// names one (by the old key, the new): a timeline built again gives
    /// its rows new keys.
    pub(super) fn carry(&mut self, account: usize, room: RoomKey, carried: &HashMap<u64, u64>) {
        for dialog in self.dialogs.values_mut() {
            if dialog.account != account || dialog.room != room {
                continue;
            }
            let moved = |row: &mut RowKey| {
                if let Some(to) = carried.get(&row.0) {
                    *row = RowKey(*to);
                }
            };
            if let Subject::Event(row) | Subject::Sender(row) = &mut dialog.subject {
                moved(row);
            }
            dialog.several.iter_mut().for_each(moved);
        }
    }
}

/// What the dialog says it reports, and to whom.
fn dialog_text(subject: Subject, several: usize, room_name: &str, of_person: bool) -> String {
    let what = match subject {
        Subject::Event(_) if several > 1 => format!("the {several} selected messages"),
        Subject::Room => format!("the room {room_name}"),
        Subject::Event(_) => "the selected message".to_owned(),
        Subject::Sender(_) => "the sender of the selected message".to_owned(),
        Subject::Member(_) if of_person => "this person".to_owned(),
        Subject::Member(_) => format!("the selected member of {room_name}"),
    };
    format!(
        "Report {what} to your homeserver's administrators. They see the report and the reason you give."
    )
}

/// The status line's word for a report's answer.
fn outcome_text(outcome: Result<Result<(), ReportError>, impl Sized>) -> String {
    match outcome {
        Ok(Ok(())) => "Report sent to your homeserver".to_owned(),
        Ok(Err(e)) => format!("Report not sent: {e}"),
        Err(_) => "Report not sent: the account is not connected".to_owned(),
    }
}

impl Workspace {
    /// Opens the report dialog in the panel of `at` for what `request` names,
    /// and focuses its reason field.
    pub(super) fn open_report(
        &mut self,
        request: HostRequest,
        at: MessagesAt,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let (panel, account, room) = (at.panel.raw(), at.account, at.room);
        let selected = self.chosen_message(at);
        let (subject, sender) = match request {
            HostRequest::ReportRoom => (Subject::Room, false),
            HostRequest::ReportSelectedEvent => (
                Subject::Event(selected.ok_or(HostError::NothingSelected)?),
                false,
            ),
            HostRequest::ReportSelectedSender => (
                Subject::Sender(selected.ok_or(HostError::NothingSelected)?),
                true,
            ),
            _ => return Err(HostError::NotHere),
        };
        // A report by a row the key pool decrypted asks first (D56): the
        // core decides, and the panel's confirmation carries the report as
        // it carries a reply. The dialog opens once the user goes on.
        let row = selected
            .filter(|_| subject != Subject::Room)
            .and_then(|key| self.row_of(at, key).cloned());
        if let Some(row) = row
            && self.asks_first(panel, &Act::Report { sender }, &row)
        {
            self.data_revision += 1;
            cx.notify();
            return Ok(());
        }
        self.open_report_dialog(subject, panel, account, room, false, window, cx);
        Ok(())
    }

    /// Opens the report dialog in `panel` for `subject` and focuses its
    /// reason field. `confirmed` says the user confirmed reporting by a row
    /// the key pool decrypted.
    #[expect(
        clippy::too_many_arguments,
        reason = "the panel, its context and the report, each needed once"
    )]
    pub(super) fn open_report_dialog(
        &mut self,
        subject: Subject,
        panel: u64,
        account: usize,
        room: RoomKey,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let view = self.report_view(panel);
        let id = format!("kyubi.panel.{view}.{panel}.report.reason");
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some("Reason for the report".into()))
                    .with_accessibility_id(Some(id.into())),
            );
            state
        });
        let handle = input.read(cx).focus_handle(cx);
        self.reports.dialogs.insert(
            panel,
            ReportDialog {
                view,
                account,
                room,
                subject,
                several: Vec::new(),
                confirmed,
                input,
            },
        );
        window.focus(&handle, cx);
    }

    /// Opens the report dialog in the panel of `at` for the messages
    /// `rows`, which one reason is given for.
    pub(super) fn open_several_report(
        &mut self,
        at: MessagesAt,
        rows: &[RowKey],
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(first) = rows.first() else {
            return;
        };
        let subject = Subject::Event(*first);
        let (panel, account, room) = (at.panel.raw(), at.account, at.room);
        self.open_report_dialog(subject, panel, account, room, confirmed, window, cx);
        if let Some(dialog) = self.reports.dialogs.get_mut(&panel) {
            dialog.several = rows.to_vec();
        }
    }

    /// The view name of panel `panel` in accessibility IDs.
    fn report_view(&self, panel: u64) -> &'static str {
        let kind = self
            .layout
            .panels()
            .into_iter()
            .find(|p| p.raw() == panel)
            .map(|p| self.panel_kind(p));
        match kind {
            Some(super::PanelKind::View(crate::views::ViewKind::Navigator)) => "navigator",
            Some(super::PanelKind::Members(..)) => super::members::MEMBERS_VIEW,
            Some(super::PanelKind::Person(..)) => super::person::PERSON_VIEW,
            Some(super::PanelKind::Thread(..)) => super::threads::THREAD_VIEW,
            _ => "timeline",
        }
    }

    /// `reporting::ReportUser` in a members view: opens the report dialog
    /// in members panel `panel` for its selected member of (`account`,
    /// `room`), through the panel's account (D11), and focuses its reason
    /// field. A member has no row, so the key pool asks nothing (D56).
    pub(super) fn open_member_report(
        &mut self,
        panel: u64,
        account: usize,
        room: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let user = self
            .selected_member(panel)
            .map(|m| m.user)
            .ok_or(HostError::NothingSelected)?;
        self.open_report_dialog(
            Subject::Member(user),
            panel,
            account,
            room,
            false,
            window,
            cx,
        );
        Ok(())
    }

    /// The same in person view `panel`, for the person it shows, unless they
    /// are the account's own user or the view asks something else.
    pub(super) fn open_person_report(
        &mut self,
        panel: u64,
        account: usize,
        person: kyubi_matrix::account::person::PersonIn,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        if !self.person_reportable(panel) {
            return Err(HostError::NotHere);
        }
        self.open_report_dialog(
            Subject::Member(person.user),
            panel,
            account,
            person.room,
            false,
            window,
            cx,
        );
        Ok(())
    }

    /// Puts the reporting module's handlers meant for a members or a person
    /// view on the element of panel `panel`, which is one, where the core resolves the module
    /// active for the panel's account `account`. The module has no room
    /// predicate, so the account's resolution is the room's.
    pub(super) fn install_member_reports(
        &self,
        element: gpui::Stateful<gpui::Div>,
        account: usize,
        panel: u64,
        cx: &gpui::App,
    ) -> gpui::Stateful<gpui::Div> {
        let (Some(modules), Some(model)) = (
            cx.try_global::<crate::features::ModulesGlobal>(),
            self.accounts.get(account),
        ) else {
            return element;
        };
        let resolutions: Vec<_> = self
            .features
            .resolutions(account, None)
            .iter()
            .filter(|(id, _)| id.as_str() == MODULE)
            .copied()
            .collect();
        let here = match self.panel_numbered(panel).map(|p| self.panel_kind(p)) {
            Some(super::PanelKind::Person(..)) => "Person",
            _ => "Members",
        };
        let here = gpui::KeyContext::parse(here).unwrap_or_default();
        modules.0.install_actions_where(
            element,
            &resolutions,
            &model.handle,
            None,
            panel,
            |entry| entry.meant_for(&here),
        )
    }

    /// The action that reports the person a view is on, while `account` has
    /// the reporting module on: what a button of the view runs.
    pub(super) fn person_report(
        &self,
        account: usize,
        cx: &gpui::App,
    ) -> Option<Box<dyn gpui::Action>> {
        self.features
            .resolutions(account, None)
            .iter()
            .any(|(id, resolution)| id.as_str() == MODULE && resolution.active)
            .then(|| cx.build_action(super::context_menu::REPORT_USER, None))?
            .ok()
    }

    /// `reporting::ReportRoom` in the navigator: opens the report dialog in
    /// navigator panel `panel` for its selected room, through the browsed
    /// account (D11), and focuses its reason field.
    pub(super) fn open_navigator_report(
        &mut self,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let (room, _) = self
            .nav_rooms()
            .get(self.nav.selection)
            .cloned()
            .ok_or(HostError::NothingSelected)?;
        let account = self.nav.account;
        self.open_report_dialog(Subject::Room, panel, account, room, false, window, cx);
        Ok(())
    }

    /// Puts the reporting module's handlers meant for the navigator on
    /// navigator panel `panel`'s element, where the core resolves the
    /// module active for the browsed account. The module has no room
    /// predicate, so the account's resolution is the room's.
    pub(super) fn install_navigator_reports(
        &self,
        element: gpui::Stateful<gpui::Div>,
        panel: u64,
        cx: &gpui::App,
    ) -> gpui::Stateful<gpui::Div> {
        let account = self.nav.account;
        let (Some(modules), Some(model)) = (
            cx.try_global::<crate::features::ModulesGlobal>(),
            self.accounts.get(account),
        ) else {
            return element;
        };
        let resolutions: Vec<_> = self
            .features
            .resolutions(account, None)
            .iter()
            .filter(|(id, _)| id.as_str() == MODULE)
            .copied()
            .collect();
        let here = gpui::KeyContext::parse(crate::views::ViewKind::Navigator.key_context())
            .unwrap_or_default();
        modules.0.install_actions_where(
            element,
            &resolutions,
            &model.handle,
            None,
            panel,
            |entry| entry.meant_for(&here),
        )
    }

    /// The navigator's open report dialog, drawn under its rooms.
    pub(super) fn render_navigator_report(&self, p: u64) -> Option<AnyElement> {
        let dialog = self.reports.dialogs.get(&p)?;
        let name = self
            .accounts
            .get(dialog.account)
            .map_or_else(String::new, |m| {
                m.tab_rooms
                    .iter()
                    .chain(m.rooms.iter())
                    .find(|e| e.room == dialog.room)
                    .map_or_else(String::new, |e| e.name.clone())
            });
        self.render_report(p, &name)
    }

    /// Whether nothing can be reported through account `account`, as where the
    /// server does not take reports.
    pub(super) fn reporting_is_off(&self, account: usize) -> bool {
        self.features.account_active(account, MODULE) == Some(false)
    }

    /// Sends the focused panel's report and closes its dialog.
    pub(super) fn send_report(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let Some(dialog) = self.reports.dialogs.remove(&panel.raw()) else {
            return;
        };
        let reason = dialog.input.read(cx).value().to_string();
        if dialog.several.len() > 1 {
            let handle = self.handle_for(panel, cx);
            window.focus(&handle, cx);
            let act = OnMessages::Report { reason };
            let begun = Begun {
                pooled: dialog.confirmed,
                ..Begun::default()
            };
            let (place, rows) = ((dialog.account, dialog.room), &dialog.several);
            self.begin_on_messages(place, act, rows, begun, window, cx);
            self.data_revision += 1;
            cx.notify();
            return;
        }
        let (done, answer) = report_reply();
        let sent = self.accounts.get(dialog.account).is_some_and(|model| {
            model
                .handle
                .command(Command::Report(ReportCommand {
                    room: dialog.room,
                    subject: dialog.subject,
                    reason,
                    confirmed: dialog.confirmed,
                    done,
                }))
                .is_ok()
        });
        let handle = self.handle_for(panel, cx);
        window.focus(&handle, cx);
        if !sent {
            self.status = Some(StatusLine::refused(
                "Report not sent: the account is not connected",
            ));
            cx.notify();
            return;
        }
        self.notice = Some("Sending the report…".into());
        cx.spawn(async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                // A report taken is a notice; one not sent is a refusal.
                match outcome {
                    Ok(Ok(())) => {
                        this.status = None;
                        this.notice = Some(outcome_text(outcome).into());
                    }
                    _ => this.status = Some(StatusLine::failed(outcome_text(outcome))),
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        self.data_revision += 1;
        cx.notify();
    }

    /// Closes the focused panel's report dialog without sending.
    pub(super) fn cancel_report(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if self.reports.dialogs.remove(&panel.raw()).is_some() {
            let handle = self.handle_for(panel, cx);
            window.focus(&handle, cx);
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// Forgets the dialogs of panels that are gone. `live` lists the open
    /// panels' raw IDs.
    pub(super) fn keep_reports(&mut self, live: &[u64]) {
        self.reports.dialogs.retain(|raw, _| live.contains(raw));
    }

    /// The panel's report dialog, while it is open.
    pub(super) fn render_report(&self, p: u64, room_name: &str) -> Option<AnyElement> {
        let dialog = self.reports.dialogs.get(&p)?;
        let text = dialog_text(
            dialog.subject,
            dialog.several.len(),
            room_name,
            dialog.view == super::person::PERSON_VIEW,
        );
        let id = format!("kyubi.panel.{}.{p}.report", dialog.view);
        let answers = vec![
            Answer::strong("send", "Send the report".to_owned(), actions::Send),
            Answer::cancel(actions::Cancel),
        ];
        Some(
            self.question(Role::Dialog, &id, text.clone())
                .child(crate::emoji::text(text))
                .child(self.add_field("Reason", "ReportDialog", &dialog.input))
                .child(self.answers(p, &id, answers, &[]))
                .into_any_element(),
        )
    }

    /// The reason field of panel `panel`'s open dialog.
    pub(super) fn reason_input(&self, panel: u64) -> Option<Entity<InputState>> {
        self.reports.dialogs.get(&panel).map(|d| d.input.clone())
    }

    /// The panel's report dialog, for its snapshot.
    pub(super) fn report_snap(&self, p: u64, cx: &gpui::App) -> Option<ReportSnap> {
        let dialog = self.reports.dialogs.get(&p)?;
        let row = match dialog.subject {
            Subject::Room | Subject::Member(_) => None,
            Subject::Event(row) | Subject::Sender(row) => Some(row.0),
        };
        Some(ReportSnap {
            subject: dialog.subject.name(),
            row,
            reason_chars: dialog.input.read(cx).value().chars().count(),
        })
    }
}

#[cfg(test)]
impl ReportsUi {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("ReportsUi.dialogs", self.dialogs.keys().copied().collect())]
    }
}
