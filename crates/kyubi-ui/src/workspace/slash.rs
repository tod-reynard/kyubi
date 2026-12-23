// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The composer's slash commands
//! ([features-and-mscs.md, Composer slash commands](../../../../docs/features-and-mscs.md#composer-slash-commands)).
//!
//! Before a draft is sent, `kyubi_core::composer::split_draft` says what it
//! is (SL-1 to SL-5): a message, sent whole; an escaped message, sent from
//! its second byte; or a command, which is never sent. A command's name is
//! looked up among the registered commands (`Modules::commands`); a module
//! inactive for the panel's (account, room) gets the "not available in this
//! room" hint, an unknown or empty name a refusal, and a known one its
//! `parse` over the arguments and the action it returns, dispatched from the
//! composer, so it reaches the handlers of the panel around it: a timeline
//! panel's or a thread panel's, where the module is active for the panel's
//! (account, room). Both composers ask here before they send.

use gpui::{Context, Window};
use kyubi_core::composer::{Draft, split_draft};
use kyubi_matrix::account::mentions::DraftText;
use kyubi_matrix::account::rows::RoomKey;

use super::Workspace;
use super::status::StatusLine;
use crate::features::ModulesGlobal;

/// What became of a draft.
pub(super) enum Composed {
    /// Send this as the message.
    Send(DraftText),
    /// It was a command, which nothing sends: `true` when its draft goes,
    /// `false` when it was refused, or when the command keeps the draft
    /// (`SlashCommand::keeps_draft`).
    Command(bool),
}

/// What a command's name and arguments come to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum CommandOutcome {
    /// The action was dispatched; `true` when the draft goes with it.
    Run(bool),
    /// The command's module is not active for the panel's (account, room).
    Unavailable,
    /// No name was typed.
    Empty,
    /// No registered command has the name.
    Unknown,
    /// The arguments do not parse: the command's reason.
    Arguments(&'static str),
}

/// Splits `draft` as the core says. The offsets the core gives stand at the
/// first byte or at a separator, which are ASCII, so every slice is at a
/// character boundary. The mentions of an escaped message move with its
/// text.
pub(super) fn split(draft: &DraftText) -> Result<DraftText, (&str, &str)> {
    let body = draft.text.as_str();
    match split_draft(body.as_bytes()) {
        Draft::Message => Ok(draft.clone()),
        Draft::Escaped => {
            let mut message = draft.clone();
            message.text.remove(0);
            for mention in &mut message.mentions {
                mention.range.start -= 1;
                mention.range.end -= 1;
            }
            Ok(message)
        }
        Draft::Command { name_end, rest } => Err((
            body.get(1..name_end).unwrap_or_default(),
            body.get(rest..).unwrap_or_default(),
        )),
    }
}

/// Whether `draft` is the one the message `sent` was made from: the same
/// text and mentions, or its escaped form (`//x` sent as `/x`). A
/// composer is cleared once its message is queued only if it still holds
/// that draft.
pub(super) fn sent_from(draft: &DraftText, sent: &DraftText) -> bool {
    split(draft).is_ok_and(|message| message == *sent)
}

impl Workspace {
    /// What the draft `body` of a timeline or thread panel bound to
    /// (`account`, `room`) becomes: the message to send, or a command run
    /// or refused here.
    pub(super) fn compose(
        &mut self,
        account: usize,
        room: RoomKey,
        body: &DraftText,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Composed {
        let (name, args) = match split(body) {
            Ok(message) => return Composed::Send(message),
            Err(command) => command,
        };
        let outcome = self.run_command(account, room, name, args, window, cx);
        let clears = outcome == CommandOutcome::Run(true);
        self.status = match outcome {
            CommandOutcome::Run(_) => None,
            CommandOutcome::Unavailable => Some(StatusLine::refused(format!(
                "/{name} is not available in this room"
            ))),
            CommandOutcome::Empty => Some("Refused: a command needs a name".into()),
            CommandOutcome::Unknown => Some(format!("Refused: there is no command /{name}").into()),
            CommandOutcome::Arguments(why) => Some(format!("Refused: /{name}: {why}").into()),
        };
        cx.notify();
        Composed::Command(clears)
    }

    /// Looks `name` up and dispatches its action with `args`.
    fn run_command(
        &mut self,
        account: usize,
        room: RoomKey,
        name: &str,
        args: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> CommandOutcome {
        if name.is_empty() {
            return CommandOutcome::Empty;
        }
        let Some(modules) = cx
            .try_global::<ModulesGlobal>()
            .map(|m| std::rc::Rc::clone(&m.0))
        else {
            return CommandOutcome::Unknown;
        };
        let Some((module, command)) = modules
            .commands()
            .iter()
            .find(|(_, command)| command.name == name)
            .copied()
        else {
            return CommandOutcome::Unknown;
        };
        let active = self
            .features
            .resolutions(account, Some(room))
            .iter()
            .any(|(id, resolution)| *id == module && resolution.active);
        if !active {
            return CommandOutcome::Unavailable;
        }
        match (command.parse)(args) {
            Ok(action) => {
                window.dispatch_action(action, cx);
                CommandOutcome::Run(!command.keeps_draft)
            }
            Err(e) => CommandOutcome::Arguments(e.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use kyubi_matrix::account::mentions::{DraftMention, DraftText, MentionTo};

    use super::{sent_from, split};

    /// A queued message clears the draft it came from, escaped or not, and
    /// no other.
    #[test]
    fn a_draft_is_matched_to_the_message_sent_from_it() {
        let sent_from = |draft: &str, sent: &str| sent_from(&draft.into(), &sent.into());
        assert!(sent_from("hello", "hello"));
        assert!(sent_from("//hi", "/hi"));
        assert!(!sent_from("//hi", "//hi"));
        assert!(!sent_from("hello again", "hello"));
        assert!(!sent_from("/ping", "/ping"));
    }

    #[test]
    fn a_draft_is_split_as_the_core_says() {
        assert_eq!(split(&"hello".into()), Ok("hello".into()));
        assert_eq!(split(&"//not one".into()), Ok("/not one".into()));
        let command = |draft: &str, name: &str, args: &str| {
            assert_eq!(split(&draft.into()), Err((name, args)));
        };
        command("/poll Lunch? | yes", "poll", "Lunch? | yes");
        command("/me", "me", "");
        command("/", "", "");
        command("/échec ü", "échec", "ü");
        // A mention moves with the text of an escaped message.
        let room = |range| DraftMention {
            range,
            to: MentionTo::Everyone,
        };
        let draft = |text: &str, range| DraftText {
            text: text.to_owned(),
            mentions: vec![room(range)],
        };
        assert_eq!(
            split(&draft("//me @room", 5..10)),
            Ok(draft("/me @room", 4..9))
        );
    }
}
