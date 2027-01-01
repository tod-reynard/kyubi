// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The status line's text, with the core's mark beside it
//! ([`StatusMark`]): what the text says of the action behind it, that the
//! workspace refused, that the action failed, or neither, and whether a
//! `do` of the automation endpoint has passed it. The window shows every
//! text alike. Which text answers a `do` is the core's decision (AG-9 and
//! AG-10, `kyubi_core::action_answer`): never the text an earlier action
//! left, nor one that reports a success ("Source copied"). Which kind a
//! text has is stated here, by the place that puts it.

use std::fmt;
use std::ops::Deref;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui::SharedString;
use kyubi_core::action_answer::{DoAnswer, StatusMark, TextKind, do_answer};

use super::Workspace;
use crate::clipboard::{self, ClipboardError, Copied};

/// Tells one text put in the line from the next, also when both say the
/// same: the time a message stays runs from when it was put (D420). Two
/// lines that say the same are equal all the same.
#[derive(Clone, Copy)]
pub(super) struct Serial(u64);

impl Serial {
    fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }

    /// Whether `other` is the same text put at the same time.
    pub(super) fn is(self, other: Self) -> bool {
        self.0 == other.0
    }
}

impl fmt::Debug for Serial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("_")
    }
}

impl PartialEq for Serial {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Serial {}

/// The status line's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct StatusLine {
    text: SharedString,
    /// The core's mark of the text: its kind, and whether it was there
    /// before the last action the automation endpoint dispatched
    /// ([`Workspace::before_action`]).
    mark: StatusMark,
    /// What the text says of the action behind it, for how it is drawn and
    /// how long it stays.
    kind: TextKind,
    serial: Serial,
}

impl StatusLine {
    /// A text being put in the line, with a new mark, also when the line
    /// holds the same words already (AG-9).
    fn new(text: SharedString, kind: TextKind) -> Self {
        Self {
            text,
            mark: StatusMark::new(kind),
            kind,
            serial: Serial::next(),
        }
    }

    /// A refusal whose text does not start with "Refused".
    pub(super) fn refused(text: impl Into<SharedString>) -> Self {
        Self::new(text.into(), TextKind::Refused)
    }

    /// The text of an action that did not succeed.
    pub(super) fn failed(text: impl Into<SharedString>) -> Self {
        Self::new(text.into(), TextKind::Failed)
    }

    /// This text's kind, with other words: a text put in the line now.
    pub(super) fn with_text(&self, text: impl Into<SharedString>) -> Self {
        Self::new(text.into(), self.kind)
    }

    /// What is said of a copy of `what`: a copy not made is a failure, and
    /// one withheld from automation a refusal.
    pub(super) fn copied(what: &str, outcome: Result<Copied, ClipboardError>) -> Self {
        let kind = match outcome {
            Ok(_) => TextKind::Said,
            Err(ClipboardError::Withheld) => TextKind::Refused,
            Err(ClipboardError::Unsupported | ClipboardError::Os) => TextKind::Failed,
        };
        Self::new(clipboard::message(what, outcome), kind)
    }

    /// What the text says of the action behind it.
    pub(super) fn kind(&self) -> TextKind {
        self.kind
    }

    /// Which text put in the line this is.
    pub(super) fn serial(&self) -> Serial {
        self.serial
    }

    /// The text alone.
    pub(super) fn text(&self) -> SharedString {
        self.text.clone()
    }

    /// The text as it is drawn: beside the warning sign of a refusal it goes
    /// without the "Refused:" that marks it, and begins as a sentence does.
    /// Who does not see the sign is told [`Self::text`].
    pub(super) fn drawn(&self) -> SharedString {
        match self.text.strip_prefix("Refused: ") {
            Some(why) if self.kind == TextKind::Refused => as_a_sentence(why).into(),
            _ => self.text(),
        }
    }
}

/// `text` with a capital first letter, unless its first word is a name to be
/// typed as it is: a command, a setting or an action.
fn as_a_sentence(text: &str) -> String {
    let first = text.split_whitespace().next().unwrap_or_default();
    let word = first.trim_end_matches([',', ':', '.', ';']);
    let mut rest = text.chars();
    match rest.next() {
        Some(letter)
            if word
                .chars()
                .all(|c| c.is_alphabetic() || matches!(c, '\'' | '-')) =>
        {
            letter.to_uppercase().chain(rest).collect()
        }
        _ => text.to_owned(),
    }
}

/// A text is a refusal when it starts with "Refused", as the workspace's do;
/// any other text only says something. A module's text does not come this
/// way: `ViewHost::tell` makes each a refusal.
impl From<SharedString> for StatusLine {
    fn from(text: SharedString) -> Self {
        // One comparison with a literal, which stays in the shell without a
        // core function under D88 (proposed); whether the first word is the
        // rule is Q331. `a_text_is_a_refusal_by_its_first_word` pins it.
        let kind = if text.starts_with("Refused") {
            TextKind::Refused
        } else {
            TextKind::Said
        };
        Self::new(text, kind)
    }
}

impl From<String> for StatusLine {
    fn from(text: String) -> Self {
        SharedString::from(text).into()
    }
}

impl From<&'static str> for StatusLine {
    fn from(text: &'static str) -> Self {
        SharedString::from(text).into()
    }
}

impl Deref for StatusLine {
    type Target = str;

    fn deref(&self) -> &str {
        &self.text
    }
}

impl fmt::Display for StatusLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// What the status line answers for the action the automation endpoint
/// dispatched ([`Workspace::action_answer`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionAnswer {
    /// The core's answer, before the endpoint looks at the edit revision
    /// (`kyubi_core::action_answer::after_edits`).
    pub answer: DoAnswer,
    /// The text beside the mark the answer was read from, empty when the
    /// line holds none. It goes into a reply only with a refusal or a
    /// failure.
    pub text: String,
}

impl Workspace {
    /// Passes the status line's text: it is an earlier action's from now on
    /// (AG-9). The endpoint asks in the update that dispatches an action,
    /// before the dispatch. The text stays on the screen.
    pub fn before_action(&mut self) {
        if let Some(status) = &mut self.status {
            status.mark = status.mark.before_do();
        }
    }

    /// What the status line answers for the action dispatched after
    /// [`Self::before_action`] (AG-10). Read once the update that dispatched
    /// the action has ended and before any task runs, the answer is that
    /// action's own: an answer that a task brings later, of this action or
    /// an earlier one, is not told apart and not reported here.
    pub fn action_answer(&self) -> ActionAnswer {
        ActionAnswer {
            answer: do_answer(self.status.as_ref().map(|status| status.mark)),
            text: self
                .status
                .as_ref()
                .map_or_else(String::new, ToString::to_string),
        }
    }
}
