// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Composer slash commands
//! ([features-and-mscs.md, Composer slash commands](../../../docs/features-and-mscs.md#composer-slash-commands);
//! [D460 to D462](../../../docs/architecture.md#decision-records)).
//!
//! A command says in a table what it takes: its flags, whom or which rooms
//! it names, and what follows them. `kyubi-core::command` reads what is
//! typed by that table (CL-1 to CL-22), [`crate::command_line`] puts its
//! answer in words, and the command's `parse` turns what was given into a
//! GPUI action. The composer dispatches it and never sends the text as a
//! message. A `parse` converts at the boundary only: any rule it applies
//! beyond that is a core function it calls.

use kyubi_core::command::{Arguments, Follows};

use crate::command_line::Parsed;

/// Why a command's arguments were refused: a fixed sentence the composer
/// shows, never the user's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ArgError(pub &'static str);

/// What a flag's value, or an argument, may be. It decides what the
/// completion menu offers there and what is refused before the command sees
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueKind<'a> {
    /// Any text.
    Text,
    /// One of these words, each with a line on what it does.
    OneOf(&'a [(&'a str, &'a str)]),
    /// Any text, of which the menu offers these, each with a line on what it
    /// does. The command says what else it takes.
    Suggested(&'a [(&'a str, &'a str)]),
    /// A person: a mention, or a whole user ID.
    Person,
    /// A room: a mention, or a whole address or room ID.
    Room,
}

/// What a flag takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagTakes<'a> {
    /// No value.
    Nothing,
    /// One value, and the flag may be given once. The word stands for the
    /// value in the usage line, such as `text`.
    One(ValueKind<'a>, &'a str),
    /// A value each time it is given, any number of times.
    Many(ValueKind<'a>, &'a str),
}

/// One flag of a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlagSpec<'a> {
    /// The name behind `--`: ASCII letters, digits and `-`, not at its
    /// start. The core's rules hold for such names (CL-8).
    pub long: &'a str,
    /// The letter behind `-`, if it has one.
    pub short: Option<char>,
    /// What it takes.
    pub takes: FlagTakes<'a>,
    /// One line for the completion menu.
    pub help: &'a str,
}

/// How a command is written: its name, its table and the words the usage
/// line and the completion menu show. A command of Kyubi's own has them
/// written down (`'static`), and a bot's are the bot's (D920).
#[derive(Clone, Copy, Debug)]
pub struct CommandSpec<'a> {
    /// The name typed after the slash, such as `poll`.
    pub name: &'a str,
    /// Other names it answers to, looked up behind every command's name.
    pub aliases: &'a [&'a str],
    /// One line for the completion menu.
    pub summary: &'a str,
    /// Its flags.
    pub flags: &'a [FlagSpec<'a>],
    /// Whom or which rooms it names.
    pub arguments: Arguments,
    /// Whether a person may be a pattern such as `@*:spam.example`.
    pub patterns: bool,
    /// What follows them.
    pub follows: Follows,
    /// What stands for the message or the reason in the usage line, such as
    /// `<question> | <answer> | ...`.
    pub rest: &'a str,
}

impl CommandSpec<'static> {
    /// A command that takes nothing, to write another one from.
    pub const PLAIN: Self = Self {
        name: "",
        aliases: &[],
        summary: "",
        flags: &[],
        arguments: Arguments::None,
        patterns: false,
        follows: Follows::Nothing,
        rest: "",
    };
}

/// One slash command of a module.
#[derive(Clone, Copy)]
pub struct SlashCommand {
    /// How it is written.
    pub spec: CommandSpec<'static>,
    /// Whether the composer keeps the draft once the action is dispatched,
    /// as `/broadcast` needs, which takes the draft out itself when its
    /// message goes out and leaves it when the user cancels.
    pub keeps_draft: bool,
    /// Turns what was given into the action to dispatch.
    pub parse: fn(&Parsed) -> Result<Box<dyn gpui::Action>, ArgError>,
}

impl std::fmt::Debug for SlashCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SlashCommand")
            .field("spec", &self.spec)
            .finish_non_exhaustive()
    }
}
