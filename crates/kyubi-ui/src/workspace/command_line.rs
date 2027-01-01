// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A slash command while it is typed
//! ([D462](../../../../docs/architecture.md#decision-records)): what the
//! completion menu offers at the caret, the line that says how the command
//! is written or what is wrong with it, and the two actions that begin and
//! run one.
//!
//! What stands at the caret is the core's answer (`place_at`, CL-13), read
//! by the command's own table.

use gpui::{
    AnyElement, App, Context, FontWeight, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div,
};
use kyubi_core::command::{Arguments, Follows, Place};
use kyubi_core::layout::PanelId;
use kyubi_feature_api::command_line::{self, Piece};
use kyubi_feature_api::composer::{CommandSpec, FlagTakes, ValueKind};
use kyubi_matrix::account::bots::Listing;
use kyubi_matrix::account::mentions::DraftText;
use kyubi_matrix::account::rows::RoomKey;

use super::bot_commands::{self, BotName};
use super::messages_at::MessagesAt;
use super::navigator_view::id_text;
use super::send_as::PendingSend;
use super::slash::{self, Composed, Known, Typed};
use super::{PanelKind, Workspace};
use crate::accounts::{Reader, Text};
use crate::theme::{fonts, scaled, spaced};

/// What the menu completes in a command, besides what it does in any
/// message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Offers {
    /// A flag not given yet.
    Flags,
    /// One of the words the flag at this place of the table takes.
    Values(usize),
    /// One of the words that a bot's required parameters from `first` up to
    /// `last` take (D920).
    Choices {
        /// The first of them.
        first: usize,
        /// The last.
        last: usize,
    },
    /// A person, for an argument or a flag's value.
    People,
    /// A room, for an argument or a flag's value.
    Rooms,
}

/// A stretch of a command that the menu completes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Spot {
    pub(super) offers: Offers,
    /// Where the replaced bytes start.
    pub(super) start: usize,
    /// Where what is looked for starts.
    pub(super) query: usize,
}

/// The view model of the command a composer holds: no word of the user's
/// but a flag's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandSnap {
    /// How the command is written.
    pub usage: String,
    /// The piece of the usage line the caret stands in, if any.
    pub here: Option<String>,
    /// What a bot says that piece is for, if it is one of its command's.
    pub about: Option<String>,
    /// What is wrong with it so far, if anything.
    pub problem: Option<String>,
    /// The bot it is for, if it is a bot's, whose words these are then.
    pub bot: Option<String>,
}

/// The line over a composer that holds a command.
pub(super) struct Hint {
    /// How the command is written, and whether the caret stands in the piece.
    /// Empty where there is no such command.
    pieces: Vec<(String, bool)>,
    /// What the piece at the caret is for, or what else there is to say.
    about: Option<Text>,
    problem: Option<String>,
    /// The bot it is for, if it is a bot's.
    bot: Option<BotName>,
}

/// Whether the caret is in a command's own words (`Ok`, with what the menu
/// offers there, if anything) or in its message or reason, where the menu
/// does what it does in any message (`Err`). With `wanted` the user asked for
/// it, and an empty place offers what may stand there.
pub(super) fn spot(
    spec: &CommandSpec<'_>,
    draft: &DraftText,
    from: usize,
    caret: usize,
    wanted: bool,
) -> Result<Option<Spot>, ()> {
    let spot = command_line::spot(spec, draft, from, caret);
    let at = |offers, start, query| {
        Some(Spot {
            offers,
            start,
            query,
        })
    };
    let typed = |start: usize| draft.text.get(start..caret).unwrap_or_default();
    let named = |kind: ValueKind<'_>, start: usize| {
        let (offers, sign) = match kind {
            ValueKind::Person => (Offers::People, '@'),
            ValueKind::Room => (Offers::Rooms, '#'),
            ValueKind::Text | ValueKind::OneOf(_) | ValueKind::Suggested(_) => return None,
        };
        let signed = typed(start).starts_with(sign);
        (wanted || signed)
            .then(|| at(offers, start, start + usize::from(signed)))
            .flatten()
    };
    let argument = match spec.arguments {
        Arguments::People { .. } => Some(ValueKind::Person),
        Arguments::Rooms { .. } => Some(ValueKind::Room),
        Arguments::None => None,
    };
    Ok(match spot.place {
        Place::Rest { .. } => return Err(()),
        Place::Flag { start } => {
            let word = typed(start);
            let dashes = word.len() - word.trim_start_matches('-').len();
            at(Offers::Flags, start, start + dashes).filter(|_| !spot.open.is_empty())
        }
        Place::Value { flag, start } => match spec.flags.get(flag).map(|flag| flag.takes) {
            Some(FlagTakes::One(kind, _) | FlagTakes::Many(kind, _)) => match kind {
                ValueKind::OneOf(_) | ValueKind::Suggested(_) => (wanted || start < caret)
                    .then(|| at(Offers::Values(flag), start, start))
                    .flatten(),
                kind => named(kind, start),
            },
            _ => None,
        },
        Place::Argument { start } => argument.and_then(|kind| named(kind, start)),
        Place::Between { argument: open } if wanted => match argument.filter(|_| open) {
            Some(kind) => named(kind, caret),
            None => at(Offers::Flags, caret, caret).filter(|_| !spot.open.is_empty()),
        },
        Place::Between { .. } | Place::Nothing => None,
    })
}

/// The flags on offer at `caret`, by their places in the table.
pub(super) fn open_flags(
    spec: &CommandSpec<'_>,
    draft: &DraftText,
    from: usize,
    caret: usize,
) -> Vec<usize> {
    command_line::spot(spec, draft, from, caret).open
}

impl Workspace {
    /// The command that the draft of `at` holds, with where what stands
    /// behind its name starts.
    pub(super) fn command_in(
        &self,
        at: MessagesAt,
        draft: &DraftText,
        cx: &App,
    ) -> Option<(Known, usize)> {
        if self.is_editing(at.panel.raw()) {
            return None;
        }
        let Typed { name, rest } = slash::split(draft).err()?;
        let known = self.command_named(name, at.account, at.room, cx)?;
        Some((known, rest))
    }

    /// What the line over `at`'s composer says, while it holds a command. It
    /// would cover the answers of a question the panel asks, so not then.
    pub(super) fn command_hint(&self, at: MessagesAt, cx: &App) -> Option<Hint> {
        if self.question_waits(at.panel.raw()) {
            return None;
        }
        let composer = self.composer_at(at)?;
        let state = composer.read(cx);
        // Most drafts are no command.
        if !state.value().starts_with('/') || self.is_editing(at.panel.raw()) {
            return None;
        }
        let caret = state.cursor();
        let draft = self.draft_in(&composer, at.account, cx);
        let Typed { name, rest } = slash::split(&draft).err()?;
        let Some(known) = self.command_named(name, at.account, at.room, cx) else {
            // Not while the name may still become one.
            let problem = (rest > name.len() + 1 && !name.is_empty())
                .then(|| self.unknown(name, at.account, at.room, cx))
                .map(|text| text.trim_start_matches("Refused: ").to_owned());
            // What the menu lacks.
            let failed = self.bots_listing(at.account, at.room) == Some(Listing::Failed);
            let about = (failed && problem.is_none())
                .then(|| "The commands of this room's bots could not be read".to_owned());
            if problem.is_none() && about.is_none() {
                return None;
            }
            return Some(Hint {
                pieces: Vec::new(),
                about: about.map(Text::from),
                problem,
                bot: None,
            });
        };
        if let Known::Bot(entry) = &known {
            let addressed = |room| self.has_address(at.account, room);
            let hint = bot_commands::hint(&entry.command, &draft, rest, caret, &addressed);
            return Some(Hint {
                pieces: hint.pieces,
                about: hint.about,
                problem: hint.problem,
                bot: Some(entry.bot.clone()),
            });
        }
        let active = !matches!(known, Known::Module(_, false));
        let mut hint = known.with_spec(|spec| Self::own_hint(spec, active, &draft, rest, caret));
        if hint.problem.is_none() {
            let sum = draft.text.get(rest..);
            let problem = sum.and_then(|text| self.sum_problem(&known, text));
            hint.problem = problem.map(str::to_owned);
        }
        Some(hint)
    }

    /// Whether a room has an address by which a command can name it.
    pub(super) fn has_address(&self, account: usize, room: RoomKey) -> bool {
        let model = self.accounts.get(account);
        let entry = model.and_then(|model| Self::timeline_entry(model, room));
        entry.is_some_and(|entry| entry.address.starts_with('#'))
    }

    /// The line for a command of Kyubi's that `draft` holds from `rest` on.
    fn own_hint(
        spec: &CommandSpec<'_>,
        active: bool,
        draft: &DraftText,
        rest: usize,
        caret: usize,
    ) -> Hint {
        let here = match command_line::spot(spec, draft, rest, caret).place {
            Place::Value { flag, .. } => Some(Piece::Flag(flag)),
            Place::Argument { .. } | Place::Between { argument: true } => Some(Piece::Arguments),
            Place::Rest { .. } => Some(Piece::Rest),
            // Where no more may be named, the message comes next.
            Place::Between { argument: false } if spec.follows != Follows::Nothing => {
                Some(Piece::Rest)
            }
            Place::Nothing | Place::Flag { .. } | Place::Between { argument: false } => None,
        };
        let problem = if active {
            command_line::read(spec, draft, rest)
                .err()
                // A word that is still being typed is not wrong yet.
                .filter(|problem| !problem.unfinished && problem.at.end != caret)
                .map(|problem| problem.text)
        } else {
            Some("it is not available in this room".to_owned())
        };
        Hint {
            pieces: command_line::usage(spec)
                .into_iter()
                .map(|(piece, text)| (text, Some(piece) == here))
                .collect(),
            about: None,
            problem,
            bot: None,
        }
    }

    /// The hint's view model, for the snapshot of `panel`.
    pub(super) fn command_snap(&self, panel: PanelId, cx: &App) -> Option<CommandSnap> {
        let hint = self.command_hint(self.messages_at(panel)?, cx)?;
        let here = hint.pieces.iter().find(|(_, here)| *here);
        Some(CommandSnap {
            here: here.map(|(text, _)| text.clone()),
            usage: hint.usage(),
            about: hint.about.map(|about| about.label),
            problem: hint.problem,
            bot: hint.bot.map(|bot| bot.said(Reader::Tree)),
        })
    }

    /// The line itself, with `base` the panel's accessibility ID.
    pub(super) fn render_command_hint(&self, hint: Hint, p: u64, base: &str) -> AnyElement {
        let t = &self.tokens;
        let usage = hint.usage();
        let pieces = hint.pieces.into_iter().map(|(text, here)| {
            div()
                .flex_none()
                .text_color(if here { t.text } else { t.text_muted })
                .font_weight(if here {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                })
                .child(crate::emoji::text(text))
        });
        div()
            .debug_selector(|| format!("command-hint-{p}"))
            .flex()
            .flex_col()
            .gap(scaled(2.))
            .px(scaled(8.))
            .py(spaced(5.))
            .text_size(scaled(12.))
            .children(hint.bot.map(|bot| {
                let label = format!("For {}", bot.said(Reader::Tree));
                div()
                    .id(SharedString::from(format!("command-bot-{p}")))
                    .role(Role::Label)
                    .aria_label(label.clone())
                    .aria_value(label)
                    .accessibility_id(format!("{base}.bot"))
                    .min_w_0()
                    .truncate()
                    .text_color(t.text_muted)
                    .child(id_text(
                        format!("For {}", bot.said(Reader::Eye)),
                        bot.drawn_id().as_slice(),
                    ))
            }))
            .children((!usage.is_empty()).then(|| {
                div()
                    .id(SharedString::from(format!("command-usage-{p}")))
                    .role(Role::Label)
                    // The platforms name a `Label` by its value alone.
                    .aria_label(usage.clone())
                    .aria_value(usage)
                    .accessibility_id(format!("{base}.usage"))
                    .font_family(fonts::code())
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_x(scaled(7.))
                    .children(pieces)
            }))
            .children(hint.about.map(|about| {
                div()
                    .id(SharedString::from(format!("command-about-{p}")))
                    .role(Role::Label)
                    .aria_label(about.label.clone())
                    .aria_value(about.label)
                    .accessibility_id(format!("{base}.about"))
                    .text_color(t.text_muted)
                    .child(crate::emoji::text(about.drawn))
            }))
            .children(hint.problem.map(|problem| {
                div()
                    .id(SharedString::from(format!("command-problem-{p}")))
                    .role(Role::Status)
                    .aria_label(problem.clone())
                    .accessibility_id(format!("{base}.problem"))
                    .text_color(t.danger)
                    .child(crate::emoji::text(sentence(&problem)))
            }))
            .into_any_element()
    }

    /// `composer::StartCommand`: puts a `/` in the focused panel's empty
    /// composer and goes there, which opens the menu.
    pub(super) fn start_command(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if self.refuse_read_only(panel, cx) {
            return;
        }
        let Some((at, composer)) = self
            .messages_at(panel)
            .and_then(|at| Some((at, self.composer_at(at)?)))
        else {
            return self.refuse("Refused: go to a room first", cx);
        };
        if self.is_editing(panel.raw()) || !composer.read(cx).value().is_empty() {
            return self.refuse(
                "Refused: a command stands alone, and the composer holds a draft",
                cx,
            );
        }
        self.focus_composer_at(at, window, cx);
        self.vim_writes(at.panel, window, cx);
        composer.update(cx, |state, cx| state.replace("/".to_owned(), window, cx));
        self.data_revision += 1;
        cx.notify();
    }

    /// `composer::RunCommand`: runs `line` in the focused panel as if it were
    /// typed there. The draft stays.
    pub(super) fn run_line(&mut self, line: &str, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let Some(at) = self.messages_at(panel) else {
            return self.refuse("Refused: go to a room first", cx);
        };
        let draft = DraftText::from(line);
        if slash::split(&draft).is_ok() {
            return self.refuse("Refused: a command starts with a slash", cx);
        }
        // No menu opened, which asks.
        self.load_bots(at.account, at.room);
        let composed = self.compose(at.account, at.room, &draft, window, cx);
        if matches!(composed, Composed::Command(_)) {
            return;
        }
        if self.refuse_read_only(panel, cx) {
            return;
        }
        if let Some(why) = self.asks_elsewhere(at) {
            return self.refuse(why, cx);
        }
        if self.sending_at(at) {
            return self.refuse("Refused: a message of this room is still being sent", cx);
        }
        let body = match composed {
            Composed::Send(body) => body,
            Composed::ToBot(order) => return self.send_order(at, *order, window, cx),
            Composed::Command(_) => return,
        };
        match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => {
                let pending = PendingSend::Text { body, reply: None };
                self.dispatch_send(panel.raw(), account, room, pending, false, window, cx);
            }
            _ => self.dispatch_thread_send(panel, body, false, window, cx),
        }
    }
}

/// `text` with a capital, where it starts with a word.
pub(super) fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(|c| c.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

impl Hint {
    fn usage(&self) -> String {
        let pieces: Vec<&str> = self.pieces.iter().map(|(text, _)| text.as_str()).collect();
        pieces.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::command_table;

    /// What the menu offers in `text`, whose caret stands at the `|`: the
    /// kind, and what is looked for. `None` is nothing, and an error is an
    /// ordinary message.
    fn offered(text: &str, wanted: bool) -> Result<Option<(Offers, String)>, ()> {
        let caret = text.find('|').expect("a caret");
        let draft = DraftText::from(text.replacen('|', "", 1));
        let typed = slash::split(&draft).expect_err("a command");
        let command = command_table::own(typed.name).expect("one of the composer's");
        let found = spot(&command.spec, &draft, typed.rest, caret, wanted)?;
        let query = |spot: Spot| draft.text.get(spot.query..caret).unwrap_or_default();
        Ok(found.map(|spot| (spot.offers, query(spot).to_owned())))
    }

    #[test]
    fn the_menu_offers_what_may_stand_at_the_caret() {
        let found = |offers, query: &str| Ok(Some((offers, query.to_owned())));
        assert_eq!(offered("/join -|", false), found(Offers::Flags, ""));
        assert_eq!(offered("/join --dr|", false), found(Offers::Flags, "dr"));
        assert_eq!(offered("/join #la|", false), found(Offers::Rooms, "la"));
        // An empty place offers nothing until it is asked for.
        assert_eq!(offered("/join |", false), Ok(None));
        assert_eq!(offered("/join |", true), found(Offers::Rooms, ""));
        assert_eq!(offered("/msg |", true), found(Offers::People, ""));
        // In a message the menu is that of any message.
        assert_eq!(offered("/me @ca|", false), Err(()));
        assert_eq!(offered("/spoiler -r x the @ca|", false), Err(()));
        assert_eq!(offered("/spoiler -r |", true), Ok(None));
    }
}
