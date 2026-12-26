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
use crate::moderation::{Edit, EditPermit, History, LevelsPermit};
#[cfg(verus_only)]
use crate::moderation::{EditModel, LevelEdit, LevelsChange, spec_default_level};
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
        // There is no other room to give.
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
        // There are no other lines to give; the proof is the verus-prover's.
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
        // A stub until the verus-prover writes the body: nothing goes on, and
        // the line that is named is none of the room's.
        let _ = now;
        Checked {
            done: Vec::new(),
            next: Next::Stop(
                Halt {
                    line: Line {
                        room: self.room,
                        setting: Setting::Topic,
                        old: Value::Other(0),
                        new: Value::Other(0),
                        let_in: None,
                    },
                    why: Stop::Unread,
                    left: self.lines,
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
        // There are no other lines to give; the proof is the verus-prover's.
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
        // A stub until the verus-prover writes the body: it forgets the rest.
        let _ = (&self.rest, &self.default);
        RoomChanges { room: self.room, lines: Vec::new(), _facts: Ghost(self._facts@) }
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
        // A stub until the verus-prover writes the body: it forgets the
        // request, or what comes after it.
        let _ = &self.rest;
        RoomChanges { room: self.room, lines: Vec::new(), _facts: Ghost(self._facts@) }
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
        // There is no other list to give; the proof is the verus-prover's.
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
        // A stub until the verus-prover writes the body: a wrong number.
        let _ = &self.changes;
        usize::MAX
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
        // A stub until the verus-prover writes the body: a wrong number.
        let _ = self.rooms;
        usize::MAX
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
        // A stub until the verus-prover writes the body: a wrong number.
        let _ = self.spaces;
        usize::MAX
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
        // A stub until the verus-prover writes the body: nothing is agreed.
        let _ = &self.groups;
        Vec::new()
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
        // A stub until the verus-prover writes the body.
        let _ = &self.clear;
        Line {
            room: 0,
            setting: Setting::Topic,
            old: Value::Other(0),
            new: Value::Other(0),
            let_in: None,
        }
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
        // There is no other permit to give; the proof is the verus-prover's.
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
        // A stub, as the one it calls.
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
        // A stub, as the one it calls.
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
        // There are no other lines to give; the proof is the verus-prover's.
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
        // There is no other permit to give; the proof is the verus-prover's.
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
        // A stub, as the one it calls.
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
        // A stub, as the one it calls.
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
        // A stub until the verus-prover writes the body.
        let _ = &self.clear;
        Line {
            room: 0,
            setting: Setting::Topic,
            old: Value::Other(0),
            new: Value::Other(0),
            let_in: None,
        }
    }

    /// [`Clear::over`], after it was written.
    ///
    /// MR-13: everything but this change.
    pub fn over(self) -> (changes: RoomChanges)
        ensures
            changes@ == (RoomLines { room: self.cleared()@.room, lines: self.cleared().rest() }),
            changes.listed_from() == self.cleared().listed_from(),
    {
        // A stub, as the one it calls.
        self.clear.over()
    }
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
        // A stub until the verus-prover writes the body: nothing can be asked.
        let _ = self;
        None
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
    // A stub until the verus-prover writes the body: nothing can be set.
    let _ = (setting, value);
    false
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
    // A stub until the verus-prover writes the body: a room without settings.
    let _ = (room, subject);
    Held::Without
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
    // A stub until the verus-prover writes the body: nothing is known.
    let _ = (rooms, subject);
    SettingState {
        agreement: Agreement::Unclear,
        groups: Vec::new(),
        unread: Vec::new(),
        without: Vec::new(),
    }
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
    // A stub until the verus-prover writes the body: an empty list.
    let _ = (rooms, rows);
    Plan {
        pairs: Vec::new(),
        groups: Vec::new(),
        changes: 0,
        rooms: 0,
        spaces: 0,
        _facts: Ghost(PlanFacts { rooms: spec_rooms(rooms@), rows: spec_rows(rows@) }),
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
    // A stub until the verus-prover writes the body: nothing may be sent.
    let (changes, _permit) = (clear.again(), permit);
    Err(changes)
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
    // A stub until the verus-prover writes the body: nothing may be written.
    Err(clear.again())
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
    // A stub until the verus-prover writes the body: nothing may be sent.
    let (changes, _permit) = (clear.again(), permit);
    Err(changes)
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
}

/// MR-7. There are never more rooms and spaces than changes, and none exactly
/// where there is no change.
pub proof fn lemma_mr7_rooms_and_changes(pairs: Seq<Pair>)
    ensures
        spec_changed(pairs, false) + spec_changed(pairs, true) <= spec_changes(pairs).len(),
        spec_changed(pairs, false) + spec_changed(pairs, true) == 0 <==> spec_changes(pairs).len()
            == 0,
{
}

/// MR-8. What a change stands for: a line is a change in the list exactly
/// where the user edited this setting to this value, the room had another one
/// that was read, the user may change it there and did not leave it out.
pub proof fn lemma_mr8_what_a_change_stands_for(facts: PlanFacts, line: Line)
    ensures
        spec_listed(facts, line) <==> spec_asked_for(facts, line),
{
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
