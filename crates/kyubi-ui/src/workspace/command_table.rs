// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The composer's own slash commands
//! ([D461](../../../../docs/architecture.md#decision-records);
//! [features-and-mscs.md, Composer slash commands](../../../../docs/features-and-mscs.md#composer-slash-commands)).
//!
//! A command in a message's place turns what was given into the message the
//! composer sends, by the composer's own path. One about rooms names what
//! `room_commands.rs` carries out, and one about people what
//! `people_commands.rs` hands to the moderation question. Feature modules add theirs
//! (`FeatureModule::composer_commands`), which come behind these.

use kyubi_core::command::{Arguments, Follows};
use kyubi_feature_api::command_line::Parsed;
use kyubi_feature_api::composer::{CommandSpec, FlagSpec, FlagTakes, ValueKind};
use kyubi_matrix::account::mentions::{DraftMention, DraftText, MentionTo, ReadAs, SentAs};

use super::people_commands::PeopleCommand;
use super::sums;

/// A command of the composer's own.
pub(super) struct OwnCommand {
    pub(super) spec: CommandSpec<'static>,
    pub(super) does: Does,
}

/// What a command does.
#[derive(Clone, Copy)]
pub(super) enum Does {
    /// Makes the message that is sent.
    Message(fn(Parsed) -> DraftText),
    /// Sends the text behind it as a file, or the clipboard's
    /// (`long_message.rs`, D670).
    File,
    /// Acts on rooms.
    Rooms(RoomCommand),
    /// Acts on people, in one room or several.
    People(PeopleCommand),
    /// Deletes messages of people.
    Delete,
    /// Opens a person's profile.
    Whois,
    /// Gives a person in the room its older messages.
    ShareHistory,
    /// Changes the name the user has in this room.
    OwnName,
    /// Changes the picture the user has in this room.
    OwnPicture,
}

/// A command about rooms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RoomCommand {
    /// Joins rooms.
    Join,
    /// Asks to join a room.
    Knock,
    /// Leaves rooms, or this one.
    Leave,
    /// Opens the direct chat with a person.
    Message,
    /// Changes what rooms are about.
    Topic,
    /// Renames rooms.
    Name,
    /// Sends the encrypted name, topic and other state of this one again.
    ResendState,
}

pub(super) const REASON: &str = "reason";
pub(super) const DRY_RUN: &str = "dry-run";
pub(super) const YES: &str = "yes";
pub(super) const VIA: &str = "via";
pub(super) const IN: &str = "in";
pub(super) const LEVEL: &str = "level";
pub(super) const CLEAR: &str = "clear";
pub(super) const PAST: &str = "past";
pub(super) const DELETE: &str = "delete";
pub(super) const JOINED: &str = "joined";
pub(super) const LAST: &str = "last";
pub(super) const ALL: &str = "all";
pub(super) const TYPE: &str = "type";
pub(super) const AS: &str = "as";
pub(super) const CAPTION: &str = "caption";

/// What takes back a name or a picture of this room only.
const BACK_FLAG: FlagSpec<'static> = FlagSpec {
    long: CLEAR,
    short: None,
    takes: FlagTakes::Nothing,
    help: "Go back to the one your account has everywhere",
};

/// `--in` of a command about people.
const IN_FLAG: FlagSpec<'static> = FlagSpec {
    long: IN,
    short: Some('i'),
    takes: FlagTakes::Many(ValueKind::Room, "room"),
    help: "In that room, or in a space and its rooms, and not here",
};

/// `--in` of a command that changes rooms.
const OF_FLAG: FlagSpec<'static> = FlagSpec {
    help: "Change that room, or that space itself, and not this one",
    ..IN_FLAG
};

/// How far back a command that deletes goes.
const SPANS: ValueKind<'static> = ValueKind::Suggested(&[
    ("5m", "The past 5 minutes"),
    ("1h", "The past hour"),
    ("1d", "The past day"),
    ("1w", "The past week"),
]);

/// `--joined` of `/kick` and `/ban` (D1262).
const JOINED_FLAG: FlagSpec<'static> = FlagSpec {
    long: JOINED,
    short: Some('j'),
    takes: FlagTakes::One(SPANS, "time"),
    help: "Everybody who joined in the past 30s, 5m, 2h, 1d or 1w; of those you name, if any",
};

/// `--delete` of `/kick` and `/ban` (D1261).
const DELETE_FLAG: FlagSpec<'static> = FlagSpec {
    long: DELETE,
    short: Some('d'),
    takes: FlagTakes::One(SPANS, "time"),
    help: "Also delete what they wrote here in the past 30s, 5m, 2h, 1d or 1w",
};

const REASON_FLAG: FlagSpec<'static> = FlagSpec {
    long: REASON,
    short: Some('r'),
    takes: FlagTakes::One(ValueKind::Text, "text"),
    help: "Why, which everyone in the room can read",
};

const DRY_RUN_FLAG: FlagSpec<'static> = FlagSpec {
    long: DRY_RUN,
    short: Some('n'),
    takes: FlagTakes::Nothing,
    help: "Only show what would happen",
};

const YES_FLAG: FlagSpec<'static> = FlagSpec {
    long: YES,
    short: Some('y'),
    takes: FlagTakes::Nothing,
    help: "Do not ask first",
};

/// The table of `/delete` (D467). The reason is first, as `with_reason` has
/// it.
const DELETE_FLAGS: [FlagSpec<'static>; 8] = [
    REASON_FLAG,
    FlagSpec {
        long: PAST,
        short: Some('p'),
        takes: FlagTakes::One(SPANS, "time"),
        help: "Those sent in the past 30s, 5m, 2h, 1d or 1w",
    },
    FlagSpec {
        long: LAST,
        short: Some('l'),
        takes: FlagTakes::One(ValueKind::Text, "number"),
        help: "The last so many of them",
    },
    FlagSpec {
        long: ALL,
        short: Some('a'),
        takes: FlagTakes::Nothing,
        help: "All of them, back to the room's beginning",
    },
    FlagSpec {
        long: TYPE,
        short: Some('t'),
        takes: FlagTakes::Many(
            ValueKind::Suggested(&[
                ("m.room.message", "Text, pictures, files and the like"),
                ("m.sticker", "Stickers"),
                ("m.reaction", "Reactions"),
                ("m.poll.start", "Polls"),
            ]),
            "event type",
        ),
        help: "Events of this type, and not messages of every kind",
    },
    IN_FLAG,
    DRY_RUN_FLAG,
    YES_FLAG,
];

/// A command whose message is all that stands behind it.
pub(super) const fn message(
    name: &'static str,
    summary: &'static str,
    rest: &'static str,
) -> CommandSpec<'static> {
    CommandSpec {
        name,
        summary,
        rest,
        follows: Follows::Message { needed: true },
        ..CommandSpec::PLAIN
    }
}

/// A command that puts a face behind the message, or sends it alone.
const fn face(name: &'static str, summary: &'static str) -> CommandSpec<'static> {
    CommandSpec {
        follows: Follows::Message { needed: false },
        ..message(name, summary, "<message>")
    }
}

/// A command that acts on the people it names, whose table is `flags`.
const fn people(
    name: &'static str,
    aliases: &'static [&'static str],
    summary: &'static str,
    flags: &'static [FlagSpec<'static>],
) -> CommandSpec<'static> {
    CommandSpec {
        name,
        aliases,
        summary,
        flags,
        arguments: Arguments::People {
            least: 1,
            most: None,
        },
        ..CommandSpec::PLAIN
    }
}

/// One that takes a reason, which may stand at the end too. Only a command
/// about people reads plain text so: it stands behind whole user IDs and
/// mentions, as in other clients. Behind rooms it would be a mistyped room
/// as often as a reason (D463).
const fn with_reason(
    name: &'static str,
    aliases: &'static [&'static str],
    summary: &'static str,
) -> CommandSpec<'static> {
    CommandSpec {
        follows: Follows::Reason {
            needed: false,
            flag: Some(0),
        },
        rest: "<reason>",
        ..people(
            name,
            aliases,
            summary,
            &[REASON_FLAG, IN_FLAG, DRY_RUN_FLAG, YES_FLAG],
        )
    }
}

/// One about people who are in the room, whom a pattern can name.
const fn on_members(
    name: &'static str,
    aliases: &'static [&'static str],
    summary: &'static str,
) -> CommandSpec<'static> {
    CommandSpec {
        patterns: true,
        ..with_reason(name, aliases, summary)
    }
}

/// One that puts people out of a room, and can take their messages along.
const fn puts_out(
    name: &'static str,
    aliases: &'static [&'static str],
    summary: &'static str,
) -> CommandSpec<'static> {
    CommandSpec {
        flags: &[
            REASON_FLAG,
            JOINED_FLAG,
            DELETE_FLAG,
            IN_FLAG,
            DRY_RUN_FLAG,
            YES_FLAG,
        ],
        // `--joined` names people too: without it the command refuses a list
        // of nobody itself.
        arguments: Arguments::People {
            least: 0,
            most: None,
        },
        ..on_members(name, aliases, summary)
    }
}

/// One that changes rooms to the text behind it. That is read as a reason is:
/// a flag behind it would otherwise become part of it, and the command act in
/// another room than was meant.
const fn setting(
    name: &'static str,
    summary: &'static str,
    rest: &'static str,
    flags: &'static [FlagSpec<'static>],
) -> CommandSpec<'static> {
    CommandSpec {
        name,
        summary,
        rest,
        flags,
        follows: Follows::Reason {
            needed: false,
            flag: None,
        },
        ..CommandSpec::PLAIN
    }
}

const SHRUG: &str = "¯\\_(ツ)_/¯";
const TABLE_FLIP: &str = "(╯°□°)╯︵ ┻━┻";
const TABLE_BACK: &str = "┬─┬ ノ( ゜-゜ノ)";
const LENNY: &str = "( ͡° ͜ʖ ͡°)";

/// The message given, with `face` behind it, which no Markdown changes.
fn with_face(given: Parsed, face: &str) -> DraftText {
    let mut message = given.rest;
    let kept = message.text.trim_end().len();
    if message.mentions.iter().all(|m| m.range.end <= kept) {
        message.text.truncate(kept);
    }
    if !message.text.is_empty() {
        message.text.push(' ');
    }
    let start = message.text.len();
    message.text.push_str(face);
    message.mentions.push(DraftMention {
        range: start..message.text.len(),
        to: MentionTo::Nobody,
    });
    message
}

/// Every command of the composer's own.
pub(super) static COMMANDS: [OwnCommand; 28] = [
    OwnCommand {
        spec: message("me", "Say what you are doing", "<what you do>"),
        does: Does::Message(|given| DraftText {
            sent_as: SentAs::Emote,
            ..given.rest
        }),
    },
    OwnCommand {
        spec: message("notice", "Send a notice, as bots do", "<message>"),
        does: Does::Message(|given| DraftText {
            sent_as: SentAs::Notice,
            ..given.rest
        }),
    },
    OwnCommand {
        spec: message(
            "plain",
            "Send it as you typed it, not as Markdown",
            "<message>",
        ),
        does: Does::Message(|given| DraftText {
            read_as: ReadAs::Typed,
            ..given.rest
        }),
    },
    OwnCommand {
        spec: message("markdown", "Send it as Markdown", "<message>"),
        does: Does::Message(|given| DraftText {
            read_as: ReadAs::Markdown,
            ..given.rest
        }),
    },
    OwnCommand {
        spec: CommandSpec {
            flags: &[FlagSpec {
                long: REASON,
                short: Some('r'),
                takes: FlagTakes::One(ValueKind::Text, "text"),
                help: "What it is about",
            }],
            ..message(
                "spoiler",
                "Hide the message until it is clicked",
                "<message>",
            )
        },
        does: Does::Message(|given| DraftText {
            read_as: ReadAs::Hidden {
                reason: given.text(REASON).unwrap_or_default().trim().to_owned(),
            },
            ..given.rest
        }),
    },
    OwnCommand {
        spec: CommandSpec {
            flags: &[
                FlagSpec {
                    long: AS,
                    short: Some('a'),
                    takes: FlagTakes::One(
                        ValueKind::Suggested(&[
                            ("md", "Markdown, shown with its formatting"),
                            ("txt", "Plain text"),
                        ]),
                        "type",
                    ),
                    help: "The file's extension, such as md, txt or rs",
                },
                FlagSpec {
                    long: CAPTION,
                    short: Some('c'),
                    takes: FlagTakes::One(ValueKind::Text, "text"),
                    help: "What stands beside the file, in place of its first line",
                },
            ],
            follows: Follows::Message { needed: false },
            ..message("paste", "Send text as a file", "<text, or the clipboard's>")
        },
        does: Does::File,
    },
    OwnCommand {
        spec: face("shrug", "Put ¯\\_(ツ)_/¯ behind the message"),
        does: Does::Message(|given| with_face(given, SHRUG)),
    },
    OwnCommand {
        spec: face("tableflip", "Put (╯°□°)╯︵ ┻━┻ behind the message"),
        does: Does::Message(|given| with_face(given, TABLE_FLIP)),
    },
    OwnCommand {
        spec: face("unflip", "Put ┬─┬ ノ( ゜-゜ノ) behind the message"),
        does: Does::Message(|given| with_face(given, TABLE_BACK)),
    },
    OwnCommand {
        spec: face("lenny", "Put ( ͡° ͜ʖ ͡°) behind the message"),
        does: Does::Message(|given| with_face(given, LENNY)),
    },
    OwnCommand {
        spec: CommandSpec {
            name: "join",
            summary: "Join rooms by their address",
            flags: &[
                REASON_FLAG,
                FlagSpec {
                    long: VIA,
                    short: None,
                    takes: FlagTakes::Many(ValueKind::Text, "server"),
                    help: "A server that knows the room, for a room ID",
                },
                DRY_RUN_FLAG,
                YES_FLAG,
            ],
            arguments: Arguments::Rooms {
                least: 1,
                most: None,
            },
            ..CommandSpec::PLAIN
        },
        does: Does::Rooms(RoomCommand::Join),
    },
    OwnCommand {
        spec: CommandSpec {
            name: "knock",
            summary: "Ask to join a room that lets people in on request",
            rest: "<reason>",
            flags: &[
                REASON_FLAG,
                FlagSpec {
                    long: VIA,
                    short: None,
                    takes: FlagTakes::Many(ValueKind::Text, "server"),
                    help: "A server that knows the room, for a room ID",
                },
                YES_FLAG,
            ],
            arguments: Arguments::Rooms {
                least: 1,
                most: Some(1),
            },
            follows: Follows::Reason {
                needed: false,
                flag: Some(0),
            },
            ..CommandSpec::PLAIN
        },
        does: Does::Rooms(RoomCommand::Knock),
    },
    OwnCommand {
        spec: CommandSpec {
            name: "leave",
            aliases: &["part"],
            summary: "Leave this room, or the rooms you name",
            flags: &[REASON_FLAG, DRY_RUN_FLAG],
            arguments: Arguments::Rooms {
                least: 0,
                most: None,
            },
            ..CommandSpec::PLAIN
        },
        does: Does::Rooms(RoomCommand::Leave),
    },
    OwnCommand {
        spec: CommandSpec {
            name: "resendstate",
            summary: "Send this room's encrypted name and topic again, for people who can't read them",
            ..CommandSpec::PLAIN
        },
        does: Does::Rooms(RoomCommand::ResendState),
    },
    OwnCommand {
        spec: CommandSpec {
            name: "msg",
            aliases: &["dm", "query"],
            summary: "Open the direct chat with someone, with a message ready to send",
            arguments: Arguments::People {
                least: 1,
                most: Some(1),
            },
            follows: Follows::Message { needed: false },
            rest: "<message>",
            ..CommandSpec::PLAIN
        },
        does: Does::Rooms(RoomCommand::Message),
    },
    OwnCommand {
        spec: CommandSpec {
            name: "whois",
            summary: "Open somebody's profile",
            arguments: Arguments::People {
                least: 1,
                most: Some(1),
            },
            ..CommandSpec::PLAIN
        },
        does: Does::Whois,
    },
    OwnCommand {
        spec: CommandSpec {
            name: "sharehistory",
            summary: "Let somebody in this room read its older encrypted messages",
            flags: &[YES_FLAG],
            arguments: Arguments::People {
                least: 1,
                most: Some(1),
            },
            ..CommandSpec::PLAIN
        },
        does: Does::ShareHistory,
    },
    OwnCommand {
        spec: with_reason("invite", &[], "Invite people to this room"),
        does: Does::People(PeopleCommand::Invite),
    },
    OwnCommand {
        spec: puts_out("kick", &["remove"], "Remove people from this room"),
        does: Does::People(PeopleCommand::Kick),
    },
    OwnCommand {
        spec: puts_out("ban", &[], "Remove people and keep them out"),
        does: Does::People(PeopleCommand::Ban),
    },
    OwnCommand {
        spec: on_members("unban", &[], "Lift the ban of people"),
        does: Does::People(PeopleCommand::Unban),
    },
    OwnCommand {
        spec: CommandSpec {
            flags: &DELETE_FLAGS,
            ..on_members(
                "delete",
                &["purge"],
                "Delete people's messages in this room",
            )
        },
        does: Does::Delete,
    },
    OwnCommand {
        spec: CommandSpec {
            patterns: true,
            ..people(
                "op",
                &[],
                "Make people moderators, or give them a power level",
                &[
                    FlagSpec {
                        long: LEVEL,
                        short: Some('l'),
                        takes: FlagTakes::One(
                            ValueKind::Suggested(&[
                                ("moderator", "Power level 50, if no other is given"),
                                ("admin", "Power level 100"),
                            ]),
                            "level",
                        ),
                        help: "The role or the power level they get",
                    },
                    IN_FLAG,
                    DRY_RUN_FLAG,
                    YES_FLAG,
                ],
            )
        },
        does: Does::People(PeopleCommand::Op),
    },
    OwnCommand {
        spec: CommandSpec {
            patterns: true,
            ..people(
                "deop",
                &[],
                "Take people's role away",
                &[IN_FLAG, DRY_RUN_FLAG, YES_FLAG],
            )
        },
        does: Does::People(PeopleCommand::Deop),
    },
    OwnCommand {
        spec: setting(
            "topic",
            "Change what this room is about",
            "<topic>",
            &[
                OF_FLAG,
                FlagSpec {
                    long: CLEAR,
                    short: None,
                    takes: FlagTakes::Nothing,
                    help: "Take the topic away",
                },
                DRY_RUN_FLAG,
                YES_FLAG,
            ],
        ),
        does: Does::Rooms(RoomCommand::Topic),
    },
    OwnCommand {
        spec: setting(
            "roomname",
            "Rename this room",
            "<name>",
            &[
                OF_FLAG,
                FlagSpec {
                    long: CLEAR,
                    short: None,
                    takes: FlagTakes::Nothing,
                    help: "Take the name away",
                },
                DRY_RUN_FLAG,
                YES_FLAG,
            ],
        ),
        does: Does::Rooms(RoomCommand::Name),
    },
    OwnCommand {
        spec: setting(
            "myroomnick",
            "Change your own name in this room, for everyone in it",
            "<name>",
            &[BACK_FLAG],
        ),
        does: Does::OwnName,
    },
    OwnCommand {
        spec: CommandSpec {
            name: "myroomavatar",
            summary: "Choose your own picture in this room, for everyone in it",
            flags: &[BACK_FLAG],
            ..CommandSpec::PLAIN
        },
        does: Does::OwnPicture,
    },
];

/// Every name a command of the composer's own answers to, or one that works
/// something out ([`sums::COMMANDS`]).
pub(crate) fn names() -> Vec<&'static str> {
    COMMANDS
        .iter()
        .map(|command| &command.spec)
        .chain(sums::COMMANDS.iter().map(|command| &command.spec))
        .flat_map(|spec| std::iter::once(spec.name).chain(spec.aliases.iter().copied()))
        .collect()
}

/// The setting that offers the commands [`silly`] names.
pub(super) const SILLY_COMMANDS: &str = "writing.composer.silly_commands";

/// Whether `command` is one of those that only put a face behind the
/// message, which stay away until the user asks for them (D469).
pub(super) fn silly(command: &OwnCommand) -> bool {
    matches!(
        command.spec.name,
        "shrug" | "tableflip" | "unflip" | "lenny"
    )
}

/// The command of the composer's own that answers to `name`.
pub(super) fn own(name: &str) -> Option<&'static OwnCommand> {
    COMMANDS
        .iter()
        .find(|command| command.spec.name == name || command.spec.aliases.contains(&name))
}
