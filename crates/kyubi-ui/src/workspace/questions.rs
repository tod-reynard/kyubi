// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How a panel asks something
//! ([D261](../../../../docs/architecture.md#decision-records)): a card over
//! the composer or in a view, with what is asked, its fields and boxes, and
//! a button for each answer. Every answer is a named action (D25), and its
//! button shows the key that gives it where the keys now are, read from
//! the keymap in force: a panel without the focus shows none, since a key
//! would not answer it.

use std::collections::HashMap;

use super::Workspace;
use super::key_tip::ButtonLook as _;
use super::navigator_view::id_wrap;
use super::tick::{tick_box, whole};
use super::timeline_view::click_all;
use crate::a11y::{Pressable as _, shortcut};
use crate::accounts::{self, AccountModel, Text};
use crate::assets::{Icon, icon};
use crate::theme::{MARK, OUTLINE, RADIUS_CONTROL, scaled, spaced};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, ClickEvent, Div, InteractiveElement as _, IntoElement as _,
    MouseButton, MouseDownEvent, ParentElement as _, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};

/// The keys that answer the focused panel's question, by the action's name.
pub(super) type AnswerKeys = HashMap<&'static str, SharedString>;

/// The spaces module's answers, which are built by name.
const MODULE_ANSWERS: [&str; 10] = [
    "spaces::ConfirmJoin",
    "spaces::CancelJoin",
    "spaces::ClosePreview",
    "spaces::ToggleLeaveRoom",
    "spaces::ConfirmLeave",
    "spaces::CancelLeave",
    "spaces::NextEditor",
    "spaces::ConfirmEdit",
    "spaces::CancelEdit",
    "spaces::LoadMore",
];

/// The core's own answers.
fn core_answers() -> Vec<Box<dyn Action>> {
    use super::account_manager::{manager_actions as manager, rename_actions as rename};
    use super::account_page::actions as account;
    use super::acting::actions as acting;
    use super::attachment_review::actions as review;
    use super::button_form::actions as form;
    use super::connection_form::actions as connection;
    use super::deed_dialog::actions as deed;
    use super::deleting::actions as deleting;
    use super::devices_sheet::actions as devices;
    use super::exits_sheet::actions as exits;
    use super::identity_notice::actions as identity;
    use super::invites::actions as invite;
    use super::knocking::actions::question as knock;
    use super::link_opener::actions as link;
    use super::manage::actions as manage;
    use super::members::actions as members;
    use super::membership::actions::leave_question as leave;
    use super::person::actions as person;
    use super::poll_dialog::actions as poll;
    use super::removal::removal_actions as removal;
    use super::reporting::actions as report;
    use super::room_commands::actions as rooms;
    use super::search::actions as search;
    use super::several::actions as several;
    use super::share_ahead::actions as ahead;
    use super::share_history::actions as share;
    use accounts::{long_message, paste, pooled_row, send_as};
    vec![
        Box::new(several::Discard),
        Box::new(several::Review),
        Box::new(several::Make),
        Box::new(several::Back),
        Box::new(pooled_row::Continue),
        Box::new(pooled_row::OpenInDecrypter),
        Box::new(pooled_row::Cancel),
        Box::new(send_as::Confirm),
        Box::new(send_as::Cancel),
        Box::new(long_message::SendAsFile),
        Box::new(long_message::SendAsMessage),
        Box::new(long_message::ToggleRemember),
        Box::new(paste::Confirm),
        Box::new(paste::Cancel),
        Box::new(members::StartDm),
        Box::new(members::CancelStartDm),
        Box::new(person::StartChat),
        Box::new(person::CancelChat),
        Box::new(person::BlockHere),
        Box::new(person::BlockForAll),
        Box::new(person::BlockForOthers),
        Box::new(person::CancelBlock),
        Box::new(identity::ConfirmBlock),
        Box::new(identity::CancelBlock),
        Box::new(leave::Confirm),
        Box::new(leave::Cancel),
        Box::new(rooms::Confirm),
        Box::new(rooms::Cancel),
        Box::new(deleting::Confirm),
        Box::new(deleting::Cancel),
        Box::new(deleting::StopReading),
        Box::new(super::tasks::actions::TogglePause::default()),
        Box::new(super::tasks::actions::ToBackground),
        Box::new(link::Confirm),
        Box::new(link::Copy),
        Box::new(link::Cancel),
        Box::new(super::room_preview::actions::Open),
        Box::new(report::Send),
        Box::new(report::Cancel),
        Box::new(invite::Send),
        Box::new(invite::Cancel),
        Box::new(form::Send),
        Box::new(form::Cancel),
        Box::new(poll::Discard),
        Box::new(poll::Send),
        Box::new(poll::Cancel),
        Box::new(review::NameByType),
        Box::new(review::NameRandom),
        Box::new(review::NameHash),
        Box::new(review::NameOriginal),
        Box::new(review::NextName),
        Box::new(review::ToggleOriginalQuality),
        Box::new(review::ConfirmFindings),
        Box::new(review::MakeCopy),
        Box::new(review::ToggleReplyBell),
        Box::new(review::Send),
        Box::new(review::Cancel),
        Box::new(removal::SetUpRecoveryFirst),
        Box::new(removal::ExportKeysFirst),
        Box::new(removal::ConfirmKeyLoss),
        Box::new(removal::Confirm),
        Box::new(removal::Cancel),
        Box::new(super::add_account::actions::Add),
        Box::new(manager::RenameDevice),
        Box::new(manager::RemoveAccount),
        Box::new(manager::ForgetAccount),
        Box::new(account::Connection::default()),
        Box::new(account::NewTorCircuit::default()),
        Box::new(account::NewExit::default()),
        Box::new(exits::Open),
        Box::new(exits::FetchMullvad),
        Box::new(exits::FetchIvpn),
        Box::new(exits::LoadFile),
        Box::new(exits::ForgetMullvad),
        Box::new(exits::ForgetIvpn),
        Box::new(exits::ForgetOwn),
        Box::new(exits::PickMullvad),
        Box::new(exits::PickIvpn),
        Box::new(exits::PickOwn),
        Box::new(exits::Close),
        Box::new(account::ConnectAsBefore::default()),
        Box::new(account::Pause::default()),
        Box::new(account::Resume::default()),
        Box::new(super::add_account::actions::Restart),
        Box::new(account::Devices::default()),
        Box::new(account::Deactivate),
        Box::new(crate::actions::profile::MoveAccount::default()),
        Box::new(connection::Submit),
        Box::new(connection::Cancel),
        Box::new(devices::Rename),
        Box::new(devices::SignOut),
        Box::new(devices::SignOutOthers),
        Box::new(devices::ManageOnPage),
        Box::new(devices::ToggleAddresses),
        Box::new(devices::Refresh),
        Box::new(devices::OpenPage),
        Box::new(devices::CopyPage),
        Box::new(devices::Close),
        Box::new(deed::Confirm),
        Box::new(deed::SendPassword),
        Box::new(deed::ToggleErase),
        Box::new(deed::OpenPage),
        Box::new(deed::CopyPage),
        Box::new(deed::ForgetHere),
        Box::new(deed::Cancel),
        Box::new(rename::Continue),
        Box::new(rename::Generate),
        Box::new(rename::SendAnyway),
        Box::new(rename::Submit),
        Box::new(rename::RemoveName),
        Box::new(rename::ConfirmRemoval),
        Box::new(rename::Cancel),
        Box::new(acting::Confirm),
        Box::new(acting::WithoutHistory),
        Box::new(ahead::ShowRooms),
        Box::new(acting::Cancel),
        Box::new(knock::Confirm),
        Box::new(knock::Cancel),
        Box::new(share::Confirm),
        Box::new(share::ShareMissing),
        Box::new(share::KeepMissing),
        Box::new(share::Cancel),
        Box::new(manage::Save),
        Box::new(manage::Discard),
        Box::new(manage::Confirm),
        Box::new(manage::Cancel),
        Box::new(search::StartFetching),
        Box::new(search::NextDepth),
    ]
}

/// A press on a button beside a field leaves the keys in the field, so the
/// user goes on typing after it.
pub(super) fn keep_focus(_: &MouseDownEvent, window: &mut Window, _: &mut App) {
    window.prevent_default();
}

/// What a press of panel `p`'s button does: `action`, on that panel. A
/// panel that has the focus is not activated, which would take the keys
/// from its field.
pub(super) fn press(
    p: u64,
    keyed: bool,
    action: Box<dyn Action>,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let activate = (!keyed).then(|| click_all(p, vec![action.boxed_clone()]));
    move |event, window, cx| {
        if let Some(activate) = &activate {
            activate(event, window, cx);
        } else {
            cx.stop_propagation();
            window.dispatch_action(action.boxed_clone(), cx);
        }
    }
}

/// One answer of a question.
pub(super) struct Answer {
    /// The last part of its button's accessibility ID.
    name: &'static str,
    text: Text,
    /// Whether it is the one that carries on.
    strong: bool,
    /// Whether it is drawn faint: something is missing yet, and pressing
    /// it says what (D1050).
    faint: bool,
    action: Box<dyn Action>,
}

/// A feature module's action, by its name; none where the module is not
/// linked, and then the button that would do it is not drawn.
///
/// This crate's unit tests link no module. So that they draw such buttons
/// all the same, an action that does nothing stands in for a missing one
/// there: two of them once shared an ID, which no test could see (B494).
pub(super) fn module_action(name: &str, cx: &App) -> Option<Box<dyn Action>> {
    let action = cx.build_action(name, None).ok();
    #[cfg(test)]
    let action = action.or_else(|| Some(Box::new(gpui::NoAction)));
    action
}

impl Answer {
    /// The answer that carries on.
    pub(super) fn strong(name: &'static str, text: impl Into<Text>, action: impl Action) -> Self {
        Self {
            name,
            text: text.into(),
            strong: true,
            faint: false,
            action: Box::new(action),
        }
    }

    /// The answer, drawn faint while something is missing for it.
    pub(super) fn faint(self, faint: bool) -> Self {
        Self { faint, ..self }
    }

    /// Any other answer.
    pub(super) fn plain(name: &'static str, text: impl Into<Text>, action: impl Action) -> Self {
        Self {
            strong: false,
            ..Self::strong(name, text, action)
        }
    }

    /// An answer that is a feature module's action, by its name; none
    /// where the module is not linked.
    pub(super) fn module(
        name: &'static str,
        text: &str,
        strong: bool,
        action: &'static str,
        cx: &App,
    ) -> Option<Self> {
        Some(Self {
            name,
            text: text.to_owned().into(),
            strong,
            faint: false,
            action: module_action(action, cx)?,
        })
    }

    /// The answer that changes nothing.
    pub(super) fn cancel(action: impl Action) -> Self {
        Self::plain("cancel", "Cancel".to_owned(), action)
    }
}

impl Workspace {
    /// Whether panel `panel`, which has the focus, shows answers or other
    /// buttons with keys.
    fn asks(&self, panel: u64) -> bool {
        self.dialog_open(panel)
            || self.browser_of(self.layout.focused_panel()).is_some()
            || self.asks_below_messages(panel)
            || self.paste_asking(self.layout.focused_panel())
            || self.member_chat_asking(panel)
            || self.person_chat_asking(panel)
            || self.person_block_asking(panel)
            || self.focused_manager().is_some()
            || self.manage.panel(panel).is_some()
            || self.search_asks_depth(panel)
    }

    /// Whether a question about a link or a send stands under panel
    /// `panel`'s messages.
    pub(super) fn asks_below_messages(&self, panel: u64) -> bool {
        self.timeline_ui.get(&panel).is_some_and(|ui| {
            ui.confirm.is_some() || ui.send_confirm.is_some() || ui.link.is_some()
        }) || self.thread_send_confirming(panel)
            || self.several_focused().is_some()
    }

    /// The keys of the focused panel's answers, read where the focus is in
    /// the last frame drawn; none while it asks nothing.
    pub(super) fn answer_keys(&self, window: &Window, cx: &App) -> AnswerKeys {
        let panel = self.layout.focused_panel().raw();
        if !self.asks(panel) {
            return AnswerKeys::new();
        }
        let Some(focus) = window
            .focused(cx)
            .or_else(|| self.focus_handles.get(&panel).cloned())
        else {
            return AnswerKeys::new();
        };
        let modules = MODULE_ANSWERS
            .iter()
            .filter_map(|name| cx.build_action(name, None).ok());
        core_answers()
            .into_iter()
            .chain(modules)
            .filter_map(|action| Some((action.name(), shortcut(&*action, &focus, window, cx)?)))
            .collect()
    }

    /// The card a question is asked on, to be filled: `role` is
    /// `AlertDialog` for a question alone and `Dialog` for a form.
    pub(super) fn question(&self, role: Role, id: &str, label: String) -> Stateful<Div> {
        let t = &self.tokens;
        div()
            .id(SharedString::from(id.to_owned()))
            .role(role)
            .aria_label(label)
            .accessibility_id(id.to_owned())
            .my(scaled(6.))
            .px(scaled(12.))
            .py(spaced(10.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.border)
            .bg(t.overlay)
            .flex()
            .flex_col()
            .gap(scaled(9.))
    }

    /// A question alone, with its answers. `ids` are the identifiers that
    /// the drawn texts name (D123).
    pub(super) fn ask(
        &self,
        p: u64,
        id: &str,
        text: impl Into<Text>,
        answers: Vec<Answer>,
        ids: &[&str],
    ) -> AnyElement {
        let text = text.into();
        self.question(Role::AlertDialog, id, text.label)
            .child(id_wrap(&text.drawn, ids, &format!("{id}-text")))
            .child(self.answers(p, id, answers, ids))
            .into_any_element()
    }

    /// The question before a message goes out as `model`'s account; `bot` is
    /// the user ID of the bot it names, where it does (D92).
    pub(super) fn ask_send(
        &self,
        p: u64,
        id: &str,
        text: Text,
        model: &AccountModel,
        bot: Option<&str>,
    ) -> AnyElement {
        let send = Text::new(|reader| format!("Send as {}", model.name(reader)));
        let answers = vec![
            Answer::strong("send", send, accounts::send_as::Confirm),
            Answer::cancel(accounts::send_as::Cancel),
        ];
        let ids: Vec<&str> = model.drawn_id().into_iter().chain(bot).collect();
        self.ask(p, id, text, answers, &ids)
    }

    /// The buttons of question `id`, in panel `p`. `ids` are the
    /// identifiers that the drawn answers name (D123).
    pub(super) fn answers(&self, p: u64, id: &str, answers: Vec<Answer>, ids: &[&str]) -> Div {
        let keyed = self.layout.focused_panel().raw() == p;
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(8.))
            .children(
                answers
                    .into_iter()
                    .map(|answer| self.answer_button(p, id, answer, ids, keyed)),
            )
    }

    fn answer_button(
        &self,
        p: u64,
        question: &str,
        answer: Answer,
        ids: &[&str],
        keyed: bool,
    ) -> AnyElement {
        let t = &self.tokens;
        let id = format!("{question}.{}", answer.name);
        let keys = keyed
            .then(|| self.frame_keys.answer(answer.action.name()))
            .flatten();
        let name = format!("{id}-text");
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label(answer.text.label)
            .when_some(
                keys.clone(),
                gpui::StatefulInteractiveElement::aria_keyshortcuts,
            )
            .debug_selector(|| id.clone())
            .on_mouse_down(MouseButton::Left, keep_focus)
            .pressable(id, press(p, keyed, answer.action))
            .cursor_pointer()
            .min_w_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(7.))
            .px(scaled(12.))
            .py(spaced(5.))
            .rounded(RADIUS_CONTROL)
            // Filled only once pressing it carries on.
            .button_look(t, answer.strong && !answer.faint)
            .when(answer.faint, |d| d.text_color(t.text_disabled))
            .child(id_wrap(&answer.text.drawn, ids, &name).min_w_0())
            .children(keys.map(|keys| self.key_cap(&keys)))
            .into_any_element()
    }

    /// A box of question `id` that is ticked or not, with its key beside
    /// it.
    pub(super) fn tick(
        &self,
        p: u64,
        id: String,
        label: &'static str,
        on: bool,
        action: impl Action,
    ) -> AnyElement {
        let keyed = self.layout.focused_panel().raw() == p;
        let keys = keyed
            .then(|| self.frame_keys.answer(action.name()))
            .flatten();
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::CheckBox)
            .aria_label(label)
            .aria_toggled(on.into())
            .debug_selector(|| id.clone())
            .on_mouse_down(MouseButton::Left, keep_focus)
            .pressable(id, press(p, keyed, Box::new(action)))
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .text_size(scaled(12.5))
            .child(self.tick_mark(on))
            .child(div().min_w_0().child(label))
            .children(keys.map(|keys| self.key_cap(&keys)))
            .into_any_element()
    }

    /// The check mark in a box that is ticked.
    pub(super) fn check_mark(t: &crate::theme::Tokens) -> gpui::Svg {
        icon(Icon::Check, 11.).text_color(t.on_accent)
    }

    /// The box of a line that is ticked or not.
    pub(super) fn tick_mark(&self, on: bool) -> Div {
        tick_box(&self.tokens, whole(on), false)
    }

    /// Text of a question that explains, smaller and fainter.
    pub(super) fn question_note(&self, text: impl Into<SharedString>) -> Div {
        div()
            .min_w_0()
            .text_size(scaled(12.))
            .text_color(self.tokens.text_muted)
            .child(text.into())
    }

    /// One of the choices of question `id`, of which one holds. `note` says
    /// more of it, and `keys` is the action whose key picks it now.
    pub(super) fn choice(
        &self,
        p: u64,
        id: String,
        (label, note): (&'static str, &'static str),
        on: bool,
        action: impl Action,
        keys: Option<&dyn Action>,
    ) -> AnyElement {
        let t = &self.tokens;
        let keyed = self.layout.focused_panel().raw() == p;
        let keys = keys
            .filter(|_| keyed)
            .and_then(|action| self.frame_keys.answer(action.name()));
        let mark = div()
            .flex_none()
            .mt(scaled(2.))
            .size(scaled(14.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border(MARK)
            .border_color(if on { t.link } else { t.border })
            .children(on.then(|| div().size(scaled(6.)).rounded_full().bg(t.link)));
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::RadioButton)
            .aria_label(label)
            .aria_toggled(on.into())
            .debug_selector(|| id.clone())
            .on_mouse_down(MouseButton::Left, keep_focus)
            .pressable(id, press(p, keyed, Box::new(action)))
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_start()
            .gap(scaled(8.))
            .px(scaled(6.))
            .py(spaced(3.))
            .rounded(RADIUS_CONTROL)
            .hover(|d| d.bg(t.hover))
            .text_size(scaled(12.5))
            .child(mark)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(label)
                    .children((!note.is_empty()).then(|| self.question_note(note))),
            )
            .children(keys.map(|keys| self.key_cap(&keys)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{MODULE_ANSWERS, core_answers};
    use crate::features::PRESSED_BY_NAME;

    /// Each answer whose key is read is there once, and a module's is
    /// among the names the app's tests look up.
    #[test]
    fn the_answers_are_named_once() {
        let mut names: Vec<&str> = core_answers().iter().map(|a| a.name()).collect();
        names.extend(MODULE_ANSWERS);
        let all = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all);
        for name in MODULE_ANSWERS {
            assert!(PRESSED_BY_NAME.contains(&name), "{name}");
        }
    }
}
