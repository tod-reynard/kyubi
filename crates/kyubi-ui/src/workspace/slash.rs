// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The composer's slash commands
//! ([D460](../../../../docs/architecture.md#decision-records);
//! [features-and-mscs.md, Composer slash commands](../../../../docs/features-and-mscs.md#composer-slash-commands)).
//!
//! Before a draft is sent, `kyubi_core::composer::split_draft` says what it
//! is (SL-1 to SL-5): a message, sent whole; an escaped message, sent from
//! its second byte; or a command, which is never sent as it stands. A
//! command's name is looked up among the composer's own
//! (`command_table.rs`) and then among the modules' (`Modules::commands`),
//! where one inactive for the panel's (account, room) gets the "not
//! available in this room" hint. What stands behind the name is read by the
//! command's table (`kyubi_feature_api::command_line`, CL-1 to CL-22).
//! Whatever is wrong keeps the draft and says why, a name nobody has with
//! the one that was probably meant.
//!
//! A command of the composer's own makes the message that is sent, or is
//! carried out by `room_commands.rs` or `people_commands.rs`; a module's gives an action,
//! dispatched from the composer, so that it reaches the handlers of the
//! panel around it. Both composers ask here before they send.
//!
//! A name that is none of these, switched off or not, may be a command of a
//! bot in the room (D920, `bot_commands.rs`), which the composer's panel sends
//! it (`to_bot.rs`).

use std::collections::HashSet;

use gpui::{Context, Window};
use kyubi_core::command::behind_space;
use kyubi_core::composer::{Draft, split_draft};
use kyubi_feature_api::ModuleId;
use kyubi_feature_api::command_line::{self, Parsed};
use kyubi_feature_api::composer::{CommandSpec, SlashCommand};
use kyubi_matrix::account::bots::Listing;
use kyubi_matrix::account::mentions::DraftText;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::store::{Context as SettingsContext, Place};

use super::Workspace;
use super::bot_commands::{self, BotEntry, BotNamed, Order};
use super::command_table::{self, Does, OwnCommand, SILLY_COMMANDS};
use super::long_message;
use super::status::StatusLine;
use super::sums::{self, SumCommand};
use crate::features::ModulesGlobal;
use crate::settings::SettingsGlobal;

/// What became of a draft.
pub(super) enum Composed {
    /// Send this as the message.
    Send(DraftText),
    /// Send a bot this command. The draft goes once it is queued.
    ToBot(Box<Order>),
    /// It was a command, which nothing sends: `true` when its draft goes,
    /// `false` when it was refused, or when the command keeps the draft
    /// (`SlashCommand::keeps_draft`).
    Command(bool),
}

/// A command as it was typed.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Typed<'a> {
    /// Its name, without the slash.
    pub(super) name: &'a str,
    /// Where what stands behind the name starts in the draft, in bytes.
    pub(super) rest: usize,
}

/// A command there is.
#[derive(Clone)]
pub(super) enum Known {
    /// One of the composer's own.
    Own(&'static OwnCommand),
    /// One that puts an answer in the composer.
    Sum(&'static SumCommand),
    /// A module's, and whether the module is active for the panel's
    /// (account, room).
    Module(SlashCommand, bool),
    /// One of a bot in the room.
    Bot(Box<BotEntry>),
}

impl Known {
    /// Gives `with` the command's table.
    pub(super) fn with_spec<R>(&self, with: impl FnOnce(&CommandSpec<'_>) -> R) -> R {
        match self {
            Self::Own(command) => with(&command.spec),
            Self::Sum(command) => with(&command.spec),
            Self::Module(command, _) => with(&command.spec),
            Self::Bot(entry) => bot_commands::with_table(&entry.command, with),
        }
    }

    /// Whether it is called `name`, or answers to it by another name it has.
    fn answers_to(&self, name: &str, aliases: bool) -> bool {
        self.with_spec(|spec| {
            if aliases {
                spec.aliases.contains(&name)
            } else {
                spec.name == name
            }
        })
    }

    /// What a sentence calls it, typed as `typed`: a bot's by its name alone,
    /// since the bot's user ID may stand behind it (D92).
    fn called<'a>(&'a self, typed: &'a str) -> &'a str {
        match self {
            Self::Own(_) | Self::Sum(_) | Self::Module(..) => typed,
            Self::Bot(entry) => &entry.command.typed,
        }
    }
}

/// Whether the settings of account `acct` offer the silly commands. A value
/// that cannot be read is the default, off.
fn offers_silly(acct: &str, cx: &gpui::App) -> bool {
    let place = SettingsContext::Account {
        account: acct,
        place: Place::Account,
    };
    cx.try_global::<SettingsGlobal>()
        .and_then(|settings| settings.0.stack(&place).ok()?.get(SILLY_COMMANDS).ok())
        .and_then(|read| read.value.as_bool())
        .unwrap_or(false)
}

/// Splits `draft` as the core says. The offsets the core gives stand at the
/// first byte or at a separator, which are ASCII, so every slice is at a
/// character boundary. The mentions of an escaped message move with its
/// text.
pub(super) fn split(draft: &DraftText) -> Result<DraftText, Typed<'_>> {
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
        Draft::Command { name_end, rest } => Err(Typed {
            name: body.get(1..name_end).unwrap_or_default(),
            rest,
        }),
    }
}

/// The message `draft` is sent as, if it is one: itself, its escaped form,
/// or what a command in a message's place makes of it.
fn message_of(draft: &DraftText) -> Option<DraftText> {
    let typed = match split(draft) {
        Ok(message) => return Some(message),
        Err(typed) => typed,
    };
    let command = command_table::own(typed.name)?;
    let read = || command_line::read(&command.spec, draft, typed.rest).ok();
    match command.does {
        Does::Message(make) => Some(make(read()?)),
        Does::File => long_message::as_file(read()?, draft).ok(),
        Does::Rooms(_)
        | Does::People(_)
        | Does::Delete
        | Does::Whois
        | Does::ShareHistory
        | Does::OwnName
        | Does::OwnPicture => None,
    }
}

/// Whether `draft` is the one the message `sent` was made from: the same
/// text and mentions, its escaped form (`//x` sent as `/x`), or a command
/// that makes that message. Whether it went as a message or a file may be
/// the answer to a question (D670), so that is not compared. A composer is
/// cleared once its message is queued only if it still holds that draft.
pub(super) fn sent_from(draft: &DraftText, sent: &DraftText) -> bool {
    message_of(draft).is_some_and(|mut message| {
        message.goes = sent.goes.clone();
        message == *sent
    })
}

impl Workspace {
    /// Every command of Kyubi's, for a panel of (`account`, `room`): the
    /// composer's own, then the modules'. The silly ones are there only
    /// where the account's settings ask for them (D469).
    pub(super) fn commands_at(&self, account: usize, room: RoomKey, cx: &gpui::App) -> Vec<Known> {
        let resolutions = self.features.resolutions(account, Some(room));
        let active = |module: ModuleId| {
            resolutions
                .iter()
                .any(|(id, resolution)| *id == module && resolution.active)
        };
        let modules = cx
            .try_global::<ModulesGlobal>()
            .into_iter()
            .flat_map(|modules| modules.0.commands())
            .map(|(module, command)| Known::Module(*command, active(*module)));
        let silly = self
            .accounts
            .get(account)
            .is_some_and(|model| offers_silly(&model.acct.to_string(), cx));
        command_table::COMMANDS
            .iter()
            .filter(|command| silly || !command_table::silly(command))
            .map(Known::Own)
            .chain(sums::COMMANDS.iter().map(Known::Sum))
            .chain(modules)
            .collect()
    }

    /// The command that answers to `name`: by its name, or else by another
    /// one it has.
    pub(super) fn command_named(
        &self,
        name: &str,
        account: usize,
        room: RoomKey,
        cx: &gpui::App,
    ) -> Option<Known> {
        let own = self.own_named(name, account, room, cx);
        own.or_else(|| match self.bot_named(name, account, room, cx) {
            BotNamed::Found(entry) => Some(Known::Bot(entry)),
            BotNamed::Several | BotNamed::Own | BotNamed::Nobody => None,
        })
    }

    /// Kyubi's own command that answers to `name`, whether it can be used in
    /// the room or not.
    fn own_named(
        &self,
        name: &str,
        account: usize,
        room: RoomKey,
        cx: &gpui::App,
    ) -> Option<Known> {
        let all = self.commands_at(account, room, cx);
        let by = |aliases| all.iter().find(|known| known.answers_to(name, aliases));
        by(false).or_else(|| by(true)).cloned()
    }

    /// Whether `name`, in small letters, is Kyubi's own, which no bot's command
    /// takes (BO-10), also where the settings leave it out (D469).
    pub(super) fn is_own_name(
        &self,
        name: &str,
        account: usize,
        room: RoomKey,
        cx: &gpui::App,
    ) -> bool {
        let name = name.to_ascii_lowercase();
        command_table::own(&name).is_some() || self.own_named(&name, account, room, cx).is_some()
    }

    /// Every name that Kyubi's own commands answer to, also those that the
    /// settings leave out (D920).
    pub(super) fn own_names(
        &self,
        account: usize,
        room: RoomKey,
        cx: &gpui::App,
    ) -> HashSet<String> {
        let all = self.commands_at(account, room, cx).into_iter();
        let names = all.flat_map(|known| {
            known.with_spec(|spec| {
                let names = std::iter::once(&spec.name).chain(spec.aliases);
                names.map(|name| (*name).to_owned()).collect::<Vec<_>>()
            })
        });
        let left_out = command_table::names().into_iter().map(str::to_owned);
        names.chain(left_out).collect()
    }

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
        let typed = match split(body) {
            Ok(message) => {
                return match self.slipped(body, account, room, cx) {
                    Some(why) => self.refuse_command(why, cx),
                    None => Composed::Send(message),
                };
            }
            Err(typed) => typed,
        };
        let name = typed.name;
        if name.is_empty() {
            return self.refuse_command("Refused: a command needs a name", cx);
        }
        let Some(known) = self.command_named(name, account, room, cx) else {
            // A command that was pasted opened no menu, which asks.
            self.load_bots(account, room);
            let text = self.unknown(name, account, room, cx);
            return self.refuse_command(text, cx);
        };
        if matches!(known, Known::Module(_, false)) {
            return self.refuse_command(
                StatusLine::refused(format!("/{name} is not available in this room")),
                cx,
            );
        }
        if let Known::Bot(entry) = &known {
            let addressed = |room| self.has_address(account, room);
            let command = &entry.command;
            return match bot_commands::arguments(command, body, typed.rest, &addressed) {
                Ok(arguments) => Composed::ToBot(Box::new(Order {
                    command: command.clone(),
                    bot: entry.bot.clone(),
                    arguments,
                    draft: body.clone(),
                })),
                Err(problem) => {
                    let name = bot_commands::spoken(known.called(name));
                    self.refuse_command(format!("Refused: /{name}: {}", problem.text), cx)
                }
            };
        }
        let given = match known.with_spec(|spec| command_line::read(spec, body, typed.rest)) {
            Ok(given) => given,
            Err(problem) => {
                return self.refuse_command(format!("Refused: /{name}: {}", problem.text), cx);
            }
        };
        self.run_known(&known, name, account, room, given, body, window, cx)
    }

    /// Why `body`, a message by its first byte, is not sent: ` /ban @carol`
    /// is a command with a slip before it, and is told to no room (CL-15). So
    /// is what may be a bot's: a name that several have, and any plain one
    /// while the bots' commands are not known. It asks for them, as no menu
    /// did.
    pub(super) fn slipped(
        &self,
        body: &DraftText,
        account: usize,
        room: RoomKey,
        cx: &gpui::App,
    ) -> Option<String> {
        let name = behind_space(body.text.as_bytes())?;
        let typed = body.text.get(name.start..name.end)?;
        self.load_bots(account, room);
        let plain = typed.split('@').next().unwrap_or_default();
        let name = match self.command_named(typed, account, room, cx) {
            Some(known) => known.with_spec(|spec| spec.name.to_owned()),
            None if command_table::own(typed).is_some_and(command_table::silly) => {
                return Some(self.unknown(typed, account, room, cx));
            }
            None => match self.bot_named(typed, account, room, cx) {
                BotNamed::Several | BotNamed::Own => plain.to_owned(),
                BotNamed::Found(_) | BotNamed::Nobody => {
                    let listing = self.bots_listing(account, room);
                    let unread = match listing.filter(|_| command_line::plain_name(plain))? {
                        Listing::Whole => return None,
                        Listing::Awaited => "are still being read",
                        Listing::Failed => "could not be read",
                    };
                    return Some(format!(
                        "Refused: a space stands before /{plain}, which may be a command: those \
                         of this room's bots {unread}. Take it out to run a command, or start \
                         with // to send the text"
                    ));
                }
            },
        };
        Some(format!(
            "Refused: a space stands before /{}. Take it out to run the command, or start with \
             // to send the text",
            bot_commands::spoken(&name)
        ))
    }

    /// Runs a command that was read.
    #[expect(
        clippy::too_many_arguments,
        reason = "the panel's (account, room) and gpui's two"
    )]
    fn run_known(
        &mut self,
        known: &Known,
        name: &str,
        account: usize,
        room: RoomKey,
        given: Parsed,
        body: &DraftText,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Composed {
        match known {
            Known::Own(command) => match command.does {
                Does::Message(make) => {
                    let message = make(given);
                    if message.text.trim().is_empty() {
                        return self
                            .refuse_command(format!("Refused: /{name}: it has no message"), cx);
                    }
                    Composed::Send(message)
                }
                Does::File => match long_message::as_file(given, body) {
                    Err(why) => self.refuse_command(format!("Refused: /{name}: {why}"), cx),
                    Ok(message) if message.text.trim().is_empty() => {
                        self.paste_behind(account, body, window, cx);
                        Composed::Command(false)
                    }
                    Ok(message) => {
                        self.pasted_behind_sent();
                        Composed::Send(message)
                    }
                },
                Does::Rooms(what) => {
                    self.status = None;
                    cx.notify();
                    let went =
                        self.run_room_command(what, (account, room), given, body, window, cx);
                    Composed::Command(went)
                }
                // The draft goes once the list of people is made.
                Does::People(what) => {
                    self.run_people_command(what, name, account, room, &given, body, window, cx);
                    Composed::Command(false)
                }
                Does::Whois => {
                    self.whois(name, account, &given, body, window, cx);
                    Composed::Command(false)
                }
                // It goes once the question opens or the keys went.
                Does::ShareHistory => {
                    self.share_history_command(name, (account, room), &given, body, window, cx);
                    Composed::Command(false)
                }
                // These go once the room has the new one.
                Does::OwnName => {
                    self.own_name(name, (account, room), &given, body, window, cx);
                    Composed::Command(false)
                }
                Does::OwnPicture => {
                    self.own_picture(name, (account, room), &given, body, window, cx);
                    Composed::Command(false)
                }
                // It goes once messages were found.
                Does::Delete => {
                    self.run_delete_command(name, (account, room), &given, body, window, cx);
                    Composed::Command(false)
                }
            },
            // An answer takes the draft's place once there is one.
            Known::Sum(command) => {
                self.run_sum(command.kind, name, given.rest.text, body, window, cx)
            }
            Known::Module(command, _) => match (command.parse)(&given) {
                Ok(action) => {
                    self.status = None;
                    window.dispatch_action(action, cx);
                    cx.notify();
                    Composed::Command(!command.keeps_draft)
                }
                Err(why) => self.refuse_command(format!("Refused: /{name}: {why}"), cx),
            },
            // Sent, not run (`compose`).
            Known::Bot(_) => Composed::Command(false),
        }
    }

    /// Says why a command did nothing. Its draft stays.
    fn refuse_command(
        &mut self,
        why: impl Into<StatusLine>,
        cx: &mut Context<'_, Self>,
    ) -> Composed {
        self.status = Some(why.into());
        cx.notify();
        Composed::Command(false)
    }

    /// What is said of a name no command has.
    pub(super) fn unknown(
        &self,
        name: &str,
        account: usize,
        room: RoomKey,
        cx: &gpui::App,
    ) -> String {
        if command_table::own(name).is_some_and(command_table::silly) {
            return format!(
                "Refused: /{name} is off. Turn on \u{201c}Silly commands\u{201d} in the settings, \
                 or start with // to send the text"
            );
        }
        match self.bot_named(name, account, room, cx) {
            BotNamed::Several => {
                return "Refused: several bots here have a command of that name. Pick one from \
                        the menu, which writes the bot behind it"
                    .to_owned();
            }
            BotNamed::Own => {
                return format!(
                    "Refused: alone, /{name} is Kyubi's own /{}, which is written in small \
                     letters. For the bot's, pick it from the menu, which writes the bot behind it",
                    name.to_ascii_lowercase()
                );
            }
            BotNamed::Found(_) | BotNamed::Nobody => {}
        }
        match self.bots_listing(account, room) {
            Some(Listing::Awaited) => {
                return "Refused: Kyubi has no such command, and the commands of this room's bots \
                        are still being read. Try again in a moment"
                    .to_owned();
            }
            Some(Listing::Failed) => {
                return "Refused: Kyubi has no such command, and the commands of this room's bots \
                        could not be read. Try again in half a minute"
                    .to_owned();
            }
            Some(Listing::Whole) | None => {}
        }
        let all = self.commands_at(account, room, cx);
        let names = all
            .iter()
            .filter(|known| !matches!(known, Known::Module(_, false)))
            .flat_map(|known| {
                known.with_spec(|spec| {
                    let names = std::iter::once(&spec.name).chain(spec.aliases);
                    names.map(|name| (*name).to_owned()).collect::<Vec<_>>()
                })
            });
        // A handle with a bot's user ID in it is not repeated (D92).
        let entries = self.bot_entries(account, room);
        let bots = entries.iter().map(|entry| entry.handle.clone());
        let bots = bots.filter(|name| !name.contains('@') && bot_commands::spoken(name) == *name);
        let names: Vec<String> = names.chain(bots).collect();
        let names = names.iter().map(String::as_str);
        // A name of other characters may be somebody's, and this text is in
        // labels and snapshots (D92).
        let what = if command_line::plain_name(name) {
            format!("no command /{name}")
        } else {
            "no such command".to_owned()
        };
        let lower = name.to_lowercase();
        command_line::meant(&lower, names).map_or_else(
            || {
                format!(
                    "Refused: there is {what}. Start with // to send a message that begins with \
                     a slash"
                )
            },
            |near| format!("Refused: there is {what}. Did you mean /{near}?"),
        )
    }
}

#[cfg(test)]
mod tests {
    use kyubi_matrix::account::long_messages::{AsFile, Goes};
    use kyubi_matrix::account::mentions::{DraftMention, DraftText, MentionTo, ReadAs, SentAs};

    use super::{Typed, message_of, sent_from, split};
    use crate::workspace::command_table;

    /// A queued message clears the draft it came from, escaped, made by a
    /// command or neither, and no other.
    #[test]
    fn a_draft_is_matched_to_the_message_sent_from_it() {
        let from = |draft: &str, sent: &str| sent_from(&draft.into(), &sent.into());
        assert!(from("hello", "hello"));
        assert!(from("//hi", "/hi"));
        assert!(!from("//hi", "//hi"));
        assert!(!from("hello again", "hello"));
        assert!(!from("/ping", "/ping"));
        let waves = DraftText {
            sent_as: SentAs::Emote,
            ..DraftText::from("waves")
        };
        assert!(sent_from(&"/me waves".into(), &waves));
        assert!(!from("/me waves", "waves"));
        assert!(!sent_from(&"/leave".into(), &"".into()));
    }

    #[test]
    fn a_draft_is_split_as_the_core_says() {
        assert_eq!(split(&"hello".into()), Ok("hello".into()));
        assert_eq!(split(&"//not one".into()), Ok("/not one".into()));
        let command = |draft: &str, name: &str, behind: &str| {
            let draft = DraftText::from(draft);
            let rest = draft.text.len() - behind.len();
            assert_eq!(split(&draft), Err(Typed { name, rest }));
        };
        command("/poll Lunch? | yes", "poll", "Lunch? | yes");
        command("/me", "me", "");
        command("/", "", "");
        command("/échec ü", "échec", "ü");
        // A mention moves with the text of an escaped message.
        assert_eq!(
            split(&with_room("//me @room", 5)),
            Ok(with_room("/me @room", 4))
        );
    }

    /// `text`, whose `@room` stands at `start`.
    fn with_room(text: &str, start: usize) -> DraftText {
        DraftText {
            mentions: vec![DraftMention {
                range: start..start + 5,
                to: MentionTo::Everyone,
            }],
            ..DraftText::from(text)
        }
    }

    /// Each command in a message's place, over its message and the mentions
    /// in it.
    #[test]
    fn a_command_makes_the_message() {
        let made = |draft: &str| message_of(&draft.into()).expect("a message");
        let emote = message_of(&with_room("/me thanks @room", 11)).expect("a message");
        assert_eq!(
            emote,
            DraftText {
                sent_as: SentAs::Emote,
                ..with_room("thanks @room", 7)
            }
        );
        assert_eq!(made("/notice done").sent_as, SentAs::Notice);
        assert_eq!(made("/plain **a**").read_as, ReadAs::Typed);
        assert_eq!(made("/markdown **a**").read_as, ReadAs::Markdown);
        let hidden = made("/spoiler -r \"the end\" they win");
        assert_eq!(hidden.text, "they win");
        let reason = "the end".to_owned();
        assert_eq!(hidden.read_as, ReadAs::Hidden { reason });
        // The text of a message is never searched for flags.
        assert_eq!(made("/me -r --yes 'x").text, "-r --yes 'x");
        let shrug = made("/shrug who *knows* ");
        assert_eq!(shrug.text, "who *knows* ¯\\_(ツ)_/¯");
        assert_eq!(shrug.mentions.len(), 1);
        assert_eq!(made("/shrug").text, "¯\\_(ツ)_/¯");
        assert_eq!(message_of(&"/me".into()), None);
        assert_eq!(message_of(&"/leave".into()), None);
    }

    /// `/paste` sends what stands behind it as a file, whole: the first
    /// line of a text on lines of its own keeps its indentation.
    #[test]
    fn a_paste_goes_as_a_file() {
        let file = |extension: Option<&str>, caption: Option<&str>| {
            Goes::File(Box::new(AsFile {
                extension: extension.map(str::to_owned),
                caption: caption.map(str::to_owned),
            }))
        };
        let made = |draft: &str| {
            let made = message_of(&draft.into()).expect("a message");
            (made.text, made.goes)
        };
        assert_eq!(made("/paste a b"), ("a b".to_owned(), file(None, None)));
        assert_eq!(
            made("/paste --as .TXT -c \"The log\"\n    one\n  two\n"),
            (
                "    one\n  two\n".to_owned(),
                file(Some("txt"), Some("The log"))
            )
        );
        assert_eq!(
            made("/paste -a rs --\n\n\t--flag"),
            ("\t--flag".to_owned(), file(Some("rs"), None))
        );
        assert_eq!(made("/paste   a").0, "a");
        assert_eq!(made("/paste -c '' a").1, file(None, Some("")));
        assert_eq!(made("/paste").0, "");
        for refused in [
            "/paste --as a/b x",
            "/paste --as= x",
            "/paste --as abcdefghi x",
        ] {
            assert_eq!(message_of(&refused.into()), None, "{refused}");
        }
        // A mention moves with the text before it.
        let mentioned = message_of(&with_room("/paste\n  @room", 9)).expect("a message");
        assert_eq!(mentioned.mentions, with_room("  @room", 2).mentions);
    }

    /// How a message went is no part of what a draft is matched by: a
    /// question may have changed it (D670).
    #[test]
    fn an_answered_question_clears_its_draft() {
        let file = DraftText {
            goes: Goes::File(Box::default()),
            ..DraftText::from("hello")
        };
        assert!(sent_from(&"hello".into(), &file));
        assert!(sent_from(&"/paste hello".into(), &file));
        assert!(!sent_from(&"hello again".into(), &file));
    }

    /// The core's rules hold for a table like this (CL-8), and no two
    /// commands share a name.
    #[test]
    fn every_table_is_well_formed() {
        let own = command_table::COMMANDS.iter().map(|command| &command.spec);
        let sums = crate::workspace::sums::COMMANDS
            .iter()
            .map(|command| &command.spec);
        for spec in own.chain(sums) {
            assert!(
                kyubi_feature_api::command_line::well_formed(spec),
                "{}",
                spec.name
            );
        }
        let mut names = command_table::names();
        let all = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all);
    }
}
