// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing the settings of several rooms and spaces together: what one line
//! of the page says of them, the list of changes that the user agrees to, and
//! what may still be sent just before each request.
//!
//! Component 175 of [verification.md](../../../docs/verification.md),
//! properties MR-1 to MR-12 (D1020;
//! [plans/several-rooms-at-once.md](../../../docs/plans/several-rooms-at-once.md)).
//! The shell
//!
//! - reads each room into a [`RoomFacts`], and asks [`state_of`] what a line
//!   of the page says: whether the rooms agree, and which has what;
//! - gives [`plan`] these facts and the edits, and draws the list of changes
//!   from the [`Plan`]. When the user presses the button, that very plan gives
//!   its [`Change`]s, and nothing else does;
//! - reads the room again just before a request and asks [`Change::check`],
//!   which gives a [`Clear`] only where the room still has what was shown;
//! - asks [`moderation`](crate::moderation) for its permit, as for one room,
//!   and puts the two together with [`edit_write`] or [`levels_write`]. The
//!   call that sends such a request takes the [`EditWrite`] or the
//!   [`LevelsWrite`] by value, so it needs both. A setting of kyubi's own is
//!   written for the [`Clear`] alone.
//!
//! Rooms are the shell's interned keys, never Matrix identifiers, and texts
//! are numbers that the shell gives them.
use crate::membership::JoinRule;
use crate::moderation::{Edit, EditPermit, History, LevelsPermit};
#[cfg(verus_only)]
use crate::moderation::{EditModel, LevelEdit, LevelsChange};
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
    /// Its settings. One that is not named here counts as not read.
    pub fields: Vec<Field>,
}

/// A [`RoomFacts`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct RoomModel {
    /// The room.
    pub room: u64,
    /// Its settings.
    pub fields: Seq<Field>,
}

impl View for RoomFacts {
    type V = RoomModel;

    open spec fn view(&self) -> RoomModel {
        RoomModel { room: self.room, fields: self.fields@ }
    }
}

/// What the user wants a setting to be.
pub struct Edited {
    /// The new value.
    pub new: Value,
    /// The rooms in which the user may set it to that. A room that is not
    /// named here cannot be changed.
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
    /// The setting.
    pub setting: Setting,
    /// What the user made of it; `None` where they left the rooms as they are.
    pub edited: Option<Edited>,
}

/// A [`Row`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct RowModel {
    /// The setting.
    pub setting: Setting,
    /// What the user made of it.
    pub edited: Option<EditedModel>,
}

impl View for Row {
    type V = RowModel;

    open spec fn view(&self) -> RowModel {
        RowModel {
            setting: self.setting,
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

/// MR-1. What is known of a setting in a room: what the first field that names
/// it says, where a value that is not [`spec_known`] was not read, and neither
/// was a setting that no field names.
pub closed spec fn spec_held(fields: Seq<Field>, setting: Setting) -> Held
    decreases fields.len(),
{
    if fields.len() == 0 {
        Held::Unread
    } else if fields[0].setting != setting {
        spec_held(fields.drop_first(), setting)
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
        0 <= before < at ==> (#[trigger] rows[before]).setting != rows[at].setting
}

/// MR-3. The rooms of which a setting is known to be this, each once, in their
/// order.
pub closed spec fn spec_rooms_with(rooms: Seq<RoomModel>, setting: Setting, held: Held) -> Seq<u64>
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_rooms_with(rooms.drop_last(), setting, held);
        if spec_first_room(rooms, rooms.len() - 1) && spec_held(rooms.last().fields, setting)
            == held {
            before.push(rooms.last().room)
        } else {
            before
        }
    }
}

/// MR-3. The values the rooms have a setting at, each once, in the order of
/// the first room that has it.
pub closed spec fn spec_values(rooms: Seq<RoomModel>, setting: Setting) -> Seq<Value>
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_values(rooms.drop_last(), setting);
        match spec_held(rooms.last().fields, setting) {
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
pub closed spec fn spec_state(rooms: Seq<RoomModel>, setting: Setting) -> StateModel {
    let values = spec_values(rooms, setting);
    let unread = spec_rooms_with(rooms, setting, Held::Unread);
    StateModel {
        agreement: spec_agreement(values, unread),
        groups: values.map_values(
            |value: Value|
                GroupModel { value, rooms: spec_rooms_with(rooms, setting, Held::Is(value)) },
        ),
        unread,
        without: spec_rooms_with(rooms, setting, Held::Without),
    }
}

/// MR-2, in the terms of the rooms: some room has the setting at this value,
/// and every other one has it at the same or has no such setting.
pub open spec fn spec_all_have(rooms: Seq<RoomModel>, setting: Setting, value: Value) -> bool {
    &&& exists|i: int| #[trigger]
        spec_first_room(rooms, i) && spec_held(rooms[i].fields, setting) == Held::Is(value)
    &&& forall|i: int| #[trigger]
        spec_first_room(rooms, i) ==> {
            ||| spec_held(rooms[i].fields, setting) == Held::Is(value)
            ||| spec_held(rooms[i].fields, setting) is Without
        }
}

/// MR-2, in the terms of the rooms: two of them were read and differ.
pub open spec fn spec_two_differ(rooms: Seq<RoomModel>, setting: Setting) -> bool {
    exists|i: int, j: int|
        #![trigger spec_first_room(rooms, i), spec_first_room(rooms, j)]
        spec_first_room(rooms, i) && spec_first_room(rooms, j) && spec_held(
            rooms[i].fields,
            setting,
        ) is Is && spec_held(rooms[j].fields, setting) is Is && spec_held(rooms[i].fields, setting)
            != spec_held(rooms[j].fields, setting)
}

/// MR-3, in the terms of the rooms: a list holds exactly the rooms of which
/// the setting is known to be this, in their order, and so each once.
pub open spec fn spec_lists_rooms(
    list: Seq<u64>,
    rooms: Seq<RoomModel>,
    setting: Setting,
    held: Held,
) -> bool {
    &&& forall|i: int| #[trigger]
        spec_first_room(rooms, i) ==> (list.contains(rooms[i].room) <==> spec_held(
            rooms[i].fields,
            setting,
        ) == held)
    &&& forall|k: int| 0 <= k < list.len() ==> spec_names_room(rooms, #[trigger] list[k])
    &&& forall|k: int, l: int, i: int, j: int|
        #![trigger list[k], list[l], spec_first_room(rooms, i), spec_first_room(rooms, j)]
        0 <= k < l < list.len() && spec_first_room(rooms, i) && spec_first_room(rooms, j)
            && rooms[i].room == list[k] && rooms[j].room == list[l] ==> i < j
}

/// MR-5 and MR-6. What becomes of an edited setting in a room: the first of
/// these reasons that holds, and a change where none does.
pub closed spec fn spec_fate(room: RoomModel, setting: Setting, edited: EditedModel) -> Fate {
    match spec_held(room.fields, setting) {
        Held::Without => Fate::Without,
        Held::Unread => Fate::Cannot(Why::Unread),
        Held::Is(old) => if old == edited.new {
            Fate::Same
        } else if !spec_settable(setting, edited.new) {
            Fate::Cannot(Why::Unsettable)
        } else if !edited.allowed.contains(room.room) {
            Fate::Cannot(Why::Forbidden)
        } else if edited.left_out.contains(room.room) {
            Fate::LeftOut
        } else {
            Fate::Change
        },
    }
}

/// MR-5. One room and one edited setting in the list of changes.
pub closed spec fn spec_pair(room: RoomModel, setting: Setting, edited: EditedModel) -> Pair {
    Pair {
        room: room.room,
        setting,
        old: match spec_held(room.fields, setting) {
            Held::Is(old) => Some(old),
            _ => None,
        },
        new: edited.new,
        fate: spec_fate(room, setting, edited),
    }
}

/// MR-4. What the list says of one edited setting: each room once, in their
/// order.
pub closed spec fn spec_row_pairs(
    rooms: Seq<RoomModel>,
    setting: Setting,
    edited: EditedModel,
) -> Seq<Pair>
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_row_pairs(rooms.drop_last(), setting, edited);
        if spec_first_room(rooms, rooms.len() - 1) {
            before.push(spec_pair(rooms.last(), setting, edited))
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
                before + spec_row_pairs(rooms, rows.last().setting, edited)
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
    &&& pair.setting == facts.rows[j].setting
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
pub open spec fn spec_judged(held: Held, edited: EditedModel, pair: Pair) -> bool {
    let differs = held is Is && held->Is_0 != edited.new;
    let settable = spec_settable(pair.setting, edited.new);
    let allowed = edited.allowed.contains(pair.room);
    let left_out = edited.left_out.contains(pair.room);
    &&& pair.new == edited.new
    &&& pair.old is Some <==> held is Is
    &&& held is Is ==> pair.old == Some(held->Is_0)
    &&& pair.fate is Without <==> held is Without
    &&& pair.fate == Fate::Cannot(Why::Unread) <==> held is Unread
    &&& pair.fate is Same <==> held == Held::Is(edited.new)
    &&& pair.fate == Fate::Cannot(Why::Unsettable) <==> differs && !settable
    &&& pair.fate == Fate::Cannot(Why::Forbidden) <==> differs && settable && !allowed
    &&& pair.fate is LeftOut <==> differs && settable && allowed && left_out
    &&& pair.fate is Change <==> differs && settable && allowed && !left_out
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
                Line { room: last.room, setting: last.setting, old, new: last.new },
            ),
            _ => before,
        }
    }
}

/// MR-7. How many rooms the changes are in, each counted once.
pub closed spec fn spec_changed_rooms(pairs: Seq<Pair>) -> nat {
    spec_changes(pairs).map_values(|line: Line| line.room).to_set().len()
}

/// MR-7, by a list: it names each room that has a change once, and no other.
pub open spec fn spec_names_changed(list: Seq<u64>, pairs: Seq<Pair>) -> bool {
    &&& list.no_duplicates()
    &&& forall|room: u64| #[trigger]
        list.contains(room) <==> exists|k: int|
            0 <= k < pairs.len() && (#[trigger] pairs[k]).room == room && pairs[k].fate is Change
}

/// MR-8. Whether the list of changes made from these facts holds this line as
/// a change.
pub closed spec fn spec_listed(facts: PlanFacts, line: Line) -> bool {
    spec_changes(spec_pairs(facts.rooms, facts.rows)).contains(line)
}

/// MR-8, in the terms of the page: the user edited this setting to this value,
/// the room had another one, which was read, the user may change it there and
/// did not leave the room out.
pub open spec fn spec_asked_for(facts: PlanFacts, line: Line) -> bool {
    exists|i: int, j: int|
        #![trigger spec_first_room(facts.rooms, i), spec_first_row(facts.rows, j)]
        spec_first_room(facts.rooms, i) && spec_first_row(facts.rows, j) && {
            &&& facts.rooms[i].room == line.room
            &&& facts.rows[j].setting == line.setting
            &&& spec_held(facts.rooms[i].fields, line.setting) == Held::Is(line.old)
            &&& line.old != line.new
            &&& spec_settable(line.setting, line.new)
            &&& facts.rows[j].edited is Some
            &&& facts.rows[j].edited->0.new == line.new
            &&& facts.rows[j].edited->0.allowed.contains(line.room)
            &&& !facts.rows[j].edited->0.left_out.contains(line.room)
        }
}

/// MR-9. What is known of a line's setting, by a room that was just read.
/// Another room than the line's says nothing of it.
pub closed spec fn spec_now(line: Line, now: RoomModel) -> Held {
    if now.room == line.room {
        spec_held(now.fields, line.setting)
    } else {
        Held::Unread
    }
}

/// MR-9. What a line leads to just before its request.
pub closed spec fn spec_check(line: Line, now: RoomModel) -> CheckModel {
    match spec_now(line, now) {
        Held::Is(value) => if value == line.old {
            CheckModel::Go(line)
        } else if value == line.new {
            CheckModel::Stop(Stop::Already)
        } else {
            CheckModel::Stop(Stop::Another)
        },
        Held::Without => CheckModel::Stop(Stop::Another),
        Held::Unread => CheckModel::Stop(Stop::Unread),
    }
}

/// MR-9. What holds of every [`Clear`]: its line was a change in the list made
/// from these facts, and the room, read again, still had the value shown.
pub closed spec fn spec_cleared(facts: PlanFacts, now: RoomModel, line: Line) -> bool {
    spec_listed(facts, line) && spec_check(line, now) == CheckModel::Go(line)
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

/// MR-10. Whether a permit is for what a line says, in its room.
pub closed spec fn spec_edit_fits(line: Line, permit: EditModel) -> bool {
    permit.room == line.room && spec_edit(line.setting, line.new) == Some(permit.edit)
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

/// MR-11. Whether a permit for an edit of power levels is for what the lines
/// say: `default` for the default level and `levels` for the others, each at
/// its place, all of the permit's room and none twice.
pub closed spec fn spec_levels_fit(
    default: Option<Line>,
    levels: Seq<Line>,
    permit: LevelsChange,
) -> bool {
    &&& match default {
        Some(line) => {
            &&& line.room == permit.room
            &&& line.setting is DefaultLevel
            &&& line.new is Level
            &&& permit.default.new == Some(line.new->Level_0)
        },
        None => permit.default.old == permit.default.new,
    }
    &&& levels.len() == permit.edits.len()
    &&& forall|k: int|
        0 <= k < levels.len() ==> {
            &&& (#[trigger] levels[k]).room == permit.room
            &&& levels[k].setting is Level
            &&& levels[k].new is Level
            &&& permit.edits[k].new == Some(levels[k].new->Level_0)
        }
    &&& forall|k: int, l: int|
        #![trigger levels[k], levels[l]]
        0 <= k < l < levels.len() ==> levels[k].setting != levels[l].setting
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
    /// The setting.
    pub setting: Setting,
    /// What the room has it at; `None` where that is not read, or the room has
    /// no such setting.
    pub old: Option<Value>,
    /// What the user wants it to be.
    pub new: Value,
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
}

/// The lines of some changes, as the specification reads them.
pub open spec fn spec_lines(changes: Seq<Change>) -> Seq<Line> {
    changes.map_values(|change: Change| change@)
}

/// The lines of some cleared changes, as the specification reads them.
pub open spec fn spec_clear_lines(clears: Seq<Clear>) -> Seq<Line> {
    clears.map_values(|clear: Clear| clear@)
}

/// The line of a cleared change, where there is one.
pub open spec fn spec_clear_line(clear: Option<Clear>) -> Option<Line> {
    match clear {
        Some(clear) => Some(clear@),
        None => None,
    }
}

/// A change that stood in a list of changes. Its fields are private and it
/// cannot be copied: the only way to one is [`Plan::agreed`]. It is no
/// permission yet; [`Change::check`] says whether it may still be made.
pub struct Change {
    /// What is changed.
    line: Line,
    /// What the list was made from. It is ghost state, erased from the built
    /// code; the underscore tells rustc the field is unread there on purpose.
    _facts: Ghost<PlanFacts>,
}

impl View for Change {
    type V = Line;

    closed spec fn view(&self) -> Line {
        self.line
    }
}

impl Change {
    /// What the list this change stood in was made from.
    pub closed spec fn listed_from(self) -> PlanFacts {
        self._facts@
    }

    /// MR-8. The list made from these facts has this change.
    #[verifier::type_invariant]
    spec fn stood_in_a_list(self) -> bool {
        spec_listed(self._facts@, self@)
    }

    /// What is changed.
    ///
    /// MR-8: the change satisfies its invariant.
    pub fn line(&self) -> (line: Line)
        ensures
            line == self@,
            spec_listed(self.listed_from(), self@),
    {
        // A stub until the verus-prover writes the body.
        let _ = &self.line;
        Line { room: 0, setting: Setting::Topic, old: Value::Other(0), new: Value::Other(0) }
    }

    /// Decides, just before the request, whether this change may still be
    /// made. `now` is its room as it was just read. Whether the user still has
    /// the power there, and is in the room, is
    /// [`moderation`](crate::moderation)'s to say.
    ///
    /// - MR-9: it goes on exactly where the setting still has the value the
    ///   list showed. Otherwise nothing is sent: it has the new value already,
    ///   or another one, or none that could be read. Facts of another room say
    ///   nothing of this one.
    /// - MR-12: the function has no precondition and never panics.
    pub fn check(&self, now: &RoomFacts) -> (check: Check)
        ensures
            check@ == spec_check(self@, now@),
            // MR-9.
            check is Go <==> now.room == self@.room && spec_held(now@.fields, self@.setting)
                == Held::Is(self@.old),
            check == Check::Stop(Stop::Already) <==> now.room == self@.room && spec_held(
                now@.fields,
                self@.setting,
            ) == Held::Is(self@.new),
            check == Check::Stop(Stop::Another) <==> now.room == self@.room && match spec_held(
                now@.fields,
                self@.setting,
            ) {
                Held::Without => true,
                Held::Unread => false,
                Held::Is(value) => value != self@.old && value != self@.new,
            },
            check == Check::Stop(Stop::Unread) <==> now.room != self@.room || spec_held(
                now@.fields,
                self@.setting,
            ) is Unread,
            check matches Check::Go(clear) ==> {
                &&& clear@ == self@
                &&& clear.listed_from() == self.listed_from()
                &&& clear.read_again() == now@
            },
    {
        // A stub until the verus-prover writes the body: nothing goes on.
        let _ = (&self.line, now);
        Check::Stop(Stop::Unread)
    }
}

/// Why a change is not made after all.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// The room has the new value by now.
    Already,
    /// The room has neither the value that was shown nor the new one.
    Another,
    /// What the room has now could not be read.
    Unread,
}

/// What a change leads to just before its request. It is not `Copy` and not
/// `Clone`, since it may carry a [`Clear`].
pub enum Check {
    /// The room still has the value that was shown.
    Go(Clear),
    /// Nothing is sent, and the line says why.
    Stop(Stop),
}

/// What a change leads to, as the specification reads it: a [`Check`] with the
/// line in the place of its [`Clear`].
pub ghost enum CheckModel {
    /// [`Check::Go`].
    Go(Line),
    /// [`Check::Stop`].
    Stop(Stop),
}

impl View for Check {
    type V = CheckModel;

    closed spec fn view(&self) -> CheckModel {
        match self {
            Check::Go(clear) => CheckModel::Go(clear@),
            Check::Stop(stop) => CheckModel::Stop(*stop),
        }
    }
}

/// A change whose room still had the value that was shown when it was read
/// just now. Its fields are private and it cannot be copied: the only way to
/// one is [`Change::check`], and what makes the change takes it by value. For
/// Matrix state it is half of what a request needs.
pub struct Clear {
    /// What is changed.
    line: Line,
    /// What the list was made from, as in [`Change`].
    _facts: Ghost<PlanFacts>,
    /// The room as it was read just now, as in [`Change`].
    _now: Ghost<RoomModel>,
}

impl View for Clear {
    type V = Line;

    closed spec fn view(&self) -> Line {
        self.line
    }
}

impl Clear {
    /// What the list this change stood in was made from.
    pub closed spec fn listed_from(self) -> PlanFacts {
        self._facts@
    }

    /// The room as it was read just before.
    pub closed spec fn read_again(self) -> RoomModel {
        self._now@
    }

    /// MR-9. The change stood in the list and its room still has the value
    /// that was shown.
    #[verifier::type_invariant]
    spec fn still_as_shown(self) -> bool {
        spec_cleared(self._facts@, self._now@, self@)
    }

    /// What is changed. For a setting of kyubi's own the call that writes it
    /// takes the [`Clear`] and writes this and nothing else.
    ///
    /// MR-9: the change satisfies its invariant.
    pub fn line(&self) -> (line: Line)
        ensures
            line == self@,
            spec_cleared(self.listed_from(), self.read_again(), self@),
    {
        // A stub until the verus-prover writes the body.
        let _ = &self.line;
        Line { room: 0, setting: Setting::Topic, old: Value::Other(0), new: Value::Other(0) }
    }
}

/// The list of changes, for the user to read. Its fields are private: the only
/// way to one is [`plan`], and the changes it gives once the user agreed are
/// those it showed.
pub struct Plan {
    /// Every room and edited setting.
    pairs: Vec<Pair>,
    /// The changes among them.
    changes: Vec<Change>,
    /// How many rooms they are in.
    rooms: usize,
    /// What the list was made from, as in [`Change`].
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
    /// changes and the number of rooms are those of the list.
    #[verifier::type_invariant]
    spec fn is_of_its_facts(self) -> bool {
        &&& self.pairs@ == spec_pairs(self._facts@.rooms, self._facts@.rows)
        &&& spec_lines(self.changes@) == spec_changes(self.pairs@)
        &&& forall|k: int|
            0 <= k < self.changes@.len() ==> (#[trigger] self.changes@[k]).listed_from()
                == self._facts@
        &&& self.rooms == spec_changed_rooms(self.pairs@)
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

    /// How many rooms these changes are in, for the button.
    ///
    /// MR-7: each room is counted once, however many of its settings change,
    /// and one without a change is not counted.
    pub fn rooms(&self) -> (count: usize)
        ensures
            count == spec_changed_rooms(self@),
            exists|list: Seq<u64>| #[trigger]
                spec_names_changed(list, self@) && list.len() == count,
    {
        // A stub until the verus-prover writes the body: a wrong number.
        let _ = self.rooms;
        usize::MAX
    }

    /// The changes, once the user pressed the button under this very list. It
    /// takes the list, so one is agreed to once.
    ///
    /// MR-8: exactly the pairs that were shown as a change, in their order.
    pub fn agreed(self) -> (changes: Vec<Change>)
        ensures
            spec_lines(changes@) == spec_changes(self@),
            forall|k: int|
                0 <= k < changes@.len() ==> (#[trigger] changes@[k]).listed_from()
                    == self.made_from(),
            // MR-8, by the pairs.
            forall|line: Line| #[trigger]
                spec_lines(changes@).contains(line) <==> self@.contains(
                    Pair {
                        room: line.room,
                        setting: line.setting,
                        old: Some(line.old),
                        new: line.new,
                        fate: Fate::Change,
                    },
                ),
    {
        // A stub until the verus-prover writes the body: nothing is agreed.
        let _ = &self.changes;
        Vec::new()
    }
}

/// The permission for one request that sets one of a room's settings to what
/// the user agreed to. Its fields are private and it cannot be copied: the
/// only way to one is [`edit_write`], which takes a change that is still as it
/// was shown and moderation's permit for it.
pub struct EditWrite {
    /// The change.
    clear: Clear,
    /// Moderation's permission.
    permit: EditPermit,
}

impl View for EditWrite {
    type V = Line;

    closed spec fn view(&self) -> Line {
        self.clear@
    }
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

    /// What is changed: for a topic it says which text.
    ///
    /// MR-10: the change and the permit satisfy their invariants.
    pub fn line(&self) -> (line: Line)
        ensures
            line == self@,
            spec_edit_fits(line, self.permission()@),
            spec_cleared(self.cleared().listed_from(), self.cleared().read_again(), line),
    {
        // A stub until the verus-prover writes the body.
        let _ = &self.clear;
        Line { room: 0, setting: Setting::Topic, old: Value::Other(0), new: Value::Other(0) }
    }

    /// Moderation's permit, for the call that sends the request.
    ///
    /// MR-10: the permit is for what the change says.
    pub fn permit(self) -> (permit: EditPermit)
        ensures
            permit == self.permission(),
            spec_edit_fits(self@, permit@),
    {
        // There is no other permit to give; the proof is the verus-prover's.
        self.permit
    }
}

/// The permission for one request that changes power levels of a room, as
/// [`EditWrite`] is for a setting. The only way to one is [`levels_write`].
pub struct LevelsWrite {
    /// The change of the default level, if it is among them.
    default: Option<Clear>,
    /// The changes of the other levels.
    levels: Vec<Clear>,
    /// Moderation's permission.
    permit: LevelsPermit,
}

impl LevelsWrite {
    /// The change of the default level.
    pub closed spec fn cleared_default(self) -> Option<Clear> {
        self.default
    }

    /// The changes of the other levels.
    pub closed spec fn cleared_levels(self) -> Seq<Clear> {
        self.levels@
    }

    /// The permit this was made with.
    pub closed spec fn permission(self) -> LevelsPermit {
        self.permit
    }

    /// MR-11. The permit is for what the changes say, in their room.
    #[verifier::type_invariant]
    spec fn is_one_edit(self) -> bool {
        spec_levels_fit(spec_clear_line(self.default), spec_clear_lines(self.levels@), self.permit@)
    }

    /// The change of the default level, if it is among them.
    ///
    /// MR-11: the changes and the permit satisfy their invariants.
    pub fn default(&self) -> (line: Option<Line>)
        ensures
            line == spec_clear_line(self.cleared_default()),
            spec_levels_fit(line, spec_clear_lines(self.cleared_levels()), self.permission()@),
    {
        // A stub until the verus-prover writes the body.
        let _ = &self.default;
        None
    }

    /// The changes of the other levels, in the order of the permit's edits.
    ///
    /// MR-11: the changes and the permit satisfy their invariants.
    pub fn levels(&self) -> (lines: Vec<Line>)
        ensures
            lines@ == spec_clear_lines(self.cleared_levels()),
            spec_levels_fit(spec_clear_line(self.cleared_default()), lines@, self.permission()@),
    {
        // A stub until the verus-prover writes the body.
        let _ = &self.levels;
        Vec::new()
    }

    /// Moderation's permit, for the call that sends the request.
    ///
    /// MR-11: the permit is for what the changes say.
    pub fn permit(self) -> (permit: LevelsPermit)
        ensures
            permit == self.permission(),
            spec_levels_fit(
                spec_clear_line(self.cleared_default()),
                spec_clear_lines(self.cleared_levels()),
                permit@,
            ),
    {
        // There is no other permit to give; the proof is the verus-prover's.
        self.permit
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
/// - MR-12: the function has no precondition and never panics.
pub fn held_in(room: &RoomFacts, setting: Setting) -> (held: Held)
    ensures
        held == spec_held(room@.fields, setting),
        // MR-1, by the field.
        (forall|at: int| !#[trigger] spec_first_field(room@.fields, setting, at))
            ==> held is Unread,
        forall|at: int| #[trigger]
            spec_first_field(room@.fields, setting, at) ==> match room@.fields[at].held {
                Held::Is(value) => held == if spec_known(setting, value) {
                    Held::Is(value)
                } else {
                    Held::Unread
                },
                other => held == other,
            },
{
    // A stub until the verus-prover writes the body: a room without settings.
    let _ = (room, setting);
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
pub fn state_of(rooms: &[RoomFacts], setting: Setting) -> (state: SettingState)
    ensures
        state@ == spec_state(spec_rooms(rooms@), setting),
        // MR-2, by the rooms.
        forall|value: Value| #[trigger]
            spec_all_have(spec_rooms(rooms@), setting, value) <==> state.agreement
                == Agreement::Same(value),
        state.agreement is Different <==> spec_two_differ(spec_rooms(rooms@), setting),
        state.agreement is Nowhere <==> forall|i: int| #[trigger]
            spec_first_room(spec_rooms(rooms@), i) ==> spec_held(
                spec_rooms(rooms@)[i].fields,
                setting,
            ) is Without,
        // MR-3, by the rooms.
        spec_lists_rooms(state@.unread, spec_rooms(rooms@), setting, Held::Unread),
        spec_lists_rooms(state@.without, spec_rooms(rooms@), setting, Held::Without),
        forall|g: int|
            0 <= g < state@.groups.len() ==> (#[trigger] state@.groups[g]).rooms.len() > 0
                && spec_lists_rooms(
                state@.groups[g].rooms,
                spec_rooms(rooms@),
                setting,
                Held::Is(state@.groups[g].value),
            ),
        forall|i: int| #[trigger]
            spec_first_room(spec_rooms(rooms@), i) && spec_held(
                spec_rooms(rooms@)[i].fields,
                setting,
            ) is Is ==> exists|g: int|
                0 <= g < state@.groups.len() && Held::Is((#[trigger] state@.groups[g]).value)
                    == spec_held(spec_rooms(rooms@)[i].fields, setting),
        forall|g: int, h: int|
            #![trigger state@.groups[g], state@.groups[h]]
            0 <= g < h < state@.groups.len() ==> state@.groups[g].value != state@.groups[h].value,
{
    // A stub until the verus-prover writes the body: nothing is known.
    let _ = (rooms, setting);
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
///   because no room can be given the value, or because the user may not; the
///   user left it out; and otherwise it is a change.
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
                spec_held(plan.made_from().rooms[i].fields, plan@[k].setting),
                plan.made_from().rows[j].edited->0,
                plan@[k],
            ),
{
    // A stub until the verus-prover writes the body: an empty list.
    let _ = (rooms, rows);
    Plan {
        pairs: Vec::new(),
        changes: Vec::new(),
        rooms: 0,
        _facts: Ghost(PlanFacts { rooms: spec_rooms(rooms@), rows: spec_rows(rows@) }),
    }
}

/// Puts together a change that is still as it was shown and moderation's
/// permit for it.
///
/// - MR-10: there is an answer exactly where the permit is for this room and
///   for the edit that sets this setting to the value agreed to. For a power
///   level and for a setting of kyubi's own there is none.
/// - MR-12: the function has no precondition and never panics.
pub fn edit_write(clear: Clear, permit: EditPermit) -> (write: Option<EditWrite>)
    ensures
        write is Some <==> spec_edit_fits(clear@, permit@),
        // MR-10, edit by edit.
        write is Some <==> permit@.room == clear@.room && spec_says(
            permit@.edit,
            clear@.setting,
            clear@.new,
        ),
        write matches Some(write) ==> {
            &&& write@ == clear@
            &&& write.cleared() == clear
            &&& write.permission() == permit
        },
{
    // A stub until the verus-prover writes the body: nothing may be sent.
    let _ = (clear, permit);
    None
}

/// Puts together the changes of a room's power levels that are still as they
/// were shown and moderation's permit for all of them: `default` for the
/// default level, and `levels` for the others in the order they were given to
/// `levels_step`.
///
/// - MR-11: there is an answer exactly where the permit is for this room, sets
///   the default level and each other to what was agreed to, at its place, and
///   changes nothing that no change is given for; and where no permission has
///   two changes.
/// - MR-12: the function has no precondition and never panics.
#[expect(let_underscore_drop, reason = "a stub, until the body is written")]
pub fn levels_write(default: Option<Clear>, levels: Vec<Clear>, permit: LevelsPermit) -> (write:
    Option<LevelsWrite>)
    ensures
        write is Some <==> spec_levels_fit(
            spec_clear_line(default),
            spec_clear_lines(levels@),
            permit@,
        ),
        write matches Some(write) ==> {
            &&& write.cleared_default() == default
            &&& write.cleared_levels() == levels@
            &&& write.permission() == permit
        },
{
    // A stub until the verus-prover writes the body: nothing may be sent.
    let _ = (default, levels, permit);
    None
}

/// A room with one setting that was read, for the examples below.
pub open spec fn spec_with(room: u64, setting: Setting, held: Held) -> RoomModel {
    RoomModel { room, fields: seq![Field { setting, held }] }
}

/// MR-1, by example. A setting that is not named was not read, and neither was
/// a rule kyubi does not know or a value of another kind. The first field
/// counts. A room without the setting is not one that could not be read.
pub proof fn lemma_mr1_in_values()
    ensures
        spec_held(Seq::empty(), Setting::Topic) is Unread,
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
            &&& spec_held(fields, Setting::Join) is Unread
            &&& spec_held(fields, Setting::Level(3)) == Held::Is(Value::Level(50))
            &&& spec_held(fields, Setting::Level(4)) is Unread
            &&& spec_held(fields, Setting::Listed) is Unread
            &&& spec_held(fields, Setting::Encryption) is Without
            &&& spec_held(fields, Setting::Own(3)) is Unread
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
            let agreement = |rooms: Seq<RoomModel>| spec_state(rooms, Setting::Listed).agreement;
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
pub proof fn lemma_mr3_every_room_is_counted_once(rooms: Seq<RoomModel>, setting: Setting)
    ensures
        ({
            let state = spec_state(rooms, setting);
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
            0 <= j < rows.len() && (#[trigger] rows[j]).setting == setting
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
    setting: Setting,
    edited: EditedModel,
    out: u64,
)
    ensures
        ({
            let before = spec_fate(room, setting, edited);
            let after = spec_fate(
                room,
                setting,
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

/// MR-5. A room that nobody said the user may change is never changed, and
/// one that could not be read is neither changed nor said to be the same,
/// whatever else is known.
pub proof fn lemma_mr5_what_is_not_known_is_not_changed(
    room: RoomModel,
    setting: Setting,
    edited: EditedModel,
)
    ensures
        edited.allowed.len() == 0 ==> !(spec_fate(room, setting, edited) is Change) && !(spec_fate(
            room,
            setting,
            edited,
        ) is LeftOut),
        spec_held(room.fields, setting) is Unread ==> spec_fate(room, setting, edited)
            == Fate::Cannot(Why::Unread),
        room.fields.len() == 0 ==> spec_fate(room, setting, edited) == Fate::Cannot(Why::Unread),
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
                    setting,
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
        }),
{
}

/// The rooms of the design's picture of the page, in its order. The numbers
/// are 1 to 6; 7 is the permission to invite people, which takes the level 0
/// for everyone and 50 for moderators.
pub open spec fn spec_page_rooms() -> Seq<RoomModel> {
    let room = |room: u64, join: JoinRule, invite: i64|
        RoomModel {
            room,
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
        RowModel { setting: Setting::Topic, edited: None },
        RowModel { setting: Setting::Join, edited: edited(Value::Join(JoinRule::Invite)) },
        RowModel { setting: Setting::History, edited: None },
        RowModel { setting: Setting::Level(7), edited: edited(Value::Level(50)) },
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
                    setting: Setting::Join,
                    old: Some(Value::Join(old)),
                    new: Value::Join(JoinRule::Invite),
                    fate,
                };
            let invite = |room: u64, old: i64, fate: Fate|
                Pair {
                    room,
                    setting: Setting::Level(7),
                    old: Some(Value::Level(old)),
                    new: Value::Level(50),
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
            &&& spec_changed_rooms(pairs) == 4
        }),
{
}

/// MR-7. There are never more rooms than changes, and none exactly where there
/// is no change.
pub proof fn lemma_mr7_rooms_and_changes(pairs: Seq<Pair>)
    ensures
        spec_changed_rooms(pairs) <= spec_changes(pairs).len(),
        spec_changed_rooms(pairs) == 0 <==> spec_changes(pairs).len() == 0,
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

/// MR-9. What a cleared change stands for, from the page to the last reading:
/// all that MR-8 says, and the room still has the value that was shown.
pub proof fn lemma_mr9_what_a_cleared_change_stands_for(
    facts: PlanFacts,
    now: RoomModel,
    line: Line,
)
    requires
        spec_cleared(facts, now, line),
    ensures
        spec_asked_for(facts, line),
        now.room == line.room,
        spec_held(now.fields, line.setting) == Held::Is(line.old),
        spec_known(line.setting, line.old),
        spec_known(line.setting, line.new),
{
}

/// MR-9, by example: a change of who can join, from anyone to people who are
/// invited. Somebody else's change to another rule stops it, also to one that
/// kyubi does not know; one that made it already leaves nothing to do; and
/// what another room has does not count.
pub proof fn lemma_mr9_in_values()
    ensures
        ({
            let line = Line {
                room: 1,
                setting: Setting::Join,
                old: Value::Join(JoinRule::Public),
                new: Value::Join(JoinRule::Invite),
            };
            let check = |room: u64, held: Held|
                spec_check(line, spec_with(room, Setting::Join, held));
            &&& check(1, Held::Is(Value::Join(JoinRule::Public))) == CheckModel::Go(line)
            &&& check(1, Held::Is(Value::Join(JoinRule::Invite))) == CheckModel::Stop(Stop::Already)
            &&& check(1, Held::Is(Value::Join(JoinRule::Knock))) == CheckModel::Stop(Stop::Another)
            &&& check(1, Held::Is(Value::Join(JoinRule::Other))) == CheckModel::Stop(Stop::Unread)
            &&& check(1, Held::Unread) == CheckModel::Stop(Stop::Unread)
            &&& check(1, Held::Without) == CheckModel::Stop(Stop::Another)
            &&& check(2, Held::Is(Value::Join(JoinRule::Public))) == CheckModel::Stop(Stop::Unread)
            &&& spec_check(
                line,
                spec_with(1, Setting::History, Held::Is(Value::History(History::Shared))),
            ) == CheckModel::Stop(Stop::Unread)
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
        spec_edit(setting, new) is None <==> setting is DefaultLevel || setting is Level
            || setting is Own,
{
}

/// MR-11, by example, in room 1: the permission 7 from 0 to 50 and 8 from 50
/// to 100. The permit has to be for both, each at its place, for this room,
/// and for nothing else.
pub proof fn lemma_mr11_in_values()
    ensures
        ({
            let edit = |old: i64, new: i64| LevelEdit { old: Some(old), new: Some(new) };
            let line = |setting: Setting, old: i64, new: i64|
                Line { room: 1, setting, old: Value::Level(old), new: Value::Level(new) };
            let seven = line(Setting::Level(7), 0, 50);
            let eight = line(Setting::Level(8), 50, 100);
            let default = line(Setting::DefaultLevel, 0, 10);
            let permit = |room: u64, default: LevelEdit|
                LevelsChange { room, default, edits: seq![edit(0, 50), edit(50, 100)] };
            &&& spec_levels_fit(None, seq![seven, eight], permit(1, edit(0, 0)))
            &&& spec_levels_fit(Some(default), seq![seven, eight], permit(1, edit(0, 10)))
            &&& !spec_levels_fit(None, seq![seven, eight], permit(1, edit(0, 10)))
            &&& !spec_levels_fit(Some(default), seq![seven, eight], permit(1, edit(0, 20)))
            &&& !spec_levels_fit(None, seq![seven, eight], permit(2, edit(0, 0)))
            &&& !spec_levels_fit(None, seq![eight, seven], permit(1, edit(0, 0)))
            &&& !spec_levels_fit(None, seq![seven], permit(1, edit(0, 0)))
            &&& !spec_levels_fit(None, seq![seven, eight, eight], permit(1, edit(0, 0)))
            &&& !spec_levels_fit(Some(seven), seq![seven, eight], permit(1, edit(0, 50)))
        }),
{
}

/// MR-11. Nothing a permit changes is without a line that says so: each entry
/// whose value it changes, `users_default` among them, has one of this room
/// with the same number.
pub proof fn lemma_mr11_no_level_changes_without_a_line(
    default: Option<Line>,
    levels: Seq<Line>,
    permit: LevelsChange,
)
    requires
        spec_levels_fit(default, levels, permit),
    ensures
        permit.default.old != permit.default.new ==> default is Some,
        default matches Some(line) ==> line.room == permit.room && Some(line.new)
            == match permit.default.new {
            Some(level) => Some(Value::Level(level)),
            None => None,
        },
        forall|k: int|
            0 <= k < permit.edits.len() ==> k < levels.len() && levels[k].room == permit.room && (
            #[trigger] permit.edits[k]).new is Some && levels[k].new == Value::Level(
                permit.edits[k].new->0,
            ),
{
}

} // verus!
