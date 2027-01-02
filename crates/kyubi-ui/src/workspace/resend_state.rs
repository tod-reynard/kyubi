// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sending a room's encrypted name, topic and other state again, for those
//! who have no key to it
//! ([D1094](../../../../docs/architecture.md#decision-records)): `/resendstate`,
//! `manage::ResendState`, and what the user is told where it was not done for
//! somebody they have invited.

use gpui::{Context, Window};
use kyubi_core::membership::JoinRule;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::moderation::{Failure, ModerationCommand};
use kyubi_matrix::account::resend_state::{ResendError, ResendOutcome, Resent};
use kyubi_matrix::account::room_admin::RoomAdmin;
use kyubi_matrix::account::rows::RoomKey;

use super::Workspace;
use super::acting::counted;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::tasks::job::unlisted;
use super::typed_in::TypedIn;

const SENDING: &str = "Sending the room's name and topic again\u{2026}";

/// What is missing of what was to be sent again, in whole sentences.
fn missing(resent: &Resent) -> String {
    let mut said = Vec::new();
    if resent.not_allowed > 0 {
        said.push(format!(
            "You may not change {} of the room. A moderator can send it again with /resendstate.",
            counted(resent.not_allowed, "setting", "settings")
        ));
    }
    if resent.refused > 0 {
        said.push(format!(
            "The homeserver did not take {}.",
            counted(resent.refused, "setting", "settings")
        ));
    }
    if resent.locked > 0 {
        said.push(format!(
            "{} could not be read here, so somebody else has to send it.",
            counted(resent.locked, "setting", "settings")
        ));
    }
    if let Some(failure) = resent.ended {
        said.push(format!("The rest was not sent: {failure}."));
    }
    said.join(" ")
}

/// How sending again ended, and whether nothing is missing.
fn outcome_text(outcome: &ResendOutcome) -> (String, bool) {
    match outcome {
        Ok(resent) if resent.whole() && resent.sent == 0 => (
            "This room has no encrypted name or topic to send again".to_owned(),
            true,
        ),
        Ok(resent) => {
            let sent = counted(resent.sent, "setting", "settings");
            if resent.whole() {
                let them = if resent.sent == 1 { "it" } else { "them" };
                (
                    format!(
                        "Sent {sent} of the room again: whoever is in it now has the key to {them}"
                    ),
                    true,
                )
            } else {
                (
                    format!("Sent {sent} of the room again. {}", missing(resent)),
                    false,
                )
            }
        }
        Err(error) => (format!("Nothing was sent again: {error}"), false),
    }
}

/// What the user is told where the state of a room was turned on, and not all
/// of what it had was sent encrypted.
pub(super) fn left_text(outcome: &ResendOutcome) -> String {
    let why = match outcome {
        Ok(resent) => missing(resent),
        Err(error) => format!("{}.", super::command_line::sentence(&error.to_string())),
    };
    format!(
        "The room's name and topic are encrypted from now on, but what it had could not all be \
         sent again. {why} \u{201c}Send again\u{201d} tries once more."
    )
}

impl Workspace {
    /// Sends the encrypted state of `room` again and says what came of it.
    /// `typed` is the command it was asked with, which goes once it is done.
    pub(super) fn resend_state(
        &mut self,
        (account, room): (usize, RoomKey),
        typed: Option<TypedIn>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (done, answer) = tokio::sync::oneshot::channel();
        // Nobody calls it off: it is a few requests.
        let (stopper, stop) = unlisted();
        let command = Command::Moderation(ModerationCommand::ResendState { room, stop, done });
        let sent = self
            .accounts
            .get(account)
            .is_some_and(|model| model.handle.command(command).is_ok());
        if !sent {
            self.refuse("Refused: the account is not connected", cx);
            return;
        }
        let panel = self.layout.focused_panel().raw();
        if typed.is_some() {
            self.room_commands.waits(panel);
        }
        self.status = Some(SENDING.into());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            drop(stopper);
            let _updated = this.in_place(cx, |this, window, cx| {
                let outcome = outcome.unwrap_or(Err(ResendError::Failed(Failure::Unclear)));
                let (text, whole) = outcome_text(&outcome);
                if this.status.as_deref() == Some(SENDING) {
                    this.status = None;
                }
                if let Some(typed) = typed {
                    this.room_commands.answered(panel);
                    if outcome.is_ok() && this.goes_on(&typed, window, cx) {
                        this.take_command(typed, window, cx);
                    }
                }
                if whole {
                    this.notice = Some(text.into());
                } else {
                    this.status = Some(StatusLine::failed(text));
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// The account could not send the state of a room again for somebody the
    /// user has invited.
    pub(super) fn state_not_resent(
        &mut self,
        (account, room): (usize, RoomKey),
        outcome: &ResendOutcome,
        cx: &mut Context<'_, Self>,
    ) {
        let name = self
            .accounts
            .get(account)
            .map_or_else(String::new, |model| model.room_name(room));
        let why = match outcome {
            Ok(resent) => missing(resent),
            Err(error) => format!("{}.", super::command_line::sentence(&error.to_string())),
        };
        self.status = Some(StatusLine::failed(format!(
            "Whoever you invited to {name} may not see its name, topic and other settings. {why}"
        )));
        self.data_revision += 1;
        cx.notify();
    }
}

/// What the user is told before the name, the topic and the rest of the
/// state of a room are encrypted (D1093).
pub(super) fn warnings(admin: Option<&RoomAdmin>) -> Vec<&'static str> {
    let mut said = vec![
        if admin.is_some_and(|admin| admin.now.encrypted) {
            "The room's name and topic will be encrypted, as its messages are. This cannot be \
             turned off again."
        } else {
            "The room's messages will be encrypted from now on, and its name and topic too. Neither \
             can be turned off again."
        },
        "The homeservers keep the name and topic it has had so far. They go on seeing its \
         members, its picture, and who changes what kind of thing and when.",
        "Most other Matrix apps, Element among them, will not show a new name or topic, and an \
         invitation will not show it either.",
    ];
    let Some(admin) = admin else {
        return said;
    };
    if matches!(
        admin.now.join,
        JoinRule::Public | JoinRule::Restricted | JoinRule::KnockRestricted
    ) {
        said.push(
            "People can join here without an invitation. They see a new name or topic only once \
             somebody sends it again, as /resendstate does.",
        );
    }
    if admin.levels.sealed_name_is_looser() {
        said.push(
            "In this room, more people may send an encrypted name than may change the name now. \
             Homeservers cannot tell what is inside, so any of them could rename the room.",
        );
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Before a name is encrypted for good, the user hears what that costs
    /// and what it does not hide.
    #[test]
    fn encryption_of_the_name_says_what_it_costs() {
        let said = warnings(None).join(" ");
        for part in [
            "messages will be",
            "be turned off again",
            "keep the name",
            "an invitation",
        ] {
            assert!(said.contains(part), "{part}: {said}");
        }
    }

    #[test]
    fn what_is_missing_is_said_with_what_helps() {
        let all = Resent {
            sent: 2,
            ..Resent::default()
        };
        let (text, whole) = outcome_text(&Ok(all));
        assert!(whole && text.starts_with("Sent 2 settings"), "{text}");
        let (text, whole) = outcome_text(&Ok(Resent {
            not_allowed: 1,
            locked: 1,
            ..all
        }));
        assert!(!whole, "{text}");
        assert!(text.contains("A moderator can") && text.contains("somebody else"));
        let (_, whole) = outcome_text(&Err(ResendError::NotEncrypted));
        assert!(!whole);
        assert!(outcome_text(&Ok(Resent::default())).1);
    }
}
