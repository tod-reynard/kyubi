// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing the settings of several rooms and spaces together: what one line
//! of the page says of them, the list of changes that the user agrees to, and
//! what may still be sent just before each request.
//!
//! Component 175 of [verification.md](../../../docs/verification.md),
//! properties MR-1 to MR-15 (D1020, D1021;
//! [plans/several-rooms-at-once.md](../../../docs/plans/several-rooms-at-once.md)).
//! The shell
//!
//! - reads each room into a [`RoomFacts`], and asks [`state_of`] what a line
//!   of the page says: whether the rooms agree, and which has what;
//! - gives [`plan`] these facts and the edits, and draws the list of changes
//!   from the [`Plan`]. When the user presses the button, that very plan gives
//!   its [`RoomChanges`], one for each room, and nothing else does;
//! - reads the room again just before each of its requests and asks
//!   [`RoomChanges::check`] about all that is left to do there. If one value
//!   is another one by now, nothing more goes to that room. Else there is a
//!   [`Clear`] for the next request, power levels last and all in one;
//! - asks [`moderation`](crate::moderation) for its permit, as for one room,
//!   and puts the two together with [`edit_write`] or [`levels_write`]. A
//!   setting of kyubi's own needs no permit: [`own_write`]. The call that
//!   makes the change takes what these give by value. Where they do not fit,
//!   the room's [`RoomChanges`] come back, to be checked again or told;
//! - says what came of it, `over` or `again`, which gives the room's
//!   [`RoomChanges`] back for the next check.
//!
//! Rooms are the shell's interned keys, never Matrix identifiers, and texts
//! and sets of spaces are numbers that the shell gives them.
use crate::membership::JoinRule;
use crate::moderation::{
    Edit, EditPermit, History, LevelEdit, LevelsPermit, same_history, same_join,
};
#[cfg(verus_only)]
use crate::moderation::{EditModel, LevelsChange, spec_default_level};
use vstd::prelude::*;

verus! {

/// One setting that several rooms can be given together. What each room has
/// for itself (its name, picture and address) is none, and neither is the
/// server access list, which is added to and never replaced.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    /// The topic.
    Topic,
    /// Whether messages are encrypted.
    Encryption,
    /// Who can join.
    Join,
    /// Who can read earlier messages.
    History,
    /// Whether the room is in the homeserver's public list.
    Listed,
    /// The power level of everyone who has none of their own.
    DefaultLevel,
    /// The power level that one permission takes, by the shell's number for
    /// the permission.
    Level(u64),
    /// A setting of kyubi's own, by the shell's number for it.
    Own(u64),
}

/// What a line of the page is about.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Subject {
    /// The setting.
    pub setting: Setting,
    /// Whether only rooms have it and spaces do not. It says so of a
    /// [`Setting::Level`] and of a [`Setting::Own`]; of the others the core
    /// knows it, and this changes nothing.
    pub only_rooms: bool,
}

/// What a room has a setting at. Two values are the same exactly when the page
/// shows them as the same.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Value {
    /// On or off, for [`Setting::Encryption`] and [`Setting::Listed`].
    On(bool),
    /// For [`Setting::Join`].
    Join(JoinRule),
    /// For [`Setting::History`].
    History(History),
    /// For [`Setting::DefaultLevel`] and [`Setting::Level`]: the level that
    /// holds, the default put in where the room names none.
    Level(i64),
    /// The shell's number for any other value: a topic or none, and what a
    /// setting of kyubi's own is at, with one number for "Usual", which is no
    /// value of the room's own.
    Other(u64),
}

/// What is known of a setting in a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// The room, or space, has no such setting.
    Without,
    /// It could not be read, or is not read yet.
    Unread,
    /// It is this.
    Is(Value),
}

/// One setting of a room as it was read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Field {
    /// The setting.
    pub setting: Setting,
    /// What is known of it.
    pub held: Held,
}

/// A room as it was read: at the page, and again just before a request.
pub struct RoomFacts {
    /// The room.
    pub room: u64,
    /// Whether it is a space.
    pub space: bool,
    /// The shell's number for the set of rooms whose members the rule "members
    /// of its spaces" lets in: where the room has such a rule, those it names,
    /// and else the spaces it is in. `None` where the rule names none, or the
    /// account knows no such space.
    pub let_in: Option<u64>,
    /// Its settings. One that is not named here counts as not read.
    pub fields: Vec<Field>,
}

/// A [`RoomFacts`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct RoomModel {
    /// The room.
    pub room: u64,
    /// Whether it is a space.
    pub space: bool,
    /// The set of rooms whose members could be let in.
    pub let_in: Option<u64>,
    /// Its settings.
    pub fields: Seq<Field>,
}

impl View for RoomFacts {
    type V = RoomModel;

    open spec fn view(&self) -> RoomModel {
        RoomModel { room: self.room, space: self.space, let_in: self.let_in, fields: self.fields@ }
    }
}

/// What the user wants a setting to be.
pub struct Edited {
    /// The new value.
    pub new: Value,
    /// The rooms in which the user may set it to that. A room that is not
    /// named here cannot be changed, except for a [`Setting::Own`], which the
    /// user may always change.
    pub allowed: Vec<u64>,
    /// The rooms whose change the user left out of the list.
    pub left_out: Vec<u64>,
}

/// An [`Edited`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct EditedModel {
    /// The new value.
    pub new: Value,
    /// The rooms in which the user may set it to that.
    pub allowed: Seq<u64>,
    /// The rooms whose change the user left out.
    pub left_out: Seq<u64>,
}

impl View for Edited {
    type V = EditedModel;

    open spec fn view(&self) -> EditedModel {
        EditedModel { new: self.new, allowed: self.allowed@, left_out: self.left_out@ }
    }
}

/// One line of the page.
pub struct Row {
    /// What it is about.
    pub subject: Subject,
    /// What the user made of it; `None` where they left the rooms as they are.
    pub edited: Option<Edited>,
}

/// A [`Row`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct RowModel {
    /// What it is about.
    pub subject: Subject,
    /// What the user made of it.
    pub edited: Option<EditedModel>,
}

impl View for Row {
    type V = RowModel;

    open spec fn view(&self) -> RowModel {
        RowModel {
            subject: self.subject,
            edited: match self.edited {
                Some(edited) => Some(edited@),
                None => None,
            },
        }
    }
}

/// What a list of changes was made from.
#[verifier::ext_equal]
pub ghost struct PlanFacts {
    /// The rooms.
    pub rooms: Seq<RoomModel>,
    /// The lines of the page.
    pub rows: Seq<RowModel>,
}

/// The rooms as the specification reads them.
pub open spec fn spec_rooms(rooms: Seq<RoomFacts>) -> Seq<RoomModel> {
    rooms.map_values(|room: RoomFacts| room@)
}

/// The lines of the page as the specification reads them.
pub open spec fn spec_rows(rows: Seq<Row>) -> Seq<RowModel> {
    rows.map_values(|row: Row| row@)
}

/// MR-1. Whether a value is one of this setting's and one that kyubi has a
/// word for. A join rule or history setting that it does not know is none.
pub closed spec fn spec_known(setting: Setting, value: Value) -> bool {
    match (setting, value) {
        (Setting::Topic | Setting::Own(_), Value::Other(_)) => true,
        (Setting::Encryption | Setting::Listed, Value::On(_)) => true,
        (Setting::Join, Value::Join(rule)) => !(rule is Other),
        (Setting::History, Value::History(history)) => !(history is Other),
        (Setting::DefaultLevel | Setting::Level(_), Value::Level(_)) => true,
        _ => false,
    }
}

/// MR-6. Whether a setting can be set to a value at all, in whatever room:
/// it is known, and neither encryption turned off nor the reserved join rule.
pub closed spec fn spec_settable(setting: Setting, value: Value) -> bool {
    &&& spec_known(setting, value)
    &&& !(setting is Encryption && value == Value::On(false))
    &&& value != Value::Join(JoinRule::Private)
}

/// MR-15. Whether spaces have no such setting: encryption, and a power level or
/// a setting of kyubi's own of which the page says so.
pub closed spec fn spec_only_rooms(subject: Subject) -> bool {
    match subject.setting {
        Setting::Encryption => true,
        Setting::Level(_) | Setting::Own(_) => subject.only_rooms,
        Setting::Topic
        | Setting::Join
        | Setting::History
        | Setting::Listed
        | Setting::DefaultLevel => false,
    }
}

/// MR-14. Whether a value is a join rule that lets in the members of some
/// rooms, which it has to name.
pub closed spec fn spec_names_rooms(value: Value) -> bool {
    value matches Value::Join(rule) && (rule is Restricted || rule is KnockRestricted)
}

/// MR-1. What the fields say of a setting: what the first field that names
/// it says, where a value that is not [`spec_known`] was not read, and neither
/// was a setting that no field names.
pub closed spec fn spec_read(fields: Seq<Field>, setting: Setting) -> Held
    decreases fields.len(),
{
    if fields.len() == 0 {
        Held::Unread
    } else if fields[0].setting != setting {
        spec_read(fields.drop_first(), setting)
    } else {
        match fields[0].held {
            Held::Is(value) => if spec_known(setting, value) {
                Held::Is(value)
            } else {
                Held::Unread
            },
            other => other,
        }
    }
}

/// MR-1 and MR-15. What is known of a setting in a room: a space has none that
/// only rooms have, whatever its fields say.
pub closed spec fn spec_held(room: RoomModel, subject: Subject) -> Held {
    if room.space && spec_only_rooms(subject) {
        Held::Without
    } else {
        spec_read(room.fields, subject.setting)
    }
}

/// MR-15, in other words: the room is a space, and the setting is one that
/// spaces do not have.
pub open spec fn spec_not_for(room: RoomModel, subject: Subject) -> bool {
    &&& room.space
    &&& {
        ||| subject.setting is Encryption
        ||| subject.only_rooms && (subject.setting is Level || subject.setting is Own)
    }
}

/// Whether the field at `at` is the first that names the setting.
pub open spec fn spec_first_field(fields: Seq<Field>, setting: Setting, at: int) -> bool {
    &&& 0 <= at < fields.len()
    &&& fields[at].setting == setting
    &&& forall|before: int| 0 <= before < at ==> (#[trigger] fields[before]).setting != setting
}

/// Whether the room at `at` is not named before. Of a room that is named
/// twice the first counts.
pub open spec fn spec_first_room(rooms: Seq<RoomModel>, at: int) -> bool {
    &&& 0 <= at < rooms.len()
    &&& forall|before: int| 0 <= before < at ==> (#[trigger] rooms[before]).room != rooms[at].room
}

/// Whether a room is among these.
pub open spec fn spec_names_room(rooms: Seq<RoomModel>, room: u64) -> bool {
    exists|i: int| #[trigger] spec_first_room(rooms, i) && rooms[i].room == room
}

/// Whether the line at `at` is the first of its setting. Of a setting that has
/// two lines the first counts.
pub open spec fn spec_first_row(rows: Seq<RowModel>, at: int) -> bool {
    &&& 0 <= at < rows.len()
    &&& forall|before: int|
        0 <= before < at ==> (#[trigger] rows[before]).subject.setting != rows[at].subject.setting
}

/// MR-3. The rooms of which a setting is known to be this, each once, in their
/// order.
pub closed spec fn spec_rooms_with(rooms: Seq<RoomModel>, subject: Subject, held: Held) -> Seq<u64>
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_rooms_with(rooms.drop_last(), subject, held);
        if spec_first_room(rooms, rooms.len() - 1) && spec_held(rooms.last(), subject) == held {
            before.push(rooms.last().room)
        } else {
            before
        }
    }
}

/// MR-3. The values the rooms have a setting at, each once, in the order of
/// the first room that has it.
pub closed spec fn spec_values(rooms: Seq<RoomModel>, subject: Subject) -> Seq<Value>
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_values(rooms.drop_last(), subject);
        match spec_held(rooms.last(), subject) {
            Held::Is(value) => if spec_first_room(rooms, rooms.len() - 1) && !before.contains(
                value,
            ) {
                before.push(value)
            } else {
                before
            },
            _ => before,
        }
    }
}

/// MR-2. Whether the rooms that have a setting agree, by the values there are
/// and the rooms that could not be read.
pub closed spec fn spec_agreement(values: Seq<Value>, unread: Seq<u64>) -> Agreement {
    if values.len() > 1 {
        Agreement::Different
    } else if unread.len() > 0 {
        Agreement::Unclear
    } else if values.len() == 1 {
        Agreement::Same(values[0])
    } else {
        Agreement::Nowhere
    }
}

/// MR-2 and MR-3. What a line of the page says of the rooms.
pub closed spec fn spec_state(rooms: Seq<RoomModel>, subject: Subject) -> StateModel {
    let values = spec_values(rooms, subject);
    let unread = spec_rooms_with(rooms, subject, Held::Unread);
    StateModel {
        agreement: spec_agreement(values, unread),
        groups: values.map_values(
            |value: Value|
                GroupModel { value, rooms: spec_rooms_with(rooms, subject, Held::Is(value)) },
        ),
        unread,
        without: spec_rooms_with(rooms, subject, Held::Without),
    }
}

/// MR-2, in the terms of the rooms: some room has the setting at this value,
/// and every other one has it at the same or has no such setting.
pub open spec fn spec_all_have(rooms: Seq<RoomModel>, subject: Subject, value: Value) -> bool {
    &&& exists|i: int| #[trigger]
        spec_first_room(rooms, i) && spec_held(rooms[i], subject) == Held::Is(value)
    &&& forall|i: int| #[trigger]
        spec_first_room(rooms, i) ==> {
            ||| spec_held(rooms[i], subject) == Held::Is(value)
            ||| spec_held(rooms[i], subject) is Without
        }
}

/// MR-2, in the terms of the rooms: two of them were read and differ.
pub open spec fn spec_two_differ(rooms: Seq<RoomModel>, subject: Subject) -> bool {
    exists|i: int, j: int|
        #![trigger spec_first_room(rooms, i), spec_first_room(rooms, j)]
        spec_first_room(rooms, i) && spec_first_room(rooms, j) && spec_held(rooms[i], subject) is Is
            && spec_held(rooms[j], subject) is Is && spec_held(rooms[i], subject) != spec_held(
            rooms[j],
            subject,
        )
}

/// MR-3, in the terms of the rooms: a list holds exactly the rooms of which
/// the setting is known to be this, in their order, and so each once.
pub open spec fn spec_lists_rooms(
    list: Seq<u64>,
    rooms: Seq<RoomModel>,
    subject: Subject,
    held: Held,
) -> bool {
    &&& forall|i: int| #[trigger]
        spec_first_room(rooms, i) ==> (list.contains(rooms[i].room) <==> spec_held(
            rooms[i],
            subject,
        ) == held)
    &&& forall|k: int| 0 <= k < list.len() ==> spec_names_room(rooms, #[trigger] list[k])
    &&& forall|k: int, l: int, i: int, j: int|
        #![trigger list[k], list[l], spec_first_room(rooms, i), spec_first_room(rooms, j)]
        0 <= k < l < list.len() && spec_first_room(rooms, i) && spec_first_room(rooms, j)
            && rooms[i].room == list[k] && rooms[j].room == list[l] ==> i < j
}

/// MR-5. Whether the user may set a setting to the new value in a room: a
/// setting of kyubi's own always, and another where the shell says so.
pub closed spec fn spec_may(setting: Setting, edited: EditedModel, room: u64) -> bool {
    setting is Own || edited.allowed.contains(room)
}

/// MR-5, MR-6 and MR-14. What becomes of an edited setting in a room: the
/// first of these reasons that holds, and a change where none does.
pub closed spec fn spec_fate(room: RoomModel, subject: Subject, edited: EditedModel) -> Fate {
    match spec_held(room, subject) {
        Held::Without => Fate::Without,
        Held::Unread => Fate::Cannot(Why::Unread),
        Held::Is(old) => if old == edited.new {
            Fate::Same
        } else if !spec_settable(subject.setting, edited.new) {
            Fate::Cannot(Why::Unsettable)
        } else if spec_names_rooms(edited.new) && room.let_in is None {
            if spec_names_rooms(old) {
                Fate::Cannot(Why::NamesNone)
            } else {
                Fate::Cannot(Why::NoSpace)
            }
        } else if !spec_may(subject.setting, edited, room.room) {
            Fate::Cannot(Why::Forbidden)
        } else if edited.left_out.contains(room.room) {
            Fate::LeftOut
        } else {
            Fate::Change
        },
    }
}

/// MR-5. One room and one edited setting in the list of changes.
pub closed spec fn spec_pair(room: RoomModel, subject: Subject, edited: EditedModel) -> Pair {
    Pair {
        room: room.room,
        space: room.space,
        setting: subject.setting,
        old: match spec_held(room, subject) {
            Held::Is(old) => Some(old),
            _ => None,
        },
        new: edited.new,
        let_in: if spec_names_rooms(edited.new) {
            room.let_in
        } else {
            None
        },
        fate: spec_fate(room, subject, edited),
    }
}

/// MR-4. What the list says of one edited setting: each room once, in their
/// order.
pub closed spec fn spec_row_pairs(
    rooms: Seq<RoomModel>,
    subject: Subject,
    edited: EditedModel,
) -> Seq<Pair>
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_row_pairs(rooms.drop_last(), subject, edited);
        if spec_first_room(rooms, rooms.len() - 1) {
            before.push(spec_pair(rooms.last(), subject, edited))
        } else {
            before
        }
    }
}

/// MR-4. The list of changes: the edited settings in the order of the page,
/// and under each the rooms.
pub closed spec fn spec_pairs(rooms: Seq<RoomModel>, rows: Seq<RowModel>) -> Seq<Pair>
    decreases rows.len(),
{
    if rows.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_pairs(rooms, rows.drop_last());
        match rows.last().edited {
            Some(edited) => if spec_first_row(rows, rows.len() - 1) {
                before + spec_row_pairs(rooms, rows.last().subject, edited)
            } else {
                before
            },
            None => before,
        }
    }
}

/// MR-4, in the terms of the page: a pair is of the room at `i` and of the
/// setting at `j`, which the user edited.
pub open spec fn spec_is_of(facts: PlanFacts, pair: Pair, i: int, j: int) -> bool {
    &&& spec_first_room(facts.rooms, i)
    &&& spec_first_row(facts.rows, j)
    &&& facts.rows[j].edited is Some
    &&& pair.room == facts.rooms[i].room
    &&& pair.setting == facts.rows[j].subject.setting
}

/// MR-4, in the terms of the page: a pair is of some room and of some setting
/// that the user edited.
pub open spec fn spec_is_of_page(facts: PlanFacts, pair: Pair) -> bool {
    exists|i: int, j: int| #[trigger] spec_is_of(facts, pair, i, j)
}

/// MR-4, in the terms of the page: the list holds one pair for every room and
/// every edited setting and no other, settings in their order and under each
/// the rooms in theirs.
pub open spec fn spec_covers(facts: PlanFacts, pairs: Seq<Pair>) -> bool {
    &&& forall|k: int| 0 <= k < pairs.len() ==> spec_is_of_page(facts, #[trigger] pairs[k])
    &&& forall|i: int, j: int|
        #![trigger spec_first_room(facts.rooms, i), spec_first_row(facts.rows, j)]
        spec_first_room(facts.rooms, i) && spec_first_row(facts.rows, j)
            && facts.rows[j].edited is Some ==> exists|k: int|
            0 <= k < pairs.len() && spec_is_of(facts, #[trigger] pairs[k], i, j)
    &&& forall|k: int, l: int, i: int, j: int, m: int, n: int|
        #![trigger spec_is_of(facts, pairs[k], i, j), spec_is_of(facts, pairs[l], m, n)]
        0 <= k < l < pairs.len() && spec_is_of(facts, pairs[k], i, j) && spec_is_of(
            facts,
            pairs[l],
            m,
            n,
        ) ==> j < n || j == n && i < m
}

/// MR-5, each answer exactly where it is due: what a pair says of a room of
/// which the setting is `held`, where the user wants it `edited`.
pub open spec fn spec_judged(room: RoomModel, held: Held, edited: EditedModel, pair: Pair) -> bool {
    let differs = held is Is && held->Is_0 != edited.new;
    let settable = spec_settable(pair.setting, edited.new);
    let members = edited.new == Value::Join(JoinRule::Restricted) || edited.new == Value::Join(
        JoinRule::KnockRestricted,
    );
    let nobody = members && room.let_in is None;
    let names_none = held == Held::Is(Value::Join(JoinRule::Restricted)) || held == Held::Is(
        Value::Join(JoinRule::KnockRestricted),
    );
    let allowed = pair.setting is Own || edited.allowed.contains(room.room);
    let left_out = edited.left_out.contains(room.room);
    &&& pair.space == room.space
    &&& pair.new == edited.new
    &&& pair.old is Some <==> held is Is
    &&& held is Is ==> pair.old == Some(held->Is_0)
    &&& members ==> pair.let_in == room.let_in
    &&& !members ==> pair.let_in is None
    &&& pair.fate is Without <==> held is Without
    &&& pair.fate == Fate::Cannot(Why::Unread) <==> held is Unread
    &&& pair.fate is Same <==> held == Held::Is(edited.new)
    &&& pair.fate == Fate::Cannot(Why::Unsettable) <==> differs && !settable
    &&& pair.fate == Fate::Cannot(Why::NoSpace) <==> differs && settable && nobody && !names_none
    &&& pair.fate == Fate::Cannot(Why::NamesNone) <==> differs && settable && nobody && names_none
    &&& pair.fate == Fate::Cannot(Why::Forbidden) <==> differs && settable && !nobody && !allowed
    &&& pair.fate is LeftOut <==> differs && settable && !nobody && allowed && left_out
    &&& pair.fate is Change <==> differs && settable && !nobody && allowed && !left_out
}

/// MR-8. The changes in a list, in its order.
pub closed spec fn spec_changes(pairs: Seq<Pair>) -> Seq<Line>
    decreases pairs.len(),
{
    if pairs.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_changes(pairs.drop_last());
        let last = pairs.last();
        match (last.fate, last.old) {
            (Fate::Change, Some(old)) => before.push(
                Line {
                    room: last.room,
                    setting: last.setting,
                    old,
                    new: last.new,
                    let_in: last.let_in,
                },
            ),
            _ => before,
        }
    }
}

/// MR-7. How many rooms the changes are in, or how many spaces, each counted
/// once.
pub closed spec fn spec_changed(pairs: Seq<Pair>, space: bool) -> nat {
    pairs.filter(
        |pair: Pair| pair.fate is Change && pair.old is Some && pair.space == space,
    ).map_values(|pair: Pair| pair.room).to_set().len()
}

/// MR-7, by a list: it names each room, or each space, that has a change once,
/// and no other.
pub open spec fn spec_names_changed(list: Seq<u64>, pairs: Seq<Pair>, space: bool) -> bool {
    &&& list.no_duplicates()
    &&& forall|room: u64| #[trigger]
        list.contains(room) <==> exists|k: int|
            0 <= k < pairs.len() && (#[trigger] pairs[k]).room == room && pairs[k].space == space
                && pairs[k].fate is Change
}

/// MR-8. Whether the list of changes made from these facts holds this line as
/// a change.
pub closed spec fn spec_listed(facts: PlanFacts, line: Line) -> bool {
    spec_changes(spec_pairs(facts.rooms, facts.rows)).contains(line)
}

/// MR-8, in the terms of the page: the user edited this setting to this value,
/// the room had another one, which was read, the user may change it there and
/// did not leave the room out; and a rule that lets in the members of its
/// spaces has some, and the line says which.
pub open spec fn spec_asked_for(facts: PlanFacts, line: Line) -> bool {
    exists|i: int, j: int|
        #![trigger spec_first_room(facts.rooms, i), spec_first_row(facts.rows, j)]
        spec_first_room(facts.rooms, i) && spec_first_row(facts.rows, j) && {
            &&& facts.rooms[i].room == line.room
            &&& facts.rows[j].subject.setting == line.setting
            &&& spec_held(facts.rooms[i], facts.rows[j].subject) == Held::Is(line.old)
            &&& line.old != line.new
            &&& spec_settable(line.setting, line.new)
            &&& facts.rows[j].edited is Some
            &&& facts.rows[j].edited->0.new == line.new
            &&& line.setting is Own || facts.rows[j].edited->0.allowed.contains(line.room)
            &&& !facts.rows[j].edited->0.left_out.contains(line.room)
            &&& if line.new == Value::Join(JoinRule::Restricted) || line.new == Value::Join(
                JoinRule::KnockRestricted,
            ) {
                line.let_in is Some && line.let_in == facts.rooms[i].let_in
            } else {
                line.let_in is None
            }
        }
}

/// MR-8. Whether a pair is shown as this change.
pub open spec fn spec_is_shown(pair: Pair, line: Line) -> bool {
    &&& pair.fate is Change
    &&& pair.room == line.room
    &&& pair.setting == line.setting
    &&& pair.old == Some(line.old)
    &&& pair.new == line.new
    &&& pair.let_in == line.let_in
}

/// MR-8, by the pairs: the list shows this change.
pub open spec fn spec_shows(pairs: Seq<Pair>, line: Line) -> bool {
    exists|k: int| 0 <= k < pairs.len() && spec_is_shown(#[trigger] pairs[k], line)
}

/// MR-13. Whether a setting is one of a room's power levels, which are all in
/// one state event.
pub open spec fn spec_is_level(setting: Setting) -> bool {
    setting is DefaultLevel || setting is Level
}

/// MR-13. When a room's change of this setting is made: the power levels
/// last, and the default one before the others, as moderation judges them.
pub closed spec fn spec_rank(setting: Setting) -> int {
    match setting {
        Setting::DefaultLevel => 1,
        Setting::Level(_) => 2,
        _ => 0,
    }
}

/// MR-13. The changes of a room that have one [`spec_rank`], in their order.
pub closed spec fn spec_ranked(changes: Seq<Line>, room: u64, rank: int) -> Seq<Line> {
    changes.filter(|line: Line| line.room == room && spec_rank(line.setting) == rank)
}

/// MR-8. The changes of a room, in the order they are made.
pub closed spec fn spec_room_lines(changes: Seq<Line>, room: u64) -> Seq<Line> {
    spec_ranked(changes, room, 0) + spec_ranked(changes, room, 1) + spec_ranked(changes, room, 2)
}

/// MR-8. The changes by room: the rooms that have one, each once, in their
/// order.
pub closed spec fn spec_groups(rooms: Seq<RoomModel>, changes: Seq<Line>) -> Seq<RoomLines>
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_groups(rooms.drop_last(), changes);
        let room = rooms.last().room;
        let lines = spec_room_lines(changes, room);
        if spec_first_room(rooms, rooms.len() - 1) && lines.len() > 0 {
            before.push(RoomLines { room, lines })
        } else {
            before
        }
    }
}

/// MR-13, in the terms of the lines: no setting has two, no power level comes
/// before another setting, and none before the default one.
pub open spec fn spec_in_order(lines: Seq<Line>) -> bool {
    forall|k: int, l: int|
        #![trigger lines[k], lines[l]]
        0 <= k < l < lines.len() ==> {
            &&& lines[k].setting != lines[l].setting
            &&& spec_is_level(lines[k].setting) ==> spec_is_level(lines[l].setting)
            &&& !(lines[l].setting is DefaultLevel && spec_is_level(lines[k].setting))
        }
}

/// MR-8, in the terms of the lines: every room has one group, which has
/// changes, all of them its own and in the order they are made.
pub open spec fn spec_by_room(groups: Seq<RoomLines>) -> bool {
    &&& forall|g: int|
        0 <= g < groups.len() ==> (#[trigger] groups[g]).lines.len() > 0 && spec_in_order(
            groups[g].lines,
        )
    &&& forall|g: int, k: int|
        0 <= g < groups.len() && 0 <= k < groups[g].lines.len() ==> (
        #[trigger] groups[g].lines[k]).room == groups[g].room
    &&& forall|g: int, h: int|
        #![trigger groups[g], groups[h]]
        0 <= g < h < groups.len() ==> groups[g].room != groups[h].room
}

/// MR-8. Whether some group has this line.
pub open spec fn spec_in_a_group(groups: Seq<RoomLines>, line: Line) -> bool {
    exists|g: int| 0 <= g < groups.len() && (#[trigger] groups[g]).lines.contains(line)
}

/// MR-8. What holds of every [`RoomChanges`]: its lines are changes of its room
/// in the list made from these facts, in the order they are made.
pub closed spec fn spec_left(facts: PlanFacts, group: RoomLines) -> bool {
    &&& forall|k: int|
        0 <= k < group.lines.len() ==> (#[trigger] group.lines[k]).room == group.room
            && spec_listed(facts, group.lines[k])
    &&& spec_in_order(group.lines)
}

/// MR-9. What is known of a setting, by a room that was just read. Another
/// room than the one it is about says nothing of it.
pub open spec fn spec_now(room: u64, setting: Setting, now: RoomModel) -> Held {
    if now.room == room {
        spec_held(now, Subject { setting, only_rooms: false })
    } else {
        Held::Unread
    }
}

/// MR-9 and MR-14. What has become of a line's value by the time of a request.
/// A rule that lets in the members of other spaces than the list named is
/// neither done nor as it was shown.
pub closed spec fn spec_standing(line: Line, now: RoomModel) -> Standing {
    match spec_now(line.room, line.setting, now) {
        Held::Is(value) => if value != line.new && value != line.old {
            Standing::Stopped(Stop::Another)
        } else if spec_names_rooms(line.new) && now.let_in != line.let_in {
            Standing::Stopped(Stop::Spaces)
        } else if value == line.new {
            Standing::Done
        } else {
            Standing::AsShown
        },
        Held::Without => Standing::Stopped(Stop::Another),
        Held::Unread => Standing::Stopped(Stop::Unread),
    }
}

/// MR-9. The first line that stops its room, and why.
pub closed spec fn spec_first_stop(lines: Seq<Line>, now: RoomModel) -> Option<(Line, Stop)>
    decreases lines.len(),
{
    if lines.len() == 0 {
        None
    } else {
        match spec_standing(lines[0], now) {
            Standing::Stopped(why) => Some((lines[0], why)),
            _ => spec_first_stop(lines.drop_first(), now),
        }
    }
}

/// MR-13. How many of these lines the next request is for: all, where only
/// power levels are left, and else the first.
pub closed spec fn spec_next(lines: Seq<Line>) -> int {
    if lines.len() > 0 && spec_rank(lines[0].setting) == 0 {
        1
    } else {
        lines.len() as int
    }
}

/// MR-9 and MR-13. What all that is left to do in a room leads to just before
/// its next request.
pub closed spec fn spec_check(group: RoomLines, now: RoomModel) -> CheckedModel {
    let left = group.lines.filter(|line: Line| !(spec_standing(line, now) is Done));
    CheckedModel {
        done: group.lines.filter(|line: Line| spec_standing(line, now) is Done),
        next: if left.len() == 0 {
            NextModel::Over
        } else {
            match spec_first_stop(left, now) {
                Some((line, why)) => NextModel::Stop { line, why, left },
                None => NextModel::Go {
                    lines: left.take(spec_next(left)),
                    rest: left.skip(spec_next(left)),
                },
            }
        },
    }
}

/// MR-14, in the terms of the reading: the line names no spaces, or the room's
/// are still those it names.
pub open spec fn spec_same_spaces(line: Line, now: RoomModel) -> bool {
    line.let_in is None || now.let_in == line.let_in
}

/// MR-9, in the terms of the reading: a line that stops its room. The room has
/// neither the value that was shown nor the new one, or it could not be read;
/// or the line names other spaces than the room's, whichever of the two values
/// the room has.
pub open spec fn spec_in_the_way(line: Line, now: RoomModel) -> bool {
    match spec_now(line.room, line.setting, now) {
        Held::Is(value) => value != line.new && value != line.old || !spec_same_spaces(line, now),
        Held::Without => true,
        Held::Unread => true,
    }
}

/// MR-9, in the terms of the reading: each reason exactly where it is due, for
/// a line that stops its room.
pub open spec fn spec_stopped_for(line: Line, now: RoomModel, why: Stop) -> bool {
    let held = spec_now(line.room, line.setting, now);
    &&& why is Unread <==> held is Unread
    &&& why is Spaces <==> held == Held::Is(line.old) || held == Held::Is(line.new)
    &&& why is Another <==> held is Without || held is Is && held != Held::Is(line.old) && held
        != Held::Is(line.new)
}

/// MR-9, in the terms of the reading: the line at `at` stops its room, and
/// none before it does.
pub open spec fn spec_stops_first(lines: Seq<Line>, now: RoomModel, at: int) -> bool {
    &&& 0 <= at < lines.len()
    &&& spec_in_the_way(lines[at], now)
    &&& forall|before: int| 0 <= before < at ==> !spec_in_the_way(#[trigger] lines[before], now)
}

/// MR-13, in the terms of the lines: what one request is for, where `rest` is
/// left to do after it. One setting that is no power level; or power levels,
/// and then nothing is left.
pub open spec fn spec_one_request(lines: Seq<Line>, rest: Seq<Line>) -> bool {
    ||| lines.len() == 1 && !spec_is_level(lines[0].setting)
    ||| {
        &&& lines.len() > 0
        &&& rest.len() == 0
        &&& forall|k: int| 0 <= k < lines.len() ==> spec_is_level((#[trigger] lines[k]).setting)
    }
}

/// MR-9 and MR-13. What holds of every [`Clear`]: all that was left to do in
/// the room stood in the list made from these facts, and the room, read again,
/// still had what was shown for each of it; and the lines are one request.
pub closed spec fn spec_cleared(
    facts: PlanFacts,
    now: RoomModel,
    request: RoomLines,
    rest: Seq<Line>,
    default: Held,
) -> bool {
    &&& spec_left(facts, RoomLines { room: request.room, lines: request.lines + rest })
    &&& forall|k: int|
        0 <= k < request.lines.len() ==> spec_standing(#[trigger] request.lines[k], now) is AsShown
    &&& forall|k: int| 0 <= k < rest.len() ==> spec_standing(#[trigger] rest[k], now) is AsShown
    &&& spec_one_request(request.lines, rest)
    &&& default == spec_now(request.room, Setting::DefaultLevel, now)
}

/// MR-10. What [`moderation`](crate::moderation) calls the edit that sets a
/// setting to a value; `None` for power levels, which are edited together, for
/// kyubi's own settings, and where the two do not fit.
pub closed spec fn spec_edit(setting: Setting, value: Value) -> Option<Edit> {
    match (setting, value) {
        (Setting::Topic, Value::Other(_)) => Some(Edit::Topic),
        (Setting::Encryption, Value::On(true)) => Some(Edit::Encrypt),
        (Setting::Join, Value::Join(rule)) => Some(Edit::Join(rule)),
        (Setting::History, Value::History(history)) => Some(Edit::History(history)),
        (Setting::Listed, Value::On(listed)) => Some(Edit::Listed(listed)),
        _ => None,
    }
}

/// MR-10. Whether a permit is for the one line of a request, in its room.
pub closed spec fn spec_edit_fits(request: RoomLines, permit: EditModel) -> bool {
    &&& permit.room == request.room
    &&& request.lines.len() == 1
    &&& spec_edit(request.lines[0].setting, request.lines[0].new) == Some(permit.edit)
}

/// MR-10, edit by edit: what a line says where an edit of moderation's is what
/// it leads to.
pub open spec fn spec_says(edit: Edit, setting: Setting, new: Value) -> bool {
    match edit {
        Edit::Name => false,
        Edit::Topic => setting is Topic && new is Other,
        Edit::Encrypt => setting is Encryption && new == Value::On(true),
        Edit::Join(rule) => setting is Join && new == Value::Join(rule),
        Edit::History(history) => setting is History && new == Value::History(history),
        Edit::Listed(listed) => setting is Listed && new == Value::On(listed),
    }
}

/// MR-11. Whether an entry of the power levels was judged as a line says: from
/// the level that was shown, where the room has an entry, to the one agreed to.
pub closed spec fn spec_level_fits(line: Line, edit: LevelEdit) -> bool {
    &&& line.new is Level && edit.new == Some(line.new->Level_0)
    &&& edit.old matches Some(old) ==> line.old == Value::Level(old)
}

/// MR-11. Whether a permit for an edit of power levels is for what the lines
/// say, all of them power levels of its room and the default one first:
/// `users_default` for that one, and the other edits for the others, each at
/// its place. `default` is the default level as it was just read.
pub closed spec fn spec_levels_fit(
    request: RoomLines,
    default: Held,
    permit: LevelsChange,
) -> bool {
    let lines = request.lines;
    let first: int = if lines.len() > 0 && lines[0].setting is DefaultLevel {
        1
    } else {
        0
    };
    &&& permit.room == request.room
    &&& lines.len() > 0
    &&& default == Held::Is(Value::Level(spec_default_level(permit.default.old)))
    &&& if first == 1 {
        &&& spec_level_fits(lines[0], permit.default)
        &&& lines[0].old == Value::Level(spec_default_level(permit.default.old))
    } else {
        permit.default.old == permit.default.new
    }
    &&& lines.len() == first + permit.edits.len()
    &&& forall|k: int|
        first <= k < lines.len() ==> (#[trigger] lines[k]).setting is Level && spec_level_fits(
            lines[k],
            permit.edits[k - first],
        )
}

/// Whether the rooms that have a setting agree on it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Agreement {
    /// All that have it have this value, and all were read.
    Same(Value),
    /// Two of them have different values, whether or not all were read.
    Different,
    /// No two are known to differ, and at least one could not be read.
    Unclear,
    /// None of the rooms has such a setting.
    Nowhere,
}

/// The rooms that have a setting at one value.
pub struct Group {
    /// The value.
    pub value: Value,
    /// The rooms, in their order.
    pub rooms: Vec<u64>,
}

/// A [`Group`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct GroupModel {
    /// The value.
    pub value: Value,
    /// The rooms.
    pub rooms: Seq<u64>,
}

impl View for Group {
    type V = GroupModel;

    open spec fn view(&self) -> GroupModel {
        GroupModel { value: self.value, rooms: self.rooms@ }
    }
}

/// What a line of the page says of the rooms before it is edited.
pub struct SettingState {
    /// Whether they agree.
    pub agreement: Agreement,
    /// Which value which rooms have.
    pub groups: Vec<Group>,
    /// The rooms of which it could not be read.
    pub unread: Vec<u64>,
    /// The rooms that have no such setting.
    pub without: Vec<u64>,
}

/// A [`SettingState`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct StateModel {
    /// Whether they agree.
    pub agreement: Agreement,
    /// Which value which rooms have.
    pub groups: Seq<GroupModel>,
    /// The rooms of which it could not be read.
    pub unread: Seq<u64>,
    /// The rooms that have no such setting.
    pub without: Seq<u64>,
}

impl View for SettingState {
    type V = StateModel;

    open spec fn view(&self) -> StateModel {
        StateModel {
            agreement: self.agreement,
            groups: self.groups@.map_values(|group: Group| group@),
            unread: self.unread@,
            without: self.without@,
        }
    }
}

/// Why an edited setting cannot be changed in a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// What it is now could not be read, so nobody could be shown what would
    /// be replaced.
    Unread,
    /// No room can be given this value, such as encryption turned off.
    Unsettable,
    /// The rule lets in the members of the room's spaces, and the account
    /// knows of none.
    NoSpace,
    /// The rule lets in the members of rooms, as the room's rule does already,
    /// but that one names no room, so nobody can be shown whom it would let in.
    NamesNone,
    /// The user may not set it to this there.
    Forbidden,
}

/// What becomes of one edited setting in one room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    /// It is changed.
    Change,
    /// It would be changed, and the user left it out.
    LeftOut,
    /// It has the new value already.
    Same,
    /// It cannot be changed.
    Cannot(Why),
    /// The room has no such setting.
    Without,
}

/// One room and one edited setting in the list of changes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Pair {
    /// The room.
    pub room: u64,
    /// Whether it is a space. What a space has a [`Setting::Own`] at also
    /// counts for the rooms in it that have no value of their own, which the
    /// page has to say.
    pub space: bool,
    /// The setting.
    pub setting: Setting,
    /// What the room has it at; `None` where that is not read, or the room has
    /// no such setting.
    pub old: Option<Value>,
    /// What the user wants it to be.
    pub new: Value,
    /// Where the new value lets in the members of the room's spaces, the
    /// number of that set, by [`RoomFacts::let_in`].
    pub let_in: Option<u64>,
    /// What becomes of it.
    pub fate: Fate,
}

/// One change: a room, a setting, the value that was shown and the new one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Line {
    /// The room.
    pub room: u64,
    /// The setting.
    pub setting: Setting,
    /// What the room had it at when the list was made.
    pub old: Value,
    /// What it becomes.
    pub new: Value,
    /// Where the new value lets in the members of the room's spaces, the
    /// number of the set that was shown. These are the rooms to name.
    pub let_in: Option<u64>,
}

/// Some changes of one room, as the specification reads them.
#[verifier::ext_equal]
pub ghost struct RoomLines {
    /// The room.
    pub room: u64,
    /// The changes, in the order they are made.
    pub lines: Seq<Line>,
}

/// The changes by room, as the specification reads them.
pub open spec fn spec_room_changes(groups: Seq<RoomChanges>) -> Seq<RoomLines> {
    groups.map_values(|group: RoomChanges| group@)
}

/// The changes that the user agreed to for one room and that are still to be
/// made. Its fields are private and it cannot be copied: the first comes from
/// [`Plan::agreed`], and after a request the next one from what the request
/// was made with, without its lines. It is no permission yet;
/// [`RoomChanges::check`] says whether the next request may still be made.
pub struct RoomChanges {
    /// The room.
    room: u64,
    /// The changes, in the order they are made.
    lines: Vec<Line>,
    /// What the list was made from. It is ghost state, erased from the built
    /// code; the underscore tells rustc the field is unread there on purpose.
    _facts: Ghost<PlanFacts>,
}

impl View for RoomChanges {
    type V = RoomLines;

    closed spec fn view(&self) -> RoomLines {
        RoomLines { room: self.room, lines: self.lines@ }
    }
}

impl RoomChanges {
    /// What the list these changes stood in was made from.
    pub closed spec fn listed_from(self) -> PlanFacts {
        self._facts@
    }

    /// MR-8 and MR-13. The list made from these facts has these changes, all
    /// of this room, power levels last.
    #[verifier::type_invariant]
    spec fn stood_in_a_list(self) -> bool {
        spec_left(self._facts@, self@)
    }

    /// The room.
    pub fn room(&self) -> (room: u64)
        ensures
            room == self@.room,
    {
        self.room
    }

    /// What is still to be done there, in the order it is made.
    ///
    /// MR-8: the changes satisfy their invariant.
    pub fn lines(&self) -> (lines: &[Line])
        ensures
            lines@ == self@.lines,
            spec_left(self.listed_from(), self@),
            spec_in_order(lines@),
    {
        proof {
            use_type_invariant(self);
        }
        self.lines.as_slice()
    }

    /// Decides, just before the room's next request, whether it may still be
    /// made. `now` is the room as it was just read, with every setting of the
    /// lines that are left and its default level. Whether the user still has
    /// the power there, and is in the room, is
    /// [`moderation`](crate::moderation)'s to say.
    ///
    /// - MR-9: a line whose value is the new one already is done and stops
    ///   nothing (but see MR-14). If of any other one the value is not the one
    ///   the list showed, nothing more goes to this room, and the first such
    ///   line is named. Facts of another room say nothing of this one.
    /// - MR-13: else the next request may go. It is for one setting, or, once
    ///   nothing else is left, for all of the room's power levels.
    /// - MR-14: a rule that lets in the members of its spaces was agreed to for
    ///   those that were shown. If they are others by now, the room is left
    ///   alone too, also where it has the new rule already: that one lets in
    ///   others than the list named, so it is not done.
    /// - MR-12: the function has no precondition and never panics.
    pub fn check(self, now: &RoomFacts) -> (checked: Checked)
        ensures
            checked@ == spec_check(self@, now@),
            // MR-9, line by line: what is done.
            forall|line: Line| #[trigger]
                checked.done@.contains(line) <==> self@.lines.contains(line) && spec_now(
                    self@.room,
                    line.setting,
                    now@,
                ) == Held::Is(line.new) && spec_same_spaces(line, now@),
            // Each answer exactly where it is due.
            checked.next is Over <==> forall|k: int|
                0 <= k < self@.lines.len() ==> spec_now(
                    self@.room,
                    (#[trigger] self@.lines[k]).setting,
                    now@,
                ) == Held::Is(self@.lines[k].new) && spec_same_spaces(self@.lines[k], now@),
            checked.next is Stop <==> exists|k: int|
                0 <= k < self@.lines.len() && spec_in_the_way(#[trigger] self@.lines[k], now@),
            // The first line in the way, and all that is not done with it.
            checked.next matches Next::Stop(halt) ==> {
                &&& exists|k: int| #[trigger]
                    spec_stops_first(self@.lines, now@, k) && halt.line == self@.lines[k]
                &&& spec_stopped_for(halt.line, now@, halt.why)
                &&& forall|line: Line| #[trigger]
                    halt.left@.contains(line) <==> self@.lines.contains(line)
                        && !checked.done@.contains(line)
            },
            // All that is not done has the value that was shown, and is in the
            // next request or after it.
            checked.next matches Next::Go(clear) ==> {
                &&& clear@.room == self@.room
                &&& clear.listed_from() == self.listed_from()
                &&& clear.read_again() == now@
                &&& spec_one_request(clear@.lines, clear.rest())
                &&& spec_in_order(clear@.lines + clear.rest())
                &&& forall|line: Line| #[trigger]
                    (clear@.lines + clear.rest()).contains(line) <==> self@.lines.contains(line)
                        && spec_now(self@.room, line.setting, now@) == Held::Is(line.old)
            },
    {
        proof {
            use_type_invariant(&self);
        }
        let ghost facts = self._facts@;
        let ghost group = self@;
        let mut done: Vec<Line> = Vec::new();
        let mut left: Vec<Line> = Vec::new();
        let mut stop: Option<(Line, Stop)> = None;
        let mut at: usize = 0;
        proof {
            lemma_no_lines(self.lines@.take(0), now@);
        }
        while at < self.lines.len()
            invariant
                at <= self.lines.len(),
                done@ == spec_done(self.lines@.take(at as int), now@),
                left@ == spec_undone(self.lines@.take(at as int), now@),
                stop == spec_first_stop(self.lines@.take(at as int), now@),
            decreases self.lines.len() - at,
        {
            let line = self.lines[at];
            proof {
                let before = self.lines@.take(at as int);
                assert(self.lines@.take(at + 1) =~= before.push(line));
                lemma_one_more_line(before, line, now@);
            }
            match standing_of(line, now) {
                Found::Done => done.push(line),
                Found::AsShown => left.push(line),
                Found::Stopped(why) => {
                    left.push(line);
                    if stop.is_none() {
                        stop = Some((line, why));
                    }
                },
            }
            at += 1;
        }
        proof {
            assert(self.lines@.take(at as int) =~= group.lines);
            lemma_checked(facts, group, now@);
            lemma_checked_line(facts, group, now@);
        }
        if left.is_empty() {
            return Checked { done, next: Next::Over };
        }
        if let Some((line, why)) = stop {
            return Checked { done, next: Next::Stop(Halt { line, why, left }) };
        }
        let mut lines = left;
        let ghost all = lines@;
        let count = if is_level(lines[0].setting) {
            lines.len()
        } else {
            1
        };
        let rest = lines.split_off(count);
        proof {
            assert(count == spec_next(all));
            assert(lines@ =~= all.take(spec_next(all)));
            assert(rest@ =~= all.skip(spec_next(all)));
            assert(lines@ + rest@ =~= all);
            lemma_next_request(facts, group, now@);
        }
        let default = held_now(self.room, Setting::DefaultLevel, now);
        Checked {
            done,
            next: Next::Go(
                Clear {
                    room: self.room,
                    lines,
                    rest,
                    default,
                    _facts: Ghost(facts),
                    _now: Ghost(now@),
                },
            ),
        }
    }
}

/// Why nothing more goes to a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// The room has neither the value that was shown nor the new one.
    Another,
    /// What the room has now could not be read.
    Unread,
    /// The rule would let in the members of other spaces than were shown, or
    /// is the new one already and does.
    Spaces,
}

/// What a line's value has become, as the specification reads it.
pub ghost enum Standing {
    /// It is the new one, for the spaces that were shown: there is nothing to
    /// do.
    Done,
    /// It is the one that was shown.
    AsShown,
    /// The room is left alone.
    Stopped(Stop),
}

/// What all that was left to do in a room leads to just before its next
/// request. It is not `Copy` and not `Clone`, since it may carry a [`Clear`].
pub struct Checked {
    /// The changes whose value is the new one already, for the spaces that were
    /// shown, in their order. They are told as done and are not looked at again.
    pub done: Vec<Line>,
    /// What comes next.
    pub next: Next,
}

/// What comes next in a room.
pub enum Next {
    /// Nothing is left to do.
    Over,
    /// Everything that is left still has the value that was shown: the next
    /// request.
    Go(Clear),
    /// The room is left alone: nothing more goes to it.
    Stop(Halt),
}

/// A room that is left alone.
pub struct Halt {
    /// The first line that stops it.
    pub line: Line,
    /// Why.
    pub why: Stop,
    /// All that is not made for it, this line among them, in their order.
    pub left: Vec<Line>,
}

/// A [`Checked`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct CheckedModel {
    /// The changes whose value is the new one already.
    pub done: Seq<Line>,
    /// What comes next.
    pub next: NextModel,
}

/// A [`Next`] as the specification reads it, with what its [`Clear`] and its
/// [`Halt`] hold in their places.
#[verifier::ext_equal]
pub ghost enum NextModel {
    /// [`Next::Over`].
    Over,
    /// [`Next::Go`].
    Go {
        /// What the request is for.
        lines: Seq<Line>,
        /// What is left to do after it.
        rest: Seq<Line>,
    },
    /// [`Next::Stop`].
    Stop {
        /// The first line that stops the room.
        line: Line,
        /// Why.
        why: Stop,
        /// All that is not made for it.
        left: Seq<Line>,
    },
}

impl View for Checked {
    type V = CheckedModel;

    closed spec fn view(&self) -> CheckedModel {
        CheckedModel {
            done: self.done@,
            next: match self.next {
                Next::Over => NextModel::Over,
                Next::Go(clear) => NextModel::Go { lines: clear@.lines, rest: clear.rest() },
                Next::Stop(halt) => NextModel::Stop {
                    line: halt.line,
                    why: halt.why,
                    left: halt.left@,
                },
            },
        }
    }
}

/// The changes of one request to a room that, when it was read just now, still
/// had what was shown for these and for all that is left to do there. Its
/// fields are private and it cannot be copied: the only way to one is
/// [`RoomChanges::check`]. It holds what is left as well, so that there is no
/// later request to the room before this one has had its answer:
/// [`Clear::over`] and [`Clear::again`], here and on what is made with it, are
/// the only ways on, and a write that cannot be made with it gives back what
/// [`Clear::again`] does.
pub struct Clear {
    /// The room.
    room: u64,
    /// What the request is for.
    lines: Vec<Line>,
    /// What is left to do after it.
    rest: Vec<Line>,
    /// The room's default level, as it was read just now.
    default: Held,
    /// What the list was made from, as in [`RoomChanges`].
    _facts: Ghost<PlanFacts>,
    /// The room as it was read just now, as in [`RoomChanges`].
    _now: Ghost<RoomModel>,
}

/// MR-9 and MR-13. What a [`Clear`] stands for, by what it holds.
pub open spec fn spec_is_clear(clear: Clear) -> bool {
    spec_cleared(
        clear.listed_from(),
        clear.read_again(),
        clear@,
        clear.rest(),
        clear.default_level(),
    )
}

/// MR-10 and MR-11, line by line: what is given back for a [`Clear`] that no
/// write was made with is all that was left to do in the room, the lines of the
/// request among it, and no line more.
pub open spec fn spec_all_given_back(clear: Clear, changes: RoomLines) -> bool {
    &&& changes.room == clear@.room
    &&& changes.lines.len() == clear@.lines.len() + clear.rest().len()
    &&& forall|k: int|
        0 <= k < clear@.lines.len() ==> changes.lines.contains(#[trigger] clear@.lines[k])
    &&& forall|k: int|
        0 <= k < clear.rest().len() ==> changes.lines.contains(#[trigger] clear.rest()[k])
}

impl View for Clear {
    type V = RoomLines;

    closed spec fn view(&self) -> RoomLines {
        RoomLines { room: self.room, lines: self.lines@ }
    }
}

impl Clear {
    /// What the list these changes stood in was made from.
    pub closed spec fn listed_from(self) -> PlanFacts {
        self._facts@
    }

    /// The room as it was read just before.
    pub closed spec fn read_again(self) -> RoomModel {
        self._now@
    }

    /// What is left to do in the room after this request.
    pub closed spec fn rest(self) -> Seq<Line> {
        self.rest@
    }

    /// The room's default level, as it was read just before.
    pub closed spec fn default_level(self) -> Held {
        self.default
    }

    /// MR-9 and MR-13. All that is left stood in the list and has the value
    /// that was shown, and the lines are one request.
    #[verifier::type_invariant]
    spec fn still_as_shown(self) -> bool {
        spec_cleared(self._facts@, self._now@, self@, self.rest@, self.default)
    }

    /// What is changed: one setting, or the room's power levels, the default
    /// one first. It is what [`moderation`](crate::moderation) is asked about.
    ///
    /// MR-9 and MR-13: the changes satisfy their invariant.
    pub fn lines(&self) -> (lines: &[Line])
        ensures
            lines@ == self@.lines,
            spec_is_clear(*self),
            spec_one_request(lines@, self.rest()),
    {
        proof {
            use_type_invariant(self);
        }
        self.lines.as_slice()
    }

    /// What is left to do in the room once this change has had its answer: it
    /// was made, or it will not be, since moderation or the homeserver refused
    /// it.
    ///
    /// MR-13: everything but the lines of this request.
    pub fn over(self) -> (changes: RoomChanges)
        ensures
            changes@ == (RoomLines { room: self@.room, lines: self.rest() }),
            changes.listed_from() == self.listed_from(),
            // MR-13, by the settings: none of the request's comes again.
            forall|k: int, l: int|
                #![trigger changes@.lines[k], self@.lines[l]]
                0 <= k < changes@.lines.len() && 0 <= l < self@.lines.len()
                    ==> changes@.lines[k].setting != self@.lines[l].setting,
    {
        proof {
            use_type_invariant(&self);
            lemma_rest_is_left(self._facts@, self.room, self.lines@, self.rest@);
        }
        RoomChanges { room: self.room, lines: self.rest, _facts: Ghost(self._facts@) }
    }

    /// What is left to do in the room where this change was not made, or
    /// nobody knows whether it was, and it is to be tried again: the next check
    /// says whether it is done.
    ///
    /// MR-13: the lines of this request, and everything after them.
    pub fn again(self) -> (changes: RoomChanges)
        ensures
            changes@ == (RoomLines { room: self@.room, lines: self@.lines + self.rest() }),
            changes.listed_from() == self.listed_from(),
    {
        proof {
            use_type_invariant(&self);
        }
        let mut lines = self.lines;
        let mut rest = self.rest;
        lines.append(&mut rest);
        RoomChanges { room: self.room, lines, _facts: Ghost(self._facts@) }
    }
}

/// The list of changes, for the user to read. Its fields are private: the only
/// way to one is [`plan`], and the changes it gives once the user agreed are
/// those it showed.
pub struct Plan {
    /// Every room and edited setting.
    pairs: Vec<Pair>,
    /// The changes among them, by room.
    groups: Vec<RoomChanges>,
    /// How many changes they are.
    changes: usize,
    /// How many rooms they are in that are no spaces.
    rooms: usize,
    /// How many spaces they are in.
    spaces: usize,
    /// What the list was made from, as in [`RoomChanges`].
    _facts: Ghost<PlanFacts>,
}

impl View for Plan {
    type V = Seq<Pair>;

    closed spec fn view(&self) -> Seq<Pair> {
        self.pairs@
    }
}

impl Plan {
    /// What the list was made from.
    pub closed spec fn made_from(self) -> PlanFacts {
        self._facts@
    }

    /// MR-4, MR-7 and MR-8. The list is the one these facts lead to, and the
    /// changes and the numbers are those of the list.
    #[verifier::type_invariant]
    spec fn is_of_its_facts(self) -> bool {
        &&& self.pairs@ == spec_pairs(self._facts@.rooms, self._facts@.rows)
        &&& spec_room_changes(self.groups@) == spec_groups(
            self._facts@.rooms,
            spec_changes(self.pairs@),
        )
        &&& forall|g: int|
            0 <= g < self.groups@.len() ==> (#[trigger] self.groups@[g]).listed_from()
                == self._facts@
        &&& self.changes == spec_changes(self.pairs@).len()
        &&& self.rooms == spec_changed(self.pairs@, false)
        &&& self.spaces == spec_changed(self.pairs@, true)
    }

    /// Every room and edited setting, with what becomes of it: the settings in
    /// the order of the page, and under each the rooms in theirs.
    ///
    /// MR-4: the list is the one its facts lead to.
    pub fn pairs(&self) -> (pairs: &[Pair])
        ensures
            pairs@ == self@,
            self@ == spec_pairs(self.made_from().rooms, self.made_from().rows),
    {
        proof {
            use_type_invariant(self);
        }
        self.pairs.as_slice()
    }

    /// How many changes the list has, for the button. Without any there is
    /// nothing to agree to.
    ///
    /// MR-7: as many as [`Plan::agreed`] gives.
    pub fn changes(&self) -> (count: usize)
        ensures
            count == spec_changes(self@).len(),
            count == 0 <==> forall|k: int|
                0 <= k < self@.len() ==> !((#[trigger] self@[k]).fate is Change),
    {
        proof {
            use_type_invariant(self);
            lemma_no_change(self._facts@);
        }
        self.changes
    }

    /// How many rooms these changes are in, spaces not counted, for the button.
    ///
    /// MR-7: each room is counted once, however many of its settings change,
    /// and one without a change is not counted.
    pub fn rooms(&self) -> (count: usize)
        ensures
            count == spec_changed(self@, false),
            exists|list: Seq<u64>| #[trigger]
                spec_names_changed(list, self@, false) && list.len() == count,
    {
        proof {
            use_type_invariant(self);
            lemma_changed(self._facts@, false);
        }
        self.rooms
    }

    /// How many spaces these changes are in, for the button.
    ///
    /// MR-7: as [`Plan::rooms`] counts rooms.
    pub fn spaces(&self) -> (count: usize)
        ensures
            count == spec_changed(self@, true),
            exists|list: Seq<u64>| #[trigger]
                spec_names_changed(list, self@, true) && list.len() == count,
    {
        proof {
            use_type_invariant(self);
            lemma_changed(self._facts@, true);
        }
        self.spaces
    }

    /// The changes by room, once the user pressed the button under this very
    /// list. It takes the list, so one is agreed to once.
    ///
    /// - MR-8: exactly the pairs that were shown as a change, those of one room
    ///   together, the rooms in their order.
    /// - MR-13: in a room the power levels come last, the default one first
    ///   among them, and the rest in the order of the page.
    pub fn agreed(self) -> (groups: Vec<RoomChanges>)
        ensures
            spec_room_changes(groups@) == spec_groups(self.made_from().rooms, spec_changes(self@)),
            forall|g: int|
                0 <= g < groups@.len() ==> (#[trigger] groups@[g]).listed_from()
                    == self.made_from(),
            // MR-8, by the pairs.
            forall|line: Line| #[trigger]
                spec_shows(self@, line) <==> spec_in_a_group(spec_room_changes(groups@), line),
            spec_by_room(spec_room_changes(groups@)),
    {
        proof {
            use_type_invariant(&self);
            lemma_groups_show(self._facts@);
            lemma_by_room(self._facts@);
        }
        self.groups
    }
}

/// The permission for one request that sets one of a room's settings to what
/// the user agreed to. Its fields are private and it cannot be copied: the
/// only way to one is [`edit_write`], which takes a change that is still as it
/// was shown and moderation's permit for it. The call that sends the request
/// takes it by value, and gives back what [`EditWrite::over`] or
/// [`EditWrite::again`] makes of it.
pub struct EditWrite {
    /// The change.
    clear: Clear,
    /// Moderation's permission.
    permit: EditPermit,
}

impl EditWrite {
    /// The change this was made with.
    pub closed spec fn cleared(self) -> Clear {
        self.clear
    }

    /// The permit this was made with.
    pub closed spec fn permission(self) -> EditPermit {
        self.permit
    }

    /// MR-10. The permit is for what the change says, in its room.
    #[verifier::type_invariant]
    spec fn is_one_edit(self) -> bool {
        spec_edit_fits(self.clear@, self.permit@)
    }

    /// What is changed: for a topic it says which text, and for a rule that
    /// lets in the members of its spaces, which rooms it names.
    ///
    /// MR-10: the change and the permit satisfy their invariants.
    pub fn line(&self) -> (line: Line)
        ensures
            self.cleared()@.lines == seq![line],
            spec_edit_fits(self.cleared()@, self.permission()@),
            spec_is_clear(self.cleared()),
    {
        proof {
            use_type_invariant(self);
        }
        let line = self.clear.lines()[0];
        proof {
            assert(self.clear@.lines =~= seq![line]);
        }
        line
    }

    /// Moderation's permit. It is lent and not given, so that it serves no
    /// other request.
    ///
    /// MR-10: the permit is for what the change says.
    pub fn permit(&self) -> (permit: &EditPermit)
        ensures
            *permit == self.permission(),
            spec_edit_fits(self.cleared()@, permit@),
    {
        proof {
            use_type_invariant(self);
        }
        &self.permit
    }

    /// [`Clear::over`], after the request had its answer.
    ///
    /// MR-13: everything but this change.
    pub fn over(self) -> (changes: RoomChanges)
        ensures
            changes@ == (RoomLines { room: self.cleared()@.room, lines: self.cleared().rest() }),
            changes.listed_from() == self.cleared().listed_from(),
    {
        self.clear.over()
    }

    /// [`Clear::again`], where the request is to be tried again.
    ///
    /// MR-13: this change and everything after it.
    pub fn again(self) -> (changes: RoomChanges)
        ensures
            changes@ == (RoomLines {
                room: self.cleared()@.room,
                lines: self.cleared()@.lines + self.cleared().rest(),
            }),
            changes.listed_from() == self.cleared().listed_from(),
    {
        self.clear.again()
    }
}

/// The permission for the one request that changes a room's power levels, as
/// [`EditWrite`] is for a setting. The only way to one is [`levels_write`].
pub struct LevelsWrite {
    /// The changes.
    clear: Clear,
    /// Moderation's permission.
    permit: LevelsPermit,
}

impl LevelsWrite {
    /// The changes this was made with.
    pub closed spec fn cleared(self) -> Clear {
        self.clear
    }

    /// The permit this was made with.
    pub closed spec fn permission(self) -> LevelsPermit {
        self.permit
    }

    /// MR-11. The permit is for what the changes say, in their room.
    #[verifier::type_invariant]
    spec fn is_one_edit(self) -> bool {
        spec_levels_fit(self.clear@, self.clear.default_level(), self.permit@)
    }

    /// The changes, that of the default level first if there is one, and the
    /// others in the order of the permit's edits. The call writes these entries
    /// and no other.
    ///
    /// MR-11: the changes and the permit satisfy their invariants.
    pub fn lines(&self) -> (lines: &[Line])
        ensures
            lines@ == self.cleared()@.lines,
            spec_is_clear(self.cleared()),
            spec_levels_fit(self.cleared()@, self.cleared().default_level(), self.permission()@),
    {
        proof {
            use_type_invariant(self);
        }
        self.clear.lines()
    }

    /// Moderation's permit, lent as [`EditWrite::permit`] lends it.
    ///
    /// MR-11: the permit is for what the changes say.
    pub fn permit(&self) -> (permit: &LevelsPermit)
        ensures
            *permit == self.permission(),
            spec_levels_fit(self.cleared()@, self.cleared().default_level(), permit@),
    {
        proof {
            use_type_invariant(self);
        }
        &self.permit
    }

    /// [`Clear::over`], after the request had its answer.
    ///
    /// MR-13: nothing. The power levels were the last that was left.
    pub fn over(self) -> (changes: RoomChanges)
        ensures
            changes@ == (RoomLines { room: self.cleared()@.room, lines: Seq::empty() }),
            changes.listed_from() == self.cleared().listed_from(),
    {
        proof {
            use_type_invariant(&self);
            use_type_invariant(&self.clear);
            assert(self.clear.rest() =~= Seq::empty());
        }
        self.clear.over()
    }

    /// [`Clear::again`], where the request is to be tried again.
    ///
    /// MR-13: these changes.
    pub fn again(self) -> (changes: RoomChanges)
        ensures
            changes@ == self.cleared()@,
            changes.listed_from() == self.cleared().listed_from(),
    {
        proof {
            use_type_invariant(&self);
            use_type_invariant(&self.clear);
            assert(self.clear@.lines + self.clear.rest() =~= self.clear@.lines);
        }
        self.clear.again()
    }
}

/// The permission to write one of kyubi's own settings of a room, as
/// [`EditWrite`] is for what everyone in the room sees. The only way to one is
/// [`own_write`].
pub struct OwnWrite {
    /// The change.
    clear: Clear,
}

impl OwnWrite {
    /// The change this was made with.
    pub closed spec fn cleared(self) -> Clear {
        self.clear
    }

    /// MR-10. The change is of a setting of kyubi's own.
    #[verifier::type_invariant]
    spec fn is_kyubis_own(self) -> bool {
        &&& self.clear@.lines.len() == 1
        &&& self.clear@.lines[0].setting is Own
    }

    /// What is changed.
    ///
    /// MR-10: the change satisfies its invariant.
    pub fn line(&self) -> (line: Line)
        ensures
            self.cleared()@.lines == seq![line],
            line.setting is Own,
            spec_is_clear(self.cleared()),
    {
        proof {
            use_type_invariant(self);
        }
        let line = self.clear.lines()[0];
        proof {
            assert(self.clear@.lines =~= seq![line]);
        }
        line
    }

    /// [`Clear::over`], after it was written.
    ///
    /// MR-13: everything but this change.
    pub fn over(self) -> (changes: RoomChanges)
        ensures
            changes@ == (RoomLines { room: self.cleared()@.room, lines: self.cleared().rest() }),
            changes.listed_from() == self.cleared().listed_from(),
    {
        self.clear.over()
    }
}

/// Whether two values are the same.
fn same_value(one: Value, other: Value) -> (same: bool)
    ensures
        same == (one == other),
{
    match (one, other) {
        (Value::On(one), Value::On(other)) => one == other,
        (Value::Join(one), Value::Join(other)) => same_join(one, other),
        (Value::History(one), Value::History(other)) => same_history(one, other),
        (Value::Level(one), Value::Level(other)) => one == other,
        (Value::Other(one), Value::Other(other)) => one == other,
        _ => false,
    }
}

/// Whether two settings are the same.
fn same_setting(one: Setting, other: Setting) -> (same: bool)
    ensures
        same == (one == other),
{
    match (one, other) {
        (Setting::Topic, Setting::Topic)
        | (Setting::Encryption, Setting::Encryption)
        | (Setting::Join, Setting::Join)
        | (Setting::History, Setting::History)
        | (Setting::Listed, Setting::Listed)
        | (Setting::DefaultLevel, Setting::DefaultLevel) => true,
        (Setting::Level(one), Setting::Level(other)) | (Setting::Own(one), Setting::Own(other)) => {
            one == other
        },
        _ => false,
    }
}

/// Whether two sets of spaces have the same number, or are both none.
fn same_spaces(one: Option<u64>, other: Option<u64>) -> (same: bool)
    ensures
        same == (one == other),
{
    match (one, other) {
        (Some(one), Some(other)) => one == other,
        (None, None) => true,
        _ => false,
    }
}

/// Whether two entries of the power levels are the same, or both none.
fn same_entry(one: Option<i64>, other: Option<i64>) -> (same: bool)
    ensures
        same == (one == other),
{
    match (one, other) {
        (Some(one), Some(other)) => one == other,
        (None, None) => true,
        _ => false,
    }
}

/// Whether a line's edit is this one.
fn is_edit(asked: Option<Edit>, edit: Edit) -> (same: bool)
    ensures
        same == (asked == Some(edit)),
{
    match (asked, edit) {
        (Some(Edit::Name), Edit::Name)
        | (Some(Edit::Topic), Edit::Topic)
        | (Some(Edit::Encrypt), Edit::Encrypt) => true,
        (Some(Edit::Join(one)), Edit::Join(other)) => same_join(one, other),
        (Some(Edit::History(one)), Edit::History(other)) => same_history(one, other),
        (Some(Edit::Listed(one)), Edit::Listed(other)) => one == other,
        _ => false,
    }
}

/// Whether a value is this power level.
fn is_at_level(value: Value, level: i64) -> (same: bool)
    ensures
        same == (value == Value::Level(level)),
{
    match value {
        Value::Level(held) => held == level,
        _ => false,
    }
}

/// Whether a list names a room.
fn names(list: &[u64], room: u64) -> (named: bool)
    ensures
        named == list@.contains(room),
{
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list.len(),
            forall|before: int| 0 <= before < at ==> list@[before] != room,
        decreases list.len() - at,
    {
        if list[at] == room {
            proof {
                assert(list@[at as int] == room);
            }
            return true;
        }
        at += 1;
    }
    false
}

/// MR-1, as [`spec_known`].
fn is_known(setting: Setting, value: Value) -> (known: bool)
    ensures
        known == spec_known(setting, value),
{
    match (setting, value) {
        (Setting::Topic | Setting::Own(_), Value::Other(_))
        | (Setting::Encryption | Setting::Listed, Value::On(_))
        | (Setting::DefaultLevel | Setting::Level(_), Value::Level(_)) => true,
        (Setting::Join, Value::Join(rule)) => !matches!(rule, JoinRule::Other),
        (Setting::History, Value::History(history)) => !matches!(history, History::Other),
        _ => false,
    }
}

/// MR-15, as [`spec_only_rooms`].
fn is_only_rooms(subject: Subject) -> (only: bool)
    ensures
        only == spec_only_rooms(subject),
{
    match subject.setting {
        Setting::Encryption => true,
        Setting::Level(_) | Setting::Own(_) => subject.only_rooms,
        Setting::Topic
        | Setting::Join
        | Setting::History
        | Setting::Listed
        | Setting::DefaultLevel => false,
    }
}

/// MR-14, as [`spec_names_rooms`].
fn is_for_members(value: Value) -> (names: bool)
    ensures
        names == spec_names_rooms(value),
{
    matches!(value, Value::Join(JoinRule::Restricted | JoinRule::KnockRestricted))
}

/// MR-13, as [`spec_is_level`].
fn is_level(setting: Setting) -> (level: bool)
    ensures
        level == spec_is_level(setting),
{
    matches!(setting, Setting::DefaultLevel | Setting::Level(_))
}

/// MR-1, as [`spec_read`].
fn read(fields: &[Field], setting: Setting) -> (held: Held)
    ensures
        held == spec_read(fields@, setting),
{
    let mut at: usize = 0;
    proof {
        assert(fields@.skip(0) =~= fields@);
    }
    while at < fields.len()
        invariant
            at <= fields.len(),
            spec_read(fields@, setting) == spec_read(fields@.skip(at as int), setting),
        decreases fields.len() - at,
    {
        let field = fields[at];
        proof {
            assert(fields@.skip(at as int).drop_first() =~= fields@.skip(at + 1));
            assert(fields@.skip(at as int)[0] == field);
        }
        if same_setting(field.setting, setting) {
            return match field.held {
                Held::Is(value) if !is_known(setting, value) => Held::Unread,
                held => held,
            };
        }
        at += 1;
    }
    Held::Unread
}

/// MR-9, as [`spec_now`].
fn held_now(room: u64, setting: Setting, now: &RoomFacts) -> (held: Held)
    ensures
        held == spec_now(room, setting, now@),
{
    if now.room == room {
        held_in(now, Subject { setting, only_rooms: false })
    } else {
        Held::Unread
    }
}

/// [`Standing`], which is ghost, in the built code.
enum Found {
    /// [`Standing::Done`].
    Done,
    /// [`Standing::AsShown`].
    AsShown,
    /// [`Standing::Stopped`].
    Stopped(Stop),
}

/// A [`Found`] as the specification reads it.
spec fn spec_found(found: Found) -> Standing {
    match found {
        Found::Done => Standing::Done,
        Found::AsShown => Standing::AsShown,
        Found::Stopped(why) => Standing::Stopped(why),
    }
}

/// MR-9 and MR-14, as [`spec_standing`].
fn standing_of(line: Line, now: &RoomFacts) -> (found: Found)
    ensures
        spec_found(found) == spec_standing(line, now@),
{
    match held_now(line.room, line.setting, now) {
        Held::Is(value) => {
            let is_new = same_value(value, line.new);
            if !is_new && !same_value(value, line.old) {
                Found::Stopped(Stop::Another)
            } else if is_for_members(line.new) && !same_spaces(now.let_in, line.let_in) {
                Found::Stopped(Stop::Spaces)
            } else if is_new {
                Found::Done
            } else {
                Found::AsShown
            }
        },
        Held::Without => Found::Stopped(Stop::Another),
        Held::Unread => Found::Stopped(Stop::Unread),
    }
}

/// Whether the room at a place is not named before, as [`spec_first_room`].
fn is_first_room(rooms: &[RoomFacts], at: usize) -> (first: bool)
    requires
        at < rooms.len(),
    ensures
        first == spec_first_room(spec_rooms(rooms@), at as int),
{
    let ghost model = spec_rooms(rooms@);
    let mut before: usize = 0;
    while before < at
        invariant
            before <= at < rooms.len(),
            model == spec_rooms(rooms@),
            forall|other: int|
                0 <= other < before ==> (#[trigger] model[other]).room != model[at as int].room,
        decreases at - before,
    {
        if rooms[before].room == rooms[at].room {
            proof {
                assert(model[before as int].room == model[at as int].room);
            }
            return false;
        }
        before += 1;
    }
    true
}

/// Whether these say of each room if it is not named before.
spec fn spec_flags(first: Seq<bool>, rooms: Seq<RoomModel>) -> bool {
    &&& first.len() == rooms.len()
    &&& forall|i: int|
        0 <= i < first.len() ==> #[trigger] first[i] == spec_first_room(rooms, i)
}

/// Which rooms are not named before, so that no line of the page asks again.
fn first_rooms(rooms: &[RoomFacts]) -> (first: Vec<bool>)
    ensures
        spec_flags(first@, spec_rooms(rooms@)),
{
    let mut first: Vec<bool> = Vec::new();
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            at <= rooms.len(),
            first@.len() == at,
            forall|i: int|
                0 <= i < at ==> #[trigger] first@[i] == spec_first_room(spec_rooms(rooms@), i),
        decreases rooms.len() - at,
    {
        let is_first = is_first_room(rooms, at);
        first.push(is_first);
        at += 1;
    }
    first
}

/// What the user made of the line at a place, where it is the first of its
/// setting.
fn edited_at(rows: &[Row], at: usize) -> (edited: Option<&Edited>)
    requires
        at < rows.len(),
    ensures
        edited is Some <==> spec_first_row(spec_rows(rows@), at as int) && spec_rows(
            rows@,
        )[at as int].edited is Some,
        edited is Some ==> spec_rows(rows@)[at as int].edited == Some(edited->0@),
{
    let ghost model = spec_rows(rows@);
    let mut before: usize = 0;
    while before < at
        invariant
            before <= at < rows.len(),
            model == spec_rows(rows@),
            forall|other: int|
                0 <= other < before ==> (#[trigger] model[other]).subject.setting
                    != model[at as int].subject.setting,
        decreases at - before,
    {
        if same_setting(rows[before].subject.setting, rows[at].subject.setting) {
            proof {
                assert(model[before as int].subject.setting == model[at as int].subject.setting);
            }
            return None;
        }
        before += 1;
    }
    rows[at].edited.as_ref()
}

/// Whether a group is what [`spec_state`] says of a value.
spec fn spec_is_group(
    group: Group,
    rooms: Seq<RoomModel>,
    subject: Subject,
    value: Value,
) -> bool {
    &&& group.value == value
    &&& group.rooms@ == spec_rooms_with(rooms, subject, Held::Is(value))
}

/// Whether these are the groups of these rooms.
spec fn spec_grouped(groups: Seq<Group>, rooms: Seq<RoomModel>, subject: Subject) -> bool {
    &&& groups.len() == spec_values(rooms, subject).len()
    &&& forall|g: int|
        0 <= g < groups.len() ==> spec_is_group(
            #[trigger] groups[g],
            rooms,
            subject,
            spec_values(rooms, subject)[g],
        )
}

/// Puts the last of these rooms into the group of its value, a new one where
/// no room before it has that value.
fn put(
    groups: &mut Vec<Group>,
    value: Value,
    room: u64,
    Ghost(rooms): Ghost<Seq<RoomModel>>,
    Ghost(subject): Ghost<Subject>,
)
    requires
        rooms.len() > 0,
        spec_first_room(rooms, rooms.len() - 1),
        rooms.last().room == room,
        spec_held(rooms.last(), subject) == Held::Is(value),
        spec_grouped(old(groups)@, rooms.drop_last(), subject),
    ensures
        spec_grouped(final(groups)@, rooms, subject),
{
    let ghost start = groups@;
    let ghost values = spec_values(rooms.drop_last(), subject);
    let mut at: usize = 0;
    while at < groups.len()
        invariant
            at <= groups.len(),
            groups@ == start,
            rooms.len() > 0,
            spec_first_room(rooms, rooms.len() - 1),
            rooms.last().room == room,
            spec_held(rooms.last(), subject) == Held::Is(value),
            values == spec_values(rooms.drop_last(), subject),
            spec_grouped(start, rooms.drop_last(), subject),
            forall|g: int| 0 <= g < at ==> (#[trigger] start[g]).value != value,
        decreases groups.len() - at,
    {
        if same_value(groups[at].value, value) {
            groups[at].rooms.push(room);
            proof {
                lemma_values(rooms.drop_last(), subject);
                assert(spec_is_group(
                    start[at as int],
                    rooms.drop_last(),
                    subject,
                    values[at as int],
                ));
                assert(values[at as int] == value);
                assert(values.contains(value));
                assert(spec_values(rooms, subject) == values);
                assert forall|g: int| 0 <= g < groups@.len() implies spec_is_group(
                    #[trigger] groups@[g],
                    rooms,
                    subject,
                    values[g],
                ) by {
                    assert(spec_is_group(start[g], rooms.drop_last(), subject, values[g]));
                    if g != at {
                        assert(values[g] != values[at as int]);
                        assert(groups@[g] == start[g]);
                    }
                }
            }
            return;
        }
        at += 1;
    }
    proof {
        assert forall|g: int| 0 <= g < values.len() implies values[g] != value by {
            assert(spec_is_group(start[g], rooms.drop_last(), subject, values[g]));
        }
        assert(!values.contains(value));
        lemma_no_room_has_it(rooms.drop_last(), subject, value);
    }
    let named = vec![room];
    let group = Group { value, rooms: named };
    proof {
        let after = start.push(group);
        assert(groups@ == start);
        assert(spec_values(rooms, subject) == values.push(value));
        assert(group.rooms@ =~= spec_rooms_with(rooms, subject, Held::Is(value)));
        assert forall|g: int| 0 <= g < after.len() implies spec_is_group(
            #[trigger] after[g],
            rooms,
            subject,
            values.push(value)[g],
        ) by {
            if g < start.len() {
                assert(spec_is_group(start[g], rooms.drop_last(), subject, values[g]));
                assert(after[g] == start[g]);
            }
        }
    }
    groups.push(group);
}

/// MR-5, as [`spec_fate`], where the setting is `held` in the room.
fn fate_of(room: &RoomFacts, held: Held, subject: Subject, edited: &Edited) -> (fate: Fate)
    requires
        held == spec_held(room@, subject),
    ensures
        fate == spec_fate(room@, subject, edited@),
{
    let old = match held {
        Held::Without => return Fate::Without,
        Held::Unread => return Fate::Cannot(Why::Unread),
        Held::Is(old) => old,
    };
    if same_value(old, edited.new) {
        Fate::Same
    } else if !settable(subject.setting, edited.new) {
        Fate::Cannot(Why::Unsettable)
    } else if is_for_members(edited.new) && room.let_in.is_none() {
        if is_for_members(old) {
            Fate::Cannot(Why::NamesNone)
        } else {
            Fate::Cannot(Why::NoSpace)
        }
    } else if !matches!(subject.setting, Setting::Own(_)) && !names(
        edited.allowed.as_slice(),
        room.room,
    ) {
        Fate::Cannot(Why::Forbidden)
    } else if names(edited.left_out.as_slice(), room.room) {
        Fate::LeftOut
    } else {
        Fate::Change
    }
}

/// MR-5, as [`spec_pair`].
fn pair_of(room: &RoomFacts, subject: Subject, edited: &Edited) -> (pair: Pair)
    ensures
        pair == spec_pair(room@, subject, edited@),
{
    let held = held_in(room, subject);
    let old = match held {
        Held::Is(old) => Some(old),
        _ => None,
    };
    let let_in = if is_for_members(edited.new) {
        room.let_in
    } else {
        None
    };
    Pair {
        room: room.room,
        space: room.space,
        setting: subject.setting,
        old,
        new: edited.new,
        let_in,
        fate: fate_of(room, held, subject, edited),
    }
}

/// MR-8. The change that a pair is, where it is one.
spec fn spec_line(pair: Pair) -> Option<Line> {
    match (pair.fate, pair.old) {
        (Fate::Change, Some(old)) => Some(
            Line {
                room: pair.room,
                setting: pair.setting,
                old,
                new: pair.new,
                let_in: pair.let_in,
            },
        ),
        _ => None,
    }
}

/// MR-8, as [`spec_line`].
fn line_of(pair: Pair) -> (line: Option<Line>)
    ensures
        line == spec_line(pair),
{
    match (pair.fate, pair.old) {
        (Fate::Change, Some(old)) => Some(
            Line {
                room: pair.room,
                setting: pair.setting,
                old,
                new: pair.new,
                let_in: pair.let_in,
            },
        ),
        _ => None,
    }
}

/// The changes of one room while the list is made, by when they are made. A
/// change goes to its room as it is found, so that making the list takes no
/// search of all changes for each room.
struct Sorted {
    /// Those that are no power level.
    others: Vec<Line>,
    /// That of the default power level.
    default: Vec<Line>,
    /// Those of the other power levels.
    levels: Vec<Line>,
}

/// Whether these are the changes of a room.
spec fn spec_sorted_room(sorted: Sorted, changes: Seq<Line>, room: u64) -> bool {
    &&& sorted.others@ == spec_ranked(changes, room, 0)
    &&& sorted.default@ == spec_ranked(changes, room, 1)
    &&& sorted.levels@ == spec_ranked(changes, room, 2)
}

/// Whether these are the changes of each room from a place on, by the first
/// place that names the room.
spec fn spec_sorted_from(
    sorted: Seq<Sorted>,
    rooms: Seq<RoomModel>,
    changes: Seq<Line>,
    from: int,
) -> bool {
    &&& sorted.len() == rooms.len()
    &&& forall|i: int|
        from <= i < sorted.len() && spec_first_room(rooms, i) ==> spec_sorted_room(
            #[trigger] sorted[i],
            changes,
            rooms[i].room,
        )
}

/// Whether these are the changes of each room, by the first place that names
/// it.
spec fn spec_sorted(sorted: Seq<Sorted>, rooms: Seq<RoomModel>, changes: Seq<Line>) -> bool {
    spec_sorted_from(sorted, rooms, changes, 0)
}

/// The changes of each room before there is any.
fn nothing_sorted(rooms: &[RoomFacts]) -> (sorted: Vec<Sorted>)
    ensures
        spec_sorted(sorted@, spec_rooms(rooms@), Seq::empty()),
{
    let mut sorted: Vec<Sorted> = Vec::new();
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            at <= rooms.len(),
            sorted@.len() == at,
            forall|i: int|
                0 <= i < at ==> spec_sorted_room(
                    #[trigger] sorted@[i],
                    Seq::empty(),
                    spec_rooms(rooms@)[i].room,
                ),
        decreases rooms.len() - at,
    {
        sorted.push(Sorted { others: Vec::new(), default: Vec::new(), levels: Vec::new() });
        proof {
            let none = sorted@[at as int];
            let room = spec_rooms(rooms@)[at as int].room;
            lemma_ranked_of_none(room, 0);
            lemma_ranked_of_none(room, 1);
            lemma_ranked_of_none(room, 2);
            assert(spec_sorted_room(none, Seq::empty(), room));
        }
        at += 1;
    }
    sorted
}

/// Puts a change to those of its room.
fn sort_in(sorted: &mut Sorted, line: Line, Ghost(changes): Ghost<Seq<Line>>)
    requires
        spec_sorted_room(*old(sorted), changes, line.room),
    ensures
        spec_sorted_room(*final(sorted), changes.push(line), line.room),
{
    proof {
        lemma_ranked_push(changes, line, line.room, 0);
        lemma_ranked_push(changes, line, line.room, 1);
        lemma_ranked_push(changes, line, line.room, 2);
    }
    match line.setting {
        Setting::DefaultLevel => sorted.default.push(line),
        Setting::Level(_) => sorted.levels.push(line),
        _ => sorted.others.push(line),
    }
}

/// With a change put to those of its room, the other rooms have the changes
/// they had.
proof fn lemma_sort_in(
    before: Seq<Sorted>,
    after: Seq<Sorted>,
    rooms: Seq<RoomModel>,
    changes: Seq<Line>,
    line: Line,
    at: int,
)
    requires
        0 <= at < before.len(),
        spec_first_room(rooms, at),
        rooms[at].room == line.room,
        spec_sorted(before, rooms, changes),
        after.len() == before.len(),
        forall|i: int| 0 <= i < before.len() && i != at ==> #[trigger] after[i] == before[i],
        spec_sorted_room(after[at], changes.push(line), line.room),
    ensures
        spec_sorted(after, rooms, changes.push(line)),
{
    assert forall|i: int| 0 <= i < after.len() && spec_first_room(rooms, i) implies spec_sorted_room(
        #[trigger] after[i],
        changes.push(line),
        rooms[i].room,
    ) by {
        lemma_ranked_push(changes, line, rooms[i].room, 0);
        lemma_ranked_push(changes, line, rooms[i].room, 1);
        lemma_ranked_push(changes, line, rooms[i].room, 2);
        assert(spec_sorted_room(before[i], changes, rooms[i].room));
        if i != at {
            assert(after[i] == before[i]);
            if rooms[i].room == rooms[at].room {
                lemma_one_first_room(rooms, i, at);
            }
        }
    }
}

/// Takes the changes of a room, in the order they are made.
fn take_lines(sorted: &mut Sorted) -> (lines: Vec<Line>)
    ensures
        lines@ == old(sorted).others@ + old(sorted).default@ + old(sorted).levels@,
{
    let ghost taken = *sorted;
    let mut lines: Vec<Line> = Vec::new();
    lines.append(&mut sorted.others);
    lines.append(&mut sorted.default);
    lines.append(&mut sorted.levels);
    proof {
        assert(lines@ =~= taken.others@ + taken.default@ + taken.levels@);
    }
    lines
}

/// MR-4. Puts the pairs of one edited setting to the list, and the changes
/// among them to those of their rooms. It gives the number of all changes.
fn add_row(
    rooms: &[RoomFacts],
    first: &[bool],
    subject: Subject,
    edited: &Edited,
    pairs: &mut Vec<Pair>,
    sorted: &mut [Sorted],
    changes: usize,
) -> (counted: usize)
    requires
        spec_flags(first@, spec_rooms(rooms@)),
        spec_sorted(old(sorted)@, spec_rooms(rooms@), spec_changes(old(pairs)@)),
        changes == spec_changes(old(pairs)@).len(),
    ensures
        final(pairs)@ == old(pairs)@ + spec_row_pairs(spec_rooms(rooms@), subject, edited@),
        spec_sorted(final(sorted)@, spec_rooms(rooms@), spec_changes(final(pairs)@)),
        counted == spec_changes(final(pairs)@).len(),
{
    let ghost model = spec_rooms(rooms@);
    let ghost start = pairs@;
    let mut counted = changes;
    let mut at: usize = 0;
    proof {
        assert(start + spec_row_pairs(model.take(0), subject, edited@) =~= start);
    }
    while at < rooms.len()
        invariant
            at <= rooms.len(),
            model == spec_rooms(rooms@),
            spec_flags(first@, model),
            pairs@ == start + spec_row_pairs(model.take(at as int), subject, edited@),
            spec_sorted(sorted@, model, spec_changes(pairs@)),
            counted == spec_changes(pairs@).len(),
        decreases rooms.len() - at,
    {
        proof {
            lemma_one_more_room(model, at as int);
        }
        if first[at] {
            let pair = pair_of(&rooms[at], subject, edited);
            let ghost before = pairs@;
            pairs.push(pair);
            proof {
                lemma_changes_push(before, pair);
                lemma_changes(before);
                assert(pairs.len() == before.len() + 1);
                assert(pairs@ =~= start + spec_row_pairs(model.take(at + 1), subject, edited@));
            }
            if let Some(line) = line_of(pair) {
                let ghost start_sorted = sorted@;
                proof {
                    assert(spec_sorted_room(start_sorted[at as int], spec_changes(before), line.room));
                }
                sort_in(&mut sorted[at], line, Ghost(spec_changes(before)));
                proof {
                    lemma_sort_in(
                        start_sorted,
                        sorted@,
                        model,
                        spec_changes(before),
                        line,
                        at as int,
                    );
                }
                counted += 1;
            }
        }
        at += 1;
    }
    proof {
        assert(model.take(at as int) =~= model);
    }
    counted
}

/// MR-11, as [`spec_level_fits`].
fn level_fits(line: Line, edit: LevelEdit) -> (fits: bool)
    ensures
        fits == spec_level_fits(line, edit),
{
    let becomes = match edit.new {
        Some(level) => is_at_level(line.new, level),
        None => false,
    };
    let was = match edit.old {
        Some(level) => is_at_level(line.old, level),
        None => true,
    };
    becomes && was
}

/// MR-11, as [`spec_levels_fit`].
fn levels_fit(clear: &Clear, permit: &LevelsPermit) -> (fits: bool)
    ensures
        fits == spec_levels_fit(clear@, clear.default_level(), permit@),
{
    let lines = clear.lines.as_slice();
    let default = permit.default();
    let edits = permit.edits();
    if permit.room() != clear.room || lines.is_empty() {
        return false;
    }
    let held = default.old.unwrap_or(0);
    let is_held = match clear.default {
        Held::Is(value) => is_at_level(value, held),
        _ => false,
    };
    let changes_default = matches!(lines[0].setting, Setting::DefaultLevel);
    let default_fits = if changes_default {
        level_fits(lines[0], default) && is_at_level(lines[0].old, held)
    } else {
        same_entry(default.old, default.new)
    };
    let first: usize = match lines[0].setting {
        Setting::DefaultLevel => 1,
        _ => 0,
    };
    if !is_held || !default_fits || lines.len() - first != edits.len() {
        return false;
    }
    let mut at = first;
    while at < lines.len()
        invariant
            first <= at <= lines.len(),
            lines@ == clear@.lines,
            edits@ == permit@.edits,
            lines.len() - first == edits.len(),
            first == if lines@[0].setting is DefaultLevel {
                1int
            } else {
                0int
            },
            lines.len() > 0,
            forall|k: int|
                first <= k < at ==> (#[trigger] lines@[k]).setting is Level && spec_level_fits(
                    lines@[k],
                    permit@.edits[k - first],
                ),
        decreases lines.len() - at,
    {
        let line = lines[at];
        if !matches!(line.setting, Setting::Level(_)) || !level_fits(line, edits[at - first]) {
            return false;
        }
        at += 1;
    }
    true
}

impl Line {
    /// What [`moderation`](crate::moderation) calls this change, to ask it for
    /// a permit: `None` for a power level, which is asked about with the
    /// others of its room, and for a setting of kyubi's own.
    ///
    /// - MR-10: the edit is the one that sets this setting to the new value.
    /// - MR-12: the function has no precondition and never panics.
    pub fn edit(self) -> (edit: Option<Edit>)
        ensures
            edit == spec_edit(self.setting, self.new),
            forall|named: Edit|
                edit == Some(named) <==> #[trigger] spec_says(named, self.setting, self.new),
    {
        match (self.setting, self.new) {
            (Setting::Topic, Value::Other(_)) => Some(Edit::Topic),
            (Setting::Encryption, Value::On(true)) => Some(Edit::Encrypt),
            (Setting::Join, Value::Join(rule)) => Some(Edit::Join(rule)),
            (Setting::History, Value::History(history)) => Some(Edit::History(history)),
            (Setting::Listed, Value::On(listed)) => Some(Edit::Listed(listed)),
            _ => None,
        }
    }
}

/// Whether a setting can be set to a value in any room at all, for the page to
/// offer it.
///
/// - MR-6: the value is one of the setting's that kyubi knows. Encryption is
///   turned on and never off, and nobody sets the join rule that the Matrix
///   specification reserves.
/// - MR-12: the function has no precondition and never panics.
pub fn settable(setting: Setting, value: Value) -> (is_settable: bool)
    ensures
        is_settable == spec_settable(setting, value),
        // MR-6, setting by setting.
        setting is Encryption ==> (is_settable <==> value == Value::On(true)),
        setting is Listed ==> (is_settable <==> value is On),
        setting is Join ==> (is_settable <==> {
            ||| value == Value::Join(JoinRule::Public)
            ||| value == Value::Join(JoinRule::Knock)
            ||| value == Value::Join(JoinRule::Restricted)
            ||| value == Value::Join(JoinRule::KnockRestricted)
            ||| value == Value::Join(JoinRule::Invite)
        }),
        setting is History ==> (is_settable <==> value is History && value != Value::History(
            History::Other,
        )),
        setting is DefaultLevel || setting is Level ==> (is_settable <==> value is Level),
        setting is Topic || setting is Own ==> (is_settable <==> value is Other),
{
    is_known(setting, value) && !matches!(
        (setting, value),
        (Setting::Encryption, Value::On(false)) | (Setting::Join, Value::Join(JoinRule::Private))
    )
}

/// What is known of a setting in a room, by its facts.
///
/// - MR-1: what the first field that names the setting says. A setting that no
///   field names was not read, and neither was a value that is none of this
///   setting's or that kyubi does not know.
/// - MR-15: a space has no setting that only rooms have, whatever a field says.
/// - MR-12: the function has no precondition and never panics.
pub fn held_in(room: &RoomFacts, subject: Subject) -> (held: Held)
    ensures
        held == spec_held(room@, subject),
        // MR-15.
        spec_not_for(room@, subject) ==> held is Without,
        // MR-1, by the field.
        !spec_not_for(room@, subject) ==> {
            &&& (forall|at: int| !#[trigger] spec_first_field(room@.fields, subject.setting, at))
                ==> held is Unread
            &&& forall|at: int| #[trigger]
                spec_first_field(room@.fields, subject.setting, at)
                    ==> match room@.fields[at].held {
                    Held::Is(value) => held == if spec_known(subject.setting, value) {
                        Held::Is(value)
                    } else {
                        Held::Unread
                    },
                    other => held == other,
                }
        },
{
    proof {
        lemma_read(room.fields@, subject.setting);
    }
    if room.space && is_only_rooms(subject) {
        Held::Without
    } else {
        read(room.fields.as_slice(), subject.setting)
    }
}

/// What a line of the page says of the rooms before it is edited.
///
/// - MR-2: they agree on a value exactly where all that have the setting were
///   read and have it. They differ exactly where two that were read do. Where
///   neither is known the answer is that it is unclear, and where no room has
///   such a setting, that none has.
/// - MR-3: each value is given with the rooms that have it, in the order of
///   the rooms, and apart from them the rooms that could not be read and those
///   that have no such setting. A room that is named twice counts as it was
///   named first.
/// - MR-12: the function has no precondition and never panics.
pub fn state_of(rooms: &[RoomFacts], subject: Subject) -> (state: SettingState)
    ensures
        state@ == spec_state(spec_rooms(rooms@), subject),
        // MR-2, by the rooms.
        forall|value: Value| #[trigger]
            spec_all_have(spec_rooms(rooms@), subject, value) <==> state.agreement
                == Agreement::Same(value),
        state.agreement is Different <==> spec_two_differ(spec_rooms(rooms@), subject),
        state.agreement is Nowhere <==> forall|i: int| #[trigger]
            spec_first_room(spec_rooms(rooms@), i) ==> spec_held(
                spec_rooms(rooms@)[i],
                subject,
            ) is Without,
        // MR-3, by the rooms.
        spec_lists_rooms(state@.unread, spec_rooms(rooms@), subject, Held::Unread),
        spec_lists_rooms(state@.without, spec_rooms(rooms@), subject, Held::Without),
        forall|g: int|
            0 <= g < state@.groups.len() ==> (#[trigger] state@.groups[g]).rooms.len() > 0
                && spec_lists_rooms(
                state@.groups[g].rooms,
                spec_rooms(rooms@),
                subject,
                Held::Is(state@.groups[g].value),
            ),
        forall|i: int| #[trigger]
            spec_first_room(spec_rooms(rooms@), i) && spec_held(
                spec_rooms(rooms@)[i],
                subject,
            ) is Is ==> exists|g: int|
                0 <= g < state@.groups.len() && Held::Is((#[trigger] state@.groups[g]).value)
                    == spec_held(spec_rooms(rooms@)[i], subject),
        forall|g: int, h: int|
            #![trigger state@.groups[g], state@.groups[h]]
            0 <= g < h < state@.groups.len() ==> state@.groups[g].value != state@.groups[h].value,
{
    let ghost model = spec_rooms(rooms@);
    let mut groups: Vec<Group> = Vec::new();
    let mut unread: Vec<u64> = Vec::new();
    let mut without: Vec<u64> = Vec::new();
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            at <= rooms.len(),
            model == spec_rooms(rooms@),
            spec_grouped(groups@, model.take(at as int), subject),
            unread@ == spec_rooms_with(model.take(at as int), subject, Held::Unread),
            without@ == spec_rooms_with(model.take(at as int), subject, Held::Without),
        decreases rooms.len() - at,
    {
        let ghost now = model.take(at + 1);
        let first = is_first_room(rooms, at);
        let room = &rooms[at];
        let held = held_in(room, subject);
        proof {
            lemma_one_more_room(model, at as int);
            if !(first && held is Is) {
                lemma_grouped_stays(groups@, now, subject);
            }
        }
        if first {
            match held {
                Held::Without => without.push(room.room),
                Held::Unread => unread.push(room.room),
                Held::Is(value) => put(&mut groups, value, room.room, Ghost(now), Ghost(subject)),
            }
        }
        at += 1;
    }
    proof {
        assert(model.take(at as int) =~= model);
        assert(groups@.map_values(|group: Group| group@) =~= spec_state(model, subject).groups);
        lemma_state(model, subject);
    }
    let agreement = if groups.len() > 1 {
        Agreement::Different
    } else if !unread.is_empty() {
        Agreement::Unclear
    } else if groups.len() == 1 {
        Agreement::Same(groups[0].value)
    } else {
        Agreement::Nowhere
    };
    SettingState { agreement, groups, unread, without }
}

/// Makes the list of changes from the rooms as they were read and the lines of
/// the page.
///
/// - MR-4: a setting that the user did not edit is not in it at all. Every
///   room and every edited setting is in it once, the settings in their order
///   and under each the rooms in theirs. Of a room or a setting that is named
///   twice the first counts.
/// - MR-5: each of them has one of five fates, the first of this order that
///   holds: the room has no such setting; it cannot be changed because what it
///   is now was not read; it has the new value already; it cannot be changed
///   because no room can be given the value, because the room is in no space
///   whose members could be let in, or because the user may not; the user left
///   it out; and otherwise it is a change.
/// - MR-14: a rule that lets in the members of its spaces is shown with the
///   number of that set.
/// - MR-15: a space has no such setting where only rooms have it.
/// - MR-12: the function has no precondition and never panics.
pub fn plan(rooms: &[RoomFacts], rows: &[Row]) -> (plan: Plan)
    ensures
        plan.made_from() == (PlanFacts { rooms: spec_rooms(rooms@), rows: spec_rows(rows@) }),
        plan@ == spec_pairs(spec_rooms(rooms@), spec_rows(rows@)),
        // MR-4, by the page.
        spec_covers(plan.made_from(), plan@),
        // MR-5, each fate exactly where it is due.
        forall|k: int, i: int, j: int|
            0 <= k < plan@.len() && #[trigger] spec_is_of(plan.made_from(), plan@[k], i, j)
                ==> spec_judged(
                plan.made_from().rooms[i],
                spec_held(plan.made_from().rooms[i], plan.made_from().rows[j].subject),
                plan.made_from().rows[j].edited->0,
                plan@[k],
            ),
        // MR-15.
        forall|k: int, i: int, j: int|
            0 <= k < plan@.len() && #[trigger] spec_is_of(plan.made_from(), plan@[k], i, j)
                && spec_not_for(plan.made_from().rooms[i], plan.made_from().rows[j].subject)
                ==> plan@[k].fate is Without,
{
    let ghost facts = PlanFacts { rooms: spec_rooms(rooms@), rows: spec_rows(rows@) };
    let first = first_rooms(rooms);
    let mut sorted = nothing_sorted(rooms);
    let mut pairs: Vec<Pair> = Vec::new();
    let mut changes: usize = 0;
    let mut at: usize = 0;
    while at < rows.len()
        invariant
            at <= rows.len(),
            facts == (PlanFacts { rooms: spec_rooms(rooms@), rows: spec_rows(rows@) }),
            spec_flags(first@, facts.rooms),
            pairs@ == spec_pairs(facts.rooms, facts.rows.take(at as int)),
            changes == spec_changes(pairs@).len(),
            spec_sorted(sorted@, facts.rooms, spec_changes(pairs@)),
        decreases rows.len() - at,
    {
        proof {
            lemma_one_more_row(facts.rows, at as int);
        }
        if let Some(edited) = edited_at(rows, at) {
            changes = add_row(
                rooms,
                first.as_slice(),
                rows[at].subject,
                edited,
                &mut pairs,
                sorted.as_mut_slice(),
                changes,
            );
        }
        at += 1;
    }
    proof {
        assert(facts.rows.take(at as int) =~= facts.rows);
    }
    let ghost lines = spec_changes(pairs@);
    let mut groups: Vec<RoomChanges> = Vec::new();
    let mut changed_rooms: usize = 0;
    let mut changed_spaces: usize = 0;
    let mut place: usize = 0;
    while place < rooms.len()
        invariant
            place <= rooms.len(),
            facts.rooms == spec_rooms(rooms@),
            lines == spec_changes(spec_pairs(facts.rooms, facts.rows)),
            spec_flags(first@, facts.rooms),
            spec_sorted_from(sorted@, facts.rooms, lines, place as int),
            spec_room_changes(groups@) == spec_groups(facts.rooms.take(place as int), lines),
            forall|g: int|
                0 <= g < groups@.len() ==> (#[trigger] groups@[g]).listed_from() == facts,
            changed_rooms == spec_where(
                facts.rooms.take(place as int),
                spec_changes_in(lines, false),
            ).len(),
            changed_spaces == spec_where(
                facts.rooms.take(place as int),
                spec_changes_in(lines, true),
            ).len(),
            changed_rooms <= place,
            changed_spaces <= place,
        decreases rooms.len() - place,
    {
        proof {
            lemma_one_more_room(facts.rooms, place as int);
        }
        if first[place] {
            let room = rooms[place].room;
            let made = take_lines(&mut sorted[place]);
            proof {
                assert(made@ =~= spec_room_lines(lines, room));
                lemma_group_is_left(facts, room);
            }
            if !made.is_empty() {
                if rooms[place].space {
                    changed_spaces += 1;
                } else {
                    changed_rooms += 1;
                }
                let ghost before = groups@;
                let group = RoomChanges { room, lines: made, _facts: Ghost(facts) };
                proof {
                    let after = before.push(group);
                    assert(spec_room_changes(after) =~= spec_room_changes(before).push(group@));
                }
                groups.push(group);
            }
        }
        place += 1;
    }
    proof {
        assert(facts.rooms.take(place as int) =~= facts.rooms);
        lemma_changed(facts, false);
        lemma_changed(facts, true);
        lemma_covers(facts);
        lemma_judged(facts);
    }
    Plan {
        pairs,
        groups,
        changes,
        rooms: changed_rooms,
        spaces: changed_spaces,
        _facts: Ghost(facts),
    }
}

/// Puts together a change that is still as it was shown and moderation's
/// permit for it.
///
/// - MR-10: there is a write exactly where the permit is for this room and
///   for the edit that sets this setting to the value agreed to. For power
///   levels and for a setting of kyubi's own there is none.
/// - MR-12: the function has no precondition and never panics.
///
/// # Errors
///
/// MR-10: where there is no write, all that is left to do in the room, this
/// change first, as [`Clear::again`] gives it. The permit is used up.
pub fn edit_write(clear: Clear, permit: EditPermit) -> (write: Result<EditWrite, RoomChanges>)
    ensures
        write is Ok <==> spec_edit_fits(clear@, permit@),
        // MR-10, edit by edit.
        write is Ok <==> permit@.room == clear@.room && spec_says(
            permit@.edit,
            clear@.lines[0].setting,
            clear@.lines[0].new,
        ),
        write matches Ok(write) ==> {
            &&& write.cleared() == clear
            &&& write.permission() == permit
        },
        // Nothing is lost where there is none.
        write matches Err(changes) ==> {
            &&& changes@ == (RoomLines { room: clear@.room, lines: clear@.lines + clear.rest() })
            &&& changes.listed_from() == clear.listed_from()
            &&& spec_all_given_back(clear, changes@)
        },
{
    proof {
        use_type_invariant(&clear);
        lemma_given_back(clear);
    }
    let fits = clear.lines.len() == 1 && permit.room() == clear.room && is_edit(
        clear.lines[0].edit(),
        permit.edit(),
    );
    if fits {
        Ok(EditWrite { clear, permit })
    } else {
        Err(clear.again())
    }
}

/// Lets one of kyubi's own settings be written. The user may always change
/// them, so there is no permit.
///
/// - MR-10: there is a write exactly where the change is of such a setting:
///   what everyone in the room sees is never written on this way.
/// - MR-12: the function has no precondition and never panics.
///
/// # Errors
///
/// MR-10: where there is no write, all that is left to do in the room, the
/// lines of this request first, as [`Clear::again`] gives it.
pub fn own_write(clear: Clear) -> (write: Result<OwnWrite, RoomChanges>)
    ensures
        write is Ok <==> clear@.lines[0].setting is Own,
        // MR-10, by the others: neither moderation's edits nor power levels.
        write is Ok <==> !spec_is_level(clear@.lines[0].setting) && forall|edit: Edit|
            !#[trigger] spec_says(edit, clear@.lines[0].setting, clear@.lines[0].new),
        write matches Ok(write) ==> write.cleared() == clear,
        // Nothing is lost where there is none.
        write matches Err(changes) ==> {
            &&& changes@ == (RoomLines { room: clear@.room, lines: clear@.lines + clear.rest() })
            &&& changes.listed_from() == clear.listed_from()
            &&& spec_all_given_back(clear, changes@)
        },
{
    proof {
        use_type_invariant(&clear);
        lemma_given_back(clear);
        lemma_own_or_everyones(clear);
    }
    if matches!(clear.lines[0].setting, Setting::Own(_)) {
        Ok(OwnWrite { clear })
    } else {
        Err(clear.again())
    }
}

/// Puts together the changes of a room's power levels that are still as they
/// were shown and moderation's permit for all of them. The permit is asked for
/// with the entry of [`Setting::DefaultLevel`] as `users_default` and the
/// others in the order of [`Clear::lines`].
///
/// - MR-11: there is a write exactly where the permit is for this room, sets
///   the default level and each other to what was agreed to, at its place, and
///   changes nothing that no change is given for; and where the entries it was
///   judged with had the levels that were shown: the default level is the one
///   that was just read, no entry counting as 0, and an entry the room has is
///   at the old level of its change.
/// - What else moderation judged from is not compared, since the permit does
///   not hold it: the level that each permission takes before and after the
///   edit, on which the warnings rest, the level the edit itself takes, and
///   the account's own. That these come from the same reading of the room as
///   the entries is the shell's duty.
/// - MR-12: the function has no precondition and never panics.
///
/// # Errors
///
/// MR-11: where there is no write, all that is left to do in the room, the
/// lines of this request first, as [`Clear::again`] gives it. The permit is
/// used up.
pub fn levels_write(clear: Clear, permit: LevelsPermit) -> (write: Result<LevelsWrite, RoomChanges>)
    ensures
        write is Ok <==> spec_levels_fit(clear@, clear.default_level(), permit@),
        // MR-11, by the entries: all are power levels, and the default level
        // that the permit holds is the one just read.
        write is Ok ==> {
            &&& forall|k: int|
                0 <= k < clear@.lines.len() ==> spec_is_level((#[trigger] clear@.lines[k]).setting)
            &&& spec_now(clear@.room, Setting::DefaultLevel, clear.read_again()) == Held::Is(
                Value::Level(spec_default_level(permit@.default.old)),
            )
        },
        write matches Ok(write) ==> {
            &&& write.cleared() == clear
            &&& write.permission() == permit
        },
        // Nothing is lost where there is none.
        write matches Err(changes) ==> {
            &&& changes@ == (RoomLines { room: clear@.room, lines: clear@.lines + clear.rest() })
            &&& changes.listed_from() == clear.listed_from()
            &&& spec_all_given_back(clear, changes@)
        },
{
    proof {
        use_type_invariant(&clear);
        lemma_given_back(clear);
    }
    if levels_fit(&clear, &permit) {
        Ok(LevelsWrite { clear, permit })
    } else {
        Err(clear.again())
    }
}

/// Where the first field that names a setting is, or that none does.
proof fn lemma_read(fields: Seq<Field>, setting: Setting) -> (at: int)
    ensures
        at == -1 ==> spec_read(fields, setting) is Unread && forall|k: int|
            0 <= k < fields.len() ==> (#[trigger] fields[k]).setting != setting,
        at != -1 ==> spec_first_field(fields, setting, at) && spec_read(fields, setting) == (
        match fields[at].held {
            Held::Is(value) => if spec_known(setting, value) {
                Held::Is(value)
            } else {
                Held::Unread
            },
            other => other,
        }),
    decreases fields.len(),
{
    if fields.len() == 0 {
        -1
    } else if fields[0].setting == setting {
        0
    } else {
        let rest = fields.drop_first();
        let found = lemma_read(rest, setting);
        let to = if found == -1 {
            fields.len() as int
        } else {
            found + 1
        };
        assert forall|k: int| 0 <= k < to implies (#[trigger] fields[k]).setting != setting by {
            if k > 0 {
                assert(rest[k - 1] == fields[k]);
            }
        }
        if found == -1 {
            -1
        } else {
            assert(rest[found] == fields[found + 1]);
            found + 1
        }
    }
}

/// What the fields say, by the first that names the setting.
proof fn lemma_read_at(fields: Seq<Field>, setting: Setting, at: int)
    requires
        spec_first_field(fields, setting, at),
    ensures
        spec_read(fields, setting) == (match fields[at].held {
            Held::Is(value) => if spec_known(setting, value) {
                Held::Is(value)
            } else {
                Held::Unread
            },
            other => other,
        }),
{
    let found = lemma_read(fields, setting);
    assert(fields[at].setting == setting);
    assert(found != -1);
    assert(fields[found].setting == setting);
}

/// A value that was read is one that kyubi knows.
proof fn lemma_read_is_known(room: RoomModel, subject: Subject)
    ensures
        spec_held(room, subject) matches Held::Is(value) ==> spec_known(subject.setting, value),
{
    let found = lemma_read(room.fields, subject.setting);
}

/// The first places of the rooms that a test holds of, in their order. Every
/// walk over the rooms visits such places.
spec fn spec_places(rooms: Seq<RoomModel>, keep: spec_fn(RoomModel) -> bool) -> Seq<int>
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_places(rooms.drop_last(), keep);
        if spec_first_room(rooms, rooms.len() - 1) && keep(rooms.last()) {
            before.push(rooms.len() - 1)
        } else {
            before
        }
    }
}

/// The rooms that a test holds of, each once, in their order.
spec fn spec_where(rooms: Seq<RoomModel>, keep: spec_fn(RoomModel) -> bool) -> Seq<u64>
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_where(rooms.drop_last(), keep);
        if spec_first_room(rooms, rooms.len() - 1) && keep(rooms.last()) {
            before.push(rooms.last().room)
        } else {
            before
        }
    }
}

/// The test that holds of every room.
spec fn spec_any() -> spec_fn(RoomModel) -> bool {
    |room: RoomModel| true
}

/// Whether a setting of a room is known to be this.
spec fn spec_has(subject: Subject, held: Held) -> spec_fn(RoomModel) -> bool {
    |room: RoomModel| spec_held(room, subject) == held
}

/// Whether a room has one of these changes.
spec fn spec_has_lines(changes: Seq<Line>) -> spec_fn(RoomModel) -> bool {
    |room: RoomModel| spec_room_lines(changes, room.room).len() > 0
}

/// Whether a room, or a space, has one of these changes.
spec fn spec_changes_in(changes: Seq<Line>, space: bool) -> spec_fn(RoomModel) -> bool {
    |room: RoomModel| spec_room_lines(changes, room.room).len() > 0 && room.space == space
}

/// Two first places of one room are one place.
proof fn lemma_one_first_room(rooms: Seq<RoomModel>, one: int, other: int)
    requires
        spec_first_room(rooms, one),
        spec_first_room(rooms, other),
        rooms[one].room == rooms[other].room,
    ensures
        one == other,
{
}

/// Two first lines of one setting are one line.
proof fn lemma_one_first_row(rows: Seq<RowModel>, one: int, other: int)
    requires
        spec_first_row(rows, one),
        spec_first_row(rows, other),
        rows[one].subject.setting == rows[other].subject.setting,
    ensures
        one == other,
{
}

/// Whether a room is named before does not depend on those after it.
proof fn lemma_first_rooms_before(rooms: Seq<RoomModel>)
    requires
        rooms.len() > 0,
    ensures
        forall|i: int|
            #![trigger spec_first_room(rooms.drop_last(), i)]
            #![trigger spec_first_room(rooms, i)]
            i < rooms.len() - 1 ==> spec_first_room(rooms.drop_last(), i) == spec_first_room(
                rooms,
                i,
            ),
{
    let rest = rooms.drop_last();
    assert forall|i: int|
        #![trigger spec_first_room(rooms.drop_last(), i)]
        #![trigger spec_first_room(rooms, i)]
        i < rooms.len() - 1 implies spec_first_room(rooms.drop_last(), i) == spec_first_room(
        rooms,
        i,
    ) by {
        if 0 <= i {
            assert(rest[i] == rooms[i]);
            if spec_first_room(rest, i) {
                assert forall|before: int| 0 <= before < i implies (
                #[trigger] rooms[before]).room != rooms[i].room by {
                    assert(rest[before] == rooms[before]);
                }
            }
            if spec_first_room(rooms, i) {
                assert forall|before: int| 0 <= before < i implies (
                #[trigger] rest[before]).room != rest[i].room by {
                    assert(rest[before] == rooms[before]);
                }
            }
        }
    }
}

/// The same of the lines of the page.
proof fn lemma_first_rows_before(rows: Seq<RowModel>)
    requires
        rows.len() > 0,
    ensures
        forall|j: int|
            #![trigger spec_first_row(rows.drop_last(), j)]
            #![trigger spec_first_row(rows, j)]
            j < rows.len() - 1 ==> spec_first_row(rows.drop_last(), j) == spec_first_row(rows, j),
{
    let rest = rows.drop_last();
    assert forall|j: int|
        #![trigger spec_first_row(rows.drop_last(), j)]
        #![trigger spec_first_row(rows, j)]
        j < rows.len() - 1 implies spec_first_row(rows.drop_last(), j) == spec_first_row(
        rows,
        j,
    ) by {
        if 0 <= j {
            assert(rest[j] == rows[j]);
            if spec_first_row(rest, j) {
                assert forall|before: int| 0 <= before < j implies (
                #[trigger] rows[before]).subject.setting != rows[j].subject.setting by {
                    assert(rest[before] == rows[before]);
                }
            }
            if spec_first_row(rows, j) {
                assert forall|before: int| 0 <= before < j implies (
                #[trigger] rest[before]).subject.setting != rest[j].subject.setting by {
                    assert(rest[before] == rows[before]);
                }
            }
        }
    }
}

/// One more room, for the walks from the first room on.
proof fn lemma_one_more_room(rooms: Seq<RoomModel>, at: int)
    requires
        0 <= at < rooms.len(),
    ensures
        rooms.take(at + 1).len() == at + 1,
        rooms.take(at + 1).drop_last() == rooms.take(at),
        rooms.take(at + 1).last() == rooms[at],
        spec_first_room(rooms.take(at + 1), rooms.take(at + 1).len() - 1) == spec_first_room(
            rooms,
            at,
        ),
{
    let more = rooms.take(at + 1);
    assert(more.drop_last() =~= rooms.take(at));
    assert(more[at] == rooms[at]);
    if spec_first_room(rooms, at) {
        assert forall|before: int| 0 <= before < at implies (#[trigger] more[before]).room
            != more[at].room by {
            assert(more[before] == rooms[before]);
        }
    }
    if spec_first_room(more, at) {
        assert forall|before: int| 0 <= before < at implies (#[trigger] rooms[before]).room
            != rooms[at].room by {
            assert(more[before] == rooms[before]);
        }
    }
}

/// One more line of the page, for the walk from the first on.
proof fn lemma_one_more_row(rows: Seq<RowModel>, at: int)
    requires
        0 <= at < rows.len(),
    ensures
        rows.take(at + 1).len() == at + 1,
        rows.take(at + 1).drop_last() == rows.take(at),
        rows.take(at + 1).last() == rows[at],
        spec_first_row(rows.take(at + 1), rows.take(at + 1).len() - 1) == spec_first_row(rows, at),
{
    let more = rows.take(at + 1);
    assert(more.drop_last() =~= rows.take(at));
    assert(more[at] == rows[at]);
    if spec_first_row(rows, at) {
        assert forall|before: int| 0 <= before < at implies (
        #[trigger] more[before]).subject.setting != more[at].subject.setting by {
            assert(more[before] == rows[before]);
        }
    }
    if spec_first_row(more, at) {
        assert forall|before: int| 0 <= before < at implies (
        #[trigger] rows[before]).subject.setting != rows[at].subject.setting by {
            assert(more[before] == rows[before]);
        }
    }
}

/// The places are first ones that the test holds of, all of them, in their
/// order.
proof fn lemma_places(rooms: Seq<RoomModel>, keep: spec_fn(RoomModel) -> bool)
    ensures
        spec_places(rooms, keep).len() <= rooms.len(),
        forall|k: int|
            0 <= k < spec_places(rooms, keep).len() ==> spec_first_room(
                rooms,
                #[trigger] spec_places(rooms, keep)[k],
            ) && keep(rooms[spec_places(rooms, keep)[k]]),
        forall|k: int, l: int|
            #![trigger spec_places(rooms, keep)[k], spec_places(rooms, keep)[l]]
            0 <= k < l < spec_places(rooms, keep).len() ==> spec_places(rooms, keep)[k]
                < spec_places(rooms, keep)[l],
        forall|i: int| #[trigger]
            spec_first_room(rooms, i) && keep(rooms[i]) ==> spec_places(rooms, keep).contains(i),
    decreases rooms.len(),
{
    let places = spec_places(rooms, keep);
    if rooms.len() > 0 {
        let rest = rooms.drop_last();
        let last = rooms.len() - 1;
        let before = spec_places(rest, keep);
        lemma_places(rest, keep);
        lemma_first_rooms_before(rooms);
        assert forall|k: int| 0 <= k < places.len() implies spec_first_room(
            rooms,
            #[trigger] places[k],
        ) && keep(rooms[places[k]]) by {
            if k < before.len() {
                assert(places[k] == before[k]);
                assert(spec_first_room(rest, before[k]));
                assert(rest[before[k]] == rooms[before[k]]);
            }
        }
        assert forall|k: int, l: int|
            #![trigger places[k], places[l]]
            0 <= k < l < places.len() implies places[k] < places[l] by {
            assert(places[k] == before[k]);
            assert(spec_first_room(rest, before[k]));
            if l < before.len() {
                assert(places[l] == before[l]);
            }
        }
        assert forall|i: int| #[trigger]
            spec_first_room(rooms, i) && keep(rooms[i]) implies places.contains(i) by {
            if i < last {
                assert(spec_first_room(rest, i));
                assert(rest[i] == rooms[i]);
                assert(before.contains(i));
                let k = choose|k: int| 0 <= k < before.len() && before[k] == i;
                assert(places[k] == i);
            } else {
                assert(places[before.len() as int] == i);
            }
        }
    }
}

/// The rooms that a test holds of are those at the places it holds of.
proof fn lemma_where(rooms: Seq<RoomModel>, keep: spec_fn(RoomModel) -> bool)
    ensures
        spec_where(rooms, keep).len() == spec_places(rooms, keep).len(),
        forall|k: int|
            #![trigger spec_where(rooms, keep)[k]]
            #![trigger spec_places(rooms, keep)[k]]
            0 <= k < spec_where(rooms, keep).len() ==> spec_where(rooms, keep)[k]
                == rooms[spec_places(rooms, keep)[k]].room,
    decreases rooms.len(),
{
    if rooms.len() > 0 {
        let rest = rooms.drop_last();
        lemma_where(rest, keep);
        lemma_places(rest, keep);
        assert forall|k: int|
            #![trigger spec_where(rooms, keep)[k]]
            #![trigger spec_places(rooms, keep)[k]]
            0 <= k < spec_where(rooms, keep).len() implies spec_where(rooms, keep)[k]
            == rooms[spec_places(rooms, keep)[k]].room by {
            let before = spec_places(rest, keep);
            if k < before.len() {
                assert(spec_places(rooms, keep)[k] == before[k]);
                assert(spec_where(rooms, keep)[k] == spec_where(rest, keep)[k]);
                assert(spec_first_room(rest, before[k]));
                assert(rest[before[k]] == rooms[before[k]]);
            }
        }
    }
}

/// Such a list names a room once, and exactly where the test holds of the
/// place that counts.
proof fn lemma_where_names(rooms: Seq<RoomModel>, keep: spec_fn(RoomModel) -> bool)
    ensures
        spec_where(rooms, keep).no_duplicates(),
        forall|i: int| #[trigger]
            spec_first_room(rooms, i) ==> (spec_where(rooms, keep).contains(rooms[i].room)
                <==> keep(rooms[i])),
{
    let list = spec_where(rooms, keep);
    let places = spec_places(rooms, keep);
    lemma_where(rooms, keep);
    lemma_places(rooms, keep);
    assert forall|k: int, l: int| 0 <= k < l < list.len() implies list[k] != list[l] by {
        assert(places[k] < places[l]);
        assert(spec_first_room(rooms, places[k]));
        assert(spec_first_room(rooms, places[l]));
        assert(rooms[places[k]].room != rooms[places[l]].room);
    }
    assert forall|i: int| #[trigger] spec_first_room(rooms, i) implies (list.contains(
        rooms[i].room,
    ) <==> keep(rooms[i])) by {
        if list.contains(rooms[i].room) {
            let k = choose|k: int| 0 <= k < list.len() && list[k] == rooms[i].room;
            assert(spec_first_room(rooms, places[k]));
            lemma_one_first_room(rooms, i, places[k]);
        }
        if keep(rooms[i]) {
            assert(places.contains(i));
            let k = choose|k: int| 0 <= k < places.len() && places[k] == i;
            assert(list[k] == rooms[i].room);
        }
    }
}

/// MR-3. The rooms of which a setting is this, by the test.
proof fn lemma_rooms_with(rooms: Seq<RoomModel>, subject: Subject, held: Held)
    ensures
        spec_rooms_with(rooms, subject, held) == spec_where(rooms, spec_has(subject, held)),
    decreases rooms.len(),
{
    if rooms.len() > 0 {
        lemma_rooms_with(rooms.drop_last(), subject, held);
    }
}

/// MR-3, in the terms of the rooms.
proof fn lemma_lists_rooms(rooms: Seq<RoomModel>, subject: Subject, held: Held)
    ensures
        spec_lists_rooms(spec_rooms_with(rooms, subject, held), rooms, subject, held),
{
    let keep = spec_has(subject, held);
    let list = spec_rooms_with(rooms, subject, held);
    let places = spec_places(rooms, keep);
    lemma_rooms_with(rooms, subject, held);
    lemma_where(rooms, keep);
    lemma_where_names(rooms, keep);
    lemma_places(rooms, keep);
    assert forall|k: int| 0 <= k < list.len() implies spec_names_room(
        rooms,
        #[trigger] list[k],
    ) by {
        assert(spec_first_room(rooms, places[k]));
    }
    assert forall|k: int, l: int, i: int, j: int|
        #![trigger list[k], list[l], spec_first_room(rooms, i), spec_first_room(rooms, j)]
        0 <= k < l < list.len() && spec_first_room(rooms, i) && spec_first_room(rooms, j)
            && rooms[i].room == list[k] && rooms[j].room == list[l] implies i < j by {
        assert(spec_first_room(rooms, places[k]));
        assert(spec_first_room(rooms, places[l]));
        lemma_one_first_room(rooms, i, places[k]);
        lemma_one_first_room(rooms, j, places[l]);
    }
}

/// Whether some room has a setting at this value.
spec fn spec_some_has(rooms: Seq<RoomModel>, subject: Subject, value: Value) -> bool {
    exists|i: int| #[trigger]
        spec_first_room(rooms, i) && spec_held(rooms[i], subject) == Held::Is(value)
}

/// MR-3. The values are those that some room has, each once.
proof fn lemma_values(rooms: Seq<RoomModel>, subject: Subject)
    ensures
        forall|g: int, h: int|
            #![trigger spec_values(rooms, subject)[g], spec_values(rooms, subject)[h]]
            0 <= g < h < spec_values(rooms, subject).len() ==> spec_values(rooms, subject)[g]
                != spec_values(rooms, subject)[h],
        forall|g: int|
            0 <= g < spec_values(rooms, subject).len() ==> spec_some_has(
                rooms,
                subject,
                #[trigger] spec_values(rooms, subject)[g],
            ),
        forall|i: int| #[trigger]
            spec_first_room(rooms, i) && spec_held(rooms[i], subject) is Is ==> spec_values(
                rooms,
                subject,
            ).contains(spec_held(rooms[i], subject)->Is_0),
    decreases rooms.len(),
{
    let values = spec_values(rooms, subject);
    if rooms.len() > 0 {
        let rest = rooms.drop_last();
        let last = rooms.len() - 1;
        let before = spec_values(rest, subject);
        lemma_values(rest, subject);
        lemma_first_rooms_before(rooms);
        assert(before.len() <= values.len());
        assert forall|g: int| 0 <= g < before.len() implies values[g] == before[g] by {}
        assert forall|g: int, h: int|
            #![trigger values[g], values[h]]
            0 <= g < h < values.len() implies values[g] != values[h] by {
            assert(values[g] == before[g]);
            if h < before.len() {
                assert(values[h] == before[h]);
            } else {
                assert(before.contains(before[g]));
            }
        }
        assert forall|g: int| 0 <= g < values.len() implies spec_some_has(
            rooms,
            subject,
            #[trigger] values[g],
        ) by {
            if g < before.len() {
                assert(spec_some_has(rest, subject, before[g]));
                let i = choose|i: int| #[trigger]
                    spec_first_room(rest, i) && spec_held(rest[i], subject) == Held::Is(before[g]);
                assert(spec_first_room(rooms, i));
                assert(rest[i] == rooms[i]);
            } else {
                assert(spec_first_room(rooms, last));
            }
        }
        assert forall|i: int| #[trigger]
            spec_first_room(rooms, i) && spec_held(rooms[i], subject) is Is implies values.contains(
            spec_held(rooms[i], subject)->Is_0,
        ) by {
            let value = spec_held(rooms[i], subject)->Is_0;
            if i < last {
                assert(spec_first_room(rest, i));
                assert(rest[i] == rooms[i]);
                assert(before.contains(value));
                let g = choose|g: int| 0 <= g < before.len() && before[g] == value;
                assert(values[g] == value);
            } else if before.contains(value) {
                assert(values == before);
            } else {
                assert(values[before.len() as int] == value);
            }
        }
    }
}

/// A value that is not among those the rooms have has no rooms.
proof fn lemma_no_room_has_it(rooms: Seq<RoomModel>, subject: Subject, value: Value)
    requires
        !spec_values(rooms, subject).contains(value),
    ensures
        spec_rooms_with(rooms, subject, Held::Is(value)) == Seq::<u64>::empty(),
{
    let keep = spec_has(subject, Held::Is(value));
    let list = spec_rooms_with(rooms, subject, Held::Is(value));
    lemma_rooms_with(rooms, subject, Held::Is(value));
    lemma_where(rooms, keep);
    lemma_places(rooms, keep);
    lemma_values(rooms, subject);
    if list.len() > 0 {
        let i = spec_places(rooms, keep)[0];
        assert(spec_first_room(rooms, i));
        assert(spec_held(rooms[i], subject) == Held::Is(value));
    }
    assert(list =~= Seq::<u64>::empty());
}

/// The groups are the same with one more room that is in none of them.
proof fn lemma_grouped_stays(groups: Seq<Group>, rooms: Seq<RoomModel>, subject: Subject)
    requires
        rooms.len() > 0,
        spec_grouped(groups, rooms.drop_last(), subject),
        !(spec_first_room(rooms, rooms.len() - 1) && spec_held(rooms.last(), subject) is Is),
    ensures
        spec_grouped(groups, rooms, subject),
{
    let values = spec_values(rooms, subject);
    assert(values == spec_values(rooms.drop_last(), subject));
    assert forall|g: int| 0 <= g < groups.len() implies spec_is_group(
        #[trigger] groups[g],
        rooms,
        subject,
        values[g],
    ) by {
        assert(spec_is_group(groups[g], rooms.drop_last(), subject, values[g]));
    }
}

/// MR-2. What [`spec_agreement`] says, in the terms of the rooms.
proof fn lemma_agreement(rooms: Seq<RoomModel>, subject: Subject)
    ensures
        forall|value: Value| #[trigger]
            spec_all_have(rooms, subject, value) <==> spec_state(rooms, subject).agreement
                == Agreement::Same(value),
        spec_state(rooms, subject).agreement is Different <==> spec_two_differ(rooms, subject),
        spec_state(rooms, subject).agreement is Nowhere <==> forall|i: int| #[trigger]
            spec_first_room(rooms, i) ==> spec_held(rooms[i], subject) is Without,
{
    let values = spec_values(rooms, subject);
    let unread = spec_rooms_with(rooms, subject, Held::Unread);
    let agreement = spec_state(rooms, subject).agreement;
    assert(agreement == spec_agreement(values, unread));
    lemma_values(rooms, subject);
    lemma_lists_rooms(rooms, subject, Held::Unread);
    // Of an unread room the list says so, and it has one where it has any.
    if unread.len() > 0 {
        assert(spec_names_room(rooms, unread[0]));
        let i = choose|i: int| #[trigger]
            spec_first_room(rooms, i) && rooms[i].room == unread[0];
        assert(unread.contains(rooms[i].room));
        assert(spec_first_room(rooms, i) && spec_held(rooms[i], subject) == Held::Unread);
    }
    assert forall|i: int| #[trigger]
        spec_first_room(rooms, i) && unread.len() == 0 implies !(spec_held(
        rooms[i],
        subject,
    ) is Unread) by {
        assert(!unread.contains(rooms[i].room));
    }
    if values.len() > 0 {
        assert(spec_some_has(rooms, subject, values[0]));
    }
    if values.len() > 1 {
        assert(spec_some_has(rooms, subject, values[1]));
        assert(values[0] != values[1]);
        let i = choose|i: int| #[trigger]
            spec_first_room(rooms, i) && spec_held(rooms[i], subject) == Held::Is(values[0]);
        let j = choose|j: int| #[trigger]
            spec_first_room(rooms, j) && spec_held(rooms[j], subject) == Held::Is(values[1]);
        assert(spec_first_room(rooms, i) && spec_first_room(rooms, j));
        assert(spec_two_differ(rooms, subject));
    }
    assert forall|value: Value| #[trigger]
        spec_all_have(rooms, subject, value) <==> agreement == Agreement::Same(value) by {
        if spec_all_have(rooms, subject, value) {
            let i = choose|i: int| #[trigger]
                spec_first_room(rooms, i) && spec_held(rooms[i], subject) == Held::Is(value);
            assert(values.contains(value));
        }
        if agreement == Agreement::Same(value) {
            assert(values[0] == value);
            assert forall|i: int| #[trigger] spec_first_room(rooms, i) implies {
                ||| spec_held(rooms[i], subject) == Held::Is(value)
                ||| spec_held(rooms[i], subject) is Without
            } by {
                if spec_held(rooms[i], subject) is Is {
                    assert(values.contains(spec_held(rooms[i], subject)->Is_0));
                }
            }
        }
    }
    if spec_two_differ(rooms, subject) {
        let (i, j) = choose|i: int, j: int|
            #![trigger spec_first_room(rooms, i), spec_first_room(rooms, j)]
            spec_first_room(rooms, i) && spec_first_room(rooms, j) && spec_held(
                rooms[i],
                subject,
            ) is Is && spec_held(rooms[j], subject) is Is && spec_held(rooms[i], subject)
                != spec_held(rooms[j], subject);
        assert(values.contains(spec_held(rooms[i], subject)->Is_0));
        assert(values.contains(spec_held(rooms[j], subject)->Is_0));
    }
    if agreement is Nowhere {
        assert forall|i: int| #[trigger] spec_first_room(rooms, i) implies spec_held(
            rooms[i],
            subject,
        ) is Without by {
            if spec_held(rooms[i], subject) is Is {
                assert(values.contains(spec_held(rooms[i], subject)->Is_0));
            }
        }
    }
}

/// MR-2 and MR-3, as [`state_of`] says them of its answer.
proof fn lemma_state(rooms: Seq<RoomModel>, subject: Subject)
    ensures
        forall|value: Value| #[trigger]
            spec_all_have(rooms, subject, value) <==> spec_state(rooms, subject).agreement
                == Agreement::Same(value),
        spec_state(rooms, subject).agreement is Different <==> spec_two_differ(rooms, subject),
        spec_state(rooms, subject).agreement is Nowhere <==> forall|i: int| #[trigger]
            spec_first_room(rooms, i) ==> spec_held(rooms[i], subject) is Without,
        spec_lists_rooms(spec_state(rooms, subject).unread, rooms, subject, Held::Unread),
        spec_lists_rooms(spec_state(rooms, subject).without, rooms, subject, Held::Without),
        forall|g: int|
            0 <= g < spec_state(rooms, subject).groups.len() ==> (#[trigger] spec_state(
                rooms,
                subject,
            ).groups[g]).rooms.len() > 0 && spec_lists_rooms(
                spec_state(rooms, subject).groups[g].rooms,
                rooms,
                subject,
                Held::Is(spec_state(rooms, subject).groups[g].value),
            ),
        forall|i: int| #[trigger]
            spec_first_room(rooms, i) && spec_held(rooms[i], subject) is Is ==> exists|g: int|
                0 <= g < spec_state(rooms, subject).groups.len() && Held::Is(
                    (#[trigger] spec_state(rooms, subject).groups[g]).value,
                ) == spec_held(rooms[i], subject),
        forall|g: int, h: int|
            #![trigger spec_state(rooms, subject).groups[g], spec_state(rooms, subject).groups[h]]
            0 <= g < h < spec_state(rooms, subject).groups.len() ==> spec_state(
                rooms,
                subject,
            ).groups[g].value != spec_state(rooms, subject).groups[h].value,
{
    let values = spec_values(rooms, subject);
    let groups = spec_state(rooms, subject).groups;
    lemma_agreement(rooms, subject);
    lemma_lists_rooms(rooms, subject, Held::Unread);
    lemma_lists_rooms(rooms, subject, Held::Without);
    lemma_values(rooms, subject);
    assert(groups.len() == values.len());
    assert forall|g: int| 0 <= g < groups.len() implies (#[trigger] groups[g]).rooms.len() > 0
        && spec_lists_rooms(
        groups[g].rooms,
        rooms,
        subject,
        Held::Is(groups[g].value),
    ) by {
        lemma_lists_rooms(rooms, subject, Held::Is(values[g]));
        assert(groups[g].value == values[g]);
        assert(spec_some_has(rooms, subject, values[g]));
        let i = choose|i: int| #[trigger]
            spec_first_room(rooms, i) && spec_held(rooms[i], subject) == Held::Is(values[g]);
        assert(groups[g].rooms.contains(rooms[i].room));
    }
    assert forall|i: int| #[trigger]
        spec_first_room(rooms, i) && spec_held(rooms[i], subject) is Is implies exists|g: int|
        0 <= g < groups.len() && Held::Is((#[trigger] groups[g]).value) == spec_held(
            rooms[i],
            subject,
        ) by {
        let value = spec_held(rooms[i], subject)->Is_0;
        assert(values.contains(value));
        let g = choose|g: int| 0 <= g < values.len() && values[g] == value;
        assert(groups[g].value == value);
    }
    assert forall|g: int, h: int|
        #![trigger groups[g], groups[h]]
        0 <= g < h < groups.len() implies groups[g].value != groups[h].value by {
        assert(values[g] != values[h]);
    }
}

/// MR-4. The pairs of one edited setting, by the places of the rooms.
proof fn lemma_row_pairs(rooms: Seq<RoomModel>, subject: Subject, edited: EditedModel)
    ensures
        spec_row_pairs(rooms, subject, edited).len() == spec_places(rooms, spec_any()).len(),
        forall|k: int|
            #![trigger spec_row_pairs(rooms, subject, edited)[k]]
            #![trigger spec_places(rooms, spec_any())[k]]
            0 <= k < spec_row_pairs(rooms, subject, edited).len() ==> spec_row_pairs(
                rooms,
                subject,
                edited,
            )[k] == spec_pair(rooms[spec_places(rooms, spec_any())[k]], subject, edited),
    decreases rooms.len(),
{
    if rooms.len() > 0 {
        let rest = rooms.drop_last();
        lemma_row_pairs(rest, subject, edited);
        lemma_places(rest, spec_any());
        assert forall|k: int|
            #![trigger spec_row_pairs(rooms, subject, edited)[k]]
            #![trigger spec_places(rooms, spec_any())[k]]
            0 <= k < spec_row_pairs(rooms, subject, edited).len() implies spec_row_pairs(
            rooms,
            subject,
            edited,
        )[k] == spec_pair(rooms[spec_places(rooms, spec_any())[k]], subject, edited) by {
            let before = spec_places(rest, spec_any());
            if k < before.len() {
                assert(spec_places(rooms, spec_any())[k] == before[k]);
                assert(spec_row_pairs(rooms, subject, edited)[k] == spec_row_pairs(
                    rest,
                    subject,
                    edited,
                )[k]);
                assert(spec_first_room(rest, before[k]));
                assert(rest[before[k]] == rooms[before[k]]);
            }
        }
    }
}

/// Where each pair of the list is from: the place of its room, and that of
/// its line.
spec fn spec_sources(rooms: Seq<RoomModel>, rows: Seq<RowModel>) -> Seq<(int, int)>
    decreases rows.len(),
{
    if rows.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_sources(rooms, rows.drop_last());
        if rows.last().edited is Some && spec_first_row(rows, rows.len() - 1) {
            before + spec_places(rooms, spec_any()).map_values(|i: int| (i, rows.len() - 1))
        } else {
            before
        }
    }
}

/// Whether a pair is what this room and this line of the page lead to.
spec fn spec_is_from(
    rooms: Seq<RoomModel>,
    rows: Seq<RowModel>,
    pair: Pair,
    source: (int, int),
) -> bool {
    &&& spec_first_room(rooms, source.0)
    &&& spec_first_row(rows, source.1)
    &&& rows[source.1].edited is Some
    &&& pair == spec_pair(
        rooms[source.0],
        rows[source.1].subject,
        rows[source.1].edited->0,
    )
}

/// Whether one source comes before another in the list.
spec fn spec_source_before(one: (int, int), other: (int, int)) -> bool {
    one.1 < other.1 || one.1 == other.1 && one.0 < other.0
}

/// MR-4. Each pair is from its source, all sources have one, and they are in
/// the order of the page.
proof fn lemma_sources(rooms: Seq<RoomModel>, rows: Seq<RowModel>)
    ensures
        spec_sources(rooms, rows).len() == spec_pairs(rooms, rows).len(),
        forall|k: int|
            #![trigger spec_pairs(rooms, rows)[k]]
            #![trigger spec_sources(rooms, rows)[k]]
            0 <= k < spec_pairs(rooms, rows).len() ==> spec_is_from(
                rooms,
                rows,
                spec_pairs(rooms, rows)[k],
                spec_sources(rooms, rows)[k],
            ),
        forall|k: int, l: int|
            #![trigger spec_sources(rooms, rows)[k], spec_sources(rooms, rows)[l]]
            0 <= k < l < spec_sources(rooms, rows).len() ==> spec_source_before(
                spec_sources(rooms, rows)[k],
                spec_sources(rooms, rows)[l],
            ),
        forall|i: int, j: int|
            #![trigger spec_first_room(rooms, i), spec_first_row(rows, j)]
            spec_first_room(rooms, i) && spec_first_row(rows, j) && rows[j].edited is Some
                ==> spec_sources(rooms, rows).contains((i, j)),
    decreases rows.len(),
{
    let pairs = spec_pairs(rooms, rows);
    let sources = spec_sources(rooms, rows);
    if rows.len() > 0 {
        let rest = rows.drop_last();
        let last = rows.len() - 1;
        let some_pairs = spec_pairs(rooms, rest);
        let some = spec_sources(rooms, rest);
        let places = spec_places(rooms, spec_any());
        let added = rows.last().edited is Some && spec_first_row(rows, last);
        lemma_sources(rooms, rest);
        lemma_first_rows_before(rows);
        lemma_places(rooms, spec_any());
        if added {
            lemma_row_pairs(rooms, rows.last().subject, rows.last().edited->0);
        }
        assert forall|k: int| 0 <= k < some.len() implies {
            &&& pairs[k] == some_pairs[k]
            &&& #[trigger] sources[k] == some[k]
            &&& sources[k].1 < last
            &&& spec_is_from(rooms, rows, pairs[k], sources[k])
        } by {
            assert(spec_is_from(rooms, rest, some_pairs[k], some[k]));
            assert(rest[some[k].1] == rows[some[k].1]);
        }
        assert forall|k: int| some.len() <= k < pairs.len() implies {
            &&& added
            &&& #[trigger] sources[k] == (places[k - some.len()], last)
            &&& spec_is_from(rooms, rows, pairs[k], sources[k])
        } by {
            assert(spec_first_room(rooms, places[k - some.len()]));
        }
        assert forall|k: int|
            #![trigger pairs[k]]
            #![trigger sources[k]]
            0 <= k < pairs.len() implies spec_is_from(rooms, rows, pairs[k], sources[k]) by {
            let source = sources[k];
        }
        assert forall|k: int, l: int|
            #![trigger sources[k], sources[l]]
            0 <= k < l < sources.len() implies spec_source_before(sources[k], sources[l]) by {
            if l < some.len() {
                assert(spec_source_before(some[k], some[l]));
            } else if k >= some.len() {
                assert(places[k - some.len()] < places[l - some.len()]);
            }
        }
        assert forall|i: int, j: int|
            #![trigger spec_first_room(rooms, i), spec_first_row(rows, j)]
            spec_first_room(rooms, i) && spec_first_row(rows, j)
                && rows[j].edited is Some implies sources.contains((i, j)) by {
            if j < last {
                assert(spec_first_row(rest, j));
                assert(rest[j] == rows[j]);
                assert(some.contains((i, j)));
                let k = choose|k: int| 0 <= k < some.len() && some[k] == (i, j);
                assert(sources[k] == (i, j));
            } else {
                assert(places.contains(i));
                let k = choose|k: int| 0 <= k < places.len() && places[k] == i;
                assert(sources[some.len() + k] == (i, j));
            }
        }
    }
}

/// MR-4. The room and the line a pair is of are its source.
proof fn lemma_is_of(facts: PlanFacts, k: int, i: int, j: int)
    requires
        0 <= k < spec_pairs(facts.rooms, facts.rows).len(),
        spec_is_of(facts, spec_pairs(facts.rooms, facts.rows)[k], i, j),
    ensures
        spec_sources(facts.rooms, facts.rows)[k] == (i, j),
        spec_is_from(facts.rooms, facts.rows, spec_pairs(facts.rooms, facts.rows)[k], (i, j)),
{
    lemma_sources(facts.rooms, facts.rows);
    let pair = spec_pairs(facts.rooms, facts.rows)[k];
    let source = spec_sources(facts.rooms, facts.rows)[k];
    assert(spec_is_from(facts.rooms, facts.rows, pair, source));
    lemma_one_first_room(facts.rooms, i, source.0);
    lemma_one_first_row(facts.rows, j, source.1);
}

/// MR-4, in the terms of the page.
proof fn lemma_covers(facts: PlanFacts)
    ensures
        spec_covers(facts, spec_pairs(facts.rooms, facts.rows)),
{
    let pairs = spec_pairs(facts.rooms, facts.rows);
    let sources = spec_sources(facts.rooms, facts.rows);
    lemma_sources(facts.rooms, facts.rows);
    assert forall|k: int| 0 <= k < pairs.len() implies spec_is_of_page(
        facts,
        #[trigger] pairs[k],
    ) by {
        assert(spec_is_from(facts.rooms, facts.rows, pairs[k], sources[k]));
        assert(spec_is_of(facts, pairs[k], sources[k].0, sources[k].1));
    }
    assert forall|i: int, j: int|
        #![trigger spec_first_room(facts.rooms, i), spec_first_row(facts.rows, j)]
        spec_first_room(facts.rooms, i) && spec_first_row(facts.rows, j)
            && facts.rows[j].edited is Some implies exists|k: int|
        0 <= k < pairs.len() && spec_is_of(facts, #[trigger] pairs[k], i, j) by {
        assert(sources.contains((i, j)));
        let k = choose|k: int| 0 <= k < sources.len() && sources[k] == (i, j);
        assert(spec_is_from(facts.rooms, facts.rows, pairs[k], sources[k]));
        assert(spec_is_of(facts, pairs[k], i, j));
    }
    assert forall|k: int, l: int, i: int, j: int, m: int, n: int|
        #![trigger spec_is_of(facts, pairs[k], i, j), spec_is_of(facts, pairs[l], m, n)]
        0 <= k < l < pairs.len() && spec_is_of(facts, pairs[k], i, j) && spec_is_of(
            facts,
            pairs[l],
            m,
            n,
        ) implies j < n || j == n && i < m by {
        lemma_is_of(facts, k, i, j);
        lemma_is_of(facts, l, m, n);
        assert(spec_source_before(sources[k], sources[l]));
    }
}

/// MR-5, each fate exactly where it is due.
proof fn lemma_pair_is_judged(room: RoomModel, subject: Subject, edited: EditedModel)
    ensures
        spec_judged(room, spec_held(room, subject), edited, spec_pair(room, subject, edited)),
        spec_not_for(room, subject) ==> spec_pair(room, subject, edited).fate is Without,
{
}

/// MR-5 and MR-15, as [`plan`] says them of its list.
proof fn lemma_judged(facts: PlanFacts)
    ensures
        forall|k: int, i: int, j: int|
            0 <= k < spec_pairs(facts.rooms, facts.rows).len() && #[trigger] spec_is_of(
                facts,
                spec_pairs(facts.rooms, facts.rows)[k],
                i,
                j,
            ) ==> spec_judged(
                facts.rooms[i],
                spec_held(facts.rooms[i], facts.rows[j].subject),
                facts.rows[j].edited->0,
                spec_pairs(facts.rooms, facts.rows)[k],
            ),
        forall|k: int, i: int, j: int|
            0 <= k < spec_pairs(facts.rooms, facts.rows).len() && #[trigger] spec_is_of(
                facts,
                spec_pairs(facts.rooms, facts.rows)[k],
                i,
                j,
            ) && spec_not_for(facts.rooms[i], facts.rows[j].subject) ==> spec_pairs(
                facts.rooms,
                facts.rows,
            )[k].fate is Without,
{
    let pairs = spec_pairs(facts.rooms, facts.rows);
    assert forall|k: int, i: int, j: int|
        0 <= k < pairs.len() && #[trigger] spec_is_of(facts, pairs[k], i, j) implies spec_judged(
        facts.rooms[i],
        spec_held(facts.rooms[i], facts.rows[j].subject),
        facts.rows[j].edited->0,
        pairs[k],
    ) && (spec_not_for(facts.rooms[i], facts.rows[j].subject) ==> pairs[k].fate is Without) by {
        lemma_is_of(facts, k, i, j);
        lemma_pair_is_judged(facts.rooms[i], facts.rows[j].subject, facts.rows[j].edited->0);
    }
}

/// MR-5. A change has an old value.
proof fn lemma_a_change_was_read(rooms: Seq<RoomModel>, rows: Seq<RowModel>)
    ensures
        forall|k: int|
            0 <= k < spec_pairs(rooms, rows).len() && (#[trigger] spec_pairs(
                rooms,
                rows,
            )[k]).fate is Change ==> spec_pairs(rooms, rows)[k].old is Some,
{
    let pairs = spec_pairs(rooms, rows);
    lemma_sources(rooms, rows);
    assert forall|k: int|
        0 <= k < pairs.len() && (#[trigger] pairs[k]).fate is Change implies pairs[k].old is Some by {
        assert(spec_is_from(rooms, rows, pairs[k], spec_sources(rooms, rows)[k]));
    }
}

/// MR-8. The changes with one more pair.
proof fn lemma_changes_push(pairs: Seq<Pair>, pair: Pair)
    ensures
        spec_changes(pairs.push(pair)) == match spec_line(pair) {
            Some(line) => spec_changes(pairs).push(line),
            None => spec_changes(pairs),
        },
{
    assert(pairs.push(pair).drop_last() =~= pairs);
}

/// Whether one of the pairs is this change.
spec fn spec_gives(pairs: Seq<Pair>, line: Line) -> bool {
    exists|k: int| 0 <= k < pairs.len() && spec_line(#[trigger] pairs[k]) == Some(line)
}

/// MR-8. The changes are those that a pair is.
proof fn lemma_changes(pairs: Seq<Pair>)
    ensures
        spec_changes(pairs).len() <= pairs.len(),
        forall|line: Line| #[trigger]
            spec_changes(pairs).contains(line) <==> spec_gives(pairs, line),
    decreases pairs.len(),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    let changes = spec_changes(pairs);
    if pairs.len() > 0 {
        let rest = pairs.drop_last();
        let last = pairs.len() - 1;
        lemma_changes(rest);
        assert(rest.push(pairs.last()) =~= pairs);
        lemma_changes_push(rest, pairs.last());
        assert forall|line: Line| #[trigger] changes.contains(line) <==> spec_gives(
            pairs,
            line,
        ) by {
            if spec_gives(pairs, line) {
                let k = choose|k: int|
                    0 <= k < pairs.len() && spec_line(#[trigger] pairs[k]) == Some(line);
                if k < last {
                    assert(rest[k] == pairs[k]);
                    assert(spec_gives(rest, line));
                }
            }
            if changes.contains(line) {
                if spec_changes(rest).contains(line) {
                    assert(spec_gives(rest, line));
                    let k = choose|k: int|
                        0 <= k < rest.len() && spec_line(#[trigger] rest[k]) == Some(line);
                    assert(rest[k] == pairs[k]);
                } else {
                    assert(spec_line(pairs[last]) == Some(line));
                }
            }
        }
    } else {
        assert forall|line: Line| #[trigger] changes.contains(line) <==> spec_gives(
            pairs,
            line,
        ) by {}
    }
}

/// MR-7. There is no change exactly where no pair is one.
proof fn lemma_no_change(facts: PlanFacts)
    ensures
        ({
            let pairs = spec_pairs(facts.rooms, facts.rows);
            spec_changes(pairs).len() == 0 <==> forall|k: int|
                0 <= k < pairs.len() ==> !((#[trigger] pairs[k]).fate is Change)
        }),
{
    let pairs = spec_pairs(facts.rooms, facts.rows);
    let changes = spec_changes(pairs);
    lemma_changes(pairs);
    lemma_a_change_was_read(facts.rooms, facts.rows);
    if changes.len() == 0 {
        assert forall|k: int| 0 <= k < pairs.len() implies !((
        #[trigger] pairs[k]).fate is Change) by {
            if pairs[k].fate is Change {
                let line = spec_line(pairs[k])->0;
                assert(spec_gives(pairs, line));
                assert(changes.contains(line));
            }
        }
    } else {
        assert(changes.contains(changes[0]));
        assert(spec_gives(pairs, changes[0]));
    }
}

/// Whether no room has two of these changes for one setting.
spec fn spec_apart(changes: Seq<Line>) -> bool {
    forall|a: int, b: int|
        #![trigger changes[a], changes[b]]
        0 <= a < b < changes.len() && changes[a].room == changes[b].room ==> changes[a].setting
            != changes[b].setting
}

/// Whether no room has two of these pairs for one setting.
spec fn spec_pairs_apart(pairs: Seq<Pair>) -> bool {
    forall|a: int, b: int|
        #![trigger pairs[a], pairs[b]]
        0 <= a < b < pairs.len() && pairs[a].room == pairs[b].room ==> pairs[a].setting
            != pairs[b].setting
}

/// MR-4. No room has two pairs of one setting.
proof fn lemma_pairs_apart(rooms: Seq<RoomModel>, rows: Seq<RowModel>)
    ensures
        spec_pairs_apart(spec_pairs(rooms, rows)),
{
    let pairs = spec_pairs(rooms, rows);
    let sources = spec_sources(rooms, rows);
    lemma_sources(rooms, rows);
    assert forall|a: int, b: int|
        #![trigger pairs[a], pairs[b]]
        0 <= a < b < pairs.len() && pairs[a].room == pairs[b].room implies pairs[a].setting
        != pairs[b].setting by {
        assert(spec_is_from(rooms, rows, pairs[a], sources[a]));
        assert(spec_is_from(rooms, rows, pairs[b], sources[b]));
        assert(spec_source_before(sources[a], sources[b]));
        lemma_one_first_room(rooms, sources[a].0, sources[b].0);
        if pairs[a].setting == pairs[b].setting {
            lemma_one_first_row(rows, sources[a].1, sources[b].1);
        }
    }
}

/// MR-8. So no room has two changes of one setting.
proof fn lemma_changes_apart(pairs: Seq<Pair>)
    requires
        spec_pairs_apart(pairs),
    ensures
        spec_apart(spec_changes(pairs)),
    decreases pairs.len(),
{
    if pairs.len() > 0 {
        let rest = pairs.drop_last();
        let last = pairs.len() - 1;
        let before = spec_changes(rest);
        let changes = spec_changes(pairs);
        assert forall|a: int, b: int|
            #![trigger rest[a], rest[b]]
            0 <= a < b < rest.len() && rest[a].room == rest[b].room implies rest[a].setting
            != rest[b].setting by {
            assert(rest[a] == pairs[a]);
            assert(rest[b] == pairs[b]);
        }
        lemma_changes_apart(rest);
        lemma_changes(rest);
        assert forall|a: int, b: int|
            #![trigger changes[a], changes[b]]
            0 <= a < b < changes.len() && changes[a].room
                == changes[b].room implies changes[a].setting != changes[b].setting by {
            assert(changes[a] == before[a]);
            if b < before.len() {
                assert(changes[b] == before[b]);
            } else {
                assert(before.contains(before[a]));
                assert(spec_gives(rest, before[a]));
                let k = choose|k: int|
                    0 <= k < rest.len() && spec_line(#[trigger] rest[k]) == Some(before[a]);
                assert(rest[k] == pairs[k]);
                assert(spec_line(pairs[last]) == Some(changes[b]));
            }
        }
    }
}

/// Where the items that a filter keeps come from.
proof fn lemma_filter_places<A>(s: Seq<A>, keep: spec_fn(A) -> bool) -> (places: Seq<int>)
    ensures
        places.len() == s.filter(keep).len(),
        forall|k: int|
            #![trigger places[k]]
            #![trigger s.filter(keep)[k]]
            0 <= k < places.len() ==> 0 <= places[k] < s.len() && s.filter(keep)[k] == s[places[k]]
                && keep(s[places[k]]),
        forall|k: int, l: int|
            #![trigger places[k], places[l]]
            0 <= k < l < places.len() ==> places[k] < places[l],
    decreases s.len(),
{
    reveal(Seq::filter);
    if s.len() == 0 {
        Seq::empty()
    } else {
        let rest = s.drop_last();
        let before = lemma_filter_places(rest, keep);
        let places = if keep(s.last()) {
            before.push(s.len() - 1)
        } else {
            before
        };
        assert forall|k: int|
            #![trigger places[k]]
            #![trigger s.filter(keep)[k]]
            0 <= k < places.len() implies 0 <= places[k] < s.len() && s.filter(keep)[k]
            == s[places[k]] && keep(s[places[k]]) by {
            if k < before.len() {
                assert(places[k] == before[k]);
                assert(s.filter(keep)[k] == rest.filter(keep)[k]);
                assert(rest[before[k]] == s[before[k]]);
            }
        }
        assert forall|k: int, l: int|
            #![trigger places[k], places[l]]
            0 <= k < l < places.len() implies places[k] < places[l] by {
            assert(places[k] == before[k]);
            if l < before.len() {
                assert(places[l] == before[l]);
            }
        }
        places
    }
}

/// What a filter keeps.
proof fn lemma_filter_has<A>(s: Seq<A>, keep: spec_fn(A) -> bool)
    ensures
        forall|x: A| #[trigger] s.filter(keep).contains(x) <==> s.contains(x) && keep(x),
{
    let kept = s.filter(keep);
    let places = lemma_filter_places(s, keep);
    assert forall|x: A| #[trigger] kept.contains(x) <==> s.contains(x) && keep(x) by {
        if kept.contains(x) {
            let k = choose|k: int| 0 <= k < kept.len() && kept[k] == x;
            assert(s[places[k]] == x);
        }
        if s.contains(x) && keep(x) {
            let i = choose|i: int| 0 <= i < s.len() && s[i] == x;
            assert(s.filter(keep).contains(s[i]));
        }
    }
}

/// A filter keeps exactly the items at these places.
proof fn lemma_filter_is<A>(s: Seq<A>, keep: spec_fn(A) -> bool, places: Seq<int>)
    requires
        forall|k: int|
            0 <= k < places.len() ==> 0 <= #[trigger] places[k] < s.len() && keep(s[places[k]]),
        forall|k: int, l: int|
            #![trigger places[k], places[l]]
            0 <= k < l < places.len() ==> places[k] < places[l],
        forall|i: int| 0 <= i < s.len() && keep(#[trigger] s[i]) ==> places.contains(i),
    ensures
        s.filter(keep).len() == places.len(),
        forall|k: int|
            #![trigger s.filter(keep)[k]]
            0 <= k < places.len() ==> s.filter(keep)[k] == s[places[k]],
    decreases s.len(),
{
    reveal(Seq::filter);
    if s.len() == 0 {
        if places.len() > 0 {
            assert(0 <= places[0] < s.len());
        }
    } else {
        let rest = s.drop_last();
        let last = s.len() - 1;
        let some = if keep(s.last()) {
            places.drop_last()
        } else {
            places
        };
        if keep(s[last]) {
            assert(places.contains(last));
            let k = choose|k: int| 0 <= k < places.len() && places[k] == last;
            if k < places.len() - 1 {
                assert(places[k] < places[places.len() - 1]);
            }
            assert(places[places.len() - 1] == last);
        }
        assert forall|k: int| 0 <= k < some.len() implies 0 <= #[trigger] some[k] < rest.len()
            && keep(rest[some[k]]) by {
            assert(some[k] == places[k]);
            if keep(s[last]) {
                assert(places[k] < places[places.len() - 1]);
            }
            assert(rest[places[k]] == s[places[k]]);
        }
        assert forall|k: int, l: int|
            #![trigger some[k], some[l]]
            0 <= k < l < some.len() implies some[k] < some[l] by {
            assert(places[k] < places[l]);
        }
        assert forall|i: int| 0 <= i < rest.len() && keep(
            #[trigger] rest[i],
        ) implies some.contains(i) by {
            assert(rest[i] == s[i]);
            assert(places.contains(i));
            let k = choose|k: int| 0 <= k < places.len() && places[k] == i;
            assert(some[k] == i);
        }
        lemma_filter_is(rest, keep, some);
        assert forall|k: int|
            #![trigger s.filter(keep)[k]]
            0 <= k < places.len() implies s.filter(keep)[k] == s[places[k]] by {
            if k < some.len() {
                assert(s.filter(keep)[k] == rest.filter(keep)[k]);
                assert(some[k] == places[k]);
                assert(rest[places[k]] == s[places[k]]);
            }
        }
    }
}

/// Two filters that share no item keep together what the third does.
proof fn lemma_filter_or<A>(
    s: Seq<A>,
    one: spec_fn(A) -> bool,
    other: spec_fn(A) -> bool,
    both: spec_fn(A) -> bool,
)
    requires
        forall|i: int|
            0 <= i < s.len() ==> both(#[trigger] s[i]) == (one(s[i]) || other(s[i])) && !(one(s[i])
                && other(s[i])),
    ensures
        s.filter(one).len() + s.filter(other).len() == s.filter(both).len(),
    decreases s.len(),
{
    reveal(Seq::filter);
    if s.len() > 0 {
        let rest = s.drop_last();
        assert forall|i: int| 0 <= i < rest.len() implies both(#[trigger] rest[i]) == (one(rest[i])
            || other(rest[i])) && !(one(rest[i]) && other(rest[i])) by {
            assert(rest[i] == s[i]);
        }
        lemma_filter_or(rest, one, other, both);
        assert(s[s.len() - 1] == s.last());
    }
}

/// Before there is a change, no room has any.
proof fn lemma_ranked_of_none(room: u64, rank: int)
    ensures
        spec_ranked(Seq::empty(), room, rank) == Seq::<Line>::empty(),
{
    reveal(Seq::filter);
}

/// MR-13. One more change goes to those of its room and its rank.
proof fn lemma_ranked_push(changes: Seq<Line>, line: Line, room: u64, rank: int)
    ensures
        spec_ranked(changes.push(line), room, rank) == if line.room == room && spec_rank(
            line.setting,
        ) == rank {
            spec_ranked(changes, room, rank).push(line)
        } else {
            spec_ranked(changes, room, rank)
        },
{
    reveal(Seq::filter);
    assert(changes.push(line).drop_last() =~= changes);
}

/// MR-13. The changes of a room that have one rank.
proof fn lemma_ranked(changes: Seq<Line>, room: u64, rank: int)
    ensures
        forall|line: Line| #[trigger]
            spec_ranked(changes, room, rank).contains(line) <==> changes.contains(line)
                && line.room == room && spec_rank(line.setting) == rank,
        spec_apart(changes) ==> forall|k: int, l: int|
            #![trigger spec_ranked(changes, room, rank)[k], spec_ranked(changes, room, rank)[l]]
            0 <= k < l < spec_ranked(changes, room, rank).len() ==> spec_ranked(
                changes,
                room,
                rank,
            )[k].setting != spec_ranked(changes, room, rank)[l].setting,
{
    let keep = |line: Line| line.room == room && spec_rank(line.setting) == rank;
    let ranked = spec_ranked(changes, room, rank);
    assert(ranked == changes.filter(keep));
    lemma_filter_has(changes, keep);
    let places = lemma_filter_places(changes, keep);
    if spec_apart(changes) {
        assert forall|k: int, l: int|
            #![trigger ranked[k], ranked[l]]
            0 <= k < l < ranked.len() implies ranked[k].setting != ranked[l].setting by {
            assert(places[k] < places[l]);
            assert(changes[places[k]] == ranked[k]);
            assert(changes[places[l]] == ranked[l]);
        }
    }
}

/// MR-8. The changes of a room are those of the list that name it.
proof fn lemma_room_lines(changes: Seq<Line>, room: u64)
    ensures
        forall|line: Line| #[trigger]
            spec_room_lines(changes, room).contains(line) <==> changes.contains(line) && line.room
                == room,
{
    broadcast use vstd::seq_lib::lemma_seq_concat_contains_all_elements;

    lemma_ranked(changes, room, 0);
    lemma_ranked(changes, room, 1);
    lemma_ranked(changes, room, 2);
    let lines = spec_room_lines(changes, room);
    let others = spec_ranked(changes, room, 0);
    let default = spec_ranked(changes, room, 1);
    let levels = spec_ranked(changes, room, 2);
    assert forall|line: Line| #[trigger] lines.contains(line) <==> changes.contains(line)
        && line.room == room by {
        assert(lines.contains(line) <==> (others + default).contains(line) || levels.contains(
            line,
        ));
        assert((others + default).contains(line) <==> others.contains(line) || default.contains(
            line,
        ));
        let rank = spec_rank(line.setting);
        assert(rank == 0 || rank == 1 || rank == 2);
    }
}

/// MR-13. They are in the order they are made.
proof fn lemma_room_lines_in_order(changes: Seq<Line>, room: u64)
    requires
        spec_apart(changes),
    ensures
        spec_in_order(spec_room_lines(changes, room)),
{
    lemma_ranked(changes, room, 0);
    lemma_ranked(changes, room, 1);
    lemma_ranked(changes, room, 2);
    let lines = spec_room_lines(changes, room);
    let others = spec_ranked(changes, room, 0);
    let default = spec_ranked(changes, room, 1);
    let levels = spec_ranked(changes, room, 2);
    let a = others.len();
    let b = a + default.len();
    assert forall|k: int| 0 <= k < lines.len() implies {
        &&& k < a ==> #[trigger] lines[k] == others[k] && spec_rank(lines[k].setting) == 0
        &&& a <= k < b ==> lines[k] == default[k - a] && spec_rank(lines[k].setting) == 1
        &&& b <= k ==> lines[k] == levels[k - b] && spec_rank(lines[k].setting) == 2
    } by {
        if k < a {
            assert(others.contains(others[k]));
        } else if k < b {
            assert(default.contains(default[k - a]));
        } else {
            assert(levels.contains(levels[k - b]));
        }
    }
    assert forall|k: int, l: int|
        #![trigger lines[k], lines[l]]
        0 <= k < l < lines.len() implies {
        &&& lines[k].setting != lines[l].setting
        &&& spec_is_level(lines[k].setting) ==> spec_is_level(lines[l].setting)
        &&& !(lines[l].setting is DefaultLevel && spec_is_level(lines[k].setting))
    } by {
        if l < a {
            assert(others[k].setting != others[l].setting);
        } else if a <= k && l < b {
            assert(default[k - a].setting != default[l - a].setting);
        } else if b <= k {
            assert(levels[k - b].setting != levels[l - b].setting);
        }
    }
}

/// MR-8. What a room gets of the list is what a [`RoomChanges`] may hold.
proof fn lemma_group_is_left(facts: PlanFacts, room: u64)
    ensures
        spec_left(
            facts,
            RoomLines {
                room,
                lines: spec_room_lines(spec_changes(spec_pairs(facts.rooms, facts.rows)), room),
            },
        ),
{
    let pairs = spec_pairs(facts.rooms, facts.rows);
    let changes = spec_changes(pairs);
    let lines = spec_room_lines(changes, room);
    lemma_pairs_apart(facts.rooms, facts.rows);
    lemma_changes_apart(pairs);
    lemma_room_lines(changes, room);
    lemma_room_lines_in_order(changes, room);
    assert forall|k: int| 0 <= k < lines.len() implies (#[trigger] lines[k]).room == room
        && spec_listed(facts, lines[k]) by {
        assert(lines.contains(lines[k]));
    }
}

/// MR-8. The changes by room, by the places of the rooms that have some.
proof fn lemma_groups(rooms: Seq<RoomModel>, changes: Seq<Line>)
    ensures
        spec_groups(rooms, changes).len() == spec_places(rooms, spec_has_lines(changes)).len(),
        forall|g: int|
            #![trigger spec_groups(rooms, changes)[g]]
            #![trigger spec_places(rooms, spec_has_lines(changes))[g]]
            0 <= g < spec_groups(rooms, changes).len() ==> spec_groups(rooms, changes)[g]
                == spec_group_at(rooms, changes, spec_places(rooms, spec_has_lines(changes))[g]),
    decreases rooms.len(),
{
    if rooms.len() > 0 {
        let rest = rooms.drop_last();
        let keep = spec_has_lines(changes);
        lemma_groups(rest, changes);
        lemma_places(rest, keep);
        assert forall|g: int|
            #![trigger spec_groups(rooms, changes)[g]]
            #![trigger spec_places(rooms, spec_has_lines(changes))[g]]
            0 <= g < spec_groups(rooms, changes).len() implies spec_groups(rooms, changes)[g]
            == spec_group_at(rooms, changes, spec_places(rooms, spec_has_lines(changes))[g]) by {
            let before = spec_places(rest, keep);
            if g < before.len() {
                assert(spec_places(rooms, keep)[g] == before[g]);
                assert(spec_groups(rooms, changes)[g] == spec_groups(rest, changes)[g]);
                assert(spec_first_room(rest, before[g]));
                assert(rest[before[g]] == rooms[before[g]]);
            }
        }
    }
}

/// What the room at a place gets of the changes.
spec fn spec_group_at(rooms: Seq<RoomModel>, changes: Seq<Line>, at: int) -> RoomLines {
    RoomLines { room: rooms[at].room, lines: spec_room_lines(changes, rooms[at].room) }
}

/// MR-8, in the terms of the lines.
proof fn lemma_by_room(facts: PlanFacts)
    ensures
        spec_by_room(
            spec_groups(facts.rooms, spec_changes(spec_pairs(facts.rooms, facts.rows))),
        ),
{
    let changes = spec_changes(spec_pairs(facts.rooms, facts.rows));
    let groups = spec_groups(facts.rooms, changes);
    let places = spec_places(facts.rooms, spec_has_lines(changes));
    lemma_groups(facts.rooms, changes);
    lemma_places(facts.rooms, spec_has_lines(changes));
    assert forall|g: int| 0 <= g < groups.len() implies {
        &&& (#[trigger] groups[g]).lines.len() > 0
        &&& spec_left(facts, groups[g])
    } by {
        assert(groups[g] == spec_group_at(facts.rooms, changes, places[g]));
        assert(spec_has_lines(changes)(facts.rooms[places[g]]));
        lemma_group_is_left(facts, facts.rooms[places[g]].room);
    }
    assert forall|g: int, k: int|
        0 <= g < groups.len() && 0 <= k < groups[g].lines.len() implies (
    #[trigger] groups[g].lines[k]).room == groups[g].room by {
        assert(spec_left(facts, groups[g]));
    }
    assert forall|g: int, h: int|
        #![trigger groups[g], groups[h]]
        0 <= g < h < groups.len() implies groups[g].room != groups[h].room by {
        assert(places[g] < places[h]);
        assert(spec_first_room(facts.rooms, places[h]));
        assert(spec_first_room(facts.rooms, places[g]));
        assert(facts.rooms[places[g]].room != facts.rooms[places[h]].room);
    }
}

/// MR-8, by the pairs: what is shown as a change is in a group, and nothing
/// else is.
proof fn lemma_groups_show(facts: PlanFacts)
    ensures
        ({
            let pairs = spec_pairs(facts.rooms, facts.rows);
            let groups = spec_groups(facts.rooms, spec_changes(pairs));
            forall|line: Line| #[trigger]
                spec_shows(pairs, line) <==> spec_in_a_group(groups, line)
        }),
{
    let pairs = spec_pairs(facts.rooms, facts.rows);
    let changes = spec_changes(pairs);
    let groups = spec_groups(facts.rooms, changes);
    let keep = spec_has_lines(changes);
    let places = spec_places(facts.rooms, keep);
    lemma_sources(facts.rooms, facts.rows);
    lemma_changes(pairs);
    lemma_groups(facts.rooms, changes);
    lemma_places(facts.rooms, keep);
    assert forall|line: Line| #[trigger] spec_shows(pairs, line) <==> spec_in_a_group(
        groups,
        line,
    ) by {
        lemma_room_lines(changes, line.room);
        if spec_shows(pairs, line) {
            let k = choose|k: int|
                0 <= k < pairs.len() && spec_is_shown(#[trigger] pairs[k], line);
            assert(spec_line(pairs[k]) == Some(line));
            assert(spec_gives(pairs, line));
            assert(changes.contains(line));
            assert(spec_room_lines(changes, line.room).contains(line));
            let i = spec_sources(facts.rooms, facts.rows)[k].0;
            assert(spec_first_room(facts.rooms, i));
            assert(facts.rooms[i].room == line.room);
            assert(keep(facts.rooms[i]));
            assert(places.contains(i));
            let g = choose|g: int| 0 <= g < places.len() && places[g] == i;
            assert(groups[g] == spec_group_at(facts.rooms, changes, i));
            assert(groups[g].lines.contains(line));
        }
        if spec_in_a_group(groups, line) {
            let g = choose|g: int|
                0 <= g < groups.len() && (#[trigger] groups[g]).lines.contains(line);
            assert(groups[g] == spec_group_at(facts.rooms, changes, places[g]));
            lemma_room_lines(changes, facts.rooms[places[g]].room);
            assert(changes.contains(line));
            assert(spec_gives(pairs, line));
            let k = choose|k: int|
                0 <= k < pairs.len() && spec_line(#[trigger] pairs[k]) == Some(line);
            assert(spec_is_shown(pairs[k], line));
        }
    }
}

/// MR-7. A list that names each room with a change once is as long as the
/// number of them.
proof fn lemma_changed_is(list: Seq<u64>, pairs: Seq<Pair>, space: bool)
    requires
        spec_names_changed(list, pairs, space),
        forall|k: int|
            0 <= k < pairs.len() && (#[trigger] pairs[k]).fate is Change ==> pairs[k].old is Some,
    ensures
        spec_changed(pairs, space) == list.len(),
{
    let keep = |pair: Pair| pair.fate is Change && pair.old is Some && pair.space == space;
    let kept = pairs.filter(keep);
    let named = kept.map_values(|pair: Pair| pair.room);
    assert(spec_changed(pairs, space) == named.to_set().len());
    lemma_filter_has(pairs, keep);
    assert forall|room: u64| #[trigger] named.contains(room) <==> list.contains(room) by {
        if named.contains(room) {
            let n = choose|n: int| 0 <= n < named.len() && named[n] == room;
            assert(kept.contains(kept[n]));
            assert(pairs.contains(kept[n]));
            let k = choose|k: int| 0 <= k < pairs.len() && pairs[k] == kept[n];
            assert(pairs[k].room == room && pairs[k].space == space && pairs[k].fate is Change);
        }
        if list.contains(room) {
            let k = choose|k: int|
                0 <= k < pairs.len() && (#[trigger] pairs[k]).room == room && pairs[k].space
                    == space && pairs[k].fate is Change;
            assert(pairs.contains(pairs[k]));
            assert(kept.contains(pairs[k]));
            let n = choose|n: int| 0 <= n < kept.len() && kept[n] == pairs[k];
            assert(named[n] == room);
        }
    }
    assert(named.to_set() =~= list.to_set());
    list.unique_seq_to_set();
}

/// MR-7. The rooms that have a change, or the spaces, by the walk that counts
/// them.
proof fn lemma_changed(facts: PlanFacts, space: bool)
    ensures
        ({
            let pairs = spec_pairs(facts.rooms, facts.rows);
            let list = spec_where(facts.rooms, spec_changes_in(spec_changes(pairs), space));
            &&& spec_names_changed(list, pairs, space)
            &&& list.len() == spec_changed(pairs, space)
        }),
{
    let pairs = spec_pairs(facts.rooms, facts.rows);
    let sources = spec_sources(facts.rooms, facts.rows);
    let changes = spec_changes(pairs);
    let keep = spec_changes_in(changes, space);
    let list = spec_where(facts.rooms, keep);
    let places = spec_places(facts.rooms, keep);
    lemma_sources(facts.rooms, facts.rows);
    lemma_changes(pairs);
    lemma_a_change_was_read(facts.rooms, facts.rows);
    lemma_where(facts.rooms, keep);
    lemma_where_names(facts.rooms, keep);
    lemma_places(facts.rooms, keep);
    assert forall|room: u64| #[trigger] list.contains(room) <==> exists|k: int|
        0 <= k < pairs.len() && (#[trigger] pairs[k]).room == room && pairs[k].space == space
            && pairs[k].fate is Change by {
        lemma_room_lines(changes, room);
        let lines = spec_room_lines(changes, room);
        if list.contains(room) {
            let n = choose|n: int| 0 <= n < list.len() && list[n] == room;
            let i = places[n];
            assert(spec_first_room(facts.rooms, i));
            assert(keep(facts.rooms[i]));
            assert(lines.contains(lines[0]));
            assert(spec_gives(pairs, lines[0]));
            let k = choose|k: int|
                0 <= k < pairs.len() && spec_line(#[trigger] pairs[k]) == Some(lines[0]);
            assert(spec_is_from(facts.rooms, facts.rows, pairs[k], sources[k]));
            lemma_one_first_room(facts.rooms, i, sources[k].0);
            assert(pairs[k].room == room && pairs[k].space == space && pairs[k].fate is Change);
        }
        if exists|k: int|
            0 <= k < pairs.len() && (#[trigger] pairs[k]).room == room && pairs[k].space == space
                && pairs[k].fate is Change {
            let k = choose|k: int|
                0 <= k < pairs.len() && (#[trigger] pairs[k]).room == room && pairs[k].space
                    == space && pairs[k].fate is Change;
            let line = spec_line(pairs[k])->0;
            assert(spec_gives(pairs, line));
            assert(changes.contains(line));
            assert(lines.contains(line));
            assert(spec_is_from(facts.rooms, facts.rows, pairs[k], sources[k]));
            let i = sources[k].0;
            assert(spec_first_room(facts.rooms, i));
            assert(keep(facts.rooms[i]));
        }
    }
    lemma_changed_is(list, pairs, space);
}

/// The lines that are done, as [`spec_check`] has them.
spec fn spec_done(lines: Seq<Line>, now: RoomModel) -> Seq<Line> {
    lines.filter(|line: Line| spec_standing(line, now) is Done)
}

/// The lines that are not, as [`spec_check`] has them.
spec fn spec_undone(lines: Seq<Line>, now: RoomModel) -> Seq<Line> {
    lines.filter(|line: Line| !(spec_standing(line, now) is Done))
}

/// Without lines nothing is done and nothing is left.
proof fn lemma_no_lines(lines: Seq<Line>, now: RoomModel)
    requires
        lines.len() == 0,
    ensures
        spec_done(lines, now) == Seq::<Line>::empty(),
        spec_undone(lines, now) == Seq::<Line>::empty(),
        spec_first_stop(lines, now) is None,
{
    reveal(Seq::filter);
    assert(lines =~= Seq::empty());
}

/// MR-9. The first line that stops its room, with one more line.
proof fn lemma_first_stop_push(lines: Seq<Line>, line: Line, now: RoomModel)
    ensures
        spec_first_stop(lines.push(line), now) == match spec_first_stop(lines, now) {
            Some(stop) => Some(stop),
            None => match spec_standing(line, now) {
                Standing::Stopped(why) => Some((line, why)),
                _ => None,
            },
        },
    decreases lines.len(),
{
    let more = lines.push(line);
    if lines.len() == 0 {
        assert(more[0] == line);
        assert(spec_first_stop(more.drop_first(), now) is None);
    } else {
        assert(more[0] == lines[0]);
        assert(more.drop_first() =~= lines.drop_first().push(line));
        lemma_first_stop_push(lines.drop_first(), line, now);
        assert(spec_first_stop(more.drop_first(), now) == spec_first_stop(
            lines.drop_first().push(line),
            now,
        ));
    }
}

/// MR-9. One more line, for the walk from the first on.
proof fn lemma_one_more_line(lines: Seq<Line>, line: Line, now: RoomModel)
    ensures
        spec_done(lines.push(line), now) == if spec_standing(line, now) is Done {
            spec_done(lines, now).push(line)
        } else {
            spec_done(lines, now)
        },
        spec_undone(lines.push(line), now) == if spec_standing(line, now) is Done {
            spec_undone(lines, now)
        } else {
            spec_undone(lines, now).push(line)
        },
        spec_first_stop(lines.push(line), now) == match spec_first_stop(lines, now) {
            Some(stop) => Some(stop),
            None => match spec_standing(line, now) {
                Standing::Stopped(why) => Some((line, why)),
                _ => None,
            },
        },
{
    reveal(Seq::filter);
    assert(lines.push(line).drop_last() =~= lines);
    lemma_first_stop_push(lines, line, now);
}

/// MR-9. What is done stops nothing, so that the first stop is the same with
/// and without it.
proof fn lemma_first_stop_of_undone(lines: Seq<Line>, now: RoomModel)
    ensures
        spec_first_stop(spec_undone(lines, now), now) == spec_first_stop(lines, now),
    decreases lines.len(),
{
    if lines.len() == 0 {
        lemma_no_lines(lines, now);
    } else {
        let rest = lines.drop_last();
        let line = lines.last();
        assert(rest.push(line) =~= lines);
        lemma_first_stop_of_undone(rest, now);
        lemma_one_more_line(rest, line, now);
        lemma_first_stop_push(spec_undone(rest, now), line, now);
    }
}

/// MR-9. Where the first line that stops its room is, or that none does.
proof fn lemma_first_stop(lines: Seq<Line>, now: RoomModel) -> (at: int)
    ensures
        spec_first_stop(lines, now) is None ==> forall|k: int|
            0 <= k < lines.len() ==> !(spec_standing(#[trigger] lines[k], now) is Stopped),
        spec_first_stop(lines, now) matches Some(stop) ==> {
            &&& 0 <= at < lines.len()
            &&& stop.0 == lines[at]
            &&& spec_standing(lines[at], now) == Standing::Stopped(stop.1)
            &&& forall|k: int|
                0 <= k < at ==> !(spec_standing(#[trigger] lines[k], now) is Stopped)
        },
    decreases lines.len(),
{
    if lines.len() == 0 || spec_standing(lines[0], now) is Stopped {
        0
    } else {
        let rest = lines.drop_first();
        let found = lemma_first_stop(rest, now);
        let to = if spec_first_stop(lines, now) is Some {
            found + 1
        } else {
            lines.len() as int
        };
        assert forall|k: int| 0 <= k < to implies !(spec_standing(
            #[trigger] lines[k],
            now,
        ) is Stopped) by {
            if k > 0 {
                assert(rest[k - 1] == lines[k]);
            }
        }
        if spec_first_stop(lines, now) is Some {
            assert(rest[found] == lines[found + 1]);
        }
        found + 1
    }
}

/// MR-9 and MR-14. What becomes of a line of the list, in the terms of the
/// reading.
proof fn lemma_stands(facts: PlanFacts, line: Line, now: RoomModel)
    requires
        spec_listed(facts, line),
    ensures
        spec_standing(line, now) is Done <==> spec_now(line.room, line.setting, now) == Held::Is(
            line.new,
        ) && spec_same_spaces(line, now),
        spec_standing(line, now) is Stopped <==> spec_in_the_way(line, now),
        spec_standing(line, now) matches Standing::Stopped(why) ==> spec_stopped_for(
            line,
            now,
            why,
        ),
        spec_standing(line, now) is AsShown <==> !spec_in_the_way(line, now) && spec_now(
            line.room,
            line.setting,
            now,
        ) == Held::Is(line.old),
        line.old != line.new,
{
    lemma_mr8_what_a_change_stands_for(facts, line);
    assert(spec_asked_for(facts, line));
}

/// Of a [`spec_left`] every line, by itself.
proof fn lemma_left_line(facts: PlanFacts, group: RoomLines, line: Line)
    requires
        spec_left(facts, group),
        group.lines.contains(line),
    ensures
        line.room == group.room,
        spec_listed(facts, line),
{
    let k = choose|k: int| 0 <= k < group.lines.len() && group.lines[k] == line;
    assert(group.lines[k] == line);
}

/// MR-9, as [`RoomChanges::check`] says it of the lines.
proof fn lemma_checked(facts: PlanFacts, group: RoomLines, now: RoomModel)
    requires
        spec_left(facts, group),
    ensures
        spec_check(group, now).done == spec_done(group.lines, now),
        spec_check(group, now).next == if spec_undone(group.lines, now).len() == 0 {
            NextModel::Over
        } else {
            let left = spec_undone(group.lines, now);
            match spec_first_stop(group.lines, now) {
                Some((line, why)) => NextModel::Stop { line, why, left },
                None => NextModel::Go {
                    lines: left.take(spec_next(left)),
                    rest: left.skip(spec_next(left)),
                },
            }
        },
        spec_undone(group.lines, now).len() == 0 <==> forall|k: int|
            0 <= k < group.lines.len() ==> spec_now(
                group.room,
                (#[trigger] group.lines[k]).setting,
                now,
            ) == Held::Is(group.lines[k].new) && spec_same_spaces(group.lines[k], now),
        spec_first_stop(group.lines, now) is Some <==> exists|k: int|
            0 <= k < group.lines.len() && spec_in_the_way(#[trigger] group.lines[k], now),
        spec_first_stop(group.lines, now) is Some ==> spec_undone(group.lines, now).len() > 0,
        spec_first_stop(group.lines, now) matches Some(stop) ==> {
            &&& exists|k: int| #[trigger]
                spec_stops_first(group.lines, now, k) && stop.0 == group.lines[k]
            &&& spec_stopped_for(stop.0, now, stop.1)
        },
{
    let lines = group.lines;
    let left = spec_undone(lines, now);
    lemma_first_stop_of_undone(lines, now);
    let undone = |line: Line| !(spec_standing(line, now) is Done);
    assert(left == lines.filter(undone));
    lemma_filter_has(lines, undone);
    assert forall|k: int| 0 <= k < lines.len() implies {
        &&& (#[trigger] lines[k]).room == group.room
        &&& spec_standing(lines[k], now) is Stopped <==> spec_in_the_way(lines[k], now)
        &&& spec_standing(lines[k], now) is Done <==> spec_now(
            group.room,
            lines[k].setting,
            now,
        ) == Held::Is(lines[k].new) && spec_same_spaces(lines[k], now)
    } by {
        lemma_stands(facts, lines[k], now);
    }
    if left.len() == 0 {
        assert forall|k: int| 0 <= k < lines.len() implies spec_now(
            group.room,
            (#[trigger] lines[k]).setting,
            now,
        ) == Held::Is(lines[k].new) && spec_same_spaces(lines[k], now) by {
            assert(lines.contains(lines[k]));
            assert(!left.contains(lines[k]));
        }
    } else {
        assert(left.contains(left[0]));
        assert(lines.contains(left[0]));
        let k = choose|k: int| 0 <= k < lines.len() && lines[k] == left[0];
        assert(!(spec_standing(lines[k], now) is Done));
    }
    let at = lemma_first_stop(lines, now);
    if let Some(stop) = spec_first_stop(lines, now) {
        assert(lines.contains(lines[at]));
        assert(left.contains(lines[at]));
        lemma_stands(facts, lines[at], now);
        assert(spec_stops_first(lines, now, at));
    }
}

/// MR-9, as [`RoomChanges::check`] says it of what is in its lists.
proof fn lemma_checked_line(facts: PlanFacts, group: RoomLines, now: RoomModel)
    requires
        spec_left(facts, group),
    ensures
        forall|line: Line| #[trigger]
            spec_done(group.lines, now).contains(line) <==> group.lines.contains(line) && spec_now(
                group.room,
                line.setting,
                now,
            ) == Held::Is(line.new) && spec_same_spaces(line, now),
        forall|line: Line| #[trigger]
            spec_undone(group.lines, now).contains(line) <==> group.lines.contains(line)
                && !spec_done(group.lines, now).contains(line),
{
    let lines = group.lines;
    let is_done = |line: Line| spec_standing(line, now) is Done;
    let undone = |line: Line| !(spec_standing(line, now) is Done);
    assert(spec_done(lines, now) == lines.filter(is_done));
    assert(spec_undone(lines, now) == lines.filter(undone));
    lemma_filter_has(lines, is_done);
    lemma_filter_has(lines, undone);
    assert forall|line: Line| #[trigger] spec_done(lines, now).contains(line) <==> lines.contains(
        line,
    ) && spec_now(group.room, line.setting, now) == Held::Is(line.new) && spec_same_spaces(
        line,
        now,
    ) by {
        if lines.contains(line) {
            lemma_left_line(facts, group, line);
            lemma_stands(facts, line, now);
        }
    }
}

/// What is left of the lines may still be left.
proof fn lemma_undone_is_left(facts: PlanFacts, group: RoomLines, now: RoomModel)
    requires
        spec_left(facts, group),
    ensures
        spec_left(facts, RoomLines { room: group.room, lines: spec_undone(group.lines, now) }),
{
    let lines = group.lines;
    let left = spec_undone(lines, now);
    let undone = |line: Line| !(spec_standing(line, now) is Done);
    assert(left == lines.filter(undone));
    let places = lemma_filter_places(lines, undone);
    assert forall|k: int| 0 <= k < left.len() implies (#[trigger] left[k]).room == group.room
        && spec_listed(facts, left[k]) by {
        assert(lines[places[k]] == left[k]);
    }
    assert forall|k: int, l: int|
        #![trigger left[k], left[l]]
        0 <= k < l < left.len() implies {
        &&& left[k].setting != left[l].setting
        &&& spec_is_level(left[k].setting) ==> spec_is_level(left[l].setting)
        &&& !(left[l].setting is DefaultLevel && spec_is_level(left[k].setting))
    } by {
        assert(places[k] < places[l]);
        assert(lines[places[k]] == left[k]);
        assert(lines[places[l]] == left[l]);
    }
}

/// MR-9 and MR-13. Where no line stops the room, the next request is what a
/// [`Clear`] may hold, and all that is left still is as it was shown.
proof fn lemma_next_request(facts: PlanFacts, group: RoomLines, now: RoomModel)
    requires
        spec_left(facts, group),
        spec_first_stop(group.lines, now) is None,
        spec_undone(group.lines, now).len() > 0,
    ensures
        ({
            let left = spec_undone(group.lines, now);
            &&& left.take(spec_next(left)) + left.skip(spec_next(left)) == left
            &&& spec_cleared(
                facts,
                now,
                RoomLines { room: group.room, lines: left.take(spec_next(left)) },
                left.skip(spec_next(left)),
                spec_now(group.room, Setting::DefaultLevel, now),
            )
            &&& spec_in_order(left)
            &&& forall|line: Line| #[trigger]
                left.contains(line) <==> group.lines.contains(line) && spec_now(
                    group.room,
                    line.setting,
                    now,
                ) == Held::Is(line.old)
        }),
{
    let lines = group.lines;
    let left = spec_undone(lines, now);
    let first = left.take(spec_next(left));
    let rest = left.skip(spec_next(left));
    let undone = |line: Line| !(spec_standing(line, now) is Done);
    assert(left == lines.filter(undone));
    lemma_filter_has(lines, undone);
    lemma_undone_is_left(facts, group, now);
    assert(first + rest =~= left);
    let none = lemma_first_stop(lines, now);
    assert forall|line: Line| #[trigger] left.contains(line) <==> lines.contains(line) && spec_now(
        group.room,
        line.setting,
        now,
    ) == Held::Is(line.old) by {
        if lines.contains(line) {
            let k = choose|k: int| 0 <= k < lines.len() && lines[k] == line;
            assert(!(spec_standing(lines[k], now) is Stopped));
            lemma_left_line(facts, group, line);
            lemma_stands(facts, line, now);
        }
    }
    assert forall|k: int| 0 <= k < left.len() implies spec_standing(
        #[trigger] left[k],
        now,
    ) is AsShown by {
        assert(left.contains(left[k]));
        assert(lines.contains(left[k]));
        let n = choose|n: int| 0 <= n < lines.len() && lines[n] == left[k];
        assert(!(spec_standing(lines[n], now) is Stopped));
    }
    assert forall|k: int| 0 <= k < first.len() implies spec_standing(
        #[trigger] first[k],
        now,
    ) is AsShown by {
        assert(first[k] == left[k]);
    }
    assert forall|k: int| 0 <= k < rest.len() implies spec_standing(
        #[trigger] rest[k],
        now,
    ) is AsShown by {
        assert(rest[k] == left[k + spec_next(left)]);
    }
    assert(first[0] == left[0]);
    if spec_is_level(left[0].setting) {
        assert forall|k: int| 0 <= k < first.len() implies spec_is_level(
            (#[trigger] first[k]).setting,
        ) by {
            assert(first[k] == left[k]);
        }
    }
}

/// MR-13. What comes after a request may still be left, and has none of its
/// settings.
proof fn lemma_rest_is_left(facts: PlanFacts, room: u64, lines: Seq<Line>, rest: Seq<Line>)
    requires
        spec_left(facts, RoomLines { room, lines: lines + rest }),
    ensures
        spec_left(facts, RoomLines { room, lines: rest }),
        forall|k: int, l: int|
            #![trigger rest[k], lines[l]]
            0 <= k < rest.len() && 0 <= l < lines.len() ==> rest[k].setting != lines[l].setting,
{
    let all = lines + rest;
    let n = lines.len();
    assert forall|k: int| 0 <= k < rest.len() implies (#[trigger] rest[k]).room == room
        && spec_listed(facts, rest[k]) by {
        assert(all[n + k] == rest[k]);
    }
    assert forall|k: int, l: int|
        #![trigger rest[k], rest[l]]
        0 <= k < l < rest.len() implies {
        &&& rest[k].setting != rest[l].setting
        &&& spec_is_level(rest[k].setting) ==> spec_is_level(rest[l].setting)
        &&& !(rest[l].setting is DefaultLevel && spec_is_level(rest[k].setting))
    } by {
        assert(all[n + k] == rest[k]);
        assert(all[n + l] == rest[l]);
    }
    assert forall|k: int, l: int|
        #![trigger rest[k], lines[l]]
        0 <= k < rest.len() && 0 <= l < lines.len() implies rest[k].setting
        != lines[l].setting by {
        assert(all[n + k] == rest[k]);
        assert(all[l] == lines[l]);
    }
}

/// MR-10 and MR-11, line by line: what [`Clear::again`] gives is all of it.
proof fn lemma_given_back(clear: Clear)
    ensures
        spec_all_given_back(
            clear,
            RoomLines { room: clear@.room, lines: clear@.lines + clear.rest() },
        ),
{
    let all = clear@.lines + clear.rest();
    assert forall|k: int| 0 <= k < clear@.lines.len() implies all.contains(
        #[trigger] clear@.lines[k],
    ) by {
        assert(all[k] == clear@.lines[k]);
    }
    assert forall|k: int| 0 <= k < clear.rest().len() implies all.contains(
        #[trigger] clear.rest()[k],
    ) by {
        assert(all[clear@.lines.len() + k] == clear.rest()[k]);
    }
}

/// MR-10. The first change of a request is of a setting of kyubi's own, or a
/// power level, or an edit that moderation knows.
proof fn lemma_own_or_everyones(clear: Clear)
    requires
        spec_is_clear(clear),
    ensures
        clear@.lines.len() > 0,
        clear@.lines[0].setting is Own <==> !spec_is_level(clear@.lines[0].setting) && forall|
            edit: Edit,
        |
            !#[trigger] spec_says(edit, clear@.lines[0].setting, clear@.lines[0].new),
{
    let line = clear@.lines[0];
    assert((clear@.lines + clear.rest())[0] == line);
    assert(spec_listed(clear.listed_from(), line));
    lemma_mr8_what_a_change_stands_for(clear.listed_from(), line);
    lemma_mr10_every_change_can_be_asked_about(line.setting, line.new);
    if !(line.setting is Own) && !spec_is_level(line.setting) {
        let edit = spec_edit(line.setting, line.new)->0;
        assert(spec_says(edit, line.setting, line.new));
    }
}

/// What one field says of its setting, for the examples.
proof fn lemma_one_field(setting: Setting, held: Held)
    ensures
        spec_read(seq![Field { setting, held }], setting) == match held {
            Held::Is(value) => if spec_known(setting, value) {
                held
            } else {
                Held::Unread
            },
            other => other,
        },
{
    let fields = seq![Field { setting, held }];
    assert(fields[0] == Field { setting, held });
    lemma_read_at(fields, setting, 0);
}

/// The first place that names the room at a place.
proof fn lemma_first_of(rooms: Seq<RoomModel>, at: int) -> (first: int)
    requires
        0 <= at < rooms.len(),
    ensures
        spec_first_room(rooms, first),
        rooms[first].room == rooms[at].room,
    decreases at,
{
    if spec_first_room(rooms, at) {
        at
    } else {
        let before = choose|before: int|
            0 <= before < at && (#[trigger] rooms[before]).room == rooms[at].room;
        lemma_first_of(rooms, before)
    }
}

/// How many rooms have a setting at one of these values.
spec fn spec_with_values(rooms: Seq<RoomModel>, subject: Subject, values: Seq<Value>) -> nat
    decreases values.len(),
{
    if values.len() == 0 {
        0
    } else {
        spec_with_values(rooms, subject, values.drop_last()) + spec_rooms_with(
            rooms,
            subject,
            Held::Is(values.last()),
        ).len()
    }
}

/// MR-3. One more room is counted at its value.
proof fn lemma_with_values(rooms: Seq<RoomModel>, subject: Subject, values: Seq<Value>)
    requires
        rooms.len() > 0,
        forall|g: int, h: int|
            #![trigger values[g], values[h]]
            0 <= g < h < values.len() ==> values[g] != values[h],
    ensures
        spec_with_values(rooms, subject, values) == spec_with_values(
            rooms.drop_last(),
            subject,
            values,
        ) + if spec_first_room(rooms, rooms.len() - 1) && spec_held(rooms.last(), subject) is Is
            && values.contains(spec_held(rooms.last(), subject)->Is_0) {
            1nat
        } else {
            0nat
        },
    decreases values.len(),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if values.len() > 0 {
        let rest = values.drop_last();
        let last = values.last();
        assert forall|g: int, h: int|
            #![trigger rest[g], rest[h]]
            0 <= g < h < rest.len() implies rest[g] != rest[h] by {
            assert(values[g] != values[h]);
        }
        lemma_with_values(rooms, subject, rest);
        assert(rest.push(last) =~= values);
        assert(!rest.contains(last)) by {
            assert forall|g: int| 0 <= g < rest.len() implies rest[g] != last by {
                assert(values[g] != values[values.len() - 1]);
            }
        }
        if spec_held(rooms.last(), subject) is Is {
            let value = spec_held(rooms.last(), subject)->Is_0;
            assert(values.contains(value) <==> value == last || rest.contains(value));
        }
    }
}

/// MR-3. The values, the rooms that could not be read and those without the
/// setting make up all rooms.
proof fn lemma_all_counted(rooms: Seq<RoomModel>, subject: Subject)
    ensures
        spec_with_values(rooms, subject, spec_values(rooms, subject)) + spec_rooms_with(
            rooms,
            subject,
            Held::Unread,
        ).len() + spec_rooms_with(rooms, subject, Held::Without).len() == spec_where(
            rooms,
            spec_any(),
        ).len(),
    decreases rooms.len(),
{
    if rooms.len() > 0 {
        let rest = rooms.drop_last();
        let before = spec_values(rest, subject);
        let values = spec_values(rooms, subject);
        lemma_all_counted(rest, subject);
        lemma_values(rest, subject);
        lemma_with_values(rooms, subject, before);
        if values != before {
            let value = spec_held(rooms.last(), subject)->Is_0;
            assert(values == before.push(value));
            assert(values.drop_last() =~= before);
            assert(values.last() == value);
            lemma_no_room_has_it(rest, subject, value);
            assert(spec_rooms_with(rooms, subject, Held::Is(value)).len() == 1);
            assert(spec_with_values(rooms, subject, values) == spec_with_values(
                rooms,
                subject,
                before,
            ) + 1);
        }
    }
}

/// MR-3. The groups have the rooms of their values.
proof fn lemma_in_groups(
    groups: Seq<GroupModel>,
    rooms: Seq<RoomModel>,
    subject: Subject,
    values: Seq<Value>,
)
    requires
        groups.len() == values.len(),
        forall|g: int|
            #![trigger groups[g]]
            0 <= g < groups.len() ==> groups[g].rooms == spec_rooms_with(
                rooms,
                subject,
                Held::Is(values[g]),
            ),
    ensures
        spec_in_groups(groups) == spec_with_values(rooms, subject, values),
    decreases groups.len(),
{
    if groups.len() > 0 {
        let some = groups.drop_last();
        assert forall|g: int|
            #![trigger some[g]]
            0 <= g < some.len() implies some[g].rooms == spec_rooms_with(
            rooms,
            subject,
            Held::Is(values.drop_last()[g]),
        ) by {
            assert(some[g] == groups[g]);
        }
        lemma_in_groups(some, rooms, subject, values.drop_last());
        assert(groups[groups.len() - 1] == groups.last());
    }
}

/// Two filters that agree on the items keep the same.
proof fn lemma_filter_same<A>(s: Seq<A>, one: spec_fn(A) -> bool, other: spec_fn(A) -> bool)
    requires
        forall|i: int| 0 <= i < s.len() ==> one(#[trigger] s[i]) == other(s[i]),
    ensures
        s.filter(one) == s.filter(other),
    decreases s.len(),
{
    reveal(Seq::filter);
    if s.len() > 0 {
        let rest = s.drop_last();
        assert forall|i: int| 0 <= i < rest.len() implies one(#[trigger] rest[i]) == other(
            rest[i],
        ) by {
            assert(rest[i] == s[i]);
        }
        lemma_filter_same(rest, one, other);
        assert(s[s.len() - 1] == s.last());
    }
}

/// A filter that all items pass keeps as many.
proof fn lemma_filter_all<A>(s: Seq<A>, keep: spec_fn(A) -> bool)
    requires
        forall|i: int| 0 <= i < s.len() ==> keep(#[trigger] s[i]),
    ensures
        s.filter(keep).len() == s.len(),
    decreases s.len(),
{
    reveal(Seq::filter);
    if s.len() > 0 {
        let rest = s.drop_last();
        assert forall|i: int| 0 <= i < rest.len() implies keep(#[trigger] rest[i]) by {
            assert(rest[i] == s[i]);
        }
        lemma_filter_all(rest, keep);
        assert(s[s.len() - 1] == s.last());
    }
}

/// A filter that no item passes keeps none.
proof fn lemma_filter_none<A>(s: Seq<A>, keep: spec_fn(A) -> bool)
    requires
        forall|i: int| 0 <= i < s.len() ==> !keep(#[trigger] s[i]),
    ensures
        s.filter(keep).len() == 0,
    decreases s.len(),
{
    reveal(Seq::filter);
    if s.len() > 0 {
        let rest = s.drop_last();
        assert forall|i: int| 0 <= i < rest.len() implies !keep(#[trigger] rest[i]) by {
            assert(rest[i] == s[i]);
        }
        lemma_filter_none(rest, keep);
        assert(s[s.len() - 1] == s.last());
    }
}

/// The pairs that [`spec_changed`] counts the rooms of.
spec fn spec_kept(pairs: Seq<Pair>, space: bool) -> Seq<Pair> {
    pairs.filter(|pair: Pair| pair.fate is Change && pair.old is Some && pair.space == space)
}

/// MR-7. There are no more rooms than pairs that change something in them.
proof fn lemma_changed_at_most(pairs: Seq<Pair>, space: bool)
    ensures
        spec_changed(pairs, space) <= spec_kept(pairs, space).len(),
        spec_changed(pairs, space) == 0 <==> spec_kept(pairs, space).len() == 0,
{
    let named = spec_kept(pairs, space).map_values(|pair: Pair| pair.room);
    assert(spec_changed(pairs, space) == named.to_set().len());
    named.lemma_cardinality_of_set();
    named.lemma_cardinality_of_empty_set_is_0();
}

/// MR-7. Each change is in a room or in a space.
proof fn lemma_kept_are_changes(pairs: Seq<Pair>)
    ensures
        spec_kept(pairs, false).len() + spec_kept(pairs, true).len() == spec_changes(pairs).len(),
    decreases pairs.len(),
{
    reveal(Seq::filter);
    if pairs.len() > 0 {
        lemma_kept_are_changes(pairs.drop_last());
    }
}

/// Whether a line is of a room.
spec fn spec_of_room(room: u64) -> spec_fn(Line) -> bool {
    |line: Line| line.room == room
}

/// Whether a line is of one of these rooms.
spec fn spec_of_rooms(rooms: Seq<RoomModel>) -> spec_fn(Line) -> bool {
    |line: Line| spec_names_room(rooms, line.room)
}

/// Whether a line is of a room and of one of the first two ranks.
spec fn spec_of_room_first(room: u64) -> spec_fn(Line) -> bool {
    |line: Line| line.room == room && spec_rank(line.setting) != 2
}

/// MR-8. A room gets as many changes as name it.
proof fn lemma_room_lines_len(changes: Seq<Line>, room: u64)
    ensures
        spec_room_lines(changes, room).len() == changes.filter(spec_of_room(room)).len(),
{
    let rank = |rank: int| |line: Line| line.room == room && spec_rank(line.setting) == rank;
    lemma_filter_or(changes, rank(0), rank(1), spec_of_room_first(room));
    lemma_filter_or(changes, spec_of_room_first(room), rank(2), spec_of_room(room));
    lemma_filter_same(
        changes,
        rank(0),
        |line: Line| line.room == room && spec_rank(line.setting) == 0,
    );
    lemma_ranked_is(changes, room, 0, rank(0));
    lemma_ranked_is(changes, room, 1, rank(1));
    lemma_ranked_is(changes, room, 2, rank(2));
}

/// [`spec_ranked`] by any filter that says the same.
proof fn lemma_ranked_is(changes: Seq<Line>, room: u64, rank: int, keep: spec_fn(Line) -> bool)
    requires
        forall|line: Line| #[trigger]
            keep(line) == (line.room == room && spec_rank(line.setting) == rank),
    ensures
        spec_ranked(changes, room, rank) == changes.filter(keep),
{
    lemma_filter_same(
        changes,
        |line: Line| line.room == room && spec_rank(line.setting) == rank,
        keep,
    );
}

/// MR-8. The groups have together the changes of their rooms.
proof fn lemma_in_rooms(rooms: Seq<RoomModel>, changes: Seq<Line>)
    ensures
        spec_in_rooms(spec_groups(rooms, changes)) == changes.filter(spec_of_rooms(rooms)).len(),
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        lemma_filter_none(changes, spec_of_rooms(rooms));
    } else {
        let rest = rooms.drop_last();
        let last = rooms.len() - 1;
        let room = rooms[last].room;
        let before = spec_groups(rest, changes);
        lemma_in_rooms(rest, changes);
        lemma_first_rooms_before(rooms);
        assert forall|x: u64| #[trigger] spec_names_room(rooms, x) == (spec_names_room(rest, x) || (
        spec_first_room(rooms, last) && x == room)) by {
            if spec_names_room(rooms, x) {
                let i = choose|i: int| #[trigger] spec_first_room(rooms, i) && rooms[i].room == x;
                if i < last {
                    assert(spec_first_room(rest, i));
                    assert(rest[i] == rooms[i]);
                }
            }
            if spec_names_room(rest, x) {
                let i = choose|i: int| #[trigger] spec_first_room(rest, i) && rest[i].room == x;
                assert(spec_first_room(rooms, i));
                assert(rest[i] == rooms[i]);
            }
            if spec_first_room(rooms, last) && x == room {
                assert(spec_first_room(rooms, last) && rooms[last].room == x);
            }
        }
        if spec_first_room(rooms, last) {
            assert(!spec_names_room(rest, room)) by {
                if spec_names_room(rest, room) {
                    let i = choose|i: int| #[trigger]
                        spec_first_room(rest, i) && rest[i].room == room;
                    assert(rest[i] == rooms[i]);
                    assert(rooms[i].room != rooms[last].room);
                }
            }
            lemma_filter_or(
                changes,
                spec_of_rooms(rest),
                spec_of_room(room),
                spec_of_rooms(rooms),
            );
            lemma_room_lines_len(changes, room);
            let group = RoomLines { room, lines: spec_room_lines(changes, room) };
            assert(before.push(group).drop_last() =~= before);
            assert(before.push(group).last() == group);
        } else {
            lemma_filter_same(changes, spec_of_rooms(rest), spec_of_rooms(rooms));
        }
    }
}

/// MR-7 and MR-8. The groups are of the rooms and of the spaces that have a
/// change.
proof fn lemma_groups_of_both(rooms: Seq<RoomModel>, changes: Seq<Line>)
    ensures
        spec_groups(rooms, changes).len() == spec_where(
            rooms,
            spec_changes_in(changes, false),
        ).len() + spec_where(rooms, spec_changes_in(changes, true)).len(),
    decreases rooms.len(),
{
    if rooms.len() > 0 {
        lemma_groups_of_both(rooms.drop_last(), changes);
    }
}

/// MR-9. What [`spec_check`] says, by the lines themselves.
proof fn lemma_check_is(group: RoomLines, now: RoomModel)
    ensures
        spec_check(group, now) == (CheckedModel {
            done: spec_done(group.lines, now),
            next: if spec_undone(group.lines, now).len() == 0 {
                NextModel::Over
            } else {
                let left = spec_undone(group.lines, now);
                match spec_first_stop(group.lines, now) {
                    Some((line, why)) => NextModel::Stop { line, why, left },
                    None => NextModel::Go {
                        lines: left.take(spec_next(left)),
                        rest: left.skip(spec_next(left)),
                    },
                }
            },
        }),
{
    lemma_first_stop_of_undone(group.lines, now);
}

/// MR-9. The line at a place, for the walk over an example.
proof fn lemma_next_line(lines: Seq<Line>, at: int, now: RoomModel)
    requires
        0 <= at < lines.len(),
    ensures
        spec_done(lines.take(at + 1), now) == if spec_standing(lines[at], now) is Done {
            spec_done(lines.take(at), now).push(lines[at])
        } else {
            spec_done(lines.take(at), now)
        },
        spec_undone(lines.take(at + 1), now) == if spec_standing(lines[at], now) is Done {
            spec_undone(lines.take(at), now)
        } else {
            spec_undone(lines.take(at), now).push(lines[at])
        },
        spec_first_stop(lines.take(at + 1), now) == match spec_first_stop(lines.take(at), now) {
            Some(stop) => Some(stop),
            None => match spec_standing(lines[at], now) {
                Standing::Stopped(why) => Some((lines[at], why)),
                _ => None,
            },
        },
{
    assert(lines.take(at + 1) =~= lines.take(at).push(lines[at]));
    lemma_one_more_line(lines.take(at), lines[at], now);
}

/// Those of three lines that are picked.
spec fn spec_pick(lines: Seq<Line>, one: bool, two: bool, three: bool) -> Seq<Line> {
    let none = Seq::<Line>::empty();
    let first = if one {
        none.push(lines[0])
    } else {
        none
    };
    let second = if two {
        first.push(lines[1])
    } else {
        first
    };
    if three {
        second.push(lines[2])
    } else {
        second
    }
}

/// MR-9, for the example: what three lines lead to, by what becomes of each.
proof fn lemma_three_checked(group: RoomLines, now: RoomModel)
    requires
        group.lines.len() == 3,
    ensures
        ({
            let l = group.lines;
            let one = spec_standing(l[0], now);
            let two = spec_standing(l[1], now);
            let three = spec_standing(l[2], now);
            let left = spec_pick(l, !(one is Done), !(two is Done), !(three is Done));
            spec_check(group, now) == (CheckedModel {
                done: spec_pick(l, one is Done, two is Done, three is Done),
                next: if one is Done && two is Done && three is Done {
                    NextModel::Over
                } else if one is Stopped {
                    NextModel::Stop { line: l[0], why: one->Stopped_0, left }
                } else if two is Stopped {
                    NextModel::Stop { line: l[1], why: two->Stopped_0, left }
                } else if three is Stopped {
                    NextModel::Stop { line: l[2], why: three->Stopped_0, left }
                } else {
                    NextModel::Go {
                        lines: left.take(spec_next(left)),
                        rest: left.skip(spec_next(left)),
                    }
                },
            })
        }),
{
    let l = group.lines;
    lemma_check_is(group, now);
    lemma_no_lines(l.take(0), now);
    lemma_next_line(l, 0, now);
    lemma_next_line(l, 1, now);
    lemma_next_line(l, 2, now);
    assert(l.take(3) =~= l);
}

/// MR-9, for the example: what is known of the three settings of
/// [`spec_three_lines`].
proof fn lemma_three_read(now: RoomModel, join: JoinRule, listed: Held, invite: i64)
    requires
        !now.space,
        now.fields == seq![
            Field { setting: Setting::Join, held: Held::Is(Value::Join(join)) },
            Field { setting: Setting::Listed, held: listed },
            Field { setting: Setting::Level(7), held: Held::Is(Value::Level(invite)) },
        ],
        listed matches Held::Is(value) ==> value is On,
    ensures
        spec_held(now, spec_both(Setting::Join)) == if join is Other {
            Held::Unread
        } else {
            Held::Is(Value::Join(join))
        },
        spec_held(now, spec_both(Setting::Listed)) == listed,
        spec_held(now, spec_both(Setting::Level(7))) == Held::Is(Value::Level(invite)),
{
    lemma_read_at(now.fields, Setting::Join, 0);
    lemma_read_at(now.fields, Setting::Listed, 1);
    lemma_read_at(now.fields, Setting::Level(7), 2);
}

/// MR-13, for the example: a room in which each line's setting is as it was
/// shown.
proof fn lemma_all_as_shown(group: RoomLines, now: RoomModel)
    requires
        now.room == group.room,
        !now.space,
        now.fields.len() == group.lines.len(),
        forall|k: int|
            0 <= k < group.lines.len() ==> #[trigger] now.fields[k] == (Field {
                setting: group.lines[k].setting,
                held: Held::Is(group.lines[k].old),
            }),
        forall|k: int, l: int|
            #![trigger group.lines[k], group.lines[l]]
            0 <= k < l < group.lines.len() ==> group.lines[k].setting != group.lines[l].setting,
        forall|k: int|
            0 <= k < group.lines.len() ==> {
                &&& (#[trigger] group.lines[k]).room == group.room
                &&& spec_known(group.lines[k].setting, group.lines[k].old)
                &&& group.lines[k].old != group.lines[k].new
                &&& !spec_names_rooms(group.lines[k].new)
            },
    ensures
        spec_check(group, now).next == if group.lines.len() == 0 {
            NextModel::Over
        } else {
            NextModel::Go {
                lines: group.lines.take(spec_next(group.lines)),
                rest: group.lines.skip(spec_next(group.lines)),
            }
        },
{
    let lines = group.lines;
    assert forall|k: int| 0 <= k < lines.len() implies spec_standing(
        #[trigger] lines[k],
        now,
    ) is AsShown by {
        assert forall|before: int| 0 <= before < k implies (
        #[trigger] now.fields[before]).setting != lines[k].setting by {
            assert(lines[before].setting != lines[k].setting);
        }
        assert(now.fields[k].setting == lines[k].setting);
        lemma_read_at(now.fields, lines[k].setting, k);
    }
    lemma_check_is(group, now);
    let at = lemma_first_stop(lines, now);
    lemma_all_undone(lines, now);
}

/// Lines of which none is done are all left.
proof fn lemma_all_undone(lines: Seq<Line>, now: RoomModel)
    requires
        forall|k: int| 0 <= k < lines.len() ==> spec_standing(#[trigger] lines[k], now) is AsShown,
    ensures
        spec_undone(lines, now) == lines,
    decreases lines.len(),
{
    if lines.len() == 0 {
        lemma_no_lines(lines, now);
        assert(lines =~= Seq::empty());
    } else {
        let rest = lines.drop_last();
        assert forall|k: int| 0 <= k < rest.len() implies spec_standing(
            #[trigger] rest[k],
            now,
        ) is AsShown by {
            assert(rest[k] == lines[k]);
        }
        lemma_all_undone(rest, now);
        assert(rest.push(lines[lines.len() - 1]) =~= lines);
        lemma_one_more_line(rest, lines[lines.len() - 1], now);
    }
}

/// MR-13. The change at a place, for the walk over an example.
proof fn lemma_ranked_next(changes: Seq<Line>, at: int)
    requires
        0 <= at < changes.len(),
    ensures
        forall|room: u64, rank: int| #[trigger]
            spec_ranked(changes.take(at + 1), room, rank) == if changes[at].room == room
                && spec_rank(changes[at].setting) == rank {
                spec_ranked(changes.take(at), room, rank).push(changes[at])
            } else {
                spec_ranked(changes.take(at), room, rank)
            },
{
    assert(changes.take(at + 1) =~= changes.take(at).push(changes[at]));
    assert forall|room: u64, rank: int| #[trigger]
        spec_ranked(changes.take(at + 1), room, rank) == if changes[at].room == room && spec_rank(
            changes[at].setting,
        ) == rank {
            spec_ranked(changes.take(at), room, rank).push(changes[at])
        } else {
            spec_ranked(changes.take(at), room, rank)
        } by {
        lemma_ranked_push(changes.take(at), changes[at], room, rank);
    }
}

/// MR-13. No change, for the walk over an example.
proof fn lemma_ranked_first(changes: Seq<Line>)
    ensures
        forall|room: u64, rank: int| #[trigger]
            spec_ranked(changes.take(0), room, rank) == Seq::<Line>::empty(),
{
    assert(changes.take(0) =~= Seq::empty());
    assert forall|room: u64, rank: int| #[trigger]
        spec_ranked(changes.take(0), room, rank) == Seq::<Line>::empty() by {
        lemma_ranked_of_none(room, rank);
    }
}

/// MR-8. The pair at a place, for the walk over an example.
proof fn lemma_changes_next(pairs: Seq<Pair>, at: int)
    requires
        0 <= at < pairs.len(),
    ensures
        spec_changes(pairs.take(at + 1)) == match spec_line(pairs[at]) {
            Some(line) => spec_changes(pairs.take(at)).push(line),
            None => spec_changes(pairs.take(at)),
        },
{
    assert(pairs.take(at + 1) =~= pairs.take(at).push(pairs[at]));
    lemma_changes_push(pairs.take(at), pairs[at]);
}

/// MR-8. Pairs that are no change do not count.
proof fn lemma_changes_end(pairs: Seq<Pair>, end: int)
    requires
        0 <= end <= pairs.len(),
        forall|k: int| end <= k < pairs.len() ==> !((#[trigger] pairs[k]).fate is Change),
    ensures
        spec_changes(pairs) == spec_changes(pairs.take(end)),
    decreases pairs.len(),
{
    if end == pairs.len() {
        assert(pairs.take(end) =~= pairs);
    } else {
        let rest = pairs.drop_last();
        assert forall|k: int| end <= k < rest.len() implies !((
        #[trigger] rest[k]).fate is Change) by {
            assert(rest[k] == pairs[k]);
        }
        lemma_changes_end(rest, end);
        assert(rest.take(end) =~= pairs.take(end));
        assert(!(pairs[pairs.len() - 1].fate is Change));
    }
}

/// MR-8. The room at a place, for the walk over an example.
proof fn lemma_groups_next(rooms: Seq<RoomModel>, changes: Seq<Line>, at: int)
    requires
        0 <= at < rooms.len(),
        spec_first_room(rooms, at),
    ensures
        spec_groups(rooms.take(at + 1), changes) == if spec_room_lines(
            changes,
            rooms[at].room,
        ).len() > 0 {
            spec_groups(rooms.take(at), changes).push(spec_group_at(rooms, changes, at))
        } else {
            spec_groups(rooms.take(at), changes)
        },
{
    lemma_one_more_room(rooms, at);
}

/// MR-4. The line at a place, for the walk over an example.
proof fn lemma_pairs_next(rooms: Seq<RoomModel>, rows: Seq<RowModel>, at: int)
    requires
        0 <= at < rows.len(),
    ensures
        spec_pairs(rooms, rows.take(at + 1)) == if rows[at].edited is Some && spec_first_row(
            rows,
            at,
        ) {
            spec_pairs(rooms, rows.take(at)) + spec_row_pairs(
                rooms,
                rows[at].subject,
                rows[at].edited->0,
            )
        } else {
            spec_pairs(rooms, rows.take(at))
        },
{
    lemma_one_more_row(rows, at);
}

/// MR-4. Where no room is named twice, a setting has a pair for each.
proof fn lemma_row_of_all(rooms: Seq<RoomModel>, subject: Subject, edited: EditedModel)
    requires
        forall|a: int, b: int|
            #![trigger rooms[a], rooms[b]]
            0 <= a < b < rooms.len() ==> rooms[a].room != rooms[b].room,
    ensures
        spec_row_pairs(rooms, subject, edited).len() == rooms.len(),
        forall|k: int|
            0 <= k < rooms.len() ==> #[trigger] spec_row_pairs(rooms, subject, edited)[k]
                == spec_pair(rooms[k], subject, edited),
    decreases rooms.len(),
{
    if rooms.len() > 0 {
        let rest = rooms.drop_last();
        let last = rooms.len() - 1;
        assert forall|a: int, b: int|
            #![trigger rest[a], rest[b]]
            0 <= a < b < rest.len() implies rest[a].room != rest[b].room by {
            assert(rooms[a].room != rooms[b].room);
        }
        lemma_row_of_all(rest, subject, edited);
        assert(spec_first_room(rooms, last)) by {
            assert forall|before: int| 0 <= before < last implies (
            #[trigger] rooms[before]).room != rooms[last].room by {}
        }
        assert forall|k: int| 0 <= k < rooms.len() implies #[trigger] spec_row_pairs(
            rooms,
            subject,
            edited,
        )[k] == spec_pair(rooms[k], subject, edited) by {
            if k < last {
                assert(spec_row_pairs(rooms, subject, edited)[k] == spec_row_pairs(
                    rest,
                    subject,
                    edited,
                )[k]);
                assert(rest[k] == rooms[k]);
            }
        }
    }
}

/// The rooms of the design's picture, the sixth a space or none.
spec fn spec_design_rooms(space: bool) -> Seq<RoomModel> {
    spec_page_rooms().update(5, RoomModel { space, ..spec_page_rooms()[5] })
}

/// Who can join each of them.
spec fn spec_design_join(k: int) -> JoinRule {
    if k == 0 {
        JoinRule::Invite
    } else if k == 1 || k == 3 {
        JoinRule::Restricted
    } else {
        JoinRule::Public
    }
}

/// The level that inviting takes in each of them.
spec fn spec_design_invite(k: int) -> i64 {
    if k == 0 || k == 3 {
        50
    } else {
        0
    }
}

/// What is known of the rooms of the design's picture.
proof fn lemma_design_rooms(space: bool)
    ensures
        spec_design_rooms(space).len() == 6,
        forall|k: int|
            0 <= k < 6 ==> {
                &&& (#[trigger] spec_design_rooms(space)[k]).room == k + 1
                &&& spec_design_rooms(space)[k].space == (space && k == 5)
                &&& spec_held(spec_design_rooms(space)[k], spec_both(Setting::Join)) == Held::Is(
                    Value::Join(spec_design_join(k)),
                )
                &&& spec_held(spec_design_rooms(space)[k], spec_both(Setting::Level(7)))
                    == Held::Is(Value::Level(spec_design_invite(k)))
                &&& spec_held(spec_design_rooms(space)[k], spec_both(Setting::Encryption))
                    == if space && k == 5 {
                    Held::Without
                } else {
                    Held::Unread
                }
            },
{
    let rooms = spec_design_rooms(space);
    assert forall|k: int| 0 <= k < 6 implies {
        &&& (#[trigger] rooms[k]).room == k + 1
        &&& rooms[k].space == (space && k == 5)
        &&& rooms[k].fields == seq![
            Field { setting: Setting::Join, held: Held::Is(Value::Join(spec_design_join(k))) },
            Field {
                setting: Setting::Level(7),
                held: Held::Is(Value::Level(spec_design_invite(k))),
            },
        ]
    } by {
        if k == 0 {
        } else if k == 1 {
        } else if k == 2 {
        } else if k == 3 {
        } else if k == 4 {
        } else {
            assert(k == 5);
        }
    }
    assert forall|k: int| 0 <= k < 6 implies {
        &&& spec_held(#[trigger] rooms[k], spec_both(Setting::Join)) == Held::Is(
            Value::Join(spec_design_join(k)),
        )
        &&& spec_held(rooms[k], spec_both(Setting::Level(7))) == Held::Is(
            Value::Level(spec_design_invite(k)),
        )
        &&& spec_held(rooms[k], spec_both(Setting::Encryption)) == if space && k == 5 {
            Held::Without
        } else {
            Held::Unread
        }
    } by {
        let fields = rooms[k].fields;
        assert(fields[0].setting == Setting::Join);
        assert(fields[1].setting == Setting::Level(7));
        lemma_read_at(fields, Setting::Join, 0);
        lemma_read_at(fields, Setting::Level(7), 1);
        let none = lemma_read(fields, Setting::Encryption);
    }
}

/// What becomes of the twelve pairs of the design's picture.
spec fn spec_design_fate(k: int) -> Fate {
    if k == 0 || k == 6 || k == 9 {
        Fate::Same
    } else if k == 4 || k == 10 {
        Fate::Cannot(Why::Forbidden)
    } else {
        Fate::Change
    }
}

/// The twelve pairs of the design's picture: who can join, and then who
/// invites people.
spec fn spec_design_pair(space: bool, k: int) -> Pair {
    if k < 6 {
        Pair {
            room: (k + 1) as u64,
            space: space && k == 5,
            setting: Setting::Join,
            old: Some(Value::Join(spec_design_join(k))),
            new: Value::Join(JoinRule::Invite),
            let_in: None,
            fate: spec_design_fate(k),
        }
    } else {
        Pair {
            room: (k - 5) as u64,
            space: space && k == 11,
            setting: Setting::Level(7),
            old: Some(Value::Level(spec_design_invite(k - 6))),
            new: Value::Level(50),
            let_in: None,
            fate: spec_design_fate(k),
        }
    }
}

/// MR-4 and MR-5. They are the list.
proof fn lemma_design_pairs(space: bool)
    ensures
        spec_pairs(spec_design_rooms(space), spec_page_rows()).len() == 12,
        forall|k: int|
            0 <= k < 12 ==> #[trigger] spec_pairs(spec_design_rooms(space), spec_page_rows())[k]
                == spec_design_pair(space, k),
{
    let rooms = spec_design_rooms(space);
    let rows = spec_page_rows();
    let pairs = spec_pairs(rooms, rows);
    let allowed = seq![1u64, 2, 3, 4, 6];
    let to_invite = EditedModel {
        new: Value::Join(JoinRule::Invite),
        allowed,
        left_out: Seq::empty(),
    };
    let to_fifty = EditedModel { new: Value::Level(50), allowed, left_out: Seq::empty() };
    lemma_design_rooms(space);
    assert(rows.len() == 4);
    assert(rows[0].edited is None);
    assert(rows[1].subject == spec_both(Setting::Join) && rows[1].edited == Some(to_invite));
    assert(rows[2].edited is None);
    assert(rows[3].subject == spec_both(Setting::Level(7)) && rows[3].edited == Some(to_fifty));
    assert(rows[0].subject.setting == Setting::Topic);
    assert(rows[2].subject.setting == Setting::History);
    assert(spec_first_row(rows, 1));
    assert(spec_first_row(rows, 3));
    lemma_pairs_next(rooms, rows, 0);
    lemma_pairs_next(rooms, rows, 1);
    lemma_pairs_next(rooms, rows, 2);
    lemma_pairs_next(rooms, rows, 3);
    let joins = spec_row_pairs(rooms, spec_both(Setting::Join), to_invite);
    let invites = spec_row_pairs(rooms, spec_both(Setting::Level(7)), to_fifty);
    assert(rows.take(0).len() == 0);
    assert(spec_pairs(rooms, rows.take(0)) == Seq::<Pair>::empty());
    assert(rows.take(4) =~= rows);
    assert(pairs =~= joins + invites);
    lemma_row_of_all(rooms, spec_both(Setting::Join), to_invite);
    lemma_row_of_all(rooms, spec_both(Setting::Level(7)), to_fifty);
    assert forall|room: u64| 1 <= room <= 6 implies #[trigger] allowed.contains(room) == (room
        != 5) by {
        assert(allowed.len() == 5);
        assert(allowed[0] == 1 && allowed[1] == 2 && allowed[2] == 3 && allowed[3] == 4
            && allowed[4] == 6);
        if room < 5 {
            assert(allowed[room - 1] == room);
        }
    }
    assert forall|k: int| 0 <= k < 6 implies #[trigger] joins[k] == spec_design_pair(space, k) by {
        assert(rooms[k].room == (k + 1) as u64);
        assert(allowed.contains(rooms[k].room) == (k != 4));
        assert(!to_invite.left_out.contains(rooms[k].room));
    }
    assert forall|k: int| 0 <= k < 6 implies #[trigger] invites[k] == spec_design_pair(
        space,
        k + 6,
    ) by {
        assert(rooms[k].room == (k + 1) as u64);
        assert(allowed.contains(rooms[k].room) == (k != 4));
        assert(!to_fifty.left_out.contains(rooms[k].room));
    }
    assert forall|k: int| 0 <= k < 12 implies #[trigger] pairs[k] == spec_design_pair(
        space,
        k,
    ) by {
        if k < 6 {
            assert(pairs[k] == joins[k]);
        } else {
            assert(pairs[k] == invites[k - 6]);
        }
    }
}

/// MR-8. The seven changes of the design's picture.
proof fn lemma_design_changes(space: bool, pairs: Seq<Pair>)
    requires
        pairs.len() >= 12,
        forall|k: int| 0 <= k < 12 ==> #[trigger] pairs[k] == spec_design_pair(space, k),
        forall|k: int| 12 <= k < pairs.len() ==> !((#[trigger] pairs[k]).fate is Change),
    ensures
        ({
            let changes = spec_changes(pairs);
            &&& changes.len() == 7
            &&& Some(changes[0]) == spec_line(spec_design_pair(space, 1))
            &&& Some(changes[1]) == spec_line(spec_design_pair(space, 2))
            &&& Some(changes[2]) == spec_line(spec_design_pair(space, 3))
            &&& Some(changes[3]) == spec_line(spec_design_pair(space, 5))
            &&& Some(changes[4]) == spec_line(spec_design_pair(space, 7))
            &&& Some(changes[5]) == spec_line(spec_design_pair(space, 8))
            &&& Some(changes[6]) == spec_line(spec_design_pair(space, 11))
        }),
{
    lemma_changes_end(pairs, 12);
    assert(pairs.take(0).len() == 0);
    assert(spec_changes(pairs.take(0)) == Seq::<Line>::empty());
    lemma_changes_next(pairs, 0);
    lemma_changes_next(pairs, 1);
    lemma_changes_next(pairs, 2);
    lemma_changes_next(pairs, 3);
    lemma_changes_next(pairs, 4);
    lemma_changes_next(pairs, 5);
    lemma_changes_next(pairs, 6);
    lemma_changes_next(pairs, 7);
    lemma_changes_next(pairs, 8);
    lemma_changes_next(pairs, 9);
    lemma_changes_next(pairs, 10);
    lemma_changes_next(pairs, 11);
}

/// MR-7. The rooms and spaces of the design's picture that have a change.
proof fn lemma_design_changed(space: bool, pairs: Seq<Pair>)
    requires
        pairs.len() >= 12,
        forall|k: int| 0 <= k < 12 ==> #[trigger] pairs[k] == spec_design_pair(space, k),
        forall|k: int| 12 <= k < pairs.len() ==> !((#[trigger] pairs[k]).fate is Change),
    ensures
        spec_changed(pairs, false) == if space {
            3nat
        } else {
            4nat
        },
        spec_changed(pairs, true) == if space {
            1nat
        } else {
            0nat
        },
{
    let three = Seq::<u64>::empty().push(2).push(3).push(4);
    let six = Seq::<u64>::empty().push(6);
    let rooms = if space {
        three
    } else {
        three.push(6)
    };
    let spaces = if space {
        six
    } else {
        Seq::empty()
    };
    assert forall|room: u64| #[trigger] rooms.contains(room) <==> room == 2 || room == 3 || room
        == 4 || !space && room == 6 by {
        assert(rooms[0] == 2 && rooms[1] == 3 && rooms[2] == 4);
        assert(!space ==> rooms[3] == 6);
    }
    assert forall|room: u64| #[trigger] spaces.contains(room) <==> space && room == 6 by {
        assert(space ==> spaces[0] == 6);
    }
    assert forall|k: int|
        0 <= k < pairs.len() && (#[trigger] pairs[k]).fate is Change implies pairs[k].old is Some
        && if pairs[k].space {
        spaces.contains(pairs[k].room)
    } else {
        rooms.contains(pairs[k].room)
    } by {
        assert(k < 12);
        assert(pairs[k] == spec_design_pair(space, k));
    }
    assert(pairs[1].room == 2 && pairs[1].fate is Change && !pairs[1].space);
    assert(pairs[2].room == 3 && pairs[2].fate is Change && !pairs[2].space);
    assert(pairs[3].room == 4 && pairs[3].fate is Change && !pairs[3].space);
    assert(pairs[5].room == 6 && pairs[5].fate is Change && pairs[5].space == space);
    assert(spec_names_changed(rooms, pairs, false));
    assert(spec_names_changed(spaces, pairs, true));
    lemma_changed_is(rooms, pairs, false);
    lemma_changed_is(spaces, pairs, true);
}

/// MR-13. The changes of a room with one rank, from the places they have.
proof fn lemma_ranked_places(changes: Seq<Line>, room: u64, rank: int, places: Seq<int>)
    requires
        forall|k: int|
            0 <= k < places.len() ==> 0 <= #[trigger] places[k] < changes.len()
                && changes[places[k]].room == room && spec_rank(changes[places[k]].setting) == rank,
        forall|k: int, l: int|
            #![trigger places[k], places[l]]
            0 <= k < l < places.len() ==> places[k] < places[l],
        forall|i: int|
            0 <= i < changes.len() && (#[trigger] changes[i]).room == room && spec_rank(
                changes[i].setting,
            ) == rank ==> places.contains(i),
    ensures
        spec_ranked(changes, room, rank).len() == places.len(),
        forall|k: int|
            #![trigger spec_ranked(changes, room, rank)[k]]
            0 <= k < places.len() ==> spec_ranked(changes, room, rank)[k] == changes[places[k]],
{
    lemma_filter_is(
        changes,
        |line: Line| line.room == room && spec_rank(line.setting) == rank,
        places,
    );
}

/// MR-13. The order of six changes, for the example below.
proof fn lemma_six_lines(lines: Seq<Line>)
    requires
        lines.len() == 6,
        lines[0].room == 1 && spec_rank(lines[0].setting) == 2,
        lines[1].room == 1 && spec_rank(lines[1].setting) == 0,
        lines[2].room == 2,
        lines[3].room == 1 && spec_rank(lines[3].setting) == 1,
        lines[4].room == 1 && spec_rank(lines[4].setting) == 2,
        lines[5].room == 1 && spec_rank(lines[5].setting) == 0,
    ensures
        spec_room_lines(lines, 1) == seq![lines[1], lines[5], lines[3], lines[0], lines[4]],
{
    let whole = seq![1int, 5int];
    let default = seq![3int];
    let named = seq![0int, 4int];
    assert(whole[0] == 1 && whole[1] == 5);
    assert(default[0] == 3);
    assert(named[0] == 0 && named[1] == 4);
    lemma_ranked_places(lines, 1, 0, whole);
    lemma_ranked_places(lines, 1, 1, default);
    lemma_ranked_places(lines, 1, 2, named);
    assert(spec_ranked(lines, 1, 0) =~= seq![lines[1], lines[5]]);
    assert(spec_ranked(lines, 1, 1) =~= seq![lines[3]]);
    assert(spec_ranked(lines, 1, 2) =~= seq![lines[0], lines[4]]);
    assert(spec_room_lines(lines, 1) =~= seq![
        lines[1],
        lines[5],
        lines[3],
        lines[0],
        lines[4],
    ]);
}
/// A line of the page of a setting that rooms and spaces have.
pub open spec fn spec_both(setting: Setting) -> Subject {
    Subject { setting, only_rooms: false }
}

/// A room that is no space and in none, with one setting that was read, for
/// the examples below.
pub open spec fn spec_with(room: u64, setting: Setting, held: Held) -> RoomModel {
    RoomModel { room, space: false, let_in: None, fields: seq![Field { setting, held }] }
}

/// MR-1, by example. A setting that is not named was not read, and neither was
/// a rule kyubi does not know or a value of another kind. The first field
/// counts. A room without the setting is not one that could not be read.
pub proof fn lemma_mr1_in_values()
    ensures
        spec_read(Seq::empty(), Setting::Topic) is Unread,
        ({
            let fields = seq![
                Field { setting: Setting::Join, held: Held::Is(Value::Join(JoinRule::Other)) },
                Field { setting: Setting::Level(3), held: Held::Is(Value::Level(50)) },
                Field { setting: Setting::Level(3), held: Held::Is(Value::Level(0)) },
                Field { setting: Setting::Listed, held: Held::Is(Value::Other(1)) },
                Field { setting: Setting::Encryption, held: Held::Without },
                Field { setting: Setting::Encryption, held: Held::Is(Value::On(true)) },
                Field { setting: Setting::Own(3), held: Held::Unread },
            ];
            &&& spec_read(fields, Setting::Join) is Unread
            &&& spec_read(fields, Setting::Level(3)) == Held::Is(Value::Level(50))
            &&& spec_read(fields, Setting::Level(4)) is Unread
            &&& spec_read(fields, Setting::Listed) is Unread
            &&& spec_read(fields, Setting::Encryption) is Without
            &&& spec_read(fields, Setting::Own(3)) is Unread
        }),
{
    let fields = seq![
        Field { setting: Setting::Join, held: Held::Is(Value::Join(JoinRule::Other)) },
        Field { setting: Setting::Level(3), held: Held::Is(Value::Level(50)) },
        Field { setting: Setting::Level(3), held: Held::Is(Value::Level(0)) },
        Field { setting: Setting::Listed, held: Held::Is(Value::Other(1)) },
        Field { setting: Setting::Encryption, held: Held::Without },
        Field { setting: Setting::Encryption, held: Held::Is(Value::On(true)) },
        Field { setting: Setting::Own(3), held: Held::Unread },
    ];
    lemma_read_at(fields, Setting::Join, 0);
    lemma_read_at(fields, Setting::Level(3), 1);
    let none = lemma_read(fields, Setting::Level(4));
    lemma_read_at(fields, Setting::Listed, 3);
    lemma_read_at(fields, Setting::Encryption, 4);
    lemma_read_at(fields, Setting::Own(3), 6);
}

/// MR-2, by example. A space without the setting is no other value; a room
/// that could not be read keeps two that agree from being all; and two that
/// differ do so whatever a third has.
pub proof fn lemma_mr2_in_values()
    ensures
        ({
            let on = |room: u64| spec_with(room, Setting::Listed, Held::Is(Value::On(true)));
            let off = |room: u64| spec_with(room, Setting::Listed, Held::Is(Value::On(false)));
            let space = spec_with(8, Setting::Listed, Held::Without);
            let unread = spec_with(9, Setting::Listed, Held::Unread);
            let agreement = |rooms: Seq<RoomModel>|
                spec_state(rooms, spec_both(Setting::Listed)).agreement;
            &&& agreement(seq![on(1), on(2)]) == Agreement::Same(Value::On(true))
            &&& agreement(seq![space, off(1)]) == Agreement::Same(Value::On(false))
            &&& agreement(seq![on(1), off(2)]) == Agreement::Different
            &&& agreement(seq![on(1), unread, on(2)]) == Agreement::Unclear
            &&& agreement(seq![on(1), unread, off(2)]) == Agreement::Different
            &&& agreement(seq![space, unread]) == Agreement::Unclear
            &&& agreement(seq![space]) == Agreement::Nowhere
            &&& agreement(Seq::empty()) == Agreement::Nowhere
        }),
{
    let on = |room: u64| spec_with(room, Setting::Listed, Held::Is(Value::On(true)));
    let off = |room: u64| spec_with(room, Setting::Listed, Held::Is(Value::On(false)));
    let space = spec_with(8, Setting::Listed, Held::Without);
    let unread = spec_with(9, Setting::Listed, Held::Unread);
    let agreement = |rooms: Seq<RoomModel>|
        spec_state(rooms, spec_both(Setting::Listed)).agreement;
    let subject = spec_both(Setting::Listed);
    lemma_one_field(Setting::Listed, Held::Is(Value::On(true)));
    lemma_one_field(Setting::Listed, Held::Is(Value::On(false)));
    lemma_one_field(Setting::Listed, Held::Without);
    lemma_one_field(Setting::Listed, Held::Unread);
    assert(spec_held(on(1), subject) == Held::Is(Value::On(true)));
    assert(spec_held(on(2), subject) == Held::Is(Value::On(true)));
    assert(spec_held(off(1), subject) == Held::Is(Value::On(false)));
    assert(spec_held(off(2), subject) == Held::Is(Value::On(false)));
    assert(spec_held(space, subject) is Without);
    assert(spec_held(unread, subject) is Unread);
    assert(agreement(seq![on(1), on(2)]) == Agreement::Same(Value::On(true))) by {
        let rooms = seq![on(1), on(2)];
        let is = agreement(rooms);
        lemma_agreement(rooms, subject);
        assert(rooms[0] == on(1) && rooms[1] == on(2));
        assert(spec_first_room(rooms, 0));
        assert(spec_all_have(rooms, subject, Value::On(true)));
    }
    assert(agreement(seq![space, off(1)]) == Agreement::Same(Value::On(false))) by {
        let rooms = seq![space, off(1)];
        let is = agreement(rooms);
        lemma_agreement(rooms, subject);
        assert(rooms[0] == space && rooms[1] == off(1));
        assert(spec_first_room(rooms, 1));
        assert(spec_all_have(rooms, subject, Value::On(false)));
    }
    assert(agreement(seq![on(1), off(2)]) == Agreement::Different) by {
        let rooms = seq![on(1), off(2)];
        let is = agreement(rooms);
        lemma_agreement(rooms, subject);
        assert(rooms[0] == on(1) && rooms[1] == off(2));
        assert(spec_first_room(rooms, 0) && spec_first_room(rooms, 1));
        assert(spec_two_differ(rooms, subject));
    }
    assert(agreement(seq![on(1), unread, on(2)]) == Agreement::Unclear) by {
        let rooms = seq![on(1), unread, on(2)];
        let is = agreement(rooms);
        lemma_agreement(rooms, subject);
        assert(rooms[0] == on(1) && rooms[1] == unread && rooms[2] == on(2));
        assert(spec_first_room(rooms, 0) && spec_first_room(rooms, 1));
        assert(!spec_two_differ(rooms, subject));
        if is is Same {
            assert(spec_all_have(rooms, subject, is->Same_0));
        }
    }
    assert(agreement(seq![on(1), unread, off(2)]) == Agreement::Different) by {
        let rooms = seq![on(1), unread, off(2)];
        let is = agreement(rooms);
        lemma_agreement(rooms, subject);
        assert(rooms[0] == on(1) && rooms[1] == unread && rooms[2] == off(2));
        assert(spec_first_room(rooms, 0) && spec_first_room(rooms, 2));
        assert(spec_two_differ(rooms, subject));
    }
    assert(agreement(seq![space, unread]) == Agreement::Unclear) by {
        let rooms = seq![space, unread];
        let is = agreement(rooms);
        lemma_agreement(rooms, subject);
        assert(rooms[0] == space && rooms[1] == unread);
        assert(spec_first_room(rooms, 1));
        assert(!spec_two_differ(rooms, subject));
        if is is Same {
            assert(spec_all_have(rooms, subject, is->Same_0));
        }
    }
    assert(agreement(seq![space]) == Agreement::Nowhere) by {
        let rooms = seq![space];
        let is = agreement(rooms);
        lemma_agreement(rooms, subject);
        assert(rooms[0] == space);
    }
    assert(agreement(Seq::empty()) == Agreement::Nowhere) by {
        let rooms = Seq::empty();
        let is = agreement(rooms);
        lemma_agreement(rooms, subject);
    }
}

/// How many rooms some groups name together.
pub open spec fn spec_in_groups(groups: Seq<GroupModel>) -> nat
    decreases groups.len(),
{
    if groups.len() == 0 {
        0
    } else {
        spec_in_groups(groups.drop_last()) + groups.last().rooms.len()
    }
}

/// MR-3. The groups, the rooms that could not be read and those without the
/// setting are together as many as the rooms, so that no room is left out or
/// counted twice.
pub proof fn lemma_mr3_every_room_is_counted_once(rooms: Seq<RoomModel>, subject: Subject)
    ensures
        ({
            let state = spec_state(rooms, subject);
            spec_in_groups(state.groups) + state.unread.len() + state.without.len()
                == rooms.map_values(|room: RoomModel| room.room).to_set().len()
        }),
{
    let state = spec_state(rooms, subject);
    let list = spec_where(rooms, spec_any());
    let places = spec_places(rooms, spec_any());
    let named = rooms.map_values(|room: RoomModel| room.room);
    lemma_all_counted(rooms, subject);
    lemma_in_groups(state.groups, rooms, subject, spec_values(rooms, subject));
    lemma_where(rooms, spec_any());
    lemma_where_names(rooms, spec_any());
    lemma_places(rooms, spec_any());
    assert forall|room: u64| #[trigger] named.contains(room) <==> list.contains(room) by {
        if named.contains(room) {
            let at = choose|at: int| 0 <= at < named.len() && named[at] == room;
            let first = lemma_first_of(rooms, at);
            assert(list.contains(rooms[first].room));
        }
        if list.contains(room) {
            let k = choose|k: int| 0 <= k < list.len() && list[k] == room;
            assert(spec_first_room(rooms, places[k]));
            assert(named[places[k]] == room);
        }
    }
    assert(named.to_set() =~= list.to_set());
    list.unique_seq_to_set();
}

/// MR-4. A setting whose lines were not edited is in no pair, whatever the
/// rooms have and whatever else was edited.
pub proof fn lemma_mr4_what_was_not_edited_is_not_in_the_list(
    rooms: Seq<RoomModel>,
    rows: Seq<RowModel>,
    setting: Setting,
)
    requires
        forall|j: int|
            0 <= j < rows.len() && (#[trigger] rows[j]).subject.setting == setting
                ==> rows[j].edited is None,
    ensures
        forall|k: int|
            0 <= k < spec_pairs(rooms, rows).len() ==> (#[trigger] spec_pairs(
                rooms,
                rows,
            )[k]).setting != setting,
{
    lemma_sources(rooms, rows);
    assert forall|k: int| 0 <= k < spec_pairs(rooms, rows).len() implies (#[trigger] spec_pairs(
        rooms,
        rows,
    )[k]).setting != setting by {
        let source = spec_sources(rooms, rows)[k];
        assert(spec_is_from(rooms, rows, spec_pairs(rooms, rows)[k], source));
        assert(rows[source.1].edited is Some);
    }
}

/// MR-5. Leaving a room out takes its change away and does nothing else: no
/// other room, and nothing that was no change, is any different for it.
pub proof fn lemma_mr5_leaving_out_takes_one_change_away(
    room: RoomModel,
    subject: Subject,
    edited: EditedModel,
    out: u64,
)
    ensures
        ({
            let before = spec_fate(room, subject, edited);
            let after = spec_fate(
                room,
                subject,
                EditedModel { left_out: edited.left_out.push(out), ..edited },
            );
            after == if room.room == out && before is Change {
                Fate::LeftOut
            } else {
                before
            }
        }),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    assert(edited.left_out.push(out).contains(room.room) <==> out == room.room
        || edited.left_out.contains(room.room));
}

/// MR-5. A room that nobody said the user may change is never changed in what
/// everyone sees, while a setting of kyubi's own never is one that they may
/// not; and one that could not be read is neither changed nor said to be the
/// same, whatever else is known.
pub proof fn lemma_mr5_what_is_not_known_is_not_changed(
    room: RoomModel,
    subject: Subject,
    edited: EditedModel,
)
    ensures
        ({
            let fate = spec_fate(room, subject, edited);
            &&& edited.allowed.len() == 0 && !(subject.setting is Own) ==> !(fate is Change) && !(
            fate is LeftOut)
            &&& subject.setting is Own ==> fate != Fate::Cannot(Why::Forbidden)
            &&& spec_held(room, subject) is Unread ==> fate == Fate::Cannot(Why::Unread)
            &&& room.fields.len() == 0 ==> fate == Fate::Cannot(Why::Unread) || fate is Without
            &&& room.fields.len() == 0 && !room.space ==> fate == Fate::Cannot(Why::Unread)
        }),
{
}

/// MR-5 and MR-6, by example. A room that is so already is so, whether or not
/// the user may change it or left it out; what no room can be given comes
/// before what this user may not; and leaving out comes last.
pub proof fn lemma_mr5_in_values()
    ensures
        ({
            let fate = |setting: Setting, held: Held, new: Value, may: bool, out: bool|
                spec_fate(
                    spec_with(1, setting, held),
                    spec_both(setting),
                    EditedModel {
                        new,
                        allowed: if may {
                            seq![1u64]
                        } else {
                            seq![2u64]
                        },
                        left_out: if out {
                            seq![1u64]
                        } else {
                            seq![2u64]
                        },
                    },
                );
            let on = Value::On(true);
            let off = Value::On(false);
            let listed = Setting::Listed;
            let encryption = Setting::Encryption;
            &&& fate(listed, Held::Is(off), on, true, false) is Change
            &&& fate(listed, Held::Is(off), on, true, true) is LeftOut
            &&& fate(listed, Held::Is(off), on, false, true) == Fate::Cannot(Why::Forbidden)
            &&& fate(listed, Held::Is(on), on, false, true) is Same
            &&& fate(listed, Held::Unread, on, true, false) == Fate::Cannot(Why::Unread)
            &&& fate(listed, Held::Unread, on, false, true) == Fate::Cannot(Why::Unread)
            &&& fate(listed, Held::Without, on, false, true) is Without
            &&& fate(encryption, Held::Is(off), on, true, false) is Change
            &&& fate(encryption, Held::Is(on), off, true, false) == Fate::Cannot(Why::Unsettable)
            &&& fate(encryption, Held::Is(on), off, false, true) == Fate::Cannot(Why::Unsettable)
            &&& fate(encryption, Held::Is(off), off, false, false) is Same
            &&& fate(
                Setting::Own(3),
                Held::Is(Value::Other(1)),
                Value::Other(2),
                false,
                false,
            ) is Change
            &&& fate(
                Setting::Own(3),
                Held::Is(Value::Other(1)),
                Value::Other(2),
                false,
                true,
            ) is LeftOut
            &&& fate(Setting::Topic, Held::Is(Value::Other(1)), Value::Other(2), false, false)
                == Fate::Cannot(Why::Forbidden)
        }),
{
    assert(seq![1u64].contains(1u64)) by {
        assert(seq![1u64][0] == 1u64);
    }
    assert(!seq![2u64].contains(1u64));
    lemma_one_field(Setting::Listed, Held::Is(Value::On(true)));
    lemma_one_field(Setting::Listed, Held::Is(Value::On(false)));
    lemma_one_field(Setting::Listed, Held::Unread);
    lemma_one_field(Setting::Listed, Held::Without);
    lemma_one_field(Setting::Encryption, Held::Is(Value::On(true)));
    lemma_one_field(Setting::Encryption, Held::Is(Value::On(false)));
    lemma_one_field(Setting::Own(3), Held::Is(Value::Other(1)));
    lemma_one_field(Setting::Topic, Held::Is(Value::Other(1)));
}

/// The rooms of the design's picture of the page, in its order. The numbers
/// are 1 to 6; 7 is the permission to invite people, which takes the level 0
/// for everyone and 50 for moderators; 9 is the one space all of them are in.
pub open spec fn spec_page_rooms() -> Seq<RoomModel> {
    let room = |room: u64, join: JoinRule, invite: i64|
        RoomModel {
            room,
            space: false,
            let_in: Some(9),
            fields: seq![
                Field { setting: Setting::Join, held: Held::Is(Value::Join(join)) },
                Field { setting: Setting::Level(7), held: Held::Is(Value::Level(invite)) },
            ],
        };
    seq![
        room(1, JoinRule::Invite, 50),
        room(2, JoinRule::Restricted, 0),
        room(3, JoinRule::Public, 0),
        room(4, JoinRule::Restricted, 50),
        room(5, JoinRule::Public, 0),
        room(6, JoinRule::Public, 0),
    ]
}

/// The lines of the design's picture: two edited ones, and one before and one
/// between them that are not. In room 5 the user may change neither.
pub open spec fn spec_page_rows() -> Seq<RowModel> {
    let edited = |new: Value|
        Some(EditedModel { new, allowed: seq![1u64, 2, 3, 4, 6], left_out: Seq::empty() });
    seq![
        RowModel { subject: spec_both(Setting::Topic), edited: None },
        RowModel {
            subject: spec_both(Setting::Join),
            edited: edited(Value::Join(JoinRule::Invite)),
        },
        RowModel { subject: spec_both(Setting::History), edited: None },
        RowModel { subject: spec_both(Setting::Level(7)), edited: edited(Value::Level(50)) },
    ]
}

/// MR-4, MR-5 and MR-7, by the design's picture of the list: who can join
/// changes in four rooms, who invites people in three, and the button says "Make
/// 7 changes in 4 rooms".
pub proof fn lemma_mr7_the_page_of_the_design()
    ensures
        ({
            let pairs = spec_pairs(spec_page_rooms(), spec_page_rows());
            let join = |room: u64, old: JoinRule, fate: Fate|
                Pair {
                    room,
                    space: false,
                    setting: Setting::Join,
                    old: Some(Value::Join(old)),
                    new: Value::Join(JoinRule::Invite),
                    let_in: None,
                    fate,
                };
            let invite = |room: u64, old: i64, fate: Fate|
                Pair {
                    room,
                    space: false,
                    setting: Setting::Level(7),
                    old: Some(Value::Level(old)),
                    new: Value::Level(50),
                    let_in: None,
                    fate,
                };
            &&& pairs =~= seq![
                join(1, JoinRule::Invite, Fate::Same),
                join(2, JoinRule::Restricted, Fate::Change),
                join(3, JoinRule::Public, Fate::Change),
                join(4, JoinRule::Restricted, Fate::Change),
                join(5, JoinRule::Public, Fate::Cannot(Why::Forbidden)),
                join(6, JoinRule::Public, Fate::Change),
                invite(1, 50, Fate::Same),
                invite(2, 0, Fate::Change),
                invite(3, 0, Fate::Change),
                invite(4, 50, Fate::Same),
                invite(5, 0, Fate::Cannot(Why::Forbidden)),
                invite(6, 0, Fate::Change),
            ]
            &&& spec_changes(pairs).len() == 7
            &&& spec_changed(pairs, false) == 4
            &&& spec_changed(pairs, true) == 0
        }),
{
    let pairs = spec_pairs(spec_page_rooms(), spec_page_rows());
    assert(spec_design_rooms(false) =~= spec_page_rooms());
    lemma_design_pairs(false);
    lemma_design_changes(false, pairs);
    lemma_design_changed(false, pairs);
    assert(pairs[0] == spec_design_pair(false, 0));
    assert(pairs[1] == spec_design_pair(false, 1));
    assert(pairs[2] == spec_design_pair(false, 2));
    assert(pairs[3] == spec_design_pair(false, 3));
    assert(pairs[4] == spec_design_pair(false, 4));
    assert(pairs[5] == spec_design_pair(false, 5));
    assert(pairs[6] == spec_design_pair(false, 6));
    assert(pairs[7] == spec_design_pair(false, 7));
    assert(pairs[8] == spec_design_pair(false, 8));
    assert(pairs[9] == spec_design_pair(false, 9));
    assert(pairs[10] == spec_design_pair(false, 10));
    assert(pairs[11] == spec_design_pair(false, 11));
}

/// MR-7 and MR-15, by the same picture with its sixth room a space, and one
/// more edit, encryption, that no space is given: the words of D1021, "7
/// changes in 3 rooms and 1 space".
pub proof fn lemma_mr7_a_page_with_a_space()
    ensures
        ({
            let rooms = spec_page_rooms().update(
                5,
                RoomModel { space: true, ..spec_page_rooms()[5] },
            );
            let encrypt = RowModel {
                subject: spec_both(Setting::Encryption),
                edited: Some(
                    EditedModel {
                        new: Value::On(true),
                        allowed: seq![6u64],
                        left_out: Seq::empty(),
                    },
                ),
            };
            let pairs = spec_pairs(rooms, spec_page_rows().push(encrypt));
            &&& spec_changes(pairs).len() == 7
            &&& spec_changed(pairs, false) == 3
            &&& spec_changed(pairs, true) == 1
            &&& pairs.len() == 18
            &&& pairs[17].room == 6 && pairs[17].space && pairs[17].fate is Without
        }),
{
    let rooms = spec_page_rooms().update(5, RoomModel { space: true, ..spec_page_rooms()[5] });
    let edited = EditedModel {
        new: Value::On(true),
        allowed: seq![6u64],
        left_out: Seq::empty(),
    };
    let encrypt = RowModel { subject: spec_both(Setting::Encryption), edited: Some(edited) };
    let before = spec_page_rows();
    let rows = before.push(encrypt);
    let pairs = spec_pairs(rooms, rows);
    let some = spec_pairs(rooms, before);
    let row = spec_row_pairs(rooms, spec_both(Setting::Encryption), edited);
    assert(rooms == spec_design_rooms(true));
    lemma_design_rooms(true);
    lemma_design_pairs(true);
    lemma_row_of_all(rooms, spec_both(Setting::Encryption), edited);
    assert(rows.drop_last() =~= before);
    assert(before[0].subject.setting == Setting::Topic);
    assert(before[1].subject.setting == Setting::Join);
    assert(before[2].subject.setting == Setting::History);
    assert(before[3].subject.setting == Setting::Level(7));
    assert(spec_first_row(rows, 4));
    assert(pairs == some + row);
    assert forall|k: int| 0 <= k < 12 implies #[trigger] pairs[k] == spec_design_pair(true, k) by {
        assert(pairs[k] == some[k]);
    }
    assert forall|k: int| 12 <= k < pairs.len() implies !((
    #[trigger] pairs[k]).fate is Change) by {
        assert(pairs[k] == row[k - 12]);
        assert(pairs[k] == spec_pair(rooms[k - 12], spec_both(Setting::Encryption), edited));
    }
    assert(pairs[17] == row[5]);
    assert(row[5] == spec_pair(rooms[5], spec_both(Setting::Encryption), edited));
    lemma_design_changes(true, pairs);
    lemma_design_changed(true, pairs);
}

/// MR-7. There are never more rooms and spaces than changes, and none exactly
/// where there is no change.
pub proof fn lemma_mr7_rooms_and_changes(pairs: Seq<Pair>)
    ensures
        spec_changed(pairs, false) + spec_changed(pairs, true) <= spec_changes(pairs).len(),
        spec_changed(pairs, false) + spec_changed(pairs, true) == 0 <==> spec_changes(pairs).len()
            == 0,
{
    lemma_changed_at_most(pairs, false);
    lemma_changed_at_most(pairs, true);
    lemma_kept_are_changes(pairs);
}

/// MR-8. What a change stands for: a line is a change in the list exactly
/// where the user edited this setting to this value, the room had another one
/// that was read, the user may change it there and did not leave it out.
pub proof fn lemma_mr8_what_a_change_stands_for(facts: PlanFacts, line: Line)
    ensures
        spec_listed(facts, line) <==> spec_asked_for(facts, line),
{
    let pairs = spec_pairs(facts.rooms, facts.rows);
    let sources = spec_sources(facts.rooms, facts.rows);
    lemma_sources(facts.rooms, facts.rows);
    lemma_changes(pairs);
    if spec_listed(facts, line) {
        assert(spec_gives(pairs, line));
        let k = choose|k: int| 0 <= k < pairs.len() && spec_line(#[trigger] pairs[k]) == Some(line);
        assert(spec_is_from(facts.rooms, facts.rows, pairs[k], sources[k]));
        let i = sources[k].0;
        let j = sources[k].1;
        assert(spec_first_room(facts.rooms, i) && spec_first_row(facts.rows, j));
    }
    if spec_asked_for(facts, line) {
        let (i, j) = choose|i: int, j: int|
            #![trigger spec_first_room(facts.rooms, i), spec_first_row(facts.rows, j)]
            spec_first_room(facts.rooms, i) && spec_first_row(facts.rows, j) && {
                &&& facts.rooms[i].room == line.room
                &&& facts.rows[j].subject.setting == line.setting
                &&& spec_held(facts.rooms[i], facts.rows[j].subject) == Held::Is(line.old)
                &&& line.old != line.new
                &&& spec_settable(line.setting, line.new)
                &&& facts.rows[j].edited is Some
                &&& facts.rows[j].edited->0.new == line.new
                &&& line.setting is Own || facts.rows[j].edited->0.allowed.contains(line.room)
                &&& !facts.rows[j].edited->0.left_out.contains(line.room)
                &&& if line.new == Value::Join(JoinRule::Restricted) || line.new == Value::Join(
                    JoinRule::KnockRestricted,
                ) {
                    line.let_in is Some && line.let_in == facts.rooms[i].let_in
                } else {
                    line.let_in is None
                }
            };
        assert(sources.contains((i, j)));
        let k = choose|k: int| 0 <= k < sources.len() && sources[k] == (i, j);
        assert(spec_is_from(facts.rooms, facts.rows, pairs[k], sources[k]));
        assert(spec_line(pairs[k]) == Some(line));
        assert(spec_gives(pairs, line));
    }
}

/// How many changes some rooms have together.
pub open spec fn spec_in_rooms(groups: Seq<RoomLines>) -> nat
    decreases groups.len(),
{
    if groups.len() == 0 {
        0
    } else {
        spec_in_rooms(groups.drop_last()) + groups.last().lines.len()
    }
}

/// MR-8. The rooms have together as many changes as the button counts, and are
/// as many as it counts, so that none is lost or made twice.
pub proof fn lemma_mr8_the_rooms_have_what_the_button_counts(facts: PlanFacts)
    ensures
        ({
            let pairs = spec_pairs(facts.rooms, facts.rows);
            let groups = spec_groups(facts.rooms, spec_changes(pairs));
            &&& spec_in_rooms(groups) == spec_changes(pairs).len()
            &&& groups.len() == spec_changed(pairs, false) + spec_changed(pairs, true)
        }),
{
    let pairs = spec_pairs(facts.rooms, facts.rows);
    let changes = spec_changes(pairs);
    lemma_in_rooms(facts.rooms, changes);
    lemma_groups_of_both(facts.rooms, changes);
    lemma_changed(facts, false);
    lemma_changed(facts, true);
    lemma_changes(pairs);
    lemma_sources(facts.rooms, facts.rows);
    let of_rooms = spec_of_rooms(facts.rooms);
    assert forall|n: int| 0 <= n < changes.len() implies of_rooms(#[trigger] changes[n]) by {
        assert(changes.contains(changes[n]));
        assert(spec_gives(pairs, changes[n]));
        let k = choose|k: int|
            0 <= k < pairs.len() && spec_line(#[trigger] pairs[k]) == Some(changes[n]);
        let source = spec_sources(facts.rooms, facts.rows)[k];
        assert(spec_is_from(facts.rooms, facts.rows, pairs[k], source));
        assert(spec_first_room(facts.rooms, source.0));
    }
    lemma_filter_all(changes, of_rooms);
}

/// MR-8 and MR-13, by the design's picture: the seven changes are in four
/// rooms, who can join before who invites people.
pub proof fn lemma_mr8_the_page_of_the_design_by_room()
    ensures
        ({
            let groups = spec_groups(
                spec_page_rooms(),
                spec_changes(spec_pairs(spec_page_rooms(), spec_page_rows())),
            );
            let join = |room: u64, old: JoinRule|
                Line {
                    room,
                    setting: Setting::Join,
                    old: Value::Join(old),
                    new: Value::Join(JoinRule::Invite),
                    let_in: None,
                };
            let invite = |room: u64|
                Line {
                    room,
                    setting: Setting::Level(7),
                    old: Value::Level(0),
                    new: Value::Level(50),
                    let_in: None,
                };
            &&& groups.len() == 4
            &&& groups[0] =~= RoomLines {
                room: 2,
                lines: seq![join(2, JoinRule::Restricted), invite(2)],
            }
            &&& groups[1] =~= RoomLines {
                room: 3,
                lines: seq![join(3, JoinRule::Public), invite(3)],
            }
            &&& groups[2] =~= RoomLines { room: 4, lines: seq![join(4, JoinRule::Restricted)] }
            &&& groups[3] =~= RoomLines {
                room: 6,
                lines: seq![join(6, JoinRule::Public), invite(6)],
            }
        }),
{
    let rooms = spec_page_rooms();
    let changes = spec_changes(spec_pairs(rooms, spec_page_rows()));
    assert(spec_design_rooms(false) =~= rooms);
    lemma_design_rooms(false);
    lemma_design_pairs(false);
    lemma_design_changes(false, spec_pairs(rooms, spec_page_rows()));
    lemma_ranked_first(changes);
    lemma_ranked_next(changes, 0);
    lemma_ranked_next(changes, 1);
    lemma_ranked_next(changes, 2);
    lemma_ranked_next(changes, 3);
    lemma_ranked_next(changes, 4);
    lemma_ranked_next(changes, 5);
    lemma_ranked_next(changes, 6);
    assert(changes.take(7) =~= changes);
    assert(spec_room_lines(changes, 1) =~= Seq::empty());
    assert(spec_room_lines(changes, 2) =~= seq![changes[0], changes[4]]);
    assert(spec_room_lines(changes, 3) =~= seq![changes[1], changes[5]]);
    assert(spec_room_lines(changes, 4) =~= seq![changes[2]]);
    assert(spec_room_lines(changes, 5) =~= Seq::empty());
    assert(spec_room_lines(changes, 6) =~= seq![changes[3], changes[6]]);
    assert(rooms.take(0).len() == 0);
    assert(spec_groups(rooms.take(0), changes) == Seq::<RoomLines>::empty());
    lemma_groups_next(rooms, changes, 0);
    lemma_groups_next(rooms, changes, 1);
    lemma_groups_next(rooms, changes, 2);
    lemma_groups_next(rooms, changes, 3);
    lemma_groups_next(rooms, changes, 4);
    lemma_groups_next(rooms, changes, 5);
    assert(rooms.take(6) =~= rooms);
}

/// MR-9. What a cleared change stands for, from the page to the last reading:
/// all that MR-8 says, and the room still has the value that was shown for it
/// and for everything that is left to do there.
pub proof fn lemma_mr9_what_a_cleared_change_stands_for(
    facts: PlanFacts,
    now: RoomModel,
    request: RoomLines,
    rest: Seq<Line>,
    default: Held,
)
    requires
        spec_cleared(facts, now, request, rest, default),
    ensures
        now.room == request.room,
        forall|line: Line| #[trigger]
            (request.lines + rest).contains(line) ==> {
                &&& line.room == request.room
                &&& spec_asked_for(facts, line)
                &&& spec_held(now, spec_both(line.setting)) == Held::Is(line.old)
                &&& spec_known(line.setting, line.old)
                &&& spec_known(line.setting, line.new)
                &&& line.let_in is Some ==> now.let_in == line.let_in
            },
{
    let all = request.lines + rest;
    assert(all[0] == request.lines[0]);
    assert(all[0].room == request.room);
    assert forall|line: Line| #[trigger] all.contains(line) implies {
        &&& line.room == request.room
        &&& spec_asked_for(facts, line)
        &&& spec_held(now, spec_both(line.setting)) == Held::Is(line.old)
        &&& spec_known(line.setting, line.old)
        &&& spec_known(line.setting, line.new)
        &&& line.let_in is Some ==> now.let_in == line.let_in
    } by {
        let k = choose|k: int| 0 <= k < all.len() && all[k] == line;
        if k < request.lines.len() {
            assert(request.lines[k] == line);
        } else {
            assert(rest[k - request.lines.len()] == line);
        }
        assert(spec_standing(line, now) is AsShown);
        lemma_left_line(facts, RoomLines { room: request.room, lines: all }, line);
        lemma_mr8_what_a_change_stands_for(facts, line);
        lemma_stands(facts, line, now);
        lemma_read_is_known(now, spec_both(line.setting));
    }
}

/// MR-9. No line is lost and none is told twice: each is done, in the next
/// request, after it, or left alone.
pub proof fn lemma_mr9_every_line_is_told_once(group: RoomLines, now: RoomModel)
    ensures
        ({
            let checked = spec_check(group, now);
            let others: nat = match checked.next {
                NextModel::Over => 0,
                NextModel::Go { lines, rest } => lines.len() + rest.len(),
                NextModel::Stop { line, why, left } => left.len(),
            };
            checked.done.len() + others == group.lines.len()
        }),
{
    let is_done = |line: Line| spec_standing(line, now) is Done;
    let undone = |line: Line| !(spec_standing(line, now) is Done);
    let any = |line: Line| true;
    lemma_check_is(group, now);
    assert(spec_done(group.lines, now) == group.lines.filter(is_done));
    assert(spec_undone(group.lines, now) == group.lines.filter(undone));
    lemma_filter_or(group.lines, is_done, undone, any);
    lemma_filter_all(group.lines, any);
}

/// Three changes of room 1 for the examples: anyone may join it no longer, it
/// leaves the public list, and inviting takes the level 50.
pub open spec fn spec_three_lines() -> RoomLines {
    let line = |setting: Setting, old: Value, new: Value|
        Line { room: 1, setting, old, new, let_in: None };
    RoomLines {
        room: 1,
        lines: seq![
            line(Setting::Join, Value::Join(JoinRule::Public), Value::Join(JoinRule::Invite)),
            line(Setting::Listed, Value::On(true), Value::On(false)),
            line(Setting::Level(7), Value::Level(0), Value::Level(50)),
        ],
    }
}

/// MR-9, by example: a room is left alone whole. Somebody else's change of the
/// last value stops the first change too, also to a rule that kyubi does not
/// know; a value that is the new one already leaves less to do and stops
/// nothing, whether or not another stops the room; and what another room has
/// does not count.
pub proof fn lemma_mr9_in_values()
    ensures
        ({
            let three = spec_three_lines();
            let l = three.lines;
            let now = |room: u64, join: JoinRule, listed: Held, invite: i64|
                RoomModel {
                    room,
                    space: false,
                    let_in: None,
                    fields: seq![
                        Field { setting: Setting::Join, held: Held::Is(Value::Join(join)) },
                        Field { setting: Setting::Listed, held: listed },
                        Field { setting: Setting::Level(7), held: Held::Is(Value::Level(invite)) },
                    ],
                };
            let check = |room: u64, join: JoinRule, listed: Held, invite: i64|
                spec_check(three, now(room, join, listed, invite));
            let on = Held::Is(Value::On(true));
            let off = Held::Is(Value::On(false));
            let public = JoinRule::Public;
            &&& check(1, public, on, 0) =~~= (CheckedModel {
                done: seq![],
                next: NextModel::Go { lines: seq![l[0]], rest: seq![l[1], l[2]] },
            })
            &&& check(1, public, on, 100) =~~= (CheckedModel {
                done: seq![],
                next: NextModel::Stop { line: l[2], why: Stop::Another, left: l },
            })
            &&& check(1, JoinRule::Invite, on, 0) =~~= (CheckedModel {
                done: seq![l[0]],
                next: NextModel::Go { lines: seq![l[1]], rest: seq![l[2]] },
            })
            &&& check(1, JoinRule::Invite, off, 0) =~~= (CheckedModel {
                done: seq![l[0], l[1]],
                next: NextModel::Go { lines: seq![l[2]], rest: seq![] },
            })
            &&& check(1, JoinRule::Invite, off, 50) =~~= (CheckedModel {
                done: l,
                next: NextModel::Over,
            })
            &&& check(1, JoinRule::Invite, Held::Unread, 100) =~~= (CheckedModel {
                done: seq![l[0]],
                next: NextModel::Stop { line: l[1], why: Stop::Unread, left: seq![l[1], l[2]] },
            })
            &&& check(1, JoinRule::Other, on, 0) =~~= (CheckedModel {
                done: seq![],
                next: NextModel::Stop { line: l[0], why: Stop::Unread, left: l },
            })
            &&& check(1, public, Held::Without, 0) =~~= (CheckedModel {
                done: seq![],
                next: NextModel::Stop { line: l[1], why: Stop::Another, left: l },
            })
            &&& check(2, JoinRule::Invite, off, 50) =~~= (CheckedModel {
                done: seq![],
                next: NextModel::Stop { line: l[0], why: Stop::Unread, left: l },
            })
        }),
{
    let three = spec_three_lines();
    let l = three.lines;
    let now = |room: u64, join: JoinRule, listed: Held, invite: i64|
        RoomModel {
            room,
            space: false,
            let_in: None,
            fields: seq![
                Field { setting: Setting::Join, held: Held::Is(Value::Join(join)) },
                Field { setting: Setting::Listed, held: listed },
                Field { setting: Setting::Level(7), held: Held::Is(Value::Level(invite)) },
            ],
        };
    let check = |room: u64, join: JoinRule, listed: Held, invite: i64|
        spec_check(three, now(room, join, listed, invite));
    let on = Held::Is(Value::On(true));
    let off = Held::Is(Value::On(false));
    let public = JoinRule::Public;
    assert(l.len() == 3);
    assert(l[0].setting is Join && l[1].setting is Listed && l[2].setting == Setting::Level(7));
    assert(check(1, public, on, 0) =~~= (CheckedModel {
        done: seq![],
        next: NextModel::Go { lines: seq![l[0]], rest: seq![l[1], l[2]] },
    })) by {
        lemma_three_read(now(1, public, on, 0), public, on, 0);
        lemma_three_checked(three, now(1, public, on, 0));
    }
    assert(check(1, public, on, 100) =~~= (CheckedModel {
        done: seq![],
        next: NextModel::Stop { line: l[2], why: Stop::Another, left: l },
    })) by {
        lemma_three_read(now(1, public, on, 100), public, on, 100);
        lemma_three_checked(three, now(1, public, on, 100));
    }
    assert(check(1, JoinRule::Invite, on, 0) =~~= (CheckedModel {
        done: seq![l[0]],
        next: NextModel::Go { lines: seq![l[1]], rest: seq![l[2]] },
    })) by {
        lemma_three_read(now(1, JoinRule::Invite, on, 0), JoinRule::Invite, on, 0);
        lemma_three_checked(three, now(1, JoinRule::Invite, on, 0));
    }
    assert(check(1, JoinRule::Invite, off, 0) =~~= (CheckedModel {
        done: seq![l[0], l[1]],
        next: NextModel::Go { lines: seq![l[2]], rest: seq![] },
    })) by {
        lemma_three_read(now(1, JoinRule::Invite, off, 0), JoinRule::Invite, off, 0);
        lemma_three_checked(three, now(1, JoinRule::Invite, off, 0));
    }
    assert(check(1, JoinRule::Invite, off, 50) =~~= (CheckedModel { done: l, next: NextModel::Over })) by {
        lemma_three_read(now(1, JoinRule::Invite, off, 50), JoinRule::Invite, off, 50);
        lemma_three_checked(three, now(1, JoinRule::Invite, off, 50));
    }
    assert(check(1, JoinRule::Invite, Held::Unread, 100) =~~= (CheckedModel {
        done: seq![l[0]],
        next: NextModel::Stop { line: l[1], why: Stop::Unread, left: seq![l[1], l[2]] },
    })) by {
        lemma_three_read(now(1, JoinRule::Invite, Held::Unread, 100), JoinRule::Invite, Held::Unread, 100);
        lemma_three_checked(three, now(1, JoinRule::Invite, Held::Unread, 100));
    }
    assert(check(1, JoinRule::Other, on, 0) =~~= (CheckedModel {
        done: seq![],
        next: NextModel::Stop { line: l[0], why: Stop::Unread, left: l },
    })) by {
        lemma_three_read(now(1, JoinRule::Other, on, 0), JoinRule::Other, on, 0);
        lemma_three_checked(three, now(1, JoinRule::Other, on, 0));
    }
    assert(check(1, public, Held::Without, 0) =~~= (CheckedModel {
        done: seq![],
        next: NextModel::Stop { line: l[1], why: Stop::Another, left: l },
    })) by {
        lemma_three_read(now(1, public, Held::Without, 0), public, Held::Without, 0);
        lemma_three_checked(three, now(1, public, Held::Without, 0));
    }
    assert(check(2, JoinRule::Invite, off, 50) =~~= (CheckedModel {
        done: seq![],
        next: NextModel::Stop { line: l[0], why: Stop::Unread, left: l },
    })) by {
        lemma_three_read(now(2, JoinRule::Invite, off, 50), JoinRule::Invite, off, 50);
        lemma_three_checked(three, now(2, JoinRule::Invite, off, 50));
    }
}

/// MR-10. Every edit moderation knows but the name is what exactly one setting
/// leads to, at one value; only a topic's text is not in it.
pub proof fn lemma_mr10_an_edit_has_one_line(one: Line, other: Line)
    requires
        spec_edit(one.setting, one.new) is Some,
        spec_edit(one.setting, one.new) == spec_edit(other.setting, other.new),
    ensures
        one.setting == other.setting,
        one.new == other.new || one.setting is Topic,
        spec_edit(one.setting, one.new) != Some(Edit::Name),
{
}

/// MR-10. Every change of a list that is no power level and none of kyubi's
/// own settings is an edit that moderation can be asked about.
pub proof fn lemma_mr10_every_change_can_be_asked_about(setting: Setting, new: Value)
    requires
        spec_settable(setting, new),
    ensures
        spec_edit(setting, new) is None <==> spec_is_level(setting) || setting is Own,
{
}

/// MR-11, by example, in room 1: the permission 7 from 0 to 50 and 8 from 50
/// to 100, and the default level from 50 to 0. The permit has to be for all
/// that is changed, each at its place, for this room, and for nothing else;
/// and it has to be judged from the levels that were shown. The permit of the
/// first "not" says that the default level had no entry, which is 0, so that
/// nobody was asked about the account's own level falling from 50.
pub proof fn lemma_mr11_in_values()
    ensures
        ({
            let edit = |old: Option<i64>, new: i64| LevelEdit { old, new: Some(new) };
            let stays = |level: Option<i64>| LevelEdit { old: level, new: level };
            let line = |setting: Setting, old: i64, new: i64|
                Line {
                    room: 1,
                    setting,
                    old: Value::Level(old),
                    new: Value::Level(new),
                    let_in: None,
                };
            let seven = line(Setting::Level(7), 0, 50);
            let eight = line(Setting::Level(8), 50, 100);
            let falls = line(Setting::DefaultLevel, 50, 0);
            let rises = line(Setting::DefaultLevel, 0, 10);
            let fits = |
                lines: Seq<Line>,
                read: i64,
                room: u64,
                default: LevelEdit,
                edits: Seq<LevelEdit>,
            |
                spec_levels_fit(
                    RoomLines { room: 1, lines },
                    Held::Is(Value::Level(read)),
                    LevelsChange { room, default, edits },
                );
            let two = seq![seven, eight];
            let both = seq![edit(Some(0), 50), edit(Some(50), 100)];
            &&& !fits(seq![falls], 50, 1, edit(None, 0), seq![])
            &&& fits(seq![falls], 50, 1, edit(Some(50), 0), seq![])
            &&& !fits(seq![falls], 50, 1, edit(Some(49), 0), seq![])
            &&& fits(seq![rises], 0, 1, edit(None, 10), seq![])
            &&& fits(seq![rises], 0, 1, edit(Some(0), 10), seq![])
            &&& !fits(seq![rises], 0, 1, edit(Some(0), 20), seq![])
            &&& fits(two, 0, 1, stays(None), both)
            &&& fits(two, 0, 1, stays(Some(0)), seq![edit(None, 50), edit(Some(50), 100)])
            &&& !fits(two, 0, 1, stays(Some(0)), seq![edit(Some(0), 50), edit(Some(100), 100)])
            &&& !fits(two, 25, 1, stays(None), both)
            &&& !fits(two, 0, 1, edit(Some(0), 10), both)
            &&& !fits(two, 0, 2, stays(None), both)
            &&& !fits(seq![eight, seven], 0, 1, stays(None), both)
            &&& !fits(seq![seven], 0, 1, stays(None), both)
            &&& !fits(two, 0, 1, stays(None), seq![edit(Some(0), 50)])
            &&& fits(seq![rises, seven, eight], 0, 1, edit(None, 10), both)
            &&& !fits(Seq::empty(), 0, 1, stays(None), Seq::empty())
            &&& !spec_levels_fit(
                RoomLines { room: 1, lines: two },
                Held::Unread,
                LevelsChange { room: 1, default: stays(None), edits: both },
            )
        }),
{
}

/// MR-11. Nothing a permit changes is without a line that says so: each entry
/// whose value it changes, `users_default` among them, has one of this room
/// that says the same new level.
pub proof fn lemma_mr11_no_level_changes_without_a_line(
    request: RoomLines,
    default: Held,
    permit: LevelsChange,
)
    requires
        spec_levels_fit(request, default, permit),
    ensures
        permit.room == request.room,
        permit.default.old != permit.default.new ==> exists|k: int|
            0 <= k < request.lines.len() && (#[trigger] request.lines[k]).setting is DefaultLevel
                && permit.default.new is Some && request.lines[k].new == Value::Level(
                permit.default.new->0,
            ),
        forall|e: int|
            0 <= e < permit.edits.len() ==> (#[trigger] permit.edits[e]).new is Some && exists|
                k: int,
            |
                0 <= k < request.lines.len() && (#[trigger] request.lines[k]).setting is Level
                    && request.lines[k].new == Value::Level(permit.edits[e].new->0),
{
    let lines = request.lines;
    let first: int = if lines[0].setting is DefaultLevel {
        1
    } else {
        0
    };
    if permit.default.old != permit.default.new {
        assert(lines[0].setting is DefaultLevel);
    }
    assert forall|e: int| 0 <= e < permit.edits.len() implies (
    #[trigger] permit.edits[e]).new is Some && exists|k: int|
        0 <= k < lines.len() && (#[trigger] lines[k]).setting is Level && lines[k].new
            == Value::Level(permit.edits[e].new->0) by {
        let k = e + first;
        assert(lines[k].setting is Level && spec_level_fits(lines[k], permit.edits[k - first]));
    }
}

/// MR-11. The old levels that a permit holds are those that were shown: each
/// change of a level has an entry in it whose old level is the one the list
/// showed, where the room has that entry; and its old default level is the one
/// that was just read, whether or not it changes.
///
/// It says no more than that. The permit does not hold what every permission
/// takes before and after the edit, on which moderation's warnings rest as
/// well: that this comes from the same reading of the room is the shell's duty.
pub proof fn lemma_mr11_what_was_judged_is_what_was_shown(
    request: RoomLines,
    default: Held,
    permit: LevelsChange,
)
    requires
        spec_levels_fit(request, default, permit),
    ensures
        default == Held::Is(
            Value::Level(
                match permit.default.old {
                    Some(level) => level,
                    None => 0,
                },
            ),
        ),
        forall|k: int|
            0 <= k < request.lines.len() ==> match (#[trigger] request.lines[k]).setting {
                Setting::DefaultLevel => Held::Is(request.lines[k].old) == default,
                Setting::Level(_) => exists|e: int|
                    0 <= e < permit.edits.len() && Some(request.lines[k].new) == Some(
                        Value::Level((#[trigger] permit.edits[e]).new->0),
                    ) && (permit.edits[e].old is None || request.lines[k].old == Value::Level(
                        permit.edits[e].old->0,
                    )),
                _ => false,
            },
{
}

/// MR-13. A room's power levels go once and last: a request that has one of
/// them has nothing after it, and no request leaves a setting to do that it
/// was for.
pub proof fn lemma_mr13_power_levels_go_once_and_last(
    facts: PlanFacts,
    now: RoomModel,
    request: RoomLines,
    rest: Seq<Line>,
    default: Held,
)
    requires
        spec_cleared(facts, now, request, rest, default),
    ensures
        forall|k: int|
            0 <= k < request.lines.len() && spec_is_level((#[trigger] request.lines[k]).setting)
                ==> rest.len() == 0,
        forall|k: int, l: int|
            #![trigger request.lines[k], rest[l]]
            0 <= k < request.lines.len() && 0 <= l < rest.len() ==> request.lines[k].setting
                != rest[l].setting,
{
    lemma_rest_is_left(facts, request.room, request.lines, rest);
}

/// MR-13, by example: a room's changes as the page has them, the permission 7,
/// the topic, the default level, the permission 8 and one of kyubi's own; the
/// order they are made in; and the requests this leads to where nothing comes
/// between, one for each but the power levels.
pub proof fn lemma_mr13_in_values()
    ensures
        ({
            let line = |room: u64, setting: Setting, old: Value, new: Value|
                Line { room, setting, old, new, let_in: None };
            let level = |setting: Setting| line(1, setting, Value::Level(0), Value::Level(50));
            let other = |setting: Setting| line(1, setting, Value::Other(1), Value::Other(2));
            let seven = level(Setting::Level(7));
            let topic = other(Setting::Topic);
            let default = level(Setting::DefaultLevel);
            let eight = level(Setting::Level(8));
            let own = other(Setting::Own(3));
            let elsewhere = line(2, Setting::Topic, Value::Other(1), Value::Other(2));
            let ordered = seq![topic, own, default, seven, eight];
            let left = |lines: Seq<Line>|
                spec_check(
                    RoomLines { room: 1, lines },
                    RoomModel {
                        room: 1,
                        space: false,
                        let_in: None,
                        fields: lines.map_values(
                            |line: Line| Field { setting: line.setting, held: Held::Is(line.old) },
                        ),
                    },
                ).next;
            &&& spec_room_lines(seq![seven, topic, elsewhere, default, eight, own], 1) =~= ordered
            &&& left(ordered) =~~= (NextModel::Go {
                lines: seq![topic],
                rest: seq![own, default, seven, eight],
            })
            &&& left(seq![own, default, seven, eight]) =~~= (NextModel::Go {
                lines: seq![own],
                rest: seq![default, seven, eight],
            })
            &&& left(seq![default, seven, eight]) =~~= (NextModel::Go {
                lines: seq![default, seven, eight],
                rest: seq![],
            })
            &&& left(seq![]) == NextModel::Over
        }),
{
    let line = |room: u64, setting: Setting, old: Value, new: Value|
        Line { room, setting, old, new, let_in: None };
    let level = |setting: Setting| line(1, setting, Value::Level(0), Value::Level(50));
    let other = |setting: Setting| line(1, setting, Value::Other(1), Value::Other(2));
    let seven = level(Setting::Level(7));
    let topic = other(Setting::Topic);
    let default = level(Setting::DefaultLevel);
    let eight = level(Setting::Level(8));
    let own = other(Setting::Own(3));
    let elsewhere = line(2, Setting::Topic, Value::Other(1), Value::Other(2));
    let ordered = seq![topic, own, default, seven, eight];
    let now = |lines: Seq<Line>|
        RoomModel {
            room: 1,
            space: false,
            let_in: None,
            fields: lines.map_values(
                |line: Line| Field { setting: line.setting, held: Held::Is(line.old) },
            ),
        };
    let page = seq![seven, topic, elsewhere, default, eight, own];
    assert(seven.room == 1 && seven.setting == Setting::Level(7));
    assert(topic.room == 1 && topic.setting == Setting::Topic);
    assert(elsewhere.room == 2);
    assert(default.room == 1 && default.setting == Setting::DefaultLevel);
    assert(eight.room == 1 && eight.setting == Setting::Level(8));
    assert(own.room == 1 && own.setting == Setting::Own(3));
    assert(spec_rank(seven.setting) == 2 && spec_rank(eight.setting) == 2);
    assert(spec_rank(default.setting) == 1);
    assert(spec_rank(topic.setting) == 0 && spec_rank(own.setting) == 0);
    assert(page[0] == seven && page[1] == topic && page[2] == elsewhere);
    assert(page[3] == default && page[4] == eight && page[5] == own);
    lemma_six_lines(page);
    assert(spec_room_lines(page, 1) =~= ordered);
    let four = seq![own, default, seven, eight];
    let three = seq![default, seven, eight];
    lemma_all_as_shown(RoomLines { room: 1, lines: ordered }, now(ordered));
    lemma_all_as_shown(RoomLines { room: 1, lines: four }, now(four));
    lemma_all_as_shown(RoomLines { room: 1, lines: three }, now(three));
    lemma_all_as_shown(RoomLines { room: 1, lines: seq![] }, now(seq![]));
    assert(ordered.take(1) =~= seq![topic]);
    assert(ordered.skip(1) =~= four);
    assert(four.take(1) =~= seq![own]);
    assert(four.skip(1) =~= three);
    assert(three.take(3) =~= three);
    assert(three.skip(3) =~= seq![]);
}

/// MR-14, by example. A room in no space the account knows cannot be opened to
/// the members of its spaces, by either rule, and is told so before what the
/// user may not; one that has such a rule when the list is made is so already,
/// whatever spaces there are. The list has the number of the spaces, and the
/// room is left alone, with its other changes, where that number is another one
/// or none by now, also where somebody else gave it the new rule meanwhile:
/// that is done only for the spaces that were shown. A rule that is neither the
/// old nor the new one is told as that, whatever the spaces. Where the new rule
/// lets in nobody's members the spaces do not count.
pub proof fn lemma_mr14_in_values()
    ensures
        ({
            let room = |rule: JoinRule, let_in: Option<u64>|
                RoomModel { let_in, ..spec_with(1, Setting::Join, Held::Is(Value::Join(rule))) };
            let pair = |old: JoinRule, let_in: Option<u64>, new: JoinRule, allowed: Seq<u64>|
                spec_pair(
                    room(old, let_in),
                    spec_both(Setting::Join),
                    EditedModel { new: Value::Join(new), allowed, left_out: Seq::empty() },
                );
            let invite = JoinRule::Invite;
            let members = JoinRule::Restricted;
            let knock = JoinRule::KnockRestricted;
            let may = seq![1u64];
            let line = |new: JoinRule, let_in: Option<u64>|
                Line {
                    room: 1,
                    setting: Setting::Join,
                    old: Value::Join(invite),
                    new: Value::Join(new),
                    let_in,
                };
            &&& pair(invite, None, members, may).fate == Fate::Cannot(Why::NoSpace)
            &&& pair(invite, None, knock, may).fate == Fate::Cannot(Why::NoSpace)
            &&& pair(invite, None, members, seq![]).fate == Fate::Cannot(Why::NoSpace)
            &&& pair(members, None, knock, may).fate == Fate::Cannot(Why::NamesNone)
            &&& pair(knock, None, members, seq![]).fate == Fate::Cannot(Why::NamesNone)
            &&& pair(members, None, invite, may).fate is Change
            &&& pair(invite, None, JoinRule::Knock, may).fate is Change
            &&& pair(members, None, members, may).fate is Same
            &&& pair(invite, Some(9), members, may).fate is Change
            &&& pair(invite, Some(9), members, may).let_in == Some(9u64)
            &&& pair(invite, Some(9), JoinRule::Public, may).let_in is None
            &&& pair(invite, Some(9), members, seq![]).fate == Fate::Cannot(Why::Forbidden)
            &&& spec_standing(line(members, Some(9)), room(invite, Some(9))) is AsShown
            &&& spec_standing(line(members, Some(9)), room(invite, Some(8))) == Standing::Stopped(
                Stop::Spaces,
            )
            &&& spec_standing(line(knock, Some(9)), room(invite, None)) == Standing::Stopped(
                Stop::Spaces,
            )
            &&& spec_standing(line(members, Some(9)), room(members, Some(9))) is Done
            &&& spec_standing(line(members, Some(9)), room(members, Some(8))) == Standing::Stopped(
                Stop::Spaces,
            )
            &&& spec_standing(line(knock, Some(9)), room(knock, None)) == Standing::Stopped(
                Stop::Spaces,
            )
            &&& spec_standing(line(members, Some(9)), room(knock, Some(8))) == Standing::Stopped(
                Stop::Another,
            )
            &&& spec_standing(line(JoinRule::Public, None), room(invite, Some(8))) is AsShown
            &&& spec_standing(line(JoinRule::Public, None), room(JoinRule::Public, Some(8))) is Done
        }),
        ({
            let join = Line {
                room: 1,
                setting: Setting::Join,
                old: Value::Join(JoinRule::Invite),
                new: Value::Join(JoinRule::Restricted),
                let_in: Some(9),
            };
            let listed = Line {
                room: 1,
                setting: Setting::Listed,
                old: Value::On(true),
                new: Value::On(false),
                let_in: None,
            };
            let check = |let_in: Option<u64>|
                spec_check(
                    RoomLines { room: 1, lines: seq![join, listed] },
                    RoomModel {
                        room: 1,
                        space: false,
                        let_in,
                        fields: seq![
                            Field { setting: Setting::Join, held: Held::Is(join.new) },
                            Field { setting: Setting::Listed, held: Held::Is(listed.old) },
                        ],
                    },
                );
            &&& check(Some(9)) =~~= (CheckedModel {
                done: seq![join],
                next: NextModel::Go { lines: seq![listed], rest: seq![] },
            })
            &&& check(Some(8)) =~~= (CheckedModel {
                done: seq![],
                next: NextModel::Stop { line: join, why: Stop::Spaces, left: seq![join, listed] },
            })
        }),
{
    let invite = Value::Join(JoinRule::Invite);
    let members = Value::Join(JoinRule::Restricted);
    lemma_one_field(Setting::Join, Held::Is(invite));
    lemma_one_field(Setting::Join, Held::Is(members));
    lemma_one_field(Setting::Join, Held::Is(Value::Join(JoinRule::KnockRestricted)));
    lemma_one_field(Setting::Join, Held::Is(Value::Join(JoinRule::Public)));
    assert(seq![1u64].contains(1u64)) by {
        assert(seq![1u64][0] == 1u64);
    }
    let join = Line {
        room: 1,
        setting: Setting::Join,
        old: Value::Join(JoinRule::Invite),
        new: Value::Join(JoinRule::Restricted),
        let_in: Some(9),
    };
    let listed = Line {
        room: 1,
        setting: Setting::Listed,
        old: Value::On(true),
        new: Value::On(false),
        let_in: None,
    };
    let now = |let_in: Option<u64>|
        RoomModel {
            room: 1,
            space: false,
            let_in,
            fields: seq![
                Field { setting: Setting::Join, held: Held::Is(join.new) },
                Field { setting: Setting::Listed, held: Held::Is(listed.old) },
            ],
        };
    let lines = seq![join, listed];
    let group = RoomLines { room: 1, lines };
    assert(lines.take(2) =~= lines);
    assert(lines[0] == join && lines[1] == listed);
    assert forall|let_in: Option<u64>| let_in == Some(9u64) || let_in == Some(8u64) implies {
        let is_done = let_in == Some(9u64);
        let to = if is_done {
            CheckedModel {
                done: seq![join],
                next: NextModel::Go { lines: seq![listed], rest: seq![] },
            }
        } else {
            CheckedModel {
                done: seq![],
                next: NextModel::Stop { line: join, why: Stop::Spaces, left: seq![join, listed] },
            }
        };
        #[trigger] spec_check(group, now(let_in)) =~~= to
    } by {
        let is = now(let_in);
        lemma_read_at(is.fields, Setting::Join, 0);
        lemma_read_at(is.fields, Setting::Listed, 1);
        lemma_check_is(group, is);
        lemma_no_lines(lines.take(0), is);
        lemma_next_line(lines, 0, is);
        lemma_next_line(lines, 1, is);
    }
    assert(spec_check(group, now(Some(9u64))).done =~= seq![join]);
    assert(spec_check(group, now(Some(8u64))).done =~= seq![]);
}

/// MR-15. No change gives a space what only rooms have, whatever the facts say
/// that it has: never encryption, and no power level and no setting of kyubi's
/// own of which the page says so.
pub proof fn lemma_mr15_a_space_gets_nothing_that_only_rooms_have(
    facts: PlanFacts,
    line: Line,
    i: int,
    j: int,
)
    requires
        spec_listed(facts, line),
        spec_first_room(facts.rooms, i),
        facts.rooms[i].room == line.room,
        facts.rooms[i].space,
        spec_first_row(facts.rows, j),
        facts.rows[j].subject.setting == line.setting,
    ensures
        !(line.setting is Encryption),
        line.setting is Level || line.setting is Own ==> !facts.rows[j].subject.only_rooms,
{
    lemma_mr8_what_a_change_stands_for(facts, line);
    let (n, m) = choose|n: int, m: int|
        #![trigger spec_first_room(facts.rooms, n), spec_first_row(facts.rows, m)]
        spec_first_room(facts.rooms, n) && spec_first_row(facts.rows, m) && facts.rooms[n].room
            == line.room && facts.rows[m].subject.setting == line.setting && spec_held(
            facts.rooms[n],
            facts.rows[m].subject,
        ) == Held::Is(line.old);
    lemma_one_first_room(facts.rooms, i, n);
    lemma_one_first_row(facts.rows, j, m);
}

/// MR-15, by example: a space whose facts hold everything has no encryption,
/// has a power level and a setting of kyubi's own as the page says, and has a
/// topic and a default level whatever the page says. A room has them all.
pub proof fn lemma_mr15_in_values()
    ensures
        ({
            let held = |space: bool, setting: Setting, value: Value, only_rooms: bool|
                spec_held(
                    RoomModel { space, ..spec_with(1, setting, Held::Is(value)) },
                    Subject { setting, only_rooms },
                );
            let on = Value::On(true);
            let level = Value::Level(50);
            let own = Value::Other(4);
            &&& held(true, Setting::Encryption, on, false) is Without
            &&& held(true, Setting::Encryption, on, true) is Without
            &&& held(false, Setting::Encryption, on, true) == Held::Is(on)
            &&& held(true, Setting::Level(7), level, true) is Without
            &&& held(true, Setting::Level(7), level, false) == Held::Is(level)
            &&& held(false, Setting::Level(7), level, true) == Held::Is(level)
            &&& held(true, Setting::Own(3), own, true) is Without
            &&& held(true, Setting::Own(3), own, false) == Held::Is(own)
            &&& held(true, Setting::Topic, own, true) == Held::Is(own)
            &&& held(true, Setting::DefaultLevel, level, true) == Held::Is(level)
        }),
{
}

} // verus!
