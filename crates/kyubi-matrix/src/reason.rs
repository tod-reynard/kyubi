// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The reason a user gives for a change of somebody's membership of a room
//! ([D463](../../../docs/architecture.md#decision-records)). It becomes part
//! of the membership event, so it is not encrypted, and everyone who can
//! read the room's state reads it, their servers included.

/// A reason the user typed, without the white space around it. There is
/// none without text, so no request carries an empty one.
#[derive(Clone, PartialEq, Eq)]
pub struct Reason(String);

impl Reason {
    /// The reason in `typed`; `None` where nothing but white space was.
    #[must_use]
    pub fn given(typed: &str) -> Option<Self> {
        let typed = typed.trim();
        (!typed.is_empty()).then(|| Self(typed.to_owned()))
    }

    /// The text, to send or to draw.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.0
    }

    /// The field of a request that holds `reason`.
    pub(crate) fn field(reason: Option<&Self>) -> Option<String> {
        reason.map(|reason| reason.0.clone())
    }
}

impl std::fmt::Debug for Reason {
    /// Without the text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reason(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::Reason;

    #[test]
    fn a_reason_has_text_and_does_not_print_it() {
        assert_eq!(Reason::given(" \n\t"), None);
        let reason = Reason::given("  moved away ").expect("text");
        assert_eq!(reason.text(), "moved away");
        assert_eq!(format!("{reason:?}"), "Reason(..)");
    }
}
