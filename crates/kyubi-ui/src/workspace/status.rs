// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The status line's text, with what it says of the action behind it: that
//! the workspace refused, that the action failed, or neither. The window
//! shows every text alike. The automation endpoint answers `Refused` or
//! `Failed` only for a text the action it dispatched left here
//! ([`Workspace::action_answer`]), so the text an earlier action left, and
//! one that reports a success ("Source copied"), are never its answer.

use std::fmt;
use std::ops::Deref;

use gpui::SharedString;

use super::Workspace;
use crate::clipboard::{self, ClipboardError, Copied};

/// What a status text says of the action behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A result, or a state the window is in.
    Said,
    /// The workspace refused the action.
    Refused,
    /// The action was taken and did not succeed.
    Failed,
}

/// The status line's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct StatusLine {
    text: SharedString,
    kind: Kind,
    /// Whether the text was there before the last action the automation
    /// endpoint dispatched ([`Workspace::before_action`]).
    earlier: bool,
}

impl StatusLine {
    fn new(text: SharedString, kind: Kind) -> Self {
        Self {
            text,
            kind,
            earlier: false,
        }
    }

    /// A refusal whose text does not start with "Refused".
    pub(super) fn refused(text: impl Into<SharedString>) -> Self {
        Self::new(text.into(), Kind::Refused)
    }

    /// The text of an action that did not succeed.
    pub(super) fn failed(text: impl Into<SharedString>) -> Self {
        Self::new(text.into(), Kind::Failed)
    }

    /// What is said of a copy of `what`: a copy not made is a failure.
    pub(super) fn copied(what: &str, outcome: Result<Copied, ClipboardError>) -> Self {
        let kind = match outcome {
            Ok(_) => Kind::Said,
            Err(_) => Kind::Failed,
        };
        Self::new(clipboard::message(what, outcome), kind)
    }

    /// The text alone.
    pub(super) fn text(&self) -> SharedString {
        self.text.clone()
    }
}

/// A text is a refusal when it starts with "Refused", as the workspace's do;
/// any other text only says something. A module's text does not come this
/// way: `ViewHost::tell` makes each a refusal.
impl From<SharedString> for StatusLine {
    fn from(text: SharedString) -> Self {
        let kind = if text.starts_with("Refused") {
            Kind::Refused
        } else {
            Kind::Said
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

/// Why the action the automation endpoint dispatched did not do what was
/// asked, with the status line's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionError {
    /// The workspace refused it.
    Refused(String),
    /// It was taken and did not succeed, as a copy the clipboard refused.
    Failed(String),
}

impl Workspace {
    /// Marks the status line's text as older than the action about to be
    /// dispatched. The text stays on the screen.
    pub fn before_action(&mut self) {
        if let Some(status) = &mut self.status {
            status.earlier = true;
        }
    }

    /// The refusal or failure the status line has been given since
    /// [`Self::before_action`]. Read once the update that dispatched the
    /// action has ended and before any task runs, it is that action's own:
    /// an answer that a task brings later, of this action or an earlier
    /// one, is not told apart and not reported here.
    pub fn action_answer(&self) -> Option<ActionError> {
        let status = self.status.as_ref().filter(|status| !status.earlier)?;
        match status.kind {
            Kind::Said => None,
            Kind::Refused => Some(ActionError::Refused(status.to_string())),
            Kind::Failed => Some(ActionError::Failed(status.to_string())),
        }
    }
}
