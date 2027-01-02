// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The composers' completion menu
//! ([D410](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#the-composer)):
//! people, rooms, emoji and slash commands, offered as the user types.
//!
//! What the menu completes, and which bytes of the draft an entry replaces,
//! is the core's `completion_at` (CM-1 to CM-5), asked in every frame about
//! the focused composer; so is which entry a step selects (`menu_move`,
//! CM-6), where the word an entry replaces ends (`word_end`, CM-14, D413)
//! and whether a space follows an entry (`space_after`, CM-7). What
//! `enter` and `escape` do while the menu is open is `enter_step`'s and
//! `escape_step`'s. The entries for a query are in the order of the core's
//! `keys::rank_named` (D551), and the emoji in that of its `emoji_search`
//! (D517). This file gathers what there is to offer, shows it, and puts an
//! entry in the draft.
//!
//! A person or a room goes in as one inline token (`draft_text.rs`). The
//! people are the room's members as the panel's account has them: from its
//! store, and from its homeserver where the store does not hold them all.

use std::collections::HashMap;

use emojis::Emoji;
use gpui::{
    AnyElement, App, Context, Div, Entity, Focusable as _, FontWeight, Hsla,
    InteractiveElement as _, IntoElement as _, MouseButton, ParentElement as _, Role, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, deferred, div,
    prelude::FluentBuilder as _,
};
use gpui_base::input::{Textarea, TextareaState, Undo};
use kyubi_core::completion::{
    Completes, MenuStep, completion_at, menu_move, space_after, word_end,
};
use kyubi_core::composer::{CompletionMenu, Mention};
use kyubi_feature_api::command_line::usage_line;
use kyubi_feature_api::composer::{CommandSpec, FlagTakes, ValueKind};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::image_packs::PackImage;
use kyubi_matrix::account::members::{Candidate, MembersCommand, Mentionable};
use kyubi_matrix::account::mentions::{self, DraftText, MentionTo};
use kyubi_matrix::account::rows::{RoomKey, TimelineRow, UserKey};
use kyubi_matrix::account::spaces::JoinedRoom;
use tokio::sync::oneshot;

use super::Workspace;
use super::bot_commands::{self, BotEntry, BotName, spoken, typed_word};
use super::command_line::{self, Offers};
use super::command_table::{Does, IN};
use super::custom_emoji::{pack_name, placed, written};
use super::draft_text;
use super::emoji_search::{self, Found, Search};
use super::identity::Element;
use super::messages_at::MessagesAt;
use super::navigator_view::id_text;
use super::people::{UNNAMED_PERSON, plain_name};
use super::people_commands::PeopleCommand;
use super::previews::Shown;
use super::rich_rows::PILL_WASH;
use super::slash::{self, Known};
use super::sums::{Answer, SumKind};
use crate::a11y::{Pressable as _, click_handler};
use crate::accounts::{Reader, composer};
use crate::live_region;
use crate::palette::fold;
use crate::snapshot::CompletionSnap;
use crate::theme::{
    OUTLINE, RADIUS_CONTROL, RADIUS_OVERLAY, fonts, row_height, scaled, shape::Depth as _,
};

/// How many entries the menu shows at once, and how many people, rooms or
/// emoji it has. Commands and flags are few, and it has them all.
const SHOWN: u8 = 8;

/// The place of the selected entry while none is, since the best match is too
/// far from what was typed for `enter` to take it (D517). No menu holds it, so
/// `enter` sends (SL-12) and a step goes to the first or the last (CM-6).
const UNSELECTED: usize = usize::MAX;

/// The place `tab` takes: the selected one, or the first while none is.
const fn or_first(selected: usize) -> usize {
    if selected == UNSELECTED { 0 } else { selected }
}

/// The height of an entry, in pixels before scaling.
fn entry_height() -> f32 {
    row_height(28., 20.)
}

/// The side of a custom emoji's picture in a draft, in pixels before
/// scaling.
const DRAFT_PICTURE: f32 = 20.;

/// An entry of the menu.
#[derive(Clone)]
enum Choice {
    Person(Candidate),
    /// `@room`.
    Everyone,
    Room {
        room: RoomKey,
        name: String,
        face: Option<Face>,
    },
    Emoji(&'static Emoji),
    /// A custom emoji, and the pack it is from (D512).
    Picture {
        image: PackImage,
        pack: SharedString,
    },
    Command(CommandChoice),
    Flag(FlagChoice),
    /// One of the words a flag or a parameter takes, and what it does.
    Value(String, String),
    /// What a sum comes to (D464).
    Answer(Answer),
}

/// A slash command in the menu.
#[derive(Clone)]
struct CommandChoice {
    /// What is typed behind the slash.
    handle: String,
    /// The handle and what stands behind it, but for the flags.
    usage: String,
    summary: String,
    /// Its name without the bot's, and what the bot is called, for a command of
    /// a bot.
    bot: Option<BotOf>,
}

/// Whose command an entry is.
#[derive(Clone)]
struct BotOf {
    key: UserKey,
    name: String,
    called: BotName,
}

/// A flag in the menu.
#[derive(Clone)]
struct FlagChoice {
    long: String,
    short: Option<char>,
    help: String,
}

impl CommandChoice {
    /// The entry of one of Kyubi's own.
    fn own(known: &Known) -> Self {
        known.with_spec(|spec| Self {
            handle: spec.name.to_owned(),
            usage: usage_line(&CommandSpec {
                flags: &[],
                ..*spec
            }),
            summary: spec.summary.to_owned(),
            bot: None,
        })
    }

    /// The entry of a bot's.
    fn of_bot(entry: &BotEntry) -> Self {
        let BotEntry {
            command,
            handle,
            bot,
        } = entry;
        let required = bot_commands::required_usage(command);
        Self {
            usage: format!("/{handle} {required}").trim_end().to_owned(),
            handle: handle.clone(),
            summary: command
                .description
                .as_deref()
                .unwrap_or_default()
                .to_owned(),
            bot: Some(BotOf {
                key: command.bot,
                name: command.typed.to_string(),
                called: bot.clone(),
            }),
        }
    }

    fn label(&self) -> String {
        let name = self.bot.as_ref().map_or(&self.handle, |bot| &bot.name);
        let Some(bot) = &self.bot else {
            return with_help(&format!("/{name}"), &self.summary);
        };
        let what = with_help(&format!("/{name}"), &self.summary);
        format!("{}, from {}", spoken(&what), bot.called.said(Reader::Tree))
    }
}

/// `name` with what it does behind it, where that is said.
fn with_help(name: &str, help: &str) -> String {
    if help.is_empty() {
        name.to_owned()
    } else {
        format!("{name}, {help}")
    }
}

/// What the menu completes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// What it completes in any message.
    Message(Completes),
    /// What it completes in a slash command's own words (D462).
    Command(Offers),
    /// What it puts in the place of a whole `/calculate` or `/convert`.
    Sum(SumKind),
}

impl Kind {
    /// Whether it lists people.
    fn people(self) -> bool {
        matches!(
            self,
            Self::Message(Completes::People) | Self::Command(Offers::People)
        )
    }

    /// Whether it lists rooms.
    fn rooms(self) -> bool {
        matches!(
            self,
            Self::Message(Completes::Rooms) | Self::Command(Offers::Rooms)
        )
    }
}

/// The word the menu completes: the core's `Trigger`, or a stretch of a
/// slash command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Word {
    kind: Kind,
    /// Where the replaced bytes start.
    start: usize,
    /// Where what is looked for starts.
    query: usize,
}

/// What an entry puts in the draft.
enum Put {
    Mention(MentionTo, String),
    Text(String),
}

/// A person's name for the menu and a mention: their display name on one
/// line, or none where they set none.
pub(super) fn person_name(person: &Candidate) -> Option<String> {
    let name = plain_name(person.display_name.as_deref()?);
    (!name.is_empty()).then_some(name)
}

/// The text that mentions a person: their name behind an `@`, or their user
/// ID, which starts with one.
fn person_text(name: Option<String>, user_id: &str) -> String {
    name.map_or_else(|| user_id.to_owned(), |name| format!("@{name}"))
}

/// A user ID without its server, by which a person is found too.
pub(super) fn local_part(user_id: &str) -> &str {
    let id = user_id.strip_prefix('@').unwrap_or(user_id);
    id.split_once(':').map_or(id, |(local, _)| local)
}

impl Choice {
    fn put(&self) -> Put {
        match self {
            Self::Person(person) => Put::Mention(
                MentionTo::User(person.user),
                person_text(person_name(person), &person.user_id),
            ),
            Self::Everyone => Put::Mention(MentionTo::Everyone, mentions::ROOM.to_owned()),
            Self::Room { room, name, .. } => {
                Put::Mention(MentionTo::Room(*room), format!("#{name}"))
            }
            Self::Emoji(emoji) => Put::Text(emoji.as_str().to_owned()),
            Self::Picture { image, .. } => {
                Put::Mention(MentionTo::Emoji(image.uri.to_string()), written(image))
            }
            Self::Command(command) => Put::Text(format!("/{}", command.handle)),
            Self::Flag(flag) => Put::Text(format!("--{}", flag.long)),
            Self::Value(word, _) => Put::Text(typed_word(word)),
            Self::Answer(answer) => Put::Text(answer.text.clone()),
        }
    }

    /// What a label and a snapshot call the entry: no user ID (D92).
    fn label(&self) -> String {
        match self {
            Self::Person(person) => {
                person_name(person).unwrap_or_else(|| UNNAMED_PERSON.to_owned())
            }
            Self::Everyone => format!("{}, notifies everybody here", mentions::ROOM),
            Self::Room { name, .. } => name.clone(),
            Self::Emoji(emoji) => {
                format!("{}, {}", emoji.as_str(), crate::emoji_table::code(emoji))
            }
            Self::Picture { image, pack } => format!("{}, {pack}", written(image)),
            Self::Command(command) => command.label(),
            Self::Flag(flag) => with_help(&format!("--{}", flag.long), &spoken(&flag.help)),
            Self::Value(word, help) => with_help(&spoken(word), &spoken(help)),
            Self::Answer(answer) => with_help(&answer.text, answer.note),
        }
    }
}

/// What a command's menu offers people and rooms from.
struct Scope {
    /// Whose people.
    room: RoomKey,
    /// Those who are banned there, in place of those who are in it.
    banned: bool,
    /// Whether spaces may be named too.
    spaces: bool,
}

/// The open menu.
struct Menu {
    panel: u64,
    trigger: Word,
    /// The caret, where the replaced bytes end.
    caret: usize,
    /// What was typed of the entry.
    query: String,
    entries: Vec<Choice>,
    /// The selected entry's place, or [`UNSELECTED`].
    selected: usize,
    /// Whether the entries are the answers to a sum that has changed since,
    /// and stand only until the new ones come. None of them is taken.
    stale: bool,
}

/// The members a composer may mention, as far as they are known.
#[derive(Default)]
struct People {
    known: Mentionable,
    asked: bool,
}

/// The rooms an account has joined.
#[derive(Default)]
struct Rooms {
    known: Vec<JoinedRoom>,
    asked: bool,
}

/// The completion menu and what it offers.
#[derive(Default)]
pub(super) struct CompletionUi {
    menu: Option<Menu>,
    /// The menu's list, which scrolls where there are more than [`SHOWN`].
    scroll: ScrollHandle,
    /// The panel and the word that `composer::Complete` asked for.
    wanted: Option<(u64, usize)>,
    /// The panel, the kind and the start of what `escape` closed the menu
    /// of, until no menu would open there.
    closed: Option<(u64, Kind, usize)>,
    /// What the menu would complete, for telling when it opens anew.
    last: Option<(u64, Kind, usize)>,
    /// By the account's index and the room.
    people: HashMap<(usize, RoomKey), People>,
    /// By the account's index.
    rooms: HashMap<usize, Rooms>,
    /// Counts the answers, each of which may change the entries.
    answers: u64,
    /// The answers the menu was last made with.
    made_with: u64,
    /// The word nothing was found for, and the caret and the query then.
    nothing: Option<(MessagesAt, Word, usize, String)>,
}

impl CompletionUi {
    /// Forgets a removed account's people and rooms.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.menu = None;
        self.people.retain(|(a, _), _| *a != account);
        self.rooms.remove(&account);
    }

    /// The user ID of `user`, if a menu has listed the people of a room with
    /// them.
    pub(super) fn user_id(&self, account: usize, user: UserKey) -> Option<String> {
        let rooms = self.people.iter().filter(|((of, _), _)| *of == account);
        let mut people = rooms.flat_map(|(_, people)| &people.known.people);
        let person = people.find(|person| person.user == user)?;
        Some(person.user_id.clone())
    }

    /// A sum's answers came.
    pub(super) const fn sum_worked_out(&mut self) {
        self.answers += 1;
    }

    /// The commands of a room's bots came, which a menu may offer.
    pub(super) const fn answered(&mut self) {
        self.answers += 1;
    }

    /// A room's image packs came, whose emoji a menu may offer.
    pub(super) const fn packs_loaded(&mut self) {
        self.answers += 1;
    }

    /// Closes the menu of a panel whose number another workspace may use.
    pub(super) fn forget_panels(&mut self) {
        self.menu = None;
        self.wanted = None;
        self.closed = None;
        self.last = None;
    }

    /// The menu open in panel `panel`, as `enter_step` and `escape_step`
    /// take it.
    pub(super) fn open_in(&self, panel: u64) -> Option<CompletionMenu> {
        let menu = self.menu.as_ref();
        let menu = menu.filter(|menu| menu.panel == panel && !menu.stale)?;
        Some(CompletionMenu {
            entries: menu.entries.len(),
            selected: Some(menu.selected),
        })
    }

    /// The panels this keeps state for, by what it keeps, for the workspace
    /// walk's check that each names a live panel.
    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![(
            "CompletionUi.menu",
            self.menu.iter().map(|menu| menu.panel).collect(),
        )]
    }
}

/// Whose commands stand below a line of the menu.
enum Heading {
    Kyubi,
    Bot(BotName),
}

/// The heading above each entry that needs one: the first of Kyubi's commands
/// and of each bot's, where there are commands of bots.
fn headings(entries: &[Choice]) -> Vec<Option<Heading>> {
    let handle = |choice: &Choice| match choice {
        Choice::Command(command) => Some(command.bot.as_ref().map(|bot| bot.key)),
        _ => None,
    };
    let owners: Vec<_> = entries.iter().map(handle).collect();
    let any = owners.iter().any(|owner| matches!(owner, Some(Some(_))));
    let mut last = None;
    entries
        .iter()
        .zip(owners)
        .map(|(entry, owner)| {
            if !any || last == Some(owner) {
                return None;
            }
            last = Some(owner);
            match entry {
                Choice::Command(CommandChoice { bot: Some(bot), .. }) => {
                    Some(Heading::Bot(bot.called.clone()))
                }
                _ => Some(Heading::Kyubi),
            }
        })
        .collect()
}

/// The entries of `all` that `query` finds by their name, the best first
/// (D551).
pub(super) fn ranked<T>(query: &str, all: Vec<T>, name: impl Fn(&T) -> String) -> Vec<T> {
    ranked_by(query, all, |one| (name(one), String::new()))
}

/// As [`ranked`], for entries that another text finds beside their name.
fn ranked_by<T>(query: &str, all: Vec<T>, texts: impl Fn(&T) -> (String, String)) -> Vec<T> {
    let texts: Vec<_> = all
        .iter()
        .map(|one| {
            let (name, other) = texts(one);
            (fold(&name), fold(&other))
        })
        .collect();
    let mut all: Vec<Option<T>> = all.into_iter().map(Some).collect();
    crate::matching::best_named(&fold(query), texts)
        .into_iter()
        .filter_map(|at| all.get_mut(at)?.take())
        .collect()
}

/// Whether `timeline::MentionSender` may mention the sender of `row`: it
/// has one, who is not the account itself, which the specification asks
/// clients not to mention.
pub(super) fn may_mention(row: &TimelineRow) -> bool {
    row.sender.is_some() && !row.own
}

/// The mentions in a composer's text, by their bytes.
fn mentions_in(state: &TextareaState) -> Vec<Mention> {
    let ranges = state.tokens().iter().map(|span| span.range().clone());
    ranges
        .map(|range| Mention {
            start: range.start,
            end: range.end,
        })
        .collect()
}

/// Before the field of `state` handles an `undo`: where that takes back
/// nothing but the space a completion put behind a mention, it goes on to the
/// mention, so that one `undo` brings the word back that was completed (D413).
/// The field keeps the two as steps of their own and has no way to join them.
pub(super) fn undone(state: &Entity<TextareaState>, window: &Window, cx: &mut App) {
    let before = state.read(cx).value();
    let state = state.downgrade();
    window.defer(cx, move |window, cx| {
        let Some(state) = state.upgrade() else {
            return;
        };
        let state = state.read(cx);
        let now = state.value();
        let only_the_space = state.tokens().iter().any(|token| {
            now.split_at_checked(token.range().end)
                .is_some_and(|(to, from)| {
                    let rest = before.strip_prefix(to);
                    rest.and_then(|rest| rest.strip_prefix(' ')) == Some(from)
                })
        });
        if only_the_space && state.focus_handle(cx).is_focused(window) {
            window.dispatch_action(Box::new(Undo), cx);
        }
    });
}

impl Workspace {
    /// Opens, changes or closes the completion menu after what the focused
    /// composer holds now. It runs in every frame.
    pub(super) fn update_completion(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.close_code(window, cx) {
            self.completion.menu = None;
        }
        let Some((at, text, trigger, caret)) = self.completing(window, cx) else {
            self.completion.menu = None;
            self.completion.nothing = None;
            self.completion.wanted = None;
            self.completion.closed = None;
            self.completion.last = None;
            return;
        };
        let panel = at.panel.raw();
        let here = (panel, trigger.kind, trigger.start);
        if self.completion.closed == Some(here) {
            self.completion.menu = None;
            return;
        }
        self.completion.closed = None;
        if self.completion.last != Some(here) {
            self.completion.last = Some(here);
            // What the store holds may have changed since the menu was last
            // open.
            if trigger.kind.people() {
                let room = match trigger.kind {
                    Kind::Command(_) => self.command_scope(at, caret, cx).room,
                    Kind::Message(_) | Kind::Sum(_) => at.room,
                };
                self.ask_people(at.account, room, false, cx);
            } else if trigger.kind.rooms() {
                self.ask_joined(at.account, cx);
            } else if trigger.kind == Kind::Message(Completes::Emoji) {
                self.load_packs((at.account, at.room), false);
            } else if trigger.kind == Kind::Message(Completes::Command) {
                self.load_bots(at.account, at.room);
            }
        }
        let query = text.get(trigger.query..caret).unwrap_or_default();
        if let Kind::Sum(kind) = trigger.kind
            && self.sums.of(kind, query).is_none()
        {
            self.ask_sum(kind, query, cx);
            let menu = self.completion.menu.take();
            let menu = menu.filter(|menu| (menu.panel, menu.trigger) == (panel, trigger));
            self.completion.menu = menu.map(|menu| Menu {
                stale: true,
                ..menu
            });
            return;
        }
        let open = self.completion.menu.as_ref();
        let same = open.is_some_and(|menu| {
            !menu.stale
                && (menu.panel, menu.trigger, menu.caret) == (panel, trigger, caret)
                && menu.query == query
        });
        // A word that nothing completes has no menu, and is not looked up
        // again in every frame.
        let none = self
            .completion
            .nothing
            .as_ref()
            .is_some_and(|(a, t, c, q)| (*a, *t, *c) == (at, trigger, caret) && q == query);
        if (same || none) && self.completion.made_with == self.completion.answers {
            return;
        }
        // An answer that comes while the menu is open keeps the selection.
        let selected = open
            .filter(|menu| menu.panel == panel && menu.trigger == trigger && menu.query == query)
            .map(|menu| menu.selected);
        self.completion.made_with = self.completion.answers;
        let (entries, near) = match trigger.kind {
            Kind::Message(Completes::Emoji) => self.emoji_and_near(at, query),
            kind => (self.choices(at, kind, query, caret, cx), true),
        };
        let selected = match selected {
            Some(UNSELECTED) => UNSELECTED,
            Some(entry) => entry.min(entries.len().saturating_sub(1)),
            None if near => 0,
            None => {
                // No entry's place brings the list back to its top.
                self.completion.scroll.set_offset(gpui::Point::default());
                UNSELECTED
            }
        };
        self.completion.nothing = entries
            .is_empty()
            .then(|| (at, trigger, caret, query.to_owned()));
        self.completion.menu = (!entries.is_empty()).then(|| Menu {
            panel,
            trigger,
            caret,
            query: query.to_owned(),
            selected,
            entries,
            stale: false,
        });
        self.scroll_completion();
        self.data_revision += 1;
    }

    /// Shows the menu's selected entry, if it has one. A heading above the
    /// entries of a bot is a line of the list too.
    fn scroll_completion(&self) {
        if let Some(menu) = &self.completion.menu
            && let Some(upto) = menu.entries.get(..=menu.selected)
        {
            let headings = headings(&menu.entries).into_iter().take(upto.len());
            let line = menu.selected + headings.flatten().count();
            // The heading above the first entry of a list comes with it.
            let line = if menu.selected == 0 { 0 } else { line };
            self.completion.scroll.scroll_to_item(line);
        }
    }

    /// Puts the emoji or the custom emoji for a short code that the colon just typed behind it
    /// closes (`:tada:`), if the menu was open on it: a code whose menu
    /// `escape` closed, a pasted one, and one that undo brought back stay
    /// text. No space is put behind it, since the person goes on typing.
    fn close_code(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> bool {
        let open = self.completion.menu.as_ref();
        let Some(menu) = open.filter(|menu| menu.trigger.kind == Kind::Message(Completes::Emoji))
        else {
            return false;
        };
        let at = self.messages_at(self.layout.focused_panel());
        let at = at.filter(|at| at.panel.raw() == menu.panel);
        let Some(composer) = at.and_then(|at| self.composer_at(at)) else {
            return false;
        };
        let tone = self.emoji_tone;
        let packs = at.map(|at| self.image_packs(at.account, at.room));
        let acct = at.and_then(|at| Some(self.accounts.get(at.account)?.acct));
        // Unicode's code comes first, and then the first pack's that has it.
        let custom = |code: &str| {
            let mut images = packs.iter().flat_map(|packs| packs.iter());
            let code = fold(code);
            let image = images.find_map(|pack| {
                let mut images = pack.images.iter().filter(|image| image.emoji);
                images.find(|image| fold(&image.shortcode) == code)
            })?;
            let to = MentionTo::Emoji(image.uri.to_string());
            Some(draft_text::token(acct?, &to, written(image)))
        };
        composer.update(cx, |state, cx| {
            if state.is_composing() {
                return false;
            }
            let selections = state.selections();
            let [(caret, _)] = selections.as_slice() else {
                return false;
            };
            let word = menu.trigger.start..caret.end;
            let text = state.value();
            let code = text
                .get(word.clone())
                .filter(|_| caret.is_empty())
                .and_then(|word| word.strip_prefix(':')?.strip_suffix(':'));
            let Some(code) = code else {
                return false;
            };
            let Some(emoji) = crate::emoji_table::with_code(code) else {
                return custom(code).is_some_and(|token| {
                    let put = state.replace_range_with_token(word, token, window, cx);
                    put.is_ok()
                });
            };
            let emoji = crate::emoji_table::toned(emoji, tone);
            state.set_selected_range(word, cx);
            state.replace(emoji.as_str().to_owned(), window, cx);
            true
        })
    }

    /// What the focused composer completes: its text, what the core answers
    /// about it, and the caret.
    fn completing(
        &mut self,
        window: &Window,
        cx: &App,
    ) -> Option<(MessagesAt, SharedString, Word, usize)> {
        let at = self.messages_at(self.layout.focused_panel())?;
        let panel = at.panel.raw();
        let composer = self.composer_at(at)?;
        // Where keys are commands, nothing is being written.
        if !self.vim_types(&composer) {
            return None;
        }
        let state = composer.read(cx);
        // An open composition has its own menu and keys.
        if state.is_composing() || !state.focus_handle(cx).is_focused(window) {
            return None;
        }
        // One caret and nothing selected.
        let selections = state.selections();
        let [(caret, _)] = selections.as_slice() else {
            return None;
        };
        if !caret.is_empty() {
            return None;
        }
        let caret = caret.start;
        let text = state.value();
        let mentions = mentions_in(state);
        let editing = self.is_editing(panel);
        let command = self.command_word(at, cx);
        let answer = |wanted| -> Option<Word> {
            let message = |wanted| {
                let found = completion_at(text.as_bytes(), caret, &mentions, editing, wanted)?;
                Some(Word {
                    kind: Kind::Message(found.kind),
                    start: found.start,
                    query: found.query,
                })
            };
            match command.as_ref().map(|command| command(caret, wanted)) {
                Some(Ok(found)) => message(false)
                    // A sign completes in a command as in a message, but whom
                    // or what a command names is for it to say.
                    .filter(|word| !word.kind.people() && !word.kind.rooms())
                    .or(found),
                Some(Err(())) | None => message(wanted),
            }
        };
        let wanted = self.completion.wanted.filter(|(p, _)| *p == panel);
        let trigger = match (wanted, answer(wanted.is_some())) {
            (Some((_, start)), Some(trigger)) if trigger.start == start => Some(trigger),
            // Another word than the one that was asked for.
            (Some(_), _) => {
                self.completion.wanted = None;
                answer(false)
            }
            (None, trigger) => trigger,
        }?;
        // A sum's answer takes the place of all of it, wherever the caret is.
        let end = match trigger.kind {
            Kind::Sum(_) => text.len(),
            _ => caret,
        };
        Some((at, text, trigger, end))
    }

    /// What the slash command in the composer of `at` completes at a caret,
    /// if it holds one, as `command_line::spot` says.
    fn command_word(
        &self,
        at: MessagesAt,
        cx: &App,
    ) -> Option<impl Fn(usize, bool) -> Result<Option<Word>, ()> + use<>> {
        let composer = self.composer_at(at)?;
        if !composer.read(cx).value().starts_with('/') {
            return None;
        }
        let draft = self.draft_in(&composer, at.account, cx);
        let (known, rest) = self.command_in(at, &draft, cx)?;
        let sum = match &known {
            Known::Sum(command) => Some(command.kind),
            Known::Own(_) | Known::Module(..) | Known::Bot(_) => None,
        };
        // It may be typed by another name it has.
        let name = slash::split(&draft).map_or_else(|typed| typed.name.len(), |_| 0);
        Some(move |caret: usize, wanted| {
            // The name itself is the core's to complete.
            if caret < rest || rest == name + 1 {
                return Err(());
            }
            let found = match &known {
                Known::Bot(entry) => Ok(bot_commands::spot(
                    &entry.command,
                    &draft,
                    rest,
                    caret,
                    wanted,
                )),
                _ => known.with_spec(|spec| command_line::spot(spec, &draft, rest, caret, wanted)),
            };
            if let (Some(kind), Err(())) = (sum, &found) {
                return Ok(Some(Word {
                    kind: Kind::Sum(kind),
                    start: 0,
                    query: rest,
                }));
            }
            Ok(found?.map(|spot| Word {
                kind: Kind::Command(spot.offers),
                start: spot.start,
                query: spot.query,
            }))
        })
    }

    /// Among whom the command in the composer of `at` acts, for the menu at
    /// `caret`: the last room an `--in` before it names, or the room the
    /// composer is in.
    fn command_scope(&self, at: MessagesAt, caret: usize, cx: &App) -> Scope {
        let mut scope = Scope {
            room: at.room,
            banned: false,
            spaces: false,
        };
        let composer = self.composer_at(at);
        let Some(draft) = composer.map(|composer| self.draft_in(&composer, at.account, cx)) else {
            return scope;
        };
        let Some((Known::Own(command), _)) = self.command_in(at, &draft, cx) else {
            return scope;
        };
        if !command.spec.flags.iter().any(|flag| flag.long == IN) {
            return scope;
        }

        scope.spaces = true;
        scope.banned = matches!(command.does, Does::People(PeopleCommand::Unban));
        let named = draft.mentions.iter().filter(|m| m.range.end <= caret);
        let mut named = named.filter_map(|mention| match mention.to {
            MentionTo::Room(room) => Some(room),
            _ => None,
        });
        scope.room = named.next_back().unwrap_or(at.room);
        scope
    }

    /// The flags or the words of a flag that complete `query` in the command
    /// of `at`'s composer. What is typed whole is left to `enter`, which runs
    /// the command.
    fn command_choices(
        &self,
        at: MessagesAt,
        offers: Offers,
        query: &str,
        caret: usize,
        cx: &App,
    ) -> Vec<Choice> {
        let composer = self.composer_at(at);
        let draft = composer.map(|composer| self.draft_in(&composer, at.account, cx));
        let Some(draft) = draft else {
            return Vec::new();
        };
        let Some((known, rest)) = self.command_in(at, &draft, cx) else {
            return Vec::new();
        };
        // What a word in quotation marks says is looked for without them.
        let word = query.trim_start_matches(['"', '\'']);
        let of_words = |words: Vec<(String, String)>| {
            if words.iter().any(|(known, _)| known == word) {
                return Vec::new();
            }
            ranked_by(word, words, |(word, help)| (word.clone(), help.clone()))
                .into_iter()
                .map(|(word, help)| Choice::Value(word, help))
                .collect()
        };
        match offers {
            Offers::Flags => known.with_spec(|spec| {
                let letters = !query.is_empty()
                    && draft.text.get(..caret).is_some_and(|text| {
                        let word = text.strip_suffix(query).unwrap_or_default();
                        word.ends_with('-') && !word.ends_with("--")
                    });
                let known = |c| spec.flags.iter().any(|flag| flag.short == Some(c));
                if spec.flags.iter().any(|flag| flag.long == query)
                    || letters && query.chars().all(known)
                {
                    return Vec::new();
                }
                let open = command_line::open_flags(spec, &draft, rest, caret);
                let flags = open.into_iter().filter_map(|n| spec.flags.get(n));
                let flags = flags.map(|flag| FlagChoice {
                    long: flag.long.to_owned(),
                    short: flag.short,
                    help: flag.help.to_owned(),
                });
                ranked(query, flags.collect(), |flag| flag.long.clone())
                    .into_iter()
                    .map(Choice::Flag)
                    .collect()
            }),
            Offers::Values(flag) => {
                known.with_spec(|spec| match spec.flags.get(flag).map(|flag| flag.takes) {
                    Some(
                        FlagTakes::One(ValueKind::OneOf(words) | ValueKind::Suggested(words), _)
                        | FlagTakes::Many(ValueKind::OneOf(words) | ValueKind::Suggested(words), _),
                    ) => {
                        let owned =
                            |(word, help): &(&str, &str)| ((*word).to_owned(), (*help).to_owned());
                        of_words(words.iter().map(owned).collect())
                    }
                    _ => Vec::new(),
                })
            }
            Offers::Choices { first, last } => match &known {
                Known::Bot(entry) => {
                    of_words(bot_commands::choices_of(&entry.command, first, last))
                }
                _ => Vec::new(),
            },
            Offers::People | Offers::Rooms => Vec::new(),
        }
    }

    /// The slash commands that `query` finds: Kyubi's own, and behind them
    /// each bot's.
    fn commands_for(&self, at: MessagesAt, query: &str, cx: &App) -> Vec<Choice> {
        // A command typed whole is run by `enter`, and not completed first.
        if self
            .command_named(query, at.account, at.room, cx)
            .is_some_and(|known| !matches!(known, Known::Module(_, false)))
        {
            return Vec::new();
        }
        let typed = query.to_lowercase();
        let own = self.commands_at(at.account, at.room, cx).into_iter();
        // `enter` accepts what is chosen, so a name is only found by letters
        // that stand together in it.
        let own = own.filter_map(|known| {
            let aliases = known.with_spec(|spec| {
                let mut names = std::iter::once(&spec.name).chain(spec.aliases);
                names
                    .any(|name| name.contains(&typed))
                    .then(|| spec.aliases.join(" "))
            })?;
            let usable = !matches!(known, Known::Module(_, false));
            usable.then(|| (CommandChoice::own(&known), aliases))
        });
        let names =
            |(choice, aliases): &(CommandChoice, String)| (choice.handle.clone(), aliases.clone());
        let mut all: Vec<Choice> = ranked_by(query, own.collect(), names)
            .into_iter()
            .map(|(choice, _)| Choice::Command(choice))
            .collect();
        let mut bots: Vec<(UserKey, Vec<CommandChoice>)> = Vec::new();
        for entry in self.bot_entries(at.account, at.room).iter() {
            let command = &entry.command;
            // The bot behind the `@` is looked for once one is typed.
            let whole = format!("{}{}", command.typed, command.bot_id).to_lowercase();
            let name = entry.handle.to_lowercase();
            let found = if typed.contains('@') {
                whole.contains(&typed) || name.contains(&typed)
            } else {
                command.typed.to_lowercase().contains(&typed)
            };
            if !found {
                continue;
            }
            let bot = command.bot;
            let choice = CommandChoice::of_bot(entry);
            match bots.iter_mut().find(|(of, _)| *of == bot) {
                Some((_, choices)) => choices.push(choice),
                None => bots.push((bot, vec![choice])),
            }
        }
        let name = query.split('@').next().unwrap_or_default();
        for (_, choices) in bots {
            let ranked = ranked(name, choices, |choice| choice.handle.clone());
            all.extend(ranked.into_iter().map(Choice::Command));
        }
        all
    }

    /// The entries for `query`, the best first.
    fn choices(
        &self,
        at: MessagesAt,
        kind: Kind,
        query: &str,
        caret: usize,
        cx: &App,
    ) -> Vec<Choice> {
        match kind {
            Kind::Sum(kind) => {
                let answers = self
                    .sums
                    .of(kind, query)
                    .and_then(|known| known.as_ref().ok());
                answers
                    .into_iter()
                    .flatten()
                    .cloned()
                    .map(Choice::Answer)
                    .collect()
            }
            Kind::Command(
                offers @ (Offers::Flags | Offers::Values(_) | Offers::Choices { .. }),
            ) => self.command_choices(at, offers, query, caret, cx),
            Kind::Message(Completes::People) => self.people_for(at, query),
            // A command acts on people it names, and `@room` is nobody.
            Kind::Command(Offers::People) => {
                let named = self.command_scope(at, caret, cx);
                let mut people = self.people_among(at, named.room, named.banned, query);
                people.retain(|choice| !matches!(choice, Choice::Everyone));
                people
            }
            Kind::Message(Completes::Rooms) | Kind::Command(Offers::Rooms) => {
                let spaces =
                    matches!(kind, Kind::Command(_)) && self.command_scope(at, caret, cx).spaces;
                let rooms = self.completion.rooms.get(&at.account);
                let model = self.accounts.get(at.account);
                let rooms: Vec<Choice> = rooms
                    .into_iter()
                    .flat_map(|rooms| &rooms.known)
                    .filter_map(|joined| {
                        let name = plain_name(&joined.name);
                        let entry = model.and_then(|m| Self::timeline_entry(m, joined.room));
                        (!name.is_empty() && (spaces || !joined.is_space)).then(|| Choice::Room {
                            room: joined.room,
                            name,
                            face: entry.map(|entry| entry.face),
                        })
                    })
                    .collect();
                let mut rooms = ranked(query, rooms, Choice::label);
                rooms.truncate(SHOWN.into());
                rooms
            }
            Kind::Message(Completes::Emoji) => self.emoji_for(at, query),
            Kind::Message(Completes::Command) => self.commands_for(at, query, cx),
        }
    }

    /// The emoji whose code `query` finds, Unicode's and the packs' in one
    /// order (D517).
    fn emoji_for(&self, at: MessagesAt, query: &str) -> Vec<Choice> {
        self.emoji_and_near(at, query).0
    }

    /// As [`Self::emoji_for`], and whether the first is near what was typed.
    fn emoji_and_near(&self, at: MessagesAt, query: &str) -> (Vec<Choice>, bool) {
        let packs = self.image_packs(at.account, at.room);
        let search = Search {
            unicode: true,
            packs: &packs,
            takes: |image| image.emoji,
            words: false,
            used: &self.used_emoji(at.account),
        };
        let found = emoji_search::shared(search.found(query), SHOWN.into());
        let near = found.first().is_some_and(|(_, near)| *near);
        let choice = |(one, _)| match one {
            Found::Emoji(emoji) => {
                let emoji = crate::emoji_table::toned(emoji, self.emoji_tone);
                Some(Choice::Emoji(emoji))
            }
            Found::Picture(n, image) => {
                let pack = packs.get(n)?;
                Some(Choice::Picture {
                    image: pack.images.get(image)?.clone(),
                    pack: pack_name(pack),
                })
            }
        };
        (found.into_iter().filter_map(choice).collect(), near)
    }

    /// The people to mention for `query`, and `@room`, by how well it fits
    /// their name or the local part of their user ID (D551). Those who wrote
    /// last in what the panel has loaded stand first among equals.
    fn people_for(&self, at: MessagesAt, query: &str) -> Vec<Choice> {
        self.people_among(at, at.room, false, query)
    }

    /// The people of `room`, or those banned from it, for `query`.
    fn people_among(
        &self,
        at: MessagesAt,
        room: RoomKey,
        banned: bool,
        query: &str,
    ) -> Vec<Choice> {
        let Some(people) = self.completion.people.get(&(at.account, room)) else {
            return Vec::new();
        };
        let mut latest: HashMap<UserKey, usize> = HashMap::new();
        for row in self.rows_at(at).into_iter().flatten().rev() {
            let place = latest.len();
            if let Some(sender) = row.sender {
                latest.entry(sender).or_insert(place);
            }
        }
        let candidates = if banned {
            &people.known.banned
        } else {
            &people.known.people
        };
        let mut known: Vec<(usize, Vec<u32>, &Candidate)> = candidates
            .iter()
            .map(|person| {
                let name = person_name(person);
                let name = name.as_deref().unwrap_or(local_part(&person.user_id));
                let place = latest.get(&person.user).copied().unwrap_or(usize::MAX);
                (place, fold(name), person)
            })
            .collect();
        known.sort_by(|(p, a, _), (q, b, _)| (p, a).cmp(&(q, b)));
        let mut all: Vec<Choice> = known
            .into_iter()
            .map(|(_, _, person)| Choice::Person(person.clone()))
            .collect();
        if people.known.everyone {
            all.push(Choice::Everyone);
        }
        let mut found = ranked_by(query, all, |choice| match choice {
            Choice::Person(person) => {
                let id = local_part(&person.user_id);
                let name = person_name(person).unwrap_or_else(|| id.to_owned());
                (name, id.to_owned())
            }
            Choice::Everyone => {
                let name = mentions::ROOM.trim_start_matches('@');
                (name.to_owned(), String::new())
            }
            _ => Default::default(),
        });
        found.truncate(SHOWN.into());
        found
    }

    /// Asks whom account `account` may mention in `room`: its store, or with
    /// `full` its homeserver.
    fn ask_people(
        &mut self,
        account: usize,
        room: RoomKey,
        full: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let people = self.completion.people.entry((account, room)).or_default();
        let Some(model) = self.accounts.get(account).filter(|_| !people.asked) else {
            return;
        };
        let (done, answer) = oneshot::channel();
        let command = Command::Members(MembersCommand::Mentionable { room, full, done });
        if model.handle.command(command).is_err() {
            return;
        }
        people.asked = true;
        cx.spawn(async move |this, cx| {
            let answer = answer.await.ok().flatten();
            let _updated = this.update(cx, |this, cx| {
                let people = this.completion.people.entry((account, room)).or_default();
                people.asked = false;
                let Some(known) = answer else {
                    return;
                };
                let whole = known.whole;
                people.known = known;
                this.completion.answers += 1;
                if !whole && !full {
                    this.ask_people(account, room, true, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks which rooms account `account` has joined, from its store.
    fn ask_joined(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        let rooms = self.completion.rooms.entry(account).or_default();
        let Some(model) = self.accounts.get(account).filter(|_| !rooms.asked) else {
            return;
        };
        let (done, answer) = oneshot::channel();
        if model.handle.command(Command::JoinedRooms { done }).is_err() {
            return;
        }
        rooms.asked = true;
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _updated = this.update(cx, |this, cx| {
                let rooms = this.completion.rooms.entry(account).or_default();
                rooms.asked = false;
                if let Ok(known) = answer {
                    rooms.known = known;
                    this.completion.answers += 1;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// `composer::NextCompletion` and `PrevCompletion`: selects another
    /// entry of the menu.
    pub(super) fn step_completion(&mut self, step: MenuStep, cx: &mut Context<'_, Self>) {
        if let Some(menu) = &mut self.completion.menu {
            menu.selected = menu_move(menu.entries.len(), menu.selected, step);
            self.scroll_completion();
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// `composer::Complete`: opens the menu for the word before the caret as
    /// a person's name, or again where `escape` closed it.
    pub(super) fn complete(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let start = self.wanted_word(cx);
        self.completion.wanted = start.map(|start| (panel, start));
        self.completion.closed = None;
        self.update_completion(window, cx);
        cx.notify();
    }

    /// Where what `tab` completes in the focused composer starts: the word
    /// before the caret, if it may be a person's name, or a place in a slash
    /// command.
    fn wanted_word(&self, cx: &App) -> Option<usize> {
        let at = self.messages_at(self.layout.focused_panel())?;
        let composer = self.composer_at(at)?;
        let state = composer.read(cx);
        let mentions = mentions_in(state);
        let editing = self.is_editing(at.panel.raw());
        let caret = state.cursor();
        if let Some(Ok(found)) = self
            .command_word(at, cx)
            .map(|command| command(caret, true))
        {
            return found.map(|word| word.start);
        }
        completion_at(state.value().as_bytes(), caret, &mentions, editing, true)
            .map(|trigger| trigger.start)
    }

    /// `escape` with the menu open: closes it until another word is begun.
    pub(super) fn close_completion(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(menu) = self.completion.menu.take() {
            self.completion.closed = Some((menu.panel, menu.trigger.kind, menu.trigger.start));
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// Where the bytes end that an entry of `menu` replaces: with the word
    /// the caret stands in (D413).
    fn replaced_to(&self, menu: &Menu, cx: &App) -> usize {
        // What stands in a command ends as the command's name does.
        let kind = if let Kind::Message(kind) = menu.trigger.kind {
            kind
        } else {
            Completes::Command
        };
        let panels = self.layout.panels().into_iter();
        let mut at = panels.filter(|p| p.raw() == menu.panel);
        let composer = at.find_map(|p| self.composer_at(self.messages_at(p)?));
        composer.map_or(menu.caret, |composer| {
            let state = composer.read(cx);
            let (text, mentions) = (state.value(), mentions_in(state));
            word_end(text.as_bytes(), menu.caret, &mentions, kind)
        })
    }

    /// Puts the menu's entry at place `entry`, from 0, in the draft of its
    /// composer for the word the caret stands in (D413), and a space behind it
    /// where the core says so.
    pub(super) fn accept_completion(
        &mut self,
        entry: Option<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let menu = self.completion.menu.take_if(|menu| !menu.stale);
        let Some(menu) = menu else {
            return self.refuse("Refused: nothing is offered to complete", cx);
        };
        let Some(put) = menu
            .entries
            .get(entry.unwrap_or(or_first(menu.selected)))
            .map(Choice::put)
        else {
            self.completion.menu = Some(menu);
            return self.refuse("Refused: the menu has no entry at that place", cx);
        };
        let menu = Menu {
            caret: self.replaced_to(&menu, cx),
            ..menu
        };
        let at = self
            .layout
            .panels()
            .into_iter()
            .find(|p| p.raw() == menu.panel);
        if let Some(at) = at.and_then(|panel| self.messages_at(panel)) {
            let spaced = !matches!(menu.trigger.kind, Kind::Sum(_));
            self.put_in(at, menu.trigger.start..menu.caret, &put, spaced, window, cx);
        }
    }

    /// Puts `put` in the composer of `at` for the bytes in `range`, and with
    /// `and_space` a space behind it where the core says so.
    fn put_in(
        &mut self,
        at: MessagesAt,
        range: std::ops::Range<usize>,
        put: &Put,
        and_space: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (Some(composer), Some(model)) = (self.composer_at(at), self.accounts.get(at.account))
        else {
            return;
        };
        let acct = model.acct;
        composer.update(cx, |state, cx| {
            let spaced = and_space && space_after(state.value().as_bytes(), range.end);
            let space = if spaced { " " } else { "" };
            state.set_selected_range(range.clone(), cx);
            let text = match put {
                Put::Text(text) => text,
                Put::Mention(to, text) => {
                    let token = draft_text::token(acct, to, text.clone());
                    let put = state.replace_range_with_token(range, token, window, cx);
                    if put.is_ok() {
                        if spaced {
                            // A step of its own for `undo`: see `undone`.
                            state.insert(space, window, cx);
                        }
                        return;
                    }
                    // A name the field takes no token for.
                    text
                }
            };
            // One edit, so that one `undo` takes it back.
            state.replace(format!("{text}{space}"), window, cx);
        });
        // An entry in a preview's draft keeps it, as typing does (D99).
        self.keep_used(at.panel.raw(), cx);
        self.completion.wanted = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// Puts an emoji at the caret of the composer of `at`, over what is
    /// selected there.
    pub(super) fn put_emoji(
        &mut self,
        at: MessagesAt,
        emoji: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(composer) = self.composer_at(at) {
            composer.update(cx, |state, cx| state.replace(emoji.to_owned(), window, cx));
            self.keep_used(at.panel.raw(), cx);
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// Puts a pack's emoji at the caret of the composer of `at`, over what is
    /// selected there.
    pub(super) fn put_custom_emoji(
        &mut self,
        at: MessagesAt,
        image: &PackImage,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(composer) = self.composer_at(at) {
            let to = MentionTo::Emoji(image.uri.to_string());
            let range = composer.read(cx).selected_range();
            let put = Put::Mention(to, written(image));
            self.put_in(at, range, &put, false, window, cx);
        }
    }

    /// `timeline::MentionSender`: mentions the sender of the focused panel's
    /// selected message at the caret of its composer, and goes there.
    pub(super) fn mention_sender(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.refuse_read_only(self.layout.focused_panel(), cx) {
            return;
        }
        let Some((at, row)) = self.focused_message() else {
            return self.refuse("Refused: select a message first", cx);
        };
        let Some(sender) = row.sender.filter(|_| may_mention(row)) else {
            return self.refuse("Refused: nobody else sent this message", cx);
        };
        // `sender_name` is the user ID of a sender without a display name.
        let named = Some(plain_name(&row.sender_name));
        let named = named.filter(|name| row.sender_id.is_some() && !name.is_empty());
        let id = row.sender_id.as_deref().unwrap_or(&row.sender_name);
        let put = Put::Mention(MentionTo::User(sender), person_text(named, id));
        let Some(composer) = self.composer_at(at) else {
            return self.refuse("Refused: go to a room first", cx);
        };
        let range = composer.read(cx).selected_range();
        self.put_in(at, range, &put, true, window, cx);
        self.focus_composer_at(at, window, cx);
        self.vim_writes(at.panel, window, cx);
    }

    /// The colour of each mention in `draft`, by its token's ID: that of the
    /// person or the room, as a timeline draws a mention.
    pub(super) fn mention_colours(
        &self,
        account: usize,
        room: RoomKey,
        draft: &DraftText,
    ) -> HashMap<String, Hsla> {
        let Some(model) = self.accounts.get(account) else {
            return HashMap::new();
        };
        let seed = |to: &MentionTo| match to {
            MentionTo::User(user) => {
                let people = self.completion.people.get(&(account, room));
                people
                    .and_then(|people| people.known.people.iter().find(|p| p.user == *user))
                    .map(|person| person.face.seed)
                    .or_else(|| {
                        let rows = model.timelines.get(&room)?;
                        let row = rows.iter().find(|row| row.sender == Some(*user))?;
                        Some(row.face.seed)
                    })
            }
            MentionTo::Room(of) => Self::timeline_entry(model, *of).map(|entry| entry.face.seed),
            MentionTo::Everyone | MentionTo::Nobody | MentionTo::Emoji(_) => None,
            MentionTo::Link(href) => self.link_seed(Some(account), href),
        };
        draft
            .mentions
            .iter()
            .filter_map(|mention| {
                let colour = self.identity(Element::TimelineMentions, seed(&mention.to)?)?;
                Some((draft_text::token_id(model.acct, &mention.to), colour))
            })
            .collect()
    }

    /// `field` with each mention of its draft drawn as a pill.
    pub(super) fn mention_pills(
        &self,
        field: Textarea,
        account: usize,
        room: RoomKey,
        state: &Entity<TextareaState>,
        cx: &App,
    ) -> Textarea {
        if state.read(cx).tokens().is_empty() {
            return field;
        }
        let draft = self.draft_in(state, account, cx);
        let colours = self.mention_colours(account, room, &draft);
        let uris = draft
            .mentions
            .iter()
            .filter_map(|mention| match &mention.to {
                MentionTo::Emoji(uri) => Some(uri.as_str()),
                _ => None,
            });
        let acct = self.accounts.get(account).map(|model| model.acct);
        let pictures: HashMap<String, Shown> = self
            .draft_pictures(account, room, uris)
            .into_iter()
            .filter_map(|(uri, shown)| {
                let to = MentionTo::Emoji(uri.to_owned());
                Some((draft_text::token_id(acct?, &to), shown))
            })
            .collect();
        let t = &self.tokens;
        let (accent, selection) = (t.accent, t.selection);
        field.token(move |of, _, _| {
            // A custom emoji is its picture, in a place as high as the line.
            let picture = pictures.get(of.token().id().as_ref() as &str).cloned();
            if let Some(picture) = picture.and_then(|shown| placed(shown, DRAFT_PICTURE)) {
                return div()
                    .h(of.line_height())
                    .flex()
                    .items_center()
                    .rounded(RADIUS_CONTROL)
                    .when(of.is_selected(), |d| d.bg(selection))
                    .child(picture);
            }
            let colour = colours
                .get(of.token().id().as_ref() as &str)
                .copied()
                .unwrap_or(accent);
            div()
                .px(scaled(3.))
                .rounded(RADIUS_CONTROL)
                .max_w(of.available_width())
                .h(of.line_height())
                .line_height(of.line_height())
                .truncate()
                .bg(if of.is_selected() {
                    selection
                } else {
                    colour.opacity(PILL_WASH)
                })
                .text_color(colour)
                .child(crate::emoji::text(of.token().text().clone()))
        })
    }

    /// The menu of panel `p`, over its composer.
    /// While the composer holds a slash command, how it is written stands
    /// below it, and alone where no menu is open.
    pub(super) fn render_completion(&self, p: u64, view: &str, cx: &App) -> Option<AnyElement> {
        let panel = self.layout.panels().into_iter().find(|id| id.raw() == p)?;
        let at = self.messages_at(panel)?;
        let menu = self.completion.menu.as_ref().filter(|m| m.panel == p);
        let hint = self.command_hint(at, cx).map(|hint| {
            self.render_command_hint(hint, p, &format!("kyubi.panel.{view}.{p}.command"))
        });
        if menu.is_none() && hint.is_none() {
            return None;
        }
        let t = &self.tokens;
        Some(
            deferred(
                div()
                    .id(SharedString::from(format!("completing-{p}")))
                    // The hint alone has nothing that scrolls, and lies over the
                    // messages.
                    .map(|d| {
                        if menu.is_some() {
                            d.occlude()
                        } else {
                            d.block_mouse_except_scroll()
                        }
                    })
                    // The composer keeps the focus, and with it the menu.
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .absolute()
                    .bottom_full()
                    .left_0()
                    .right_0()
                    .mb(scaled(6.))
                    .max_w(scaled(if hint.is_some() { 620. } else { 460. }))
                    .p(scaled(4.))
                    .flex()
                    .flex_col()
                    .rounded(RADIUS_OVERLAY)
                    .border(OUTLINE)
                    .border_color(t.border)
                    .bg(t.overlay)
                    .floats()
                    .text_size(scaled(13.))
                    .child(crate::paint::overlay_mark())
                    .children(menu.map(|menu| self.render_menu(menu, at, view)))
                    .children(hint),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// The menu's entries.
    fn render_menu(&self, menu: &Menu, at: MessagesAt, view: &str) -> AnyElement {
        let p = menu.panel;
        let t = &self.tokens;
        let base = format!("kyubi.panel.{view}.{p}.completion");
        let what = match menu.trigger.kind {
            Kind::Message(Completes::People) => "People to mention",
            Kind::Message(Completes::Rooms) => "Rooms to mention",
            Kind::Message(Completes::Emoji) => "Emoji",
            Kind::Message(Completes::Command) => "Commands",
            Kind::Command(Offers::People) => "People",
            Kind::Command(Offers::Rooms) => "Rooms",
            Kind::Command(Offers::Flags) => "Flags",
            Kind::Command(Offers::Values(_) | Offers::Choices { .. }) => "Values",
            Kind::Sum(_) => "Answers",
        };
        let count = menu.entries.len();
        // The keys stay in the composer, so what they chose is spoken here.
        let chosen = menu.entries.get(menu.selected).map(Choice::label);
        let chosen = live_region::selection(
            "kyubi.completion.selection",
            chosen.as_deref(),
            menu.selected,
            count,
        );
        let headings = headings(&menu.entries).into_iter();
        let headings = headings.map(|heading| Some(self.completion_heading(&heading?)));
        let rows = menu.entries.iter().enumerate().map(|(n, choice)| {
            let selected = n == menu.selected;
            let (mark, name, note) = self.completion_row(at, choice);
            div()
                .id(SharedString::from(format!("completion-{p}-{n}")))
                .role(Role::ListBoxOption)
                .aria_label(choice.label())
                .aria_selected(selected)
                .aria_position_in_set(n + 1)
                .aria_size_of_set(count)
                .pressable(
                    format!("{base}.entry.{}", n + 1),
                    click_handler(None, Box::new(composer::Accept { entry: Some(n + 1) })),
                )
                .debug_selector(|| format!("completion-{p}-{n}"))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(8.))
                .px(scaled(8.))
                .flex_none()
                .h(scaled(entry_height()))
                .rounded(RADIUS_CONTROL)
                .when(selected, |d| d.bg(t.selection))
                .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
                .child(
                    div()
                        .flex_none()
                        .w(scaled(20.))
                        .flex()
                        .justify_center()
                        .child(mark),
                )
                .child(name)
                .child(note)
        });
        div()
            .id(SharedString::from(format!("completion-{p}")))
            .role(Role::ListBox)
            .aria_label(what)
            .accessibility_id(base.clone())
            // Half an entry more tells that the list goes on.
            .max_h(scaled(entry_height() * (f32::from(SHOWN) + 0.5)))
            .overflow_y_scroll()
            .track_scroll(&self.completion.scroll)
            .flex()
            .flex_col()
            .children(
                headings
                    .zip(rows)
                    .flat_map(|(heading, row)| heading.into_iter().chain([row.into_any_element()])),
            )
            .children(chosen)
            .into_any_element()
    }

    /// The line above the commands of Kyubi or of a bot. Each entry's label
    /// says whose it is, so this one says nothing to a screen reader.
    fn completion_heading(&self, heading: &Heading) -> AnyElement {
        let t = &self.tokens;
        let bot = match heading {
            Heading::Kyubi => None,
            Heading::Bot(bot) => Some(bot),
        };
        let name = bot.map_or(Some("Kyubi"), BotName::name);
        let id = bot.and_then(BotName::drawn_id);
        div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .px(scaled(8.))
            .pt(scaled(5.))
            .pb(scaled(3.))
            .text_size(scaled(11.))
            .text_color(t.text_muted)
            .children(name.map(|name| {
                let name = crate::emoji::text(name.to_owned());
                div().min_w_0().truncate().child(name)
            }))
            .children(id.map(|id| {
                let id = id_text(id.to_owned(), &[id]);
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(fonts::code())
                    .child(id)
            }))
            .when(bot.is_some(), |d| d.child(super::bot_marks::tag(t)))
            .into_any_element()
    }

    /// An entry's picture, its name and the words behind it.
    fn completion_row(
        &self,
        at: MessagesAt,
        choice: &Choice,
    ) -> (AnyElement, AnyElement, AnyElement) {
        let t = &self.tokens;
        let name = |text: String, colour: Hsla| {
            div()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colour)
                .child(crate::emoji::text(text))
        };
        let note = |text: AnyElement| {
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(scaled(11.5))
                .text_color(t.text_muted)
                .child(text)
                .into_any_element()
        };
        let sign = |sign: &'static str| {
            div()
                .text_color(t.text_muted)
                .child(sign)
                .into_any_element()
        };
        match choice {
            Choice::Person(person) => {
                let named = person_name(person);
                let shown = named.clone().unwrap_or_else(|| person.user_id.clone());
                let mark = self.sender_face(at.account, at.room, person.face, &shown, 20.);
                let id = || id_text(person.user_id.clone(), &[person.user_id.as_str()]);
                let colour = t.hashed(person.face.seed);
                let (name, id) = match named {
                    Some(named) => (
                        name(named, colour).flex_none().max_w(gpui::relative(0.6)),
                        note(
                            div()
                                .font_family(fonts::code())
                                .child(id())
                                .into_any_element(),
                        ),
                    ),
                    None => (
                        div().min_w_0().truncate().text_color(colour).child(id()),
                        div().into_any_element(),
                    ),
                };
                (mark.into_any_element(), name.into_any_element(), id)
            }
            Choice::Everyone => (
                sign("@"),
                name(mentions::ROOM.to_owned(), t.text)
                    .flex_none()
                    .into_any_element(),
                note("Notifies everybody in the room".into_any_element()),
            ),
            Choice::Room {
                room,
                name: of,
                face,
            } => {
                let mark = face.map_or_else(
                    || sign("#"),
                    |face| {
                        self.room_face(at.account, *room, face, of, 20.)
                            .into_any_element()
                    },
                );
                let address = self
                    .accounts
                    .get(at.account)
                    .and_then(|model| Self::timeline_entry(model, *room))
                    .map(|entry| entry.address.clone())
                    .filter(|address| address.starts_with('#'))
                    .unwrap_or_default();
                let address = id_text(address.clone(), &[address.as_str()]);
                (
                    mark,
                    name(of.clone(), t.text)
                        .flex_none()
                        .max_w(gpui::relative(0.6))
                        .into_any_element(),
                    note(
                        div()
                            .font_family(fonts::code())
                            .child(address)
                            .into_any_element(),
                    ),
                )
            }
            Choice::Emoji(emoji) => (
                crate::emoji::text(emoji.as_str()).into_any_element(),
                name(format!(":{}:", crate::emoji_table::code(emoji)), t.text)
                    .flex_none()
                    .into_any_element(),
                note(
                    crate::emoji_table::toned(emoji, 0)
                        .name()
                        .into_any_element(),
                ),
            ),
            Choice::Picture { image, pack } => {
                let shown = self.pack_picture(at.account, at.room, image.picture);
                (
                    placed(shown, 20.).map_or_else(|| sign(":"), Div::into_any_element),
                    name(written(image), t.text)
                        .flex_none()
                        .max_w(gpui::relative(0.6))
                        .into_any_element(),
                    note(crate::emoji::text(pack.clone()).into_any_element()),
                )
            }
            Choice::Command(command) => (
                sign("/"),
                name(command.usage.clone(), t.text)
                    .flex_none()
                    .max_w(gpui::relative(0.6))
                    .into_any_element(),
                note(crate::emoji::text(command.summary.clone()).into_any_element()),
            ),
            Choice::Flag(flag) => (
                flag.short
                    .map_or_else(|| sign(""), |c| note(format!("-{c}").into_any_element())),
                name(format!("--{}", flag.long), t.text)
                    .flex_none()
                    .into_any_element(),
                note(crate::emoji::text(flag.help.clone()).into_any_element()),
            ),
            Choice::Answer(answer) => (
                sign("="),
                name(answer.text.clone(), t.text).into_any_element(),
                note(answer.note.into_any_element()),
            ),
            Choice::Value(word, help) => (
                sign(""),
                name(word.clone(), t.text).flex_none().into_any_element(),
                note(crate::emoji::text(help.clone()).into_any_element()),
            ),
        }
    }

    /// The menu open in panel `panel`, for its snapshot.
    pub(super) fn completion_snap(&self, panel: u64) -> Option<CompletionSnap> {
        let menu = self.completion.menu.as_ref().filter(|m| m.panel == panel)?;
        Some(CompletionSnap {
            kind: match menu.trigger.kind {
                Kind::Message(Completes::People) | Kind::Command(Offers::People) => "people",
                Kind::Message(Completes::Rooms) | Kind::Command(Offers::Rooms) => "rooms",
                Kind::Message(Completes::Emoji) => "emoji",
                Kind::Message(Completes::Command) => "commands",
                Kind::Command(Offers::Flags) => "flags",
                Kind::Command(Offers::Values(_) | Offers::Choices { .. }) => "values",
                Kind::Sum(_) => "answers",
            },
            entries: menu.entries.iter().map(Choice::label).collect(),
            selected: menu.selected.checked_add(1).unwrap_or(0),
        })
    }
}
