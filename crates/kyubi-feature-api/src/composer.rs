// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Composer slash commands
//! ([features-and-mscs.md, Composer slash commands](../../../docs/features-and-mscs.md#composer-slash-commands)).
//!
//! The composer splits `/name rest` and calls the command's `parse`, which
//! turns the rest into a GPUI action; the composer dispatches it and never
//! sends the text as a message. The split and the `//` escape are a
//! `kyubi-core` function over the composer's text (TODO.md, the slash
//! command split). A `parse` converts at the boundary only: any rule it
//! applies to the arguments beyond splitting them is a core function it
//! calls.

/// Why a command's arguments were refused: a fixed sentence the composer
/// shows, never the user's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ArgError(pub &'static str);

/// One slash command.
#[derive(Clone, Copy)]
pub struct SlashCommand {
    /// The name typed after the slash, such as `poll`.
    pub name: &'static str,
    /// The usage line, such as `/poll <question> | <answer> | ...`.
    pub usage: &'static str,
    /// One line for the completion list.
    pub summary: &'static str,
    /// Whether the composer keeps the draft once the action is dispatched,
    /// as `/broadcast` needs, which takes the draft out itself when its
    /// message goes out and leaves it when the user cancels.
    pub keeps_draft: bool,
    /// Turns the text after the name into the action to dispatch.
    pub parse: fn(&str) -> Result<Box<dyn gpui::Action>, ArgError>,
}

impl std::fmt::Debug for SlashCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SlashCommand")
            .field("name", &self.name)
            .field("usage", &self.usage)
            .finish_non_exhaustive()
    }
}
