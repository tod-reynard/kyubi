// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The side of the page for several rooms that everyone in them sees: the
//! rooms' own settings, which their homeservers hold (D471, D1020, D1021).
//!
//! The account's actor reads the rooms for as long as a panel shows the page
//! (`kyubi_matrix::account::several_rooms`), and sends the changes the user
//! agreed to as one background task (D680). Whether this account may make a
//! change in a room, and what the user is warned of, is asked of the core
//! from that same reading, room by room, whenever what is chosen or ticked
//! changes: the permissions of a room together, as they go out.

use std::collections::{BTreeSet, HashMap};

use gpui::{Context, Task, Window};
use kyubi_core::membership::JoinRule;
use kyubi_core::moderation::{EditRefusal, LevelRefusal, Warning};
use kyubi_core::several_rooms::{
    Agreement, Edited, Fate, Held, Line as Change, Plan, RoomChanges, RoomFacts, Row, Setting,
    SettingState, Subject, Value, held_in, plan, settable, state_of,
};
use kyubi_core::tasks::Item;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::moderation::{Failure, ModerationCommand, stopper};
use kyubi_matrix::account::room_admin::{EditAnswer, EditKind, LevelName, Levels, Question};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::several_rooms::{
    Forbidden, LeftWhy, LineAnswer, Names, RoomRead, RoomRun, SeveralRead, Warnings, kind_of,
};
use tokio::sync::mpsc;

use super::super::Workspace;
use super::super::acting::ROLES;
use super::super::manage::{
    HISTORIES, history_text, join_text, let_in_text, level_id, level_known, level_names,
    level_text, warning_text,
};
use super::super::people::listed;
use super::super::room_commands::SPOILER_TOO_LONG;
use super::super::tasks::{About, What, failed_item, with_ways};
use super::{Half, Line, Page, Reading, Side, Stage, Told, offers, stop_text};

/// What the page keeps of this side beside its lines and edits.
#[derive(Default)]
pub(super) struct State {
    /// The numbers the core knows topics, permissions and sets of rooms by.
    pub(super) names: Names,
    /// The rooms as they were read, in the page's order: what the facts, the
    /// lines and the warnings on screen are made from.
    reads: Vec<RoomRead>,
    /// What was read since a list of changes opened, which stays as it is.
    newer: Vec<RoomRead>,
    /// Whether the homeserver is still asked for what the store has not.
    asking: bool,
    /// The permissions there is a line for, in the page's order.
    levels: Vec<LevelName>,
    /// Why this account may not make a chosen change, by room.
    forbidden: HashMap<u64, Vec<(Setting, Forbidden)>>,
    /// What the listed changes of each room are warned of, which the user
    /// agrees to with the list.
    warnings: HashMap<u64, Warnings>,
    /// The same in words, at the setting it is about.
    warned: HashMap<u64, Vec<(Setting, String)>>,
    /// Takes in what the actor reads. Dropping it ends the reading.
    feed: Option<Task<()>>,
    /// Whether the actor ended it. The one that takes its place is asked
    /// (`several_again`), and this one not over and over.
    ended: bool,
}

impl State {
    /// Why a listed change cannot be made in `room`, where this side knows
    /// better than the core.
    pub(super) fn cannot(&self, room: u64, setting: Setting) -> Option<String> {
        let read = self.reads.iter().find(|read| read.room.0 == room)?;
        if !read.joined {
            return Some(forbidden_text(Forbidden::NotInRoom));
        }
        let found = self.forbidden.get(&room)?.iter();
        let mut found = found.filter(|(of, _)| *of == setting);
        found.next().map(|(_, why)| forbidden_text(*why))
    }

    /// What the change of `setting` in `room` is warned of.
    pub(super) fn warned(&self, room: u64, setting: Setting) -> impl Iterator<Item = &str> {
        let of = self.warned.get(&room).into_iter().flatten();
        of.filter(move |(at, _)| *at == setting)
            .map(|(_, text)| text.as_str())
    }

    /// Whether the actor tells of what changes in the rooms, or none is
    /// there to do so.
    pub(super) const fn follows(&self) -> bool {
        self.feed.is_some() || self.ended
    }

    pub(super) fn take_out(&mut self, room: RoomKey) {
        self.reads.retain(|read| read.room != room);
        self.newer.retain(|read| read.room != room);
    }
}

/// Who has a power level, in the singular, as the end of a sentence.
fn who_takes(level: i64) -> String {
    match ROLES.iter().find(|(_, of)| *of == level) {
        Some(("Admin", _)) => "an admin".to_owned(),
        Some((role, _)) => format!("a {}", role.to_lowercase()),
        None => format!("power level {level}"),
    }
}

/// Why this account may not make a change in a room, as the end of a
/// sentence.
fn forbidden_text(why: Forbidden) -> String {
    match why {
        Forbidden::NotInRoom => "you are not in it".to_owned(),
        Forbidden::Unread => "what you may do there could not be read".to_owned(),
        Forbidden::Level(level) => format!("that takes {}", who_takes(level)),
        Forbidden::Entry(LevelRefusal::HeldAbove) => {
            "it takes more power there than you have".to_owned()
        }
        Forbidden::Entry(LevelRefusal::AboveOwn) => {
            "it cannot take more power than you have there".to_owned()
        }
        Forbidden::NoSuchRule => "its room version has no such rule".to_owned(),
    }
}

/// What the new permissions of a room do, each line at the setting it is
/// about. `changed` are the permissions with a change there.
fn levels_warned(
    names: &Names,
    changed: &[Setting],
    opens: &[LevelName],
    own_falls: bool,
) -> Vec<(Setting, String)> {
    let mut at: Vec<(Setting, Vec<String>)> = Vec::new();
    for name in opens {
        // A permission without a change of its own opens because of one it
        // hangs on: what everyone has, or the default it follows.
        let candidates = [
            names.level_setting(name),
            Setting::DefaultLevel,
            names.level_setting(&name.follows()),
        ];
        let place = candidates.into_iter().find(|s| changed.contains(s));
        let Some(place) = place.or_else(|| changed.first().copied()) else {
            continue;
        };
        match at.iter_mut().find(|(setting, _)| *setting == place) {
            Some((_, texts)) => texts.push(level_text(name)),
            None => at.push((place, vec![level_text(name)])),
        }
    }
    let mut lines: Vec<(Setting, String)> = at
        .into_iter()
        .map(|(setting, texts)| {
            let text = format!("Everyone will be able to: {}.", texts.join(", "));
            (setting, text)
        })
        .collect();
    if own_falls {
        lines.push((
            Setting::DefaultLevel,
            "Your own power falls. You will not be able to raise it again yourself.".to_owned(),
        ));
    }
    lines
}

/// What something asked at the last moment would have warned of.
fn question_text(question: &Question) -> String {
    match question {
        Question::Setting(Warning::CannotUndo) => "it cannot be undone".to_owned(),
        Question::Setting(Warning::AnyoneJoins) => "anyone could join".to_owned(),
        Question::Setting(Warning::AnyoneReads) => {
            "anyone could read the messages without joining".to_owned()
        }
        Question::Levels {
            opens, own_falls, ..
        } => {
            let opens: Vec<String> = opens.iter().map(level_text).collect();
            match (opens.is_empty(), own_falls) {
                (true, _) => "your own power would fall".to_owned(),
                (false, false) => format!("everyone could: {}", listed(&opens)),
                (false, true) => format!(
                    "your own power would fall, and everyone could: {}",
                    listed(&opens)
                ),
            }
        }
        Question::Servers { .. } => "servers would be shut out".to_owned(),
    }
}

/// How an answer leaves its line, and its step of the background task.
fn heard(answer: &LineAnswer) -> (Told, Item) {
    let not = |text: String, item| (Told::Not(text), item);
    let sentence = |text: &str| {
        let mut letters = text.chars();
        letters.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(letters).collect::<String>()
        })
    };
    match answer {
        LineAnswer::Left(why) => {
            let why = match why {
                LeftWhy::Another => kyubi_core::several_rooms::Stop::Another,
                LeftWhy::Unread => kyubi_core::several_rooms::Stop::Unread,
                LeftWhy::Spaces => kyubi_core::several_rooms::Stop::Spaces,
            };
            not(stop_text(why).to_owned(), Item::Failed)
        }
        LineAnswer::Edit(answer) => match answer {
            EditAnswer::Done | EditAnswer::Refused(EditRefusal::Unchanged) => {
                (Told::Done, Item::Done)
            }
            EditAnswer::Asks(question) => not(
                format!(
                    "Left as it is: by now {}, which this list did not say",
                    question_text(question)
                ),
                Item::Failed,
            ),
            EditAnswer::Refused(refusal) => {
                let why = forbidden_text((*refusal).into());
                not(format!("Not changed: {why}"), Item::Refused)
            }
            EditAnswer::LevelRefused(name, refusal) => not(
                format!(
                    "Not changed: \u{201c}{}\u{201d}: {}",
                    level_text(name),
                    forbidden_text(Forbidden::Entry(*refusal))
                ),
                Item::Refused,
            ),
            EditAnswer::NoSpace => not(
                "Not changed: it is in no space whose members could be let in".to_owned(),
                Item::Refused,
            ),
            EditAnswer::Failed(Failure::Stopped) => not(
                "Not sent: stopped before this one".to_owned(),
                Item::NotSent,
            ),
            EditAnswer::Failed(failure) => {
                not(sentence(&failure.to_string()), failed_item(*failure))
            }
            EditAnswer::SpoilerTooLong => {
                not(format!("Not changed: {SPOILER_TOO_LONG}"), Item::Refused)
            }
            EditAnswer::Picture(why) => not(format!("Not changed: {why}"), Item::Failed),
            EditAnswer::Ready
            | EditAnswer::Entry(..)
            | EditAnswer::ShutsOutOwn
            | EditAnswer::StateLeft(_) => not("Not changed".to_owned(), Item::Failed),
        },
    }
}

/// What a line of this side is called.
fn title(names: &Names, setting: Setting, all_spaces: bool) -> String {
    let title = match setting {
        Setting::Topic => "Topic",
        Setting::Encryption => "Encryption",
        Setting::Join => "Who can join",
        Setting::History if all_spaces => "Who can see the spaces' rooms",
        Setting::History => "Who can read earlier messages",
        Setting::Listed => "Place in the server's public list",
        Setting::DefaultLevel | Setting::Level(_) | Setting::Own(_) => {
            return names
                .level(setting)
                .map_or_else(String::new, |name| level_text(&name));
        }
    };
    title.to_owned()
}

const fn about(setting: Setting) -> &'static str {
    match setting {
        Setting::Topic => "A topic written here replaces the one of every room.",
        Setting::Encryption => {
            "Only the members can read what is written from then on. It cannot be turned off \
             again."
        }
        Setting::Join => {
            "\u{201c}Members of its spaces\u{201d} are for each room those of the spaces it is \
             in. The list of changes names them."
        }
        Setting::History => "It counts for messages sent from then on.",
        Setting::Listed => "The list of rooms that the homeserver of each room shows to people.",
        Setting::DefaultLevel => {
            "What everyone has who was given no power level of their own. Members have 0 in most \
             rooms, moderators 50 and admins 100."
        }
        Setting::Level(_) => {
            "Who can do this. Only this permission changes; the room's others stay as they are."
        }
        Setting::Own(_) => "",
    }
}

const fn section(setting: Setting) -> &'static str {
    match setting {
        Setting::Topic | Setting::Encryption => "Overview",
        Setting::Join | Setting::History | Setting::Listed => "Access",
        _ => "Permissions",
    }
}

/// Whether only rooms have a permission, and spaces do not.
fn only_rooms(name: &LevelName) -> bool {
    match name {
        LevelName::EventsDefault | LevelName::Redact | LevelName::NotifyRoom => true,
        LevelName::Event(kind) => matches!(
            kind.as_str(),
            "m.reaction" | "m.room.pinned_events" | "m.call.member"
        ),
        _ => false,
    }
}

/// The permissions of the page: those the "Manage" view has for a room or a
/// space, and each that one of the rooms names besides.
fn permissions(reads: &[RoomRead]) -> Vec<LevelName> {
    let known = reads
        .iter()
        .filter_map(|read| Some((read.space, &read.permissions.as_ref()?.levels)));
    let mut all: Option<Levels> = None;
    let (mut rooms, mut spaces) = (false, false);
    for (space, levels) in known {
        rooms |= !space;
        spaces |= space;
        match &mut all {
            Some(all) => all.events.extend(levels.events.clone()),
            None => all = Some(levels.clone()),
        }
    }
    let Some(all) = all else {
        return Vec::new();
    };
    let mut names = level_names(!rooms, &all);
    if rooms
        && spaces
        && let Some(ban) = names.iter().position(|name| *name == LevelName::Ban)
    {
        names.insert(ban + 1, LevelName::Event("m.space.child".to_owned()));
    }
    names
}

impl Page {
    /// Lets go of what comes from the actor. The rooms are read anew when
    /// this side is looked at again.
    pub(super) fn let_go(&mut self) {
        self.shared.feed = None;
        self.shared.ended = false;
        self.shared.asking = false;
        self.everyone.reading = Reading::Not;
    }

    /// Makes the facts of this side again from what was read last.
    fn learn_everyone(&mut self) {
        for read in std::mem::take(&mut self.shared.newer) {
            if !self.rooms.contains(&read.room) {
                // It was taken out of the page meanwhile.
                continue;
            }
            match self.shared.reads.iter_mut().find(|r| r.room == read.room) {
                Some(held) => *held = read,
                None => self.shared.reads.push(read),
            }
        }
        let places: HashMap<RoomKey, usize> = self
            .rooms
            .iter()
            .enumerate()
            .map(|(at, room)| (*room, at))
            .collect();
        let state = &mut self.shared;
        state.reads.sort_by_key(|read| places.get(&read.room));
        state.levels = permissions(&state.reads);
        self.everyone.facts = state
            .reads
            .iter()
            .map(|read| read.facts(&state.names, &state.levels))
            .collect();
    }

    /// Makes this side's plan, and asks for each room whether the user may
    /// and what it does: from the reading the facts are of, about what is
    /// ticked now.
    pub(super) fn plan_everyone(&mut self) {
        let (state, half) = (&mut self.shared, &mut self.everyone);
        state.forbidden.clear();
        let rows: Vec<Row> = half
            .edits
            .iter()
            .map(|edit| {
                let mut allowed = Vec::new();
                for read in &state.reads {
                    match read.allows(&state.names, edit.subject.setting, edit.new) {
                        Ok(()) => allowed.push(read.room.0),
                        Err(why) => {
                            let of = state.forbidden.entry(read.room.0).or_default();
                            of.push((edit.subject.setting, why));
                        }
                    }
                }
                Row {
                    subject: edit.subject,
                    edited: Some(Edited {
                        new: edit.new,
                        allowed,
                        left_out: edit.left_out.clone(),
                    }),
                }
            })
            .collect();
        half.plan = (!rows.is_empty()).then(|| plan(&half.facts, &rows));
        let mut changes: HashMap<u64, Vec<(Setting, Value)>> = HashMap::new();
        for pair in half.plan.iter().flat_map(Plan::pairs) {
            if pair.fate == Fate::Change {
                let of = changes.entry(pair.room).or_default();
                of.push((pair.setting, pair.new));
            }
        }
        state.warnings.clear();
        state.warned.clear();
        for read in &state.reads {
            let Some(changes) = changes.get(&read.room.0) else {
                continue;
            };
            let warnings = read.warnings(&state.names, changes);
            if warnings.is_empty() {
                continue;
            }
            let mut warned: Vec<(Setting, String)> = warnings
                .settings
                .iter()
                .map(|(setting, warning)| (*setting, warning_text(*warning).to_owned()))
                .collect();
            if let Some(Question::Levels {
                opens, own_falls, ..
            }) = &warnings.levels
            {
                let permissions: Vec<Setting> = changes
                    .iter()
                    .filter(|(_, new)| matches!(new, Value::Level(_)))
                    .map(|(setting, _)| *setting)
                    .collect();
                warned.extend(levels_warned(&state.names, &permissions, opens, *own_falls));
            }
            state.warned.insert(read.room.0, warned);
            state.warnings.insert(read.room.0, warnings);
        }
    }

    /// A value of this side as the page says it. Two values have the same
    /// words only where they are the same.
    pub(super) fn everyone_text(&self, setting: Setting, value: Value) -> String {
        let on = |on| if on { "On" } else { "Off" };
        match value {
            Value::On(is) => on(is).to_owned(),
            Value::Join(rule) => join_text(rule).to_owned(),
            Value::History(history) => history_text(history).to_owned(),
            // What everyone has is a number and no role.
            Value::Level(level) if setting == Setting::DefaultLevel => level.to_string(),
            Value::Level(level) => self.level_words(level),
            Value::Other(topic) => {
                let topic = self.shared.names.topic(topic);
                if topic.is_empty() {
                    "No topic".to_owned()
                } else {
                    // On one line, and still not like one without breaks.
                    topic.lines().collect::<Vec<_>>().join(" \u{21b5} ")
                }
            }
        }
    }

    /// Who can do what takes `level`. Where a room gives everyone another
    /// level than 0 a role alone could mislead, so the number stands beside
    /// it.
    fn level_words(&self, level: i64) -> String {
        let usual = self.shared.reads.iter().all(|read| {
            let held = read.permissions.as_ref();
            held.is_none_or(|held| held.levels.users_default == 0)
        });
        let role = match level {
            0 => Some("Everyone".to_owned()),
            _ => ROLES
                .iter()
                .find(|(_, of)| *of == level)
                .map(|(role, _)| format!("{role}s")),
        };
        match (role, usual) {
            (Some(role), true) => role,
            (Some(role), false) => format!("{role} ({level})"),
            (None, _) => format!("Power level {level}"),
        }
    }

    /// The values a setting of this side offers in some order, beside those
    /// the rooms have.
    fn everyone_values(&self, setting: Setting, state: &SettingState) -> Vec<Value> {
        let reads = &self.shared.reads;
        match setting {
            Setting::Encryption | Setting::Listed => vec![Value::On(true), Value::On(false)],
            Setting::Join => {
                let spaces = self
                    .everyone
                    .facts
                    .iter()
                    .any(|facts| facts.let_in.is_some());
                [
                    JoinRule::Invite,
                    JoinRule::Knock,
                    JoinRule::Restricted,
                    JoinRule::KnockRestricted,
                    JoinRule::Public,
                ]
                .into_iter()
                .filter(|rule| reads.iter().any(|read| read.joins.contains(rule)))
                .filter(|rule| {
                    spaces || !matches!(rule, JoinRule::Restricted | JoinRule::KnockRestricted)
                })
                .map(Value::Join)
                .collect()
            }
            Setting::History => HISTORIES.map(Value::History).to_vec(),
            Setting::Level(_) => {
                let mut levels: BTreeSet<i64> = ROLES.iter().map(|(_, level)| *level).collect();
                levels.insert(0);
                levels.extend(state.groups.iter().filter_map(|group| match group.value {
                    Value::Level(level) => Some(level),
                    _ => None,
                }));
                levels.into_iter().map(Value::Level).collect()
            }
            Setting::DefaultLevel => state.groups.iter().map(|group| group.value).collect(),
            // Every room has its own: they are listed with the rooms.
            Setting::Topic | Setting::Own(_) => Vec::new(),
        }
    }

    /// The lines of what everyone in the rooms sees.
    pub(super) fn everyone_lines(&self) -> Vec<Line> {
        let state = &self.shared;
        let half = &self.everyone;
        let all_spaces = state.reads.iter().all(|read| read.space);
        let settings = [
            Setting::Topic,
            Setting::Encryption,
            Setting::Join,
            Setting::History,
            Setting::Listed,
        ];
        let settings = settings.into_iter().map(|setting| (setting, None));
        let levels = state.levels.iter();
        let levels = levels.map(|name| (state.names.level_setting(name), Some(name)));
        let mut may: HashMap<EditKind, Option<String>> = HashMap::new();
        let mut lines = Vec::new();
        for (at, (setting, name)) in settings.chain(levels).enumerate() {
            let subject = Subject {
                setting,
                only_rooms: name.is_some_and(only_rooms),
            };
            let agreed = state_of(&half.facts, subject);
            if agreed.agreement == Agreement::Nowhere {
                continue;
            }
            let chosen = half
                .edits
                .iter()
                .find(|edit| edit.subject.setting == setting)
                .map(|edit| edit.new);
            let same = match agreed.agreement {
                Agreement::Same(value) => Some(value),
                _ => None,
            };
            let mut values = self.everyone_values(setting, &agreed);
            for value in same.into_iter().chain(chosen) {
                if !values.contains(&value) {
                    values.push(value);
                }
            }
            // What no room can be given is there only where all have it.
            values.retain(|value| settable(setting, *value) || same == Some(*value));
            let named = values
                .into_iter()
                .map(|value| (value, self.everyone_text(setting, value)))
                .collect();
            let locked = if setting == Setting::Listed && state.asking && !agreed.unread.is_empty()
            {
                Some("Asking the homeserver\u{2026}".to_owned())
            } else {
                kind_of(setting).and_then(|kind| {
                    let why = may.entry(kind).or_insert_with(|| self.nobody_may(kind));
                    why.clone()
                })
            };
            let keys = |rooms: &[u64]| rooms.iter().copied().map(RoomKey).collect::<Vec<_>>();
            let mut which: Vec<(String, Vec<RoomKey>)> = agreed
                .groups
                .iter()
                .map(|group| (self.everyone_text(setting, group.value), keys(&group.rooms)))
                .collect();
            which.push(("Could not be read".to_owned(), keys(&agreed.unread)));
            which.push(("Have no such setting".to_owned(), keys(&agreed.without)));
            which.retain(|(_, rooms)| !rooms.is_empty());
            lines.push(Line {
                subject,
                id: line_id(setting, name, at),
                title: title(&state.names, setting, all_spaces),
                about: about(setting).to_owned(),
                section: section(setting),
                offers: offers(named, &agreed, chosen),
                stacked: matches!(setting, Setting::Join | Setting::History),
                writes: matches!(
                    setting,
                    Setting::Topic | Setting::DefaultLevel | Setting::Level(_)
                ),
                locked,
                which,
                effect: None,
                warnings: Vec::new(),
                state: agreed,
            });
        }
        lines
    }

    /// Why nobody can make an edit of `kind` in any of the rooms from here,
    /// if so.
    fn nobody_may(&self, kind: EditKind) -> Option<String> {
        let mut whys = Vec::new();
        for read in &self.shared.reads {
            // Spaces have no encryption that anybody could turn on.
            if kind == EditKind::Encrypt && read.space {
                continue;
            }
            match read.may(kind) {
                Ok(()) => return None,
                Err(why) => whys.push(why),
            }
        }
        let first = *whys.first()?;
        Some(match first {
            Forbidden::Level(level) if whys.iter().all(|why| *why == first) => {
                format!("This takes {} in every one of them", who_takes(level))
            }
            _ => "You may not change this in any of them".to_owned(),
        })
    }

    /// What the field for a value of this side starts with.
    pub(super) fn everyone_written(&self, value: Value) -> String {
        match value {
            Value::Other(topic) => self.shared.names.topic(topic),
            Value::Level(level) => level.to_string(),
            _ => String::new(),
        }
    }

    /// The value that `text` writes for `setting`, or why it writes none.
    pub(super) fn read_everyone_value(
        &self,
        setting: Setting,
        text: &str,
    ) -> Result<Value, String> {
        match setting {
            Setting::Topic => Ok(Value::Other(self.shared.names.topic_number(text))),
            Setting::DefaultLevel | Setting::Level(_) => text
                .trim()
                .parse()
                .map(Value::Level)
                .map_err(|_unread| "a power level is a whole number, such as 50".to_owned()),
            _ => Err("this cannot be written".to_owned()),
        }
    }

    /// The set of rooms whose members `room` lets in now, where its rule is
    /// one that does.
    pub(super) fn lets_in_now(&self, room: u64) -> Option<u64> {
        let named = |facts: &&RoomFacts| facts.room == room;
        let facts = self.everyone.facts.iter().find(named)?;
        let join = Subject {
            setting: Setting::Join,
            only_rooms: false,
        };
        match held_in(facts, join) {
            Held::Is(Value::Join(JoinRule::Restricted | JoinRule::KnockRestricted)) => facts.let_in,
            _ => None,
        }
    }
}

/// A line's name in accessibility IDs and snapshots, which holds nothing
/// another person wrote: a permission Kyubi has no words for goes by its
/// place.
fn line_id(setting: Setting, name: Option<&LevelName>, at: usize) -> String {
    match name {
        Some(name) if level_known(name) => {
            format!("level.{}", level_id(name).unwrap_or_default())
        }
        Some(_) => format!("level.{at}"),
        None => kind_of(setting).map_or("", EditKind::name).to_owned(),
    }
}

impl Workspace {
    /// Has the account's actor read the rooms of page `context` for as long
    /// as the page is shown. While a list of changes is open what is read
    /// waits beside it.
    pub(super) fn read_everyone(&mut self, context: u64, cx: &mut Context<'_, Self>) {
        let shown = self.several.shown.contains(&context);
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        if page.shared.feed.is_some() {
            if page.everyone.review.is_none() && !page.shared.newer.is_empty() {
                page.learn_everyone();
                self.relist_several(context, Side::Everyone, cx);
            }
            return;
        }
        if !shown || page.rooms.is_empty() {
            return;
        }
        let (answers, mut heard) = mpsc::unbounded_channel();
        let command = Command::Moderation(ModerationCommand::FollowSeveral {
            rooms: page.rooms.clone(),
            names: page.shared.names.clone(),
            answers,
        });
        let model = self.accounts.get(page.account).filter(|m| !m.removed);
        if model.is_none_or(|model| model.handle.command(command).is_err()) {
            // The next actor is asked (`several_again`).
            return;
        }
        page.everyone.reading = Reading::Asked;
        page.shared.asking = true;
        page.shared.ended = false;
        page.shared.feed = Some(cx.spawn(async move |this, cx| {
            while let Some(news) = heard.recv().await {
                let told = this.update(cx, |ws, cx| ws.everyone_read(context, news, cx));
                if told.is_err() {
                    return;
                }
            }
            // The actor ended. The task is not its own to drop.
            let _updated = this.update(cx, |ws, cx| {
                if let Some(page) = ws.several.pages.get_mut(&context) {
                    page.everyone.reading = Reading::Not;
                    page.shared.asking = false;
                    page.shared.ended = true;
                    if let Some(feed) = page.shared.feed.take() {
                        feed.detach();
                    }
                    ws.relist_several(context, Side::Everyone, cx);
                }
            });
        }));
    }

    /// The actor read rooms of page `context`.
    fn everyone_read(&mut self, context: u64, news: SeveralRead, cx: &mut Context<'_, Self>) {
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        page.shared.asking = news.asking;
        for read in news.rooms {
            page.shared.newer.retain(|held| held.room != read.room);
            page.shared.newer.push(read);
        }
        if page.everyone.review.is_none() {
            page.everyone.read = true;
            page.learn_everyone();
            self.relist_several(context, Side::Everyone, cx);
        }
    }

    /// Another actor is account `account`'s: the pages shown ask it, once
    /// they show this side.
    pub(in crate::workspace) fn several_again(
        &mut self,
        account: usize,
        cx: &mut Context<'_, Self>,
    ) {
        for context in self.several.shown.clone() {
            if let Some(page) = self.several.pages.get_mut(&context)
                && page.account == account
            {
                page.let_go();
            }
        }
        self.reconcile_several(cx);
    }

    /// A value of either side in words, with the rooms that a join rule lets
    /// the members of in, by name, where `let_in` says which.
    pub(super) fn several_value(
        &self,
        page: &Page,
        setting: Setting,
        value: Value,
        let_in: Option<u64>,
    ) -> String {
        let (Value::Join(rule), Some(set)) = (value, let_in) else {
            return page.value_text(setting, value);
        };
        let (mut names, mut unknown) = (Vec::new(), 0);
        for room in page.shared.names.rooms(set) {
            let known = self.is_space(page.account, room)
                || self
                    .accounts
                    .get(page.account)
                    .is_some_and(|model| Self::timeline_entry(model, room).is_some());
            if known {
                names.push(self.several_name(page.account, room));
            } else {
                unknown += 1;
            }
        }
        let_in_text(rule, &names, unknown)
    }

    /// Sends the changes the user agreed to as one background task, and says
    /// of each what became of it. `false` where the account is not there to
    /// send them.
    pub(super) fn make_everyone(
        &mut self,
        context: u64,
        account: usize,
        agreed: Vec<RoomChanges>,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(page) = self.several.pages.get_mut(&context) else {
            return false;
        };
        let state = &mut page.shared;
        let lines: Vec<Change> = agreed.iter().flat_map(|c| c.lines().to_vec()).collect();
        let steps = lines
            .iter()
            .map(|line| {
                let title = title(&state.names, line.setting, false);
                About::Setting(RoomKey(line.room), title.into())
            })
            .collect();
        let rooms = agreed
            .into_iter()
            .map(|changes| RoomRun {
                warnings: state.warnings.remove(&changes.room()).unwrap_or_default(),
                changes,
            })
            .collect();
        let (mut stopper, stop) = stopper();
        let mut ways = stopper.ways();
        let (answers, mut come) = mpsc::unbounded_channel();
        let command = Command::Moderation(ModerationCommand::EditSeveral {
            rooms,
            names: state.names.clone(),
            stop,
            answers,
        });
        let model = self.accounts.get(account).filter(|m| !m.removed);
        if model.is_none_or(|model| model.handle.command(command).is_err()) {
            return false;
        }
        self.drop_ended_several(context, cx);
        let task = self.begin_task(
            Some(account),
            What::Several(context),
            steps,
            Some(stopper),
            cx,
        );
        if let Some(review) = self
            .several
            .pages
            .get_mut(&context)
            .and_then(|page| page.everyone.review.as_mut())
        {
            review.task = Some(task);
        }
        self.several.pending += 1;
        cx.spawn(async move |this, cx| {
            let mut untold: BTreeSet<usize> = (0..lines.len()).collect();
            loop {
                let next = match &mut ways {
                    Some(ways) => {
                        with_ways(ways, come.recv(), |new| {
                            let _updated =
                                this.update(cx, |this, cx| this.task_ways(task, &new, cx));
                        })
                        .await
                    }
                    None => come.recv().await,
                };
                let Some((at, answer)) = next else {
                    break;
                };
                let Some(line) = lines.get(at) else {
                    continue;
                };
                untold.remove(&at);
                let (told, item) = heard(&answer);
                let why = match &told {
                    Told::Done => None,
                    Told::Not(why) => Some(why.clone()),
                };
                let _updated = this.update(cx, |ws, cx| {
                    ws.task_heard(task, at, item, why, cx);
                    ws.tell_several(context, Side::Everyone, &[*line], &told, cx);
                });
            }
            let _updated = this.update(cx, |ws, cx| {
                ws.task_gone(task, cx);
                let cut: Vec<Change> = untold
                    .iter()
                    .filter_map(|at| lines.get(*at).copied())
                    .collect();
                let told = Told::Not("No answer came: it may not have been changed".to_owned());
                ws.tell_several(context, Side::Everyone, &cut, &told, cx);
                ws.several.pending = ws.several.pending.saturating_sub(1);
                ws.made_several(context, Side::Everyone, cx);
            });
        })
        .detach();
        true
    }

    /// Shows page `context` for what background task left undone: the lines
    /// still hold what was chosen, and the rooms that have it by now are no
    /// change any more. `false` where the page is gone.
    pub(in crate::workspace) fn show_several(
        &mut self,
        context: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(page) = self.several.pages.get_mut(&context) else {
            return false;
        };
        page.side = Side::Everyone;
        page.writing = None;
        let half: &mut Half = &mut page.everyone;
        if half
            .review
            .as_ref()
            .is_some_and(|review| review.stage == Stage::Made)
        {
            half.review = None;
        }
        let edited = !half.edits.is_empty();
        self.open_several_panel(context, window, cx);
        self.read_everyone(context, cx);
        self.relist_several(context, Side::Everyone, cx);
        edited
    }
}
