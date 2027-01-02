// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What moderators did in a room: which events the list has, how far one step
//! reads, and which deletions are one entry (D1267).
//!
//! Component 245 of [verification.md](../../../docs/verification.md),
//! properties WM-1 to WM-9. The list of "Manage room" has what one person did
//! to somebody else or to the room, newest first, and the homeserver is asked
//! for it in steps. For each step the shell
//!
//! - asks for the types of events that [`types_asked`] names, page by page, as
//!   long as [`after_page`] says so;
//! - asks whose message was deleted where [`to_ask`] says so;
//! - keeps the events that [`group_of`] puts under a [`Group`] and that
//!   [`shown`] shows;
//! - and draws the [`entries`] of all that it has kept.
//!
//! People and reasons are numbers that the shell gives to equal texts, never
//! the texts themselves.
use vstd::prelude::*;

verus! {

/// The most pages that one step reads (D1267, proposed).
pub const STEP_PAGES: u32 = 5;

/// How many events a page has at most (D1267, proposed).
pub const PAGE_EVENTS: u32 = 100;

/// The number of entries after which a step ends (D1267, proposed).
pub const STEP_ENTRIES: usize = 30;

/// The most deletions of which one step asks the homeserver whose message it
/// was (D1267, proposed).
pub const STEP_ASKED: usize = 20;

/// What a membership event did to the person it is about, by the membership
/// before it and the one it sets. Where nothing is said of the one before, it is
/// what it would be if they had not been in the room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    /// Joined, by themselves or after an invitation.
    Joined,
    /// Left.
    Left,
    /// Was invited, also if they were already.
    Invited,
    /// Declined an invitation.
    Declined,
    /// Had their invitation taken back.
    Uninvited,
    /// Was removed.
    Removed,
    /// Was banned, whether or not they were in the room.
    Banned,
    /// May come back.
    Unbanned,
    /// Asked to join.
    Knocked,
    /// Took back that they asked.
    Unknocked,
    /// Was let in: invited after they asked.
    LetIn,
    /// Was turned away after they asked.
    TurnedAway,
    /// It can't be told: the event was deleted, or it sets a membership other
    /// than an invitation that was there before. A change of a name or a picture
    /// is this, by the person themselves.
    Unclear,
}

/// What a membership event's `prev_content` says of the membership before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prev {
    /// The event has none.
    Absent,
    /// It is there and its `membership` cannot be read.
    Unreadable,
    /// It names a membership.
    Readable,
}

/// What the homeserver says of the time before a membership event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Before {
    /// What the event's `prev_content` says.
    pub prev: Prev,
    /// The event names one that it replaced (`replaces_state`).
    pub replaces: bool,
    /// The homeserver is known to say so where an event replaced another one.
    pub tells: bool,
}

/// What is known of the membership before an event.
pub ghost enum Past {
    /// It is known.
    Said,
    /// It is known that there was none.
    Nothing,
    /// The homeserver does not say.
    Unsaid,
}

/// Who wrote a message that was deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Author {
    /// It is not known.
    Unknown,
    /// Whoever deleted it.
    Deleter,
    /// Somebody else.
    Other,
}

/// What is known of a deletion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deletion {
    /// Who wrote what was deleted.
    pub author: Author,
    /// Whoever deleted it may delete the messages of others.
    pub may_others: bool,
}

/// What an event of the room did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Happened {
    /// It set somebody's membership.
    Member {
        /// What that did.
        deed: Deed,
        /// Whoever sent it is the person it is about.
        own: bool,
        /// What is said of the time before it.
        before: Before,
    },
    /// It deleted a message.
    Deletion(Deletion),
    /// It changed the room's state for all.
    State,
    /// It is a state event about nobody but its sender, such as their part in a
    /// call.
    Part,
}

/// What the entries of the list are about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// What was done to a person.
    People,
    /// Deleted messages.
    Messages,
    /// What was done to the room.
    Room,
}

/// What the user wants to see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Everything.
    Everything,
    /// One group alone.
    Only(Group),
}

/// Which types of events the homeserver is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Types {
    /// Those that are a [`Happened::Member`].
    pub members: bool,
    /// Those that are a [`Happened::Deletion`].
    pub deletions: bool,
    /// Those that are a [`Happened::State`].
    pub state: bool,
}

/// What comes after a page, and before the first one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Ask for the next page.
    Page,
    /// The step ends.
    End {
        /// Offer "Load more".
        load_more: bool,
    },
}

/// A deletion in the list, by the shell's numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deleted {
    /// Who deleted it.
    pub by: u64,
    /// Who wrote it, or `None` where that is not known.
    pub author: Option<u64>,
    /// The reason that was given, if any.
    pub reason: Option<u64>,
}

/// An event that is in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// A deletion.
    Deletion(Deleted),
    /// Anything else.
    Other,
}

/// An entry of the list: one event, or several deletions in a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The place of its first event, which is the newest.
    pub at: usize,
    /// How many events it has. Of an entry of deletions it is the number that is
    /// shown: "deleted 12 messages".
    pub events: usize,
}

/// An [`Entry`] in the specification.
#[verifier::ext_equal]
pub ghost struct EntryModel {
    /// [`Entry::at`].
    pub at: int,
    /// [`Entry::events`].
    pub events: int,
}

impl View for Entry {
    type V = EntryModel;

    open spec fn view(&self) -> EntryModel {
        EntryModel { at: self.at as int, events: self.events as int }
    }
}

/// What is known after some pages of a step, for the statements over a whole
/// step.
pub ghost struct Seen {
    /// The entries that the step found.
    pub found: int,
    /// The homeserver has more.
    pub more: bool,
    /// The step is to stop.
    pub stopped: bool,
}

/// Entries as the specification reads them.
pub open spec fn spec_models(entries: Seq<Entry>) -> Seq<EntryModel> {
    entries.map_values(|entry: Entry| entry@)
}

/// Places in a list, as the specification counts them.
pub open spec fn spec_places(places: Seq<usize>) -> Seq<int> {
    places.map_values(|at: usize| at as int)
}

/// WM-1. Whether this is something that a person does to another one and that
/// belongs in the list.
pub open spec fn spec_act(deed: Deed) -> bool {
    match deed {
        Deed::Joined
        | Deed::Left
        | Deed::Invited
        | Deed::Declined
        | Deed::Knocked
        | Deed::Unknocked => false,
        Deed::Uninvited
        | Deed::Removed
        | Deed::Banned
        | Deed::Unbanned
        | Deed::LetIn
        | Deed::TurnedAway
        | Deed::Unclear => true,
    }
}

/// WM-1. What is known of the membership before an event. `prev_content` says it
/// if it can be read. Where there is none, there was nothing only if the event
/// names none that it replaced and the homeserver is known to do so.
pub open spec fn spec_past(before: Before) -> Past {
    match before.prev {
        Prev::Readable => Past::Said,
        Prev::Unreadable => Past::Unsaid,
        Prev::Absent => if before.tells && !before.replaces {
            Past::Nothing
        } else {
            Past::Unsaid
        },
    }
}

/// WM-2. Whether a deleted message is taken for somebody else's.
pub open spec fn spec_of_another(deletion: Deletion) -> bool {
    match deletion.author {
        Author::Unknown => deletion.may_others,
        Author::Deleter => false,
        Author::Other => true,
    }
}

/// WM-1 to WM-3. What an event is about, or `None` where the list does not have
/// it.
pub open spec fn spec_group(happened: Happened) -> Option<Group> {
    match happened {
        Happened::Member { deed, own, before } => if !own && (spec_past(before) is Unsaid
            || spec_act(deed)) {
            Some(Group::People)
        } else {
            None
        },
        Happened::Deletion(deletion) => if spec_of_another(deletion) {
            Some(Group::Messages)
        } else {
            None
        },
        Happened::State => Some(Group::Room),
        Happened::Part => None,
    }
}

/// WM-4. Whether an entry is shown under what the user chose.
pub open spec fn spec_shown(choice: Choice, group: Group) -> bool {
    match choice {
        Choice::Everything => true,
        Choice::Only(only) => only == group,
    }
}

/// WM-4. Which types the homeserver is asked for.
pub open spec fn spec_types(choice: Choice) -> Types {
    Types {
        members: spec_shown(choice, Group::People),
        deletions: spec_shown(choice, Group::Messages),
        state: spec_shown(choice, Group::Room),
    }
}

/// WM-4. Whether an event is among those that the homeserver is asked for.
pub open spec fn spec_asked_for(types: Types, happened: Happened) -> bool {
    match happened {
        Happened::Member { .. } => types.members,
        Happened::Deletion(_) => types.deletions,
        Happened::State => types.state,
        Happened::Part => false,
    }
}

/// WM-4. Whether the list shows an event under what the user chose.
pub open spec fn spec_listed(choice: Choice, happened: Happened) -> bool {
    spec_group(happened) matches Some(group) && spec_shown(choice, group)
}

/// WM-5. What comes after so many pages of a step.
pub open spec fn spec_next(pages: int, seen: Seen) -> Next {
    if seen.more && !seen.stopped && pages < STEP_PAGES && seen.found < STEP_ENTRIES {
        Next::Page
    } else {
        Next::End { load_more: seen.more }
    }
}

/// WM-5. How many pages a step reads that has read `pages`, where `seen[n]` is
/// what is known after `n` pages.
pub open spec fn spec_pages_read(seen: Seq<Seen>, pages: int) -> int
    decreases seen.len() - pages,
{
    if 0 <= pages < seen.len() && spec_next(pages, seen[pages]) is Page {
        spec_pages_read(seen, pages + 1)
    } else {
        pages
    }
}

/// WM-6. The deletions whose author is not known, by their places: those whose
/// deleter may delete the messages of others, or those whose deleter may not.
pub open spec fn spec_unknown(deletions: Seq<Deletion>, may_others: bool) -> Seq<int>
    decreases deletions.len(),
{
    if deletions.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_unknown(deletions.drop_last(), may_others);
        if deletions.last().author is Unknown && deletions.last().may_others == may_others {
            before.push(deletions.len() - 1)
        } else {
            before
        }
    }
}

/// WM-6. The deletions of which the homeserver is asked whose message it was,
/// by their places, where `asked` were asked about before in this step: first
/// those by somebody who may delete the messages of others, then the rest, as
/// many as the step has left.
pub open spec fn spec_to_ask(deletions: Seq<Deletion>, asked: int) -> Seq<int> {
    let all = spec_unknown(deletions, true) + spec_unknown(deletions, false);
    let left = if asked < STEP_ASKED {
        STEP_ASKED - asked
    } else {
        0
    };
    if all.len() <= left {
        all
    } else {
        all.take(left)
    }
}

/// WM-7. Whether an event joins the entry of the one right before it.
pub open spec fn spec_joins(before: Row, row: Row) -> bool {
    match (before, row) {
        (Row::Deletion(one), Row::Deletion(other)) => {
            &&& one.by == other.by
            &&& one.author == other.author
            &&& one.reason == other.reason
        },
        _ => false,
    }
}

/// WM-7. The entries of a list: each event joins the last one or begins one.
pub open spec fn spec_entries(rows: Seq<Row>) -> Seq<EntryModel>
    decreases rows.len(),
{
    if rows.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_entries(rows.drop_last());
        let n = rows.len() - 1;
        if n > 0 && spec_joins(rows[n - 1], rows[n]) {
            let last = before.last();
            before.drop_last().push(EntryModel { at: last.at, events: last.events + 1 })
        } else {
            before.push(EntryModel { at: n, events: 1 })
        }
    }
}

/// WM-8. Whether an entry has the event at a place.
pub open spec fn spec_has(entry: EntryModel, place: int) -> bool {
    entry.at <= place < entry.at + entry.events
}

/// WM-8. The sum of the numbers on all entries of deletions.
pub open spec fn spec_numbers(rows: Seq<Row>, entries: Seq<EntryModel>) -> int
    decreases entries.len(),
{
    if entries.len() == 0 {
        0
    } else {
        spec_numbers(rows, entries.drop_last()) + if rows[entries.last().at] is Deletion {
            entries.last().events
        } else {
            0
        }
    }
}

/// WM-8. How many events of the list are deletions.
pub open spec fn spec_deletions(rows: Seq<Row>) -> int
    decreases rows.len(),
{
    if rows.len() == 0 {
        0
    } else {
        spec_deletions(rows.drop_last()) + if rows.last() is Deletion {
            1int
        } else {
            0
        }
    }
}

/// Says under which choice the list has an event, or `None` where it does not
/// have it.
///
/// - WM-1: what somebody did to another person: removed, banned, unbanned, an
///   invitation taken back, let in, turned away, or what can't be told; and any
///   membership that they set where the homeserver does not say what was before.
///   Never what people do about themselves, and an invitation only where nothing
///   is said of the time before it.
/// - WM-2: a deletion of a message that somebody else wrote, or of which it is
///   not known who did and whose deleter may delete those of others.
/// - WM-3: every change of the room's state for all, and none about its sender
///   alone.
/// - WM-9: the function has no precondition and never panics.
pub fn group_of(happened: Happened) -> (group: Option<Group>)
    ensures
        group == spec_group(happened),
        // WM-1 in literal terms.
        happened matches Happened::Member { own, .. } && own ==> group is None,
        happened matches Happened::Member { deed, before, .. } && (before.prev is Readable
            || before.prev is Absent && !before.replaces && before.tells) && (deed is Joined
            || deed is Left || deed is Invited || deed is Declined || deed is Knocked
            || deed is Unknocked) ==> group is None,
        happened matches Happened::Member { own, before, .. } && !own && (before.prev is Unreadable
            || before.prev is Absent && (before.replaces || !before.tells)) ==> group == Some(
            Group::People,
        ),
        happened matches Happened::Member { deed, own, .. } && !own && (deed is Removed
            || deed is Banned || deed is Unbanned || deed is Uninvited || deed is LetIn
            || deed is TurnedAway || deed is Unclear) ==> group == Some(Group::People),
        // WM-2 in literal terms.
        happened matches Happened::Deletion(deletion) ==> {
            &&& deletion.author is Deleter ==> group is None
            &&& deletion.author is Other ==> group == Some(Group::Messages)
            &&& deletion.author is Unknown && deletion.may_others ==> group == Some(Group::Messages)
            &&& deletion.author is Unknown && !deletion.may_others ==> group is None
        },
        // WM-3 in literal terms.
        group == Some(Group::Room) <==> happened is State,
{
    match happened {
        Happened::Member { deed, own, before } => if !own && (unsaid(before) || act(deed)) {
            Some(Group::People)
        } else {
            None
        },
        Happened::Deletion(deletion) => if of_another(deletion) {
            Some(Group::Messages)
        } else {
            None
        },
        Happened::State => Some(Group::Room),
        Happened::Part => None,
    }
}

/// WM-1. Whether this is something that a person does to another one.
fn act(deed: Deed) -> (act: bool)
    ensures
        act == spec_act(deed),
{
    match deed {
        Deed::Joined
        | Deed::Left
        | Deed::Invited
        | Deed::Declined
        | Deed::Knocked
        | Deed::Unknocked => false,
        Deed::Uninvited
        | Deed::Removed
        | Deed::Banned
        | Deed::Unbanned
        | Deed::LetIn
        | Deed::TurnedAway
        | Deed::Unclear => true,
    }
}

/// WM-1. Whether the homeserver does not say what was before.
fn unsaid(before: Before) -> (unsaid: bool)
    ensures
        unsaid == (spec_past(before) is Unsaid),
{
    match before.prev {
        Prev::Readable => false,
        Prev::Unreadable => true,
        Prev::Absent => before.replaces || !before.tells,
    }
}

/// WM-2. Whether a deleted message is taken for somebody else's.
fn of_another(deletion: Deletion) -> (of_another: bool)
    ensures
        of_another == spec_of_another(deletion),
{
    match deletion.author {
        Author::Unknown => deletion.may_others,
        Author::Deleter => false,
        Author::Other => true,
    }
}

/// Says whether an entry is shown under what the user chose.
///
/// - WM-4: everything shows each, and a group those that are about it.
/// - WM-9: the function has no precondition and never panics.
pub fn shown(choice: Choice, group: Group) -> (shown: bool)
    ensures
        shown == spec_shown(choice, group),
        // WM-4 in literal terms.
        choice is Everything ==> shown,
        choice == Choice::Only(Group::People) ==> (shown <==> group is People),
        choice == Choice::Only(Group::Messages) ==> (shown <==> group is Messages),
        choice == Choice::Only(Group::Room) ==> (shown <==> group is Room),
{
    matches!(
        (choice, group),
        (Choice::Everything, _) | (Choice::Only(Group::People), Group::People) | (
            Choice::Only(Group::Messages),
            Group::Messages,
        ) | (Choice::Only(Group::Room), Group::Room)
    )
}

/// Says which types of events the homeserver is asked for under what the user
/// chose.
///
/// - WM-4: all that can be shown, so that nothing is missing, and no other.
/// - WM-9: the function has no precondition and never panics.
pub fn types_asked(choice: Choice) -> (types: Types)
    ensures
        types == spec_types(choice),
        // WM-4: nothing that is shown is missing from what is asked for.
        forall|happened: Happened| #[trigger]
            spec_listed(choice, happened) ==> spec_asked_for(types, happened),
        // WM-4 in literal terms.
        types.members <==> choice is Everything || choice == Choice::Only(Group::People),
        types.deletions <==> choice is Everything || choice == Choice::Only(Group::Messages),
        types.state <==> choice is Everything || choice == Choice::Only(Group::Room),
{
    Types {
        members: shown(choice, Group::People),
        deletions: shown(choice, Group::Messages),
        state: shown(choice, Group::Room),
    }
}

/// Says whether a step goes on. It is asked before the first page and after
/// each one. `pages` have been read in this step, and `found` is how many
/// entries the list has more than before it; `more` is that the homeserver has
/// more by its last answer, which is true before the first page, and `stopped`
/// that the user stopped the step or the request for a page failed.
///
/// - WM-5: another page is asked for exactly where the homeserver has more,
///   nobody stopped the step, fewer than five pages were read and fewer than 30
///   entries found. Where the step ends, "Load more" is offered exactly where
///   the homeserver has more.
/// - WM-9: the function has no precondition and never panics.
pub fn after_page(pages: u32, found: usize, more: bool, stopped: bool) -> (next: Next)
    ensures
        next == spec_next(pages as int, Seen { found: found as int, more, stopped }),
        // WM-5 in literal terms.
        pages >= 5 ==> next is End,
        found >= 30 ==> next is End,
        stopped ==> next is End,
        !more ==> next == (Next::End { load_more: false }),
        next matches Next::End { load_more } ==> load_more == more,
        pages <= 4 && found <= 29 && more && !stopped ==> next is Page,
{
    if more && !stopped && pages < STEP_PAGES && found < STEP_ENTRIES {
        Next::Page
    } else {
        Next::End { load_more: more }
    }
}

/// Says of which deletions the homeserver is asked whose message it was, by
/// their places in `deletions`, which has those of a step that were not asked
/// about yet, newest first. `asked` is how many were asked about before in this
/// step. The places are in the order in which they are asked about.
///
/// - WM-6: every one of which it is not known, those first whose deleter may
///   delete the messages of others, and each kind in the order given; 20 in a
///   step at most.
/// - WM-9: the function has no precondition and never panics.
pub fn to_ask(deletions: &[Deletion], asked: usize) -> (places: Vec<usize>)
    ensures
        spec_places(places@) == spec_to_ask(deletions@, asked as int),
        // WM-6 in literal terms.
        asked <= 20 ==> asked + places@.len() <= 20,
        asked >= 20 ==> places@.len() == 0,
        forall|i: int|
            0 <= i < places@.len() ==> (#[trigger] places@[i]) < deletions@.len()
                && deletions@[places@[i] as int].author is Unknown,
        forall|i: int, j: int|
            0 <= i < j < places@.len() && deletions@[#[trigger] places@[j] as int].may_others
                ==> deletions@[#[trigger] places@[i] as int].may_others,
{
    let mut places: Vec<usize> = Vec::new();
    let mut rest: Vec<usize> = Vec::new();
    let mut at = 0;
    while at < deletions.len()
        invariant
            at <= deletions@.len(),
            spec_places(places@) == spec_unknown(deletions@.take(at as int), true),
            spec_places(rest@) == spec_unknown(deletions@.take(at as int), false),
        decreases deletions@.len() - at,
    {
        proof {
            lemma_one_more_unknown(deletions@, true, at as int);
            lemma_one_more_unknown(deletions@, false, at as int);
        }
        let deletion = deletions[at];
        if matches!(deletion.author, Author::Unknown) {
            if deletion.may_others {
                places.push(at);
            } else {
                rest.push(at);
            }
        }
        at += 1;
    }
    places.append(&mut rest);
    places.truncate(STEP_ASKED.saturating_sub(asked));
    proof {
        assert(deletions@.take(at as int) =~= deletions@);
        assert(spec_places(places@) =~= spec_to_ask(deletions@, asked as int));
        lemma_wm6_what_is_asked(deletions@, asked as int);
        assert(forall|i: int|
            0 <= i < places@.len() ==> #[trigger] places@[i] == spec_places(places@)[i]);
    }
    places
}

/// Says which events of the list are one entry. `rows` are all events that the
/// list has under what the user chose, newest first.
///
/// - WM-7: a deletion is in one entry with the event right before it exactly
///   where that is a deletion too, by the same person, with the same author or
///   both with none that is known, and for the same reason or both for none. No
///   other event is in an entry with another one.
/// - WM-8: each event is in one entry, and the entries are in the order of the
///   events, so the number on an entry is that of its deletions.
/// - WM-9: the function has no precondition and never panics.
pub fn entries(rows: &[Row]) -> (entries: Vec<Entry>)
    ensures
        spec_models(entries@) == spec_entries(rows@),
        // WM-7 in literal terms.
        forall|i: int|
            0 <= i < entries@.len() && (#[trigger] entries@[i]).events > 1
                ==> rows@[entries@[i].at as int] is Deletion,
        // WM-8 in literal terms: the entries begin with the first event, each
        // begins where the one before it ends, and the last ends with the last
        // event.
        entries@.len() == 0 <==> rows@.len() == 0,
        entries@.len() > 0 ==> {
            &&& entries@[0].at == 0
            &&& entries@.last().at + entries@.last().events == rows@.len()
        },
        forall|i: int|
            0 <= i < entries@.len() ==> (#[trigger] entries@[i]).events >= 1 && entries@[i].at
                < rows@.len(),
        forall|i: int, j: int|
            0 <= i && j == i + 1 && j < entries@.len() ==> (#[trigger] entries@[j]).at == (
            #[trigger] entries@[i]).at + entries@[i].events,
{
    // All but the last entry, which the next event can still join.
    let mut entries: Vec<Entry> = Vec::new();
    if rows.is_empty() {
        return entries;
    }
    let mut last = Entry { at: 0, events: 1 };
    let mut at = 1;
    proof {
        lemma_one_more(rows@, 0);
    }
    while at < rows.len()
        invariant
            1 <= at <= rows@.len(),
            last.at + last.events == at,
            spec_entries(rows@.take(at as int)) == spec_models(entries@).push(last@),
        decreases rows@.len() - at,
    {
        proof {
            lemma_one_more(rows@, at as int);
        }
        if joins(rows[at - 1], rows[at]) {
            last.events += 1;
        } else {
            entries.push(last);
            last = Entry { at, events: 1 };
        }
        at += 1;
    }
    entries.push(last);
    proof {
        assert(rows@.take(at as int) =~= rows@);
        lemma_wm8_the_list_in_pieces(rows@);
        assert(forall|i: int|
            0 <= i < entries@.len() ==> (#[trigger] entries@[i])@ == spec_entries(rows@)[i]);
        assert forall|i: int|
            0 <= i < entries@.len() && (#[trigger] entries@[i]).events
                > 1 implies rows@[entries@[i].at as int] is Deletion by {
            lemma_wm7_an_entry_says_one_thing(rows@, i, entries@[i].at as int);
        }
    }
    entries
}

/// WM-7. Whether an event joins the entry of the one right before it.
fn joins(before: Row, row: Row) -> (joins: bool)
    ensures
        joins == spec_joins(before, row),
{
    match (before, row) {
        (Row::Deletion(one), Row::Deletion(other)) => one.by == other.by && one.author
            == other.author && one.reason == other.reason,
        _ => false,
    }
}

/// WM-1. In values, where it is said what was before: what was done to somebody
/// is in the list, and no invitation, no join and nothing that somebody does
/// about themselves, such as another name.
pub proof fn lemma_wm1_in_values(before: Before)
    requires
        before.prev is Readable,
    ensures
        spec_group(Happened::Member { deed: Deed::Banned, own: false, before }) == Some(
            Group::People,
        ),
        spec_group(Happened::Member { deed: Deed::Removed, own: false, before }) == Some(
            Group::People,
        ),
        spec_group(Happened::Member { deed: Deed::Unbanned, own: false, before }) == Some(
            Group::People,
        ),
        spec_group(Happened::Member { deed: Deed::Uninvited, own: false, before }) == Some(
            Group::People,
        ),
        spec_group(Happened::Member { deed: Deed::LetIn, own: false, before }) == Some(
            Group::People,
        ),
        spec_group(Happened::Member { deed: Deed::TurnedAway, own: false, before }) == Some(
            Group::People,
        ),
        spec_group(Happened::Member { deed: Deed::Unclear, own: false, before }) == Some(
            Group::People,
        ),
        forall|deed: Deed, own: bool|
            deed is Joined || deed is Left || deed is Invited || deed is Declined || deed is Knocked
                || deed is Unknocked ==> (#[trigger] spec_group(
                Happened::Member { deed, own, before },
            )) is None,
{
}

/// WM-1. What the homeserver says of the time before, by an invitation that
/// somebody else sent: it is in the list exactly where it may have let somebody
/// in and nobody says so. In the order of the clauses: `prev_content` can be
/// read; it can't; there is none, and the event replaced another one; there is
/// none, and the homeserver would have said so; and it may not have.
pub proof fn lemma_wm1_what_was_before(replaces: bool, tells: bool)
    ensures
        spec_group(
            Happened::Member {
                deed: Deed::Invited,
                own: false,
                before: Before { prev: Prev::Readable, replaces, tells },
            },
        ) is None,
        spec_group(
            Happened::Member {
                deed: Deed::Invited,
                own: false,
                before: Before { prev: Prev::Unreadable, replaces, tells },
            },
        ) == Some(Group::People),
        spec_group(
            Happened::Member {
                deed: Deed::Invited,
                own: false,
                before: Before { prev: Prev::Absent, replaces: true, tells },
            },
        ) == Some(Group::People),
        spec_group(
            Happened::Member {
                deed: Deed::Invited,
                own: false,
                before: Before { prev: Prev::Absent, replaces: false, tells: true },
            },
        ) is None,
        spec_group(
            Happened::Member {
                deed: Deed::Invited,
                own: false,
                before: Before { prev: Prev::Absent, replaces: false, tells: false },
            },
        ) == Some(Group::People),
{
}

/// WM-1. What people do about themselves is never in the list, whatever it is
/// and whatever is said of the time before. What somebody else did is missing
/// only where it is said what was before or that nothing was; and knowing more
/// of the homeserver only ever takes events out of the list.
pub proof fn lemma_wm1_knowing_more_takes_out(deed: Deed, before: Before)
    ensures
        spec_group(Happened::Member { deed, own: true, before }) is None,
        spec_group(
            Happened::Member { deed, own: false, before: Before { tells: false, ..before } },
        ) is None ==> before.prev is Readable && spec_group(
            Happened::Member { deed, own: false, before },
        ) is None,
        spec_group(
            Happened::Member { deed, own: false, before: Before { tells: true, ..before } },
        ) is Some ==> spec_group(Happened::Member { deed, own: false, before }) is Some,
{
}

/// WM-2. An unknown author is taken for somebody else where the deleter may
/// delete the messages of others, and for the deleter where they may not. Of a
/// known one, what the deleter may do changes nothing.
pub proof fn lemma_wm2_whose_it_is_taken_for(deletion: Deletion)
    ensures
        spec_group(Happened::Deletion(deletion)) is None || spec_group(Happened::Deletion(deletion))
            == Some(Group::Messages),
        deletion.author is Unknown ==> spec_group(Happened::Deletion(deletion)) == spec_group(
            Happened::Deletion(
                Deletion {
                    author: if deletion.may_others {
                        Author::Other
                    } else {
                        Author::Deleter
                    },
                    ..deletion
                },
            ),
        ),
        !(deletion.author is Unknown) ==> spec_group(Happened::Deletion(deletion)) == spec_group(
            Happened::Deletion(Deletion { may_others: !deletion.may_others, ..deletion }),
        ),
        spec_group(Happened::Deletion(Deletion { author: Author::Other, may_others: false }))
            == Some(Group::Messages),
        spec_group(
            Happened::Deletion(Deletion { author: Author::Deleter, may_others: true }),
        ) is None,
{
}

/// WM-3. What changes the room for all is about the room, and what is about its
/// sender alone is in no list.
pub proof fn lemma_wm3_in_values()
    ensures
        spec_group(Happened::State) == Some(Group::Room),
        spec_group(Happened::Part) is None,
{
}

/// WM-4. Nothing that is shown is missing from what the homeserver is asked
/// for; everything shows all that the list has; and what one choice shows, no
/// other group does.
pub proof fn lemma_wm4_nothing_is_missing(choice: Choice, happened: Happened)
    ensures
        spec_listed(choice, happened) ==> spec_asked_for(spec_types(choice), happened),
        spec_listed(Choice::Everything, happened) <==> spec_group(happened) is Some,
        spec_listed(Choice::Everything, happened) <==> {
            ||| spec_listed(Choice::Only(Group::People), happened)
            ||| spec_listed(Choice::Only(Group::Messages), happened)
            ||| spec_listed(Choice::Only(Group::Room), happened)
        },
        forall|one: Group, other: Group| #[trigger]
            spec_listed(Choice::Only(one), happened) && #[trigger] spec_listed(
                Choice::Only(other),
                happened,
            ) ==> one == other,
{
}

/// WM-4. No type is asked for of which nothing can be shown.
pub proof fn lemma_wm4_nothing_in_vain(choice: Choice)
    ensures
        spec_types(choice).members ==> spec_listed(
            choice,
            Happened::Member {
                deed: Deed::Banned,
                own: false,
                before: Before { prev: Prev::Readable, replaces: true, tells: true },
            },
        ),
        spec_types(choice).deletions ==> spec_listed(
            choice,
            Happened::Deletion(Deletion { author: Author::Other, may_others: true }),
        ),
        spec_types(choice).state ==> spec_listed(choice, Happened::State),
        // No choice asks for nothing.
        spec_types(choice).members || spec_types(choice).deletions || spec_types(choice).state,
{
}

/// The pages of a step that has read some.
proof fn lemma_pages_read(seen: Seq<Seen>, pages: int)
    requires
        0 <= pages <= 5,
        seen.len() > 5,
    ensures
        pages <= spec_pages_read(seen, pages) <= 5,
        !(spec_next(spec_pages_read(seen, pages), seen[spec_pages_read(seen, pages)]) is Page),
        forall|n: int|
            pages <= n < spec_pages_read(seen, pages) ==> spec_next(n, #[trigger] seen[n]) is Page,
    decreases 5 - pages,
{
    if spec_next(pages, seen[pages]) is Page {
        lemma_pages_read(seen, pages + 1);
    }
}

/// WM-5. Whatever the pages have, a step ends within five; before that it ends
/// only where 30 entries are found, the homeserver has no more or the step was
/// stopped; and it reads no page after one of these.
pub proof fn lemma_wm5_a_step_ends(seen: Seq<Seen>)
    requires
        seen.len() > 5,
    ensures
        ({
            let read = spec_pages_read(seen, 0);
            &&& 0 <= read <= 5
            &&& read < 5 ==> seen[read].found >= 30 || !seen[read].more || seen[read].stopped
            &&& spec_next(read, seen[read]) == (Next::End { load_more: seen[read].more })
            &&& forall|n: int|
                0 <= n < read ==> (#[trigger] seen[n]).found < 30 && seen[n].more
                    && !seen[n].stopped
        }),
{
    lemma_pages_read(seen, 0);
}

/// WM-5. A step that ended can be gone on with exactly where "Load more" is
/// offered: the next one reads a page at least, unless it is stopped at once.
pub proof fn lemma_wm5_load_more_loads(pages: int, seen: Seen)
    requires
        spec_next(pages, seen) is End,
    ensures
        spec_next(pages, seen) == (Next::End { load_more: true }) <==> spec_next(
            0,
            Seen { found: 0, more: seen.more, stopped: false },
        ) is Page,
{
}

/// WM-5. The ends in values.
pub proof fn lemma_wm5_in_values()
    ensures
        STEP_PAGES * PAGE_EVENTS == 500,
        spec_next(0, Seen { found: 0, more: true, stopped: false }) is Page,
        spec_next(4, Seen { found: 29, more: true, stopped: false }) is Page,
        spec_next(5, Seen { found: 0, more: true, stopped: false }) == (Next::End {
            load_more: true,
        }),
        spec_next(1, Seen { found: 30, more: true, stopped: false }) == (Next::End {
            load_more: true,
        }),
        spec_next(2, Seen { found: 3, more: true, stopped: true }) == (Next::End {
            load_more: true,
        }),
        spec_next(1, Seen { found: 0, more: false, stopped: false }) == (Next::End {
            load_more: false,
        }),
        spec_next(5, Seen { found: 30, more: false, stopped: true }) == (Next::End {
            load_more: false,
        }),
{
}

/// WM-6. Every question is worth it: whichever way an unknown author is taken, the
/// other answer changes whether the list has the deletion. So none is left out
/// because its deleter may not delete the messages of others any more.
pub proof fn lemma_wm6_every_answer_counts(may_others: bool)
    ensures
        ({
            let unasked = spec_group(
                Happened::Deletion(Deletion { author: Author::Unknown, may_others }),
            );
            let own = spec_group(
                Happened::Deletion(Deletion { author: Author::Deleter, may_others }),
            );
            let other = spec_group(
                Happened::Deletion(Deletion { author: Author::Other, may_others }),
            );
            &&& own != other
            &&& may_others ==> unasked != own
            &&& !may_others ==> unasked != other
        }),
        spec_to_ask(seq![Deletion { author: Author::Unknown, may_others }], 0).contains(0),
{
    let one = seq![Deletion { author: Author::Unknown, may_others }];
    assert(spec_unknown(one.drop_last(), true) =~= Seq::empty());
    assert(spec_unknown(one.drop_last(), false) =~= Seq::empty());
    assert(spec_unknown(one, may_others) =~= seq![0int]);
    assert(spec_unknown(one, !may_others) =~= Seq::empty());
    assert(spec_to_ask(one, 0)[0] == 0);
}

/// The places of one kind: all of them, in order.
pub proof fn lemma_unknown(deletions: Seq<Deletion>, may_others: bool)
    ensures
        ({
            let places = spec_unknown(deletions, may_others);
            &&& forall|i: int|
                0 <= i < places.len() ==> 0 <= #[trigger] places[i] < deletions.len()
                    && deletions[places[i]].author is Unknown && deletions[places[i]].may_others
                    == may_others
            &&& forall|i: int, j: int|
                0 <= i < j < places.len() ==> #[trigger] places[i] < #[trigger] places[j]
            &&& forall|at: int|
                0 <= at < deletions.len() && (#[trigger] deletions[at]).author is Unknown
                    && deletions[at].may_others == may_others ==> places.contains(at)
        }),
    decreases deletions.len(),
{
    if deletions.len() > 0 {
        let shorter = deletions.drop_last();
        let n = deletions.len() - 1;
        lemma_unknown(shorter, may_others);
        let before = spec_unknown(shorter, may_others);
        let places = spec_unknown(deletions, may_others);
        assert(forall|i: int| 0 <= i < before.len() ==> #[trigger] places[i] == before[i]);
        assert forall|at: int|
            0 <= at < deletions.len() && (#[trigger] deletions[at]).author is Unknown
                && deletions[at].may_others == may_others implies places.contains(at) by {
            if at < n {
                assert(deletions[at] == shorter[at]);
                let i = choose|i: int| 0 <= i < before.len() && before[i] == at;
                assert(places[i] == at);
            } else {
                assert(places[places.len() - 1] == n);
            }
        }
    }
}

/// WM-6. Which deletions are asked about, told by the list of places and not by
/// how it comes about: unknown authors only, 20 in the step at most, those first
/// whose deleter may delete the messages of others, and of one kind the newest.
/// One is left out only where the step has none left, and then it would have
/// been behind all that are asked about.
pub proof fn lemma_wm6_what_is_asked(deletions: Seq<Deletion>, asked: int)
    requires
        0 <= asked,
    ensures
        ({
            let places = spec_to_ask(deletions, asked);
            &&& asked <= 20 ==> asked + places.len() <= 20
            &&& asked >= 20 ==> places.len() == 0
            &&& forall|i: int|
                0 <= i < places.len() ==> 0 <= #[trigger] places[i] < deletions.len()
                    && deletions[places[i]].author is Unknown
            &&& forall|i: int, j: int|
                0 <= i < j < places.len() ==> spec_asked_first(
                    deletions,
                    #[trigger] places[i],
                    #[trigger] places[j],
                )
            &&& forall|at: int|
                0 <= at < deletions.len() && (#[trigger] deletions[at]).author is Unknown
                    && !places.contains(at) ==> asked + places.len() >= 20 && forall|i: int|
                    0 <= i < places.len() ==> spec_asked_first(deletions, #[trigger] places[i], at)
        }),
{
    let may = spec_unknown(deletions, true);
    let rest = spec_unknown(deletions, false);
    let all = may + rest;
    let places = spec_to_ask(deletions, asked);
    lemma_unknown(deletions, true);
    lemma_unknown(deletions, false);
    assert(forall|i: int| 0 <= i < may.len() ==> #[trigger] all[i] == may[i]);
    assert(forall|i: int| may.len() <= i < all.len() ==> #[trigger] all[i] == rest[i - may.len()]);
    assert(forall|i: int| 0 <= i < places.len() ==> #[trigger] places[i] == all[i]);
    assert forall|i: int, j: int| 0 <= i < j < all.len() implies spec_asked_first(
        deletions,
        #[trigger] all[i],
        #[trigger] all[j],
    ) by {
        if j < may.len() {
            assert(may[i] < may[j]);
        } else if i >= may.len() {
            assert(rest[i - may.len()] < rest[j - may.len()]);
        }
    }
    assert forall|at: int|
        0 <= at < deletions.len() && (#[trigger] deletions[at]).author is Unknown
            && !places.contains(at) implies asked + places.len() >= 20 && forall|i: int|
        0 <= i < places.len() ==> spec_asked_first(deletions, #[trigger] places[i], at) by {
        let k = if deletions[at].may_others {
            choose|k: int| 0 <= k < may.len() && may[k] == at
        } else {
            may.len() + choose|k: int| 0 <= k < rest.len() && rest[k] == at
        };
        assert(all[k] == at);
        if k < places.len() {
            assert(places[k] == at);
        }
        assert forall|i: int| 0 <= i < places.len() implies spec_asked_first(
            deletions,
            #[trigger] places[i],
            at,
        ) by {
            assert(spec_asked_first(deletions, all[i], all[k]));
        }
    }
}

/// WM-6. Whether one deletion is asked about before another one.
pub open spec fn spec_asked_first(deletions: Seq<Deletion>, one: int, other: int) -> bool {
    if deletions[one].may_others == deletions[other].may_others {
        one < other
    } else {
        deletions[one].may_others
    }
}

/// WM-6. In values: of five deletions, the second and the last are by somebody
/// who may delete the messages of others, the first and the third by somebody who
/// may not, and of the fourth it is known whose it was. With 17 asked about the
/// step has three left, with 19 one, with 20 none.
pub proof fn lemma_wm6_in_values()
    ensures
        ({
            let may = Deletion { author: Author::Unknown, may_others: true };
            let not = Deletion { author: Author::Unknown, may_others: false };
            let known = Deletion { author: Author::Other, may_others: true };
            let deletions = seq![not, may, not, known, may];
            &&& spec_to_ask(deletions, 0) == seq![1int, 4, 0, 2]
            &&& spec_to_ask(deletions, 17) == seq![1int, 4, 0]
            &&& spec_to_ask(deletions, 19) == seq![1int]
            &&& spec_to_ask(deletions, 20) == Seq::<int>::empty()
        }),
{
    let may = Deletion { author: Author::Unknown, may_others: true };
    let not = Deletion { author: Author::Unknown, may_others: false };
    let known = Deletion { author: Author::Other, may_others: true };
    let deletions = seq![not, may, not, known, may];
    let empty = Seq::<int>::empty();
    assert(spec_unknown(deletions.take(0), true) =~= empty);
    assert(spec_unknown(deletions.take(0), false) =~= empty);
    lemma_one_more_unknown(deletions, true, 0);
    assert(spec_unknown(deletions.take(1), true) =~= empty);
    lemma_one_more_unknown(deletions, false, 0);
    assert(spec_unknown(deletions.take(1), false) =~= seq![0int]);
    lemma_one_more_unknown(deletions, true, 1);
    assert(spec_unknown(deletions.take(2), true) =~= seq![1int]);
    lemma_one_more_unknown(deletions, false, 1);
    assert(spec_unknown(deletions.take(2), false) =~= seq![0int]);
    lemma_one_more_unknown(deletions, true, 2);
    assert(spec_unknown(deletions.take(3), true) =~= seq![1int]);
    lemma_one_more_unknown(deletions, false, 2);
    assert(spec_unknown(deletions.take(3), false) =~= seq![0int, 2]);
    lemma_one_more_unknown(deletions, true, 3);
    assert(spec_unknown(deletions.take(4), true) =~= seq![1int]);
    lemma_one_more_unknown(deletions, false, 3);
    assert(spec_unknown(deletions.take(4), false) =~= seq![0int, 2]);
    lemma_one_more_unknown(deletions, true, 4);
    assert(spec_unknown(deletions.take(5), true) =~= seq![1int, 4]);
    lemma_one_more_unknown(deletions, false, 4);
    assert(spec_unknown(deletions.take(5), false) =~= seq![0int, 2]);
    assert(deletions.take(5) =~= deletions);
    assert(spec_to_ask(deletions, 0) =~= seq![1int, 4, 0, 2]);
    assert(spec_to_ask(deletions, 17) =~= seq![1int, 4, 0]);
    assert(spec_to_ask(deletions, 19) =~= seq![1int]);
    assert(spec_to_ask(deletions, 20) =~= Seq::<int>::empty());
}

/// The places of one kind among the first deletions and one more, from those
/// among the first. For the loop of [`to_ask`] too.
pub proof fn lemma_one_more_unknown(deletions: Seq<Deletion>, may_others: bool, n: int)
    requires
        0 <= n < deletions.len(),
    ensures
        ({
            let before = spec_unknown(deletions.take(n), may_others);
            spec_unknown(deletions.take(n + 1), may_others) == if deletions[n].author is Unknown
                && deletions[n].may_others == may_others {
                before.push(n)
            } else {
                before
            }
        }),
{
    assert(deletions.take(n + 1).drop_last() =~= deletions.take(n));
}

/// WM-7 and WM-8. The entries of a list, told by where they begin and end: they
/// are the list cut into pieces, in order and without a gap; inside a piece each
/// event joins the one before it, and the first of a piece does not.
pub proof fn lemma_wm8_the_list_in_pieces(rows: Seq<Row>)
    ensures
        ({
            let entries = spec_entries(rows);
            &&& entries.len() == 0 <==> rows.len() == 0
            &&& entries.len() > 0 ==> entries[0].at == 0 && entries.last().at
                + entries.last().events == rows.len()
            &&& forall|i: int|
                0 <= i < entries.len() ==> (#[trigger] entries[i]).events >= 1 && 0 <= entries[i].at
                    && entries[i].at + entries[i].events <= rows.len()
            &&& forall|i: int, j: int|
                0 <= i && j == i + 1 && j < entries.len() ==> (#[trigger] entries[j]).at == (
                #[trigger] entries[i]).at + entries[i].events
            &&& forall|i: int, place: int|
                0 <= i < entries.len() && #[trigger] spec_has(entries[i], place) && place
                    > entries[i].at ==> spec_joins(rows[place - 1], rows[place])
            &&& forall|i: int|
                0 < i < entries.len() ==> !spec_joins(
                    rows[(#[trigger] entries[i]).at - 1],
                    rows[entries[i].at],
                )
        }),
    decreases rows.len(),
{
    if rows.len() > 0 {
        let shorter = rows.drop_last();
        let n = rows.len() - 1;
        lemma_wm8_the_list_in_pieces(shorter);
        let before = spec_entries(shorter);
        let entries = spec_entries(rows);
        let joins = n > 0 && spec_joins(rows[n - 1], rows[n]);
        let last = entries.len() - 1;
        assert(forall|k: int| 0 <= k < n ==> #[trigger] shorter[k] == rows[k]);
        assert(forall|i: int| 0 <= i < last ==> #[trigger] entries[i] == before[i]);
        if joins {
            assert(before.last() == before[last]);
            assert(entries[last].at == before[last].at);
        } else {
            assert(entries[last] == EntryModel { at: n, events: 1 });
            assert(before.len() > 0 ==> before.last() == before[last - 1]);
        }
        assert forall|i: int, j: int| 0 <= i && j == i + 1 && j < entries.len() implies (
        #[trigger] entries[j]).at == (#[trigger] entries[i]).at + entries[i].events by {
            assert(entries[i] == before[i]);
            if j < before.len() {
                assert(before[j].at == before[i].at + before[i].events);
            }
        }
        assert forall|i: int, place: int|
            0 <= i < entries.len() && #[trigger] spec_has(entries[i], place) && place
                > entries[i].at implies spec_joins(rows[place - 1], rows[place]) by {
            if place < n {
                assert(spec_has(before[i], place));
            }
        }
        assert forall|i: int| 0 < i < entries.len() implies !spec_joins(
            rows[(#[trigger] entries[i]).at - 1],
            rows[entries[i].at],
        ) by {
            if i < before.len() {
                assert(before[i].at == entries[i].at);
                assert(before[i - 1].events >= 1);
                assert(before[i].at == before[i - 1].at + before[i - 1].events);
            }
        }
    }
}

/// WM-7. All deletions of an entry are alike: by one person, of one author and
/// for one reason. An entry with anything else has that alone.
pub proof fn lemma_wm7_an_entry_says_one_thing(rows: Seq<Row>, i: int, place: int)
    requires
        0 <= i < spec_entries(rows).len(),
        spec_has(spec_entries(rows)[i], place),
    ensures
        0 <= place < rows.len(),
        rows[place] == rows[spec_entries(rows)[i].at],
        spec_entries(rows)[i].events > 1 ==> rows[place] is Deletion,
    decreases place,
{
    let entry = spec_entries(rows)[i];
    lemma_wm8_the_list_in_pieces(rows);
    if place > entry.at {
        assert(spec_has(entry, place - 1));
        lemma_wm7_an_entry_says_one_thing(rows, i, place - 1);
    } else if entry.events > 1 {
        assert(spec_has(entry, place + 1));
    }
}

/// WM-7. Two deletions in a row are one entry only if all three are the same.
pub proof fn lemma_wm7_in_values(one: Deleted, other: Deleted)
    ensures
        spec_joins(Row::Deletion(one), Row::Deletion(other)) <==> one == other,
        !spec_joins(Row::Other, Row::Other),
        !spec_joins(Row::Deletion(one), Row::Other),
        !spec_joins(Row::Other, Row::Deletion(other)),
        // Two authors that are not known count as one, and one that is not
        // known is not one that is.
        spec_joins(
            Row::Deletion(Deleted { by: 1, author: None, reason: None }),
            Row::Deletion(Deleted { by: 1, author: None, reason: None }),
        ),
        !spec_joins(
            Row::Deletion(Deleted { by: 1, author: None, reason: None }),
            Row::Deletion(Deleted { by: 1, author: Some(2), reason: None }),
        ),
        !spec_joins(
            Row::Deletion(Deleted { by: 1, author: Some(2), reason: None }),
            Row::Deletion(Deleted { by: 1, author: Some(3), reason: None }),
        ),
        !spec_joins(
            Row::Deletion(Deleted { by: 1, author: Some(2), reason: None }),
            Row::Deletion(Deleted { by: 4, author: Some(2), reason: None }),
        ),
        !spec_joins(
            Row::Deletion(Deleted { by: 1, author: Some(2), reason: None }),
            Row::Deletion(Deleted { by: 1, author: Some(2), reason: Some(5) }),
        ),
        !spec_joins(
            Row::Deletion(Deleted { by: 1, author: Some(2), reason: Some(6) }),
            Row::Deletion(Deleted { by: 1, author: Some(2), reason: Some(5) }),
        ),
{
}

/// WM-8. Every event of the list is in an entry, and in no second one.
pub proof fn lemma_wm8_each_event_once(rows: Seq<Row>, place: int)
    requires
        0 <= place < rows.len(),
    ensures
        exists|i: int|
            0 <= i < spec_entries(rows).len() && #[trigger] spec_has(spec_entries(rows)[i], place),
        forall|i: int, j: int|
            0 <= i < spec_entries(rows).len() && 0 <= j < spec_entries(rows).len()
                && #[trigger] spec_has(spec_entries(rows)[i], place) && #[trigger] spec_has(
                spec_entries(rows)[j],
                place,
            ) ==> i == j,
{
    let entries = spec_entries(rows);
    lemma_wm8_the_list_in_pieces(rows);
    lemma_entry_of(entries, place, entries.len() - 1);
    assert forall|i: int, j: int|
        0 <= i < entries.len() && 0 <= j < entries.len() && #[trigger] spec_has(entries[i], place)
            && #[trigger] spec_has(entries[j], place) implies i == j by {
        if i < j {
            lemma_entries_apart(entries, i, j);
        } else if j < i {
            lemma_entries_apart(entries, j, i);
        }
    }
}

/// Of pieces without a gap between them, one of the first ones has each place
/// before the end of the last of these.
proof fn lemma_entry_of(entries: Seq<EntryModel>, place: int, last: int)
    requires
        0 <= last < entries.len(),
        entries[0].at == 0,
        forall|i: int, j: int|
            0 <= i && j == i + 1 && j < entries.len() ==> (#[trigger] entries[j]).at == (
            #[trigger] entries[i]).at + entries[i].events,
        0 <= place < entries[last].at + entries[last].events,
    ensures
        exists|i: int| 0 <= i <= last && #[trigger] spec_has(entries[i], place),
    decreases last,
{
    if place >= entries[last].at {
        assert(spec_has(entries[last], place));
    } else {
        assert(entries[last].at == entries[last - 1].at + entries[last - 1].events);
        lemma_entry_of(entries, place, last - 1);
    }
}

/// An earlier piece ends before a later one begins.
proof fn lemma_entries_apart(entries: Seq<EntryModel>, i: int, j: int)
    requires
        0 <= i < j < entries.len(),
        forall|k: int| 0 <= k < entries.len() ==> (#[trigger] entries[k]).events >= 1,
        forall|k: int, l: int|
            0 <= k && l == k + 1 && l < entries.len() ==> (#[trigger] entries[l]).at == (
            #[trigger] entries[k]).at + entries[k].events,
    ensures
        entries[i].at + entries[i].events <= entries[j].at,
    decreases j - i,
{
    assert(entries[j].at == entries[j - 1].at + entries[j - 1].events);
    if i + 1 < j {
        lemma_entries_apart(entries, i, j - 1);
    }
}

/// WM-8. No deletion is lost and none is counted twice: the numbers on all
/// entries of deletions make the number of deletions in the list.
pub proof fn lemma_wm8_the_numbers_add_up(rows: Seq<Row>)
    ensures
        spec_numbers(rows, spec_entries(rows)) == spec_deletions(rows),
    decreases rows.len(),
{
    if rows.len() > 0 {
        let shorter = rows.drop_last();
        let n = rows.len() - 1;
        let before = spec_entries(shorter);
        let entries = spec_entries(rows);
        lemma_wm8_the_numbers_add_up(shorter);
        lemma_wm8_the_list_in_pieces(shorter);
        lemma_numbers_of_a_longer_list(shorter, rows, before);
        if n > 0 && spec_joins(rows[n - 1], rows[n]) {
            let last = before.last();
            assert(last == before[before.len() - 1]);
            assert(spec_has(before[before.len() - 1], n - 1));
            lemma_wm7_an_entry_says_one_thing(shorter, before.len() - 1, n - 1);
            assert(entries.drop_last() =~= before.drop_last());
        } else {
            assert(entries.drop_last() =~= before);
        }
    }
}

/// The numbers on entries of a list are the same for a list that begins with
/// it.
proof fn lemma_numbers_of_a_longer_list(rows: Seq<Row>, longer: Seq<Row>, entries: Seq<EntryModel>)
    requires
        rows.len() <= longer.len(),
        forall|k: int| 0 <= k < rows.len() ==> #[trigger] rows[k] == longer[k],
        forall|i: int| 0 <= i < entries.len() ==> 0 <= (#[trigger] entries[i]).at < rows.len(),
    ensures
        spec_numbers(rows, entries) == spec_numbers(longer, entries),
    decreases entries.len(),
{
    if entries.len() > 0 {
        let fewer = entries.drop_last();
        assert(forall|i: int| 0 <= i < fewer.len() ==> #[trigger] fewer[i] == entries[i]);
        assert(entries.last() == entries[entries.len() - 1]);
        lemma_numbers_of_a_longer_list(rows, longer, fewer);
    }
}

/// WM-8. What is loaded later changes nothing above it: every entry stays as it
/// is but the last, which begins where it did and only ever gets more.
pub proof fn lemma_wm8_more_changes_only_the_last(rows: Seq<Row>, more: Seq<Row>)
    ensures
        ({
            let before = spec_entries(rows);
            let after = spec_entries(rows + more);
            &&& before.len() <= after.len()
            &&& forall|i: int| 0 <= i < before.len() - 1 ==> #[trigger] after[i] == before[i]
            &&& before.len() > 0 ==> {
                let last = before.len() - 1;
                after[last].at == before[last].at && after[last].events >= before[last].events
            }
        }),
    decreases more.len(),
{
    if more.len() == 0 {
        assert(rows + more =~= rows);
    } else {
        let all = rows + more;
        assert(all.drop_last() =~= rows + more.drop_last());
        lemma_wm8_more_changes_only_the_last(rows, more.drop_last());
        lemma_wm8_the_list_in_pieces(all.drop_last());
        let middle = spec_entries(all.drop_last());
        if middle.len() > 0 {
            assert(middle.last() == middle[middle.len() - 1]);
        }
    }
}

/// WM-7 and WM-8. The design's own example, for any number: so many deletions
/// in a row by one person, of one author and for one reason, are one entry with
/// that number on it.
pub proof fn lemma_wm8_deleted_so_many(deleted: Deleted, n: nat)
    requires
        n > 0,
    ensures
        spec_entries(Seq::new(n, |k: int| Row::Deletion(deleted))) == seq![
            EntryModel { at: 0, events: n as int },
        ],
    decreases n,
{
    let rows = Seq::new(n, |k: int| Row::Deletion(deleted));
    if n == 1 {
        assert(spec_entries(rows.drop_last()) =~= Seq::empty());
        assert(spec_entries(rows) =~= seq![EntryModel { at: 0, events: 1 }]);
    } else {
        let fewer = (n - 1) as nat;
        assert(rows.drop_last() =~= Seq::new(fewer, |k: int| Row::Deletion(deleted)));
        lemma_wm8_deleted_so_many(deleted, fewer);
        assert(spec_entries(rows) =~= seq![EntryModel { at: 0, events: n as int }]);
    }
}

/// WM-7 and WM-8. A list in values: two deletions, two bans, a deletion, and two
/// of which it is not known whose message it was.
pub proof fn lemma_wm8_in_values()
    ensures
        ({
            let ren = Row::Deletion(Deleted { by: 1, author: Some(2), reason: None });
            let unknown = Row::Deletion(Deleted { by: 1, author: None, reason: None });
            spec_entries(seq![ren, ren, Row::Other, Row::Other, ren, unknown, unknown]) == seq![
                EntryModel { at: 0, events: 2 },
                EntryModel { at: 2, events: 1 },
                EntryModel { at: 3, events: 1 },
                EntryModel { at: 4, events: 1 },
                EntryModel { at: 5, events: 2 },
            ]
        }),
{
    let ren = Row::Deletion(Deleted { by: 1, author: Some(2), reason: None });
    let unknown = Row::Deletion(Deleted { by: 1, author: None, reason: None });
    let rows = seq![ren, ren, Row::Other, Row::Other, ren, unknown, unknown];
    let e0 = EntryModel { at: 0, events: 1 };
    let e1 = EntryModel { at: 0, events: 2 };
    let e2 = EntryModel { at: 2, events: 1 };
    let e3 = EntryModel { at: 3, events: 1 };
    let e4 = EntryModel { at: 4, events: 1 };
    lemma_one_more(rows, 0);
    assert(spec_entries(rows.take(0)) =~= Seq::empty());
    assert(spec_entries(rows.take(1)) =~= seq![e0]);
    lemma_one_more(rows, 1);
    assert(spec_entries(rows.take(2)) =~= seq![e1]);
    lemma_one_more(rows, 2);
    assert(spec_entries(rows.take(3)) =~= seq![e1, e2]);
    lemma_one_more(rows, 3);
    assert(spec_entries(rows.take(4)) =~= seq![e1, e2, e3]);
    lemma_one_more(rows, 4);
    assert(spec_entries(rows.take(5)) =~= seq![e1, e2, e3, e4]);
    lemma_one_more(rows, 5);
    assert(spec_entries(rows.take(6)) =~= seq![e1, e2, e3, e4, EntryModel { at: 5, events: 1 }]);
    lemma_one_more(rows, 6);
    assert(rows.take(7) =~= rows);
    assert(spec_entries(rows) =~= seq![e1, e2, e3, e4, EntryModel { at: 5, events: 2 }]);
}

/// The entries of the first events and one more, from those of the first. For
/// the loop of [`entries`] too.
pub proof fn lemma_one_more(rows: Seq<Row>, n: int)
    requires
        0 <= n < rows.len(),
    ensures
        ({
            let before = spec_entries(rows.take(n));
            spec_entries(rows.take(n + 1)) == if n > 0 && spec_joins(rows[n - 1], rows[n]) {
                before.drop_last().push(
                    EntryModel { at: before.last().at, events: before.last().events + 1 },
                )
            } else {
                before.push(EntryModel { at: n, events: 1 })
            }
        }),
{
    assert(rows.take(n + 1).drop_last() =~= rows.take(n));
}

} // verus!
