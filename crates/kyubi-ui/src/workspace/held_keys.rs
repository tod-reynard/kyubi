// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the window hears of a key before its binding runs
//! ([ui-and-keyboard.md, Held keys](../../../../docs/ui-and-keyboard.md#held-keys)).
//!
//! - A key held down repeats, which moves a selection on and must not send
//!   one message after another, nor answer the question that the first press
//!   opened. GPUI runs a binding for a repeat as for a press and does not say
//!   which it was, so the window remembers the key that is down until a key
//!   is released, and drops its repeats where the binding sends, confirms or
//!   starts a reply. A named key, such as `enter`, that ran such a binding
//!   does nothing more until it is released, whatever has the focus by then
//!   and whether or not its modifiers were let go first (D370).
//! - `escape` ends a drag, before any binding of `escape`.
//! - A key that ends a sequence of bindings without completing one is
//!   noted: GPUI then runs it alone, and Vim's modes drop it instead.
//!
//! Keystrokes made by `kyubi-ctl` and by tests have no release, and count as
//! presses until the window has heard one.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Action, App, InputPreference, Keystroke, KeystrokeEvent, Subscription, Window};

use super::{
    account_connection_actions as connection, account_deed_actions as deed,
    account_removal_actions as removal, acting_actions as moderate,
    attachment_review_actions as review, broadcast_actions as broadcast,
    button_form_actions as form, buttons_actions as buttons, context_menu_actions as menu,
    create_join_actions as create, device_rename_actions as rename, emoji_picker_actions as emoji,
    file_facts_actions as facts, forward_actions as forward, identity_actions as identity,
    invite_actions as invite, link_actions as link, manage_actions as manage,
    media_actions as media, media_viewer_actions as viewer, members_actions as members,
    membership_actions::leave_question as leave, message_edit_actions as edits,
    person_actions as person, poll_dialog_actions as poll, quiet_actions as quiet,
    report_dialog_actions as report, room_commands_actions as rooms, unsent_actions as unsent,
    verification_actions as verification,
};
use crate::accounts::{self, composer, long_message, paste, pooled_row, send_as};
use crate::actions::{palette, switcher};
use crate::settings_editor;

/// The actions of the spaces module that answer a question, which this crate
/// knows by name.
const SPACES: [&str; 3] = [
    "spaces::ConfirmJoin",
    "spaces::ConfirmLeave",
    "spaces::ConfirmEdit",
];

/// The broadcast module's action, which opens what the same key sends from.
const BROADCAST: &str = "broadcast::Open";

/// The key that is down.
#[derive(Default)]
pub(super) struct HeldKeys {
    down: Option<Keystroke>,
    /// The named key that ran an action of [`once_a_press`], until it is
    /// released: its repeats do nothing, with modifiers or without.
    spent: Option<Keystroke>,
    /// Whether the window has heard a key released, so that a key with no
    /// release since is known to be held.
    hears_releases: bool,
    /// Whether the last key is a repeat.
    repeats: bool,
    /// The last key, if it ended a sequence that it does not complete.
    astray: Option<Keystroke>,
}

impl HeldKeys {
    /// Notes `key` pressed, and says whether it is a repeat.
    fn pressed(&mut self, key: &Keystroke) -> bool {
        let repeat = self.hears_releases && self.down.as_ref() == Some(key);
        self.down = Some(key.clone());
        self.repeats = repeat;
        repeat
    }

    /// Whether the last key pressed is one held down.
    pub(super) fn repeats(&self) -> bool {
        self.repeats
    }

    /// Whether the last key, `key` where it is known, came behind the
    /// beginning of a sequence that has no such key (`ctrl-w enter`).
    pub(super) fn went_astray(&self, key: Option<&Keystroke>) -> bool {
        self.astray
            .as_ref()
            .is_some_and(|last| key.is_none_or(|key| key == last))
    }

    /// Whether `key` is a repeat of the key that is spent. Another key says
    /// that the spent one repeats no more.
    fn is_spent(&mut self, key: &Keystroke) -> bool {
        let spent = self.spent.as_ref().is_some_and(|s| s.key == key.key);
        if !spent {
            self.spent = None;
        }
        spent
    }

    /// Notes that `key` ran an action that runs once for each press. A
    /// character's key is left out, as `shift` changes its name and its
    /// release could then not be told.
    fn spend(&mut self, key: &Keystroke) {
        if self.hears_releases && key.key.chars().count() > 1 {
            self.spent = Some(key.clone());
        }
    }

    /// Notes `key` released.
    pub(super) fn released(&mut self, key: &Keystroke) {
        self.down = None;
        if self.spent.as_ref().is_some_and(|s| s.key == key.key) {
            self.spent = None;
        }
        self.hears_releases = true;
    }

    /// Notes the modifiers changed. The next stroke of the key that is down
    /// is another one; and macOS tells no release of a key let go while
    /// `cmd` is held.
    pub(super) fn modifiers_changed(&mut self) {
        self.down = None;
        if self.spent.as_ref().is_some_and(|s| s.modifiers.platform) {
            self.spent = None;
        }
    }

    /// Forgets the keys that are down, as their releases go unheard once the
    /// window has lost the keyboard.
    pub(super) fn forget(&mut self) {
        self.down = None;
        self.spent = None;
        self.astray = None;
    }
}

/// Presses `escape` once the key that is down has been dealt with, which
/// stays the one that is held.
pub(super) fn press_escape(held: &Rc<RefCell<HeldKeys>>, window: &mut Window, cx: &mut App) {
    let held = Rc::clone(held);
    window.defer(cx, move |window, cx| {
        let Ok(escape) = Keystroke::parse("escape") else {
            return;
        };
        let down = held.borrow().down.clone();
        let _taken = window.dispatch_keystroke(escape, cx);
        let mut held = held.borrow_mut();
        held.down = down;
        // No release of `escape` will come.
        held.spent = None;
    });
}

/// Whether `key` ends the sequence that `window` waits to complete, with no
/// binding for it.
fn ends_a_sequence(event: &KeystrokeEvent, window: &Window, cx: &App) -> bool {
    let Some(begun) = window.pending_input_keystrokes().filter(|b| !b.is_empty()) else {
        return false;
    };
    let mut keys = begun.to_vec();
    keys.push(event.keystroke.clone());
    let keymap = cx.key_bindings();
    let (bindings, more) = keymap
        .borrow()
        .bindings_for_input(&keys, &event.context_stack);
    bindings.is_empty() && !more
}

/// Whether `action` runs once for each press: it sends, answers a question,
/// or leads to where the same key does.
fn once_a_press(action: &dyn Action) -> bool {
    let name = action.name();
    // Vim's Normal mode sends with `enter`, and its other keys may repeat.
    let sends = action
        .as_any()
        .downcast_ref::<super::vim_actions::Press>()
        .is_some_and(|press| press.keys.split_whitespace().any(|key| key == "enter"));
    SPACES.contains(&name)
        || sends
        || name == BROADCAST
        || [
            accounts::React::name_for_type(),
            accounts::QuickReact::name_for_type(),
            accounts::ToggleNthReaction::name_for_type(),
            buttons::PressButton::name_for_type(),
            form::Send::name_for_type(),
            accounts::PickReaction::name_for_type(),
            accounts::Reply::name_for_type(),
            accounts::Quote::name_for_type(),
            composer::Send::name_for_type(),
            composer::Accept::name_for_type(),
            emoji::Take::name_for_type(),
            accounts::MentionSender::name_for_type(),
            pooled_row::Continue::name_for_type(),
            send_as::Confirm::name_for_type(),
            long_message::SendAsFile::name_for_type(),
            long_message::SendAsMessage::name_for_type(),
            paste::Confirm::name_for_type(),
            palette::Confirm::name_for_type(),
            switcher::Open::name_for_type(),
            switcher::OpenTab::name_for_type(),
            switcher::OpenRight::name_for_type(),
            switcher::OpenBelow::name_for_type(),
            menu::Confirm::name_for_type(),
            menu::Open::name_for_type(),
            quiet::Confirm::name_for_type(),
            link::Confirm::name_for_type(),
            link::OpenWith::name_for_type(),
            link::ToggleRemember::name_for_type(),
            link::NextScope::name_for_type(),
            edits::Confirm::name_for_type(),
            edits::EditMessage::name_for_type(),
            edits::DeleteMessage::name_for_type(),
            forward::Forward::name_for_type(),
            forward::Send::name_for_type(),
            unsent::SendAgain::name_for_type(),
            unsent::GiveUp::name_for_type(),
            identity::VerifyIdentity::name_for_type(),
            identity::AcceptIdentity::name_for_type(),
            identity::BlockIdentity::name_for_type(),
            identity::ConfirmBlock::name_for_type(),
            report::Send::name_for_type(),
            invite::Send::name_for_type(),
            create::Submit::name_for_type(),
            person::StartChat::name_for_type(),
            poll::Send::name_for_type(),
            media::Save::name_for_type(),
            media::Open::name_for_type(),
            facts::ShowDetails::name_for_type(),
            facts::HideWarning::name_for_type(),
            facts::TellSender::name_for_type(),
            facts::ShowExposed::name_for_type(),
            facts::CheckOlderPhotos::name_for_type(),
            facts::StopCheckingPhotos::name_for_type(),
            viewer::Save::name_for_type(),
            viewer::ToggleSource::name_for_type(),
            viewer::CopyText::name_for_type(),
            viewer::TogglePlay::name_for_type(),
            viewer::ToggleMute::name_for_type(),
            review::Send::name_for_type(),
            review::SendToRooms::name_for_type(),
            review::MakeCopy::name_for_type(),
            broadcast::Send::name_for_type(),
            broadcast::Confirm::name_for_type(),
            members::StartDm::name_for_type(),
            person::StartChat::name_for_type(),
            person::BlockPerson::name_for_type(),
            person::BlockHere::name_for_type(),
            person::BlockForAll::name_for_type(),
            person::BlockForOthers::name_for_type(),
            verification::Confirm::name_for_type(),
            verification::NoteIdentity::name_for_type(),
            verification::ConfirmQuestion::name_for_type(),
            verification::SubmitResetPassword::name_for_type(),
            verification::ResetApproved::name_for_type(),
            verification::OpenApproval::name_for_type(),
            verification::RetryReset::name_for_type(),
            connection::Submit::name_for_type(),
            deed::Confirm::name_for_type(),
            deed::SendPassword::name_for_type(),
            deed::OpenPage::name_for_type(),
            deed::ForgetHere::name_for_type(),
            removal::Confirm::name_for_type(),
            removal::ConfirmKeyLoss::name_for_type(),
            rename::Continue::name_for_type(),
            rename::Submit::name_for_type(),
            rename::SendAnyway::name_for_type(),
            rename::ConfirmRemoval::name_for_type(),
            moderate::Confirm::name_for_type(),
            super::deleting::actions::Confirm::name_for_type(),
            super::knocking_actions::question::Confirm::name_for_type(),
            super::share_history::actions::Confirm::name_for_type(),
            leave::Confirm::name_for_type(),
            rooms::Confirm::name_for_type(),
            manage::Save::name_for_type(),
            manage::Confirm::name_for_type(),
            super::room_settings_actions::ConfirmReset::name_for_type(),
            // The key that opened a link to a setting holds on over it
            // (D710).
            super::rich_rows::actions::OpenLink::name_for_type(),
            settings_editor::Edit::name_for_type(),
            settings_editor::Apply::name_for_type(),
            settings_editor::Reset::name_for_type(),
            settings_editor::OpenFile::name_for_type(),
        ]
        .contains(&name)
}

/// Listens to `window`'s keystrokes before their bindings run, keeping the
/// key that is down in `held`.
pub(super) fn listen(held: &Rc<RefCell<HeldKeys>>, window: &Window, cx: &mut App) -> Subscription {
    let id = window.window_handle().window_id();
    let held = Rc::clone(held);
    cx.intercept_keystrokes(move |event, window, cx| {
        if window.window_handle().window_id() != id {
            return;
        }
        let key = &event.keystroke;
        let repeat = held.borrow_mut().pressed(key);
        held.borrow_mut().astray = ends_a_sequence(event, window, cx).then(|| key.clone());
        if key.key == "escape" && !key.modifiers.modified() && cx.stop_active_drag(window) {
            cx.stop_propagation();
            return;
        }
        if held.borrow_mut().is_spent(key) {
            cx.stop_propagation();
            return;
        }
        if event.input_preference == InputPreference::CharacterInput {
            return;
        }
        let keymap = cx.key_bindings();
        let (bindings, _) = keymap
            .borrow()
            .bindings_for_input(std::slice::from_ref(key), &event.context_stack);
        if repeat {
            if bindings.iter().any(|b| once_a_press(b.action())) {
                cx.stop_propagation();
            }
        } else if bindings.first().is_some_and(|b| once_a_press(b.action())) {
            held.borrow_mut().spend(key);
        }
    })
}
