// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Sharing the history of a space's rooms ahead, along with an invitation to
//! the space, and what follows from it (D1104 to D1107).
//!
//! Component 189 of [verification.md](../../../docs/verification.md),
//! properties HA-1 to HA-17.
//!
//! - [`invite_rooms`]: the rooms that an invitation lists, all ticked;
//! - [`Notes`]: what the account wrote down of its own invitations and of the
//!   keys that went with them, as a sans-IO step over what happens
//!   ([`Notes::invited`], [`Notes::sent_ahead`], [`Notes::joined_room`],
//!   [`Notes::step`]);
//! - [`Notes::may_go`]: whether the keys of one room go to one person without
//!   another question, along with the invitation or after they joined, and the
//!   [`AheadPermit`] to do it. It asks `history_share`'s `share_history` for
//!   everything that component 186 decides, so it can't be laxer;
//! - [`Notes::missing`]: which sessions did not go to a person;
//! - [`Notes::shown`]: of whom a room's notice speaks;
//! - [`taken_unasked`]: whether a bundle that somebody sent is taken without a
//!   question.
//!
//! Rooms, spaces, people, identity keys and sessions are the shell's interned
//! keys, never Matrix identifiers: one number for each, for the length of a run.
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]
#![expect(
    clippy::collapsible_if,
    reason = "Verus does not support `if let` chains"
)]

use crate::history_share::{
    HeldSession, HistoryVisibility, KnownAs, Offer, OfferFacts, OfferPhase, PersonIdentity,
    SenderDevice, ShareAnswer, ShareFacts, SharePermit, ShareRefusal, ShareYes, TheirDevice,
    share_history,
};
#[cfg(verus_only)]
use crate::history_share::{OwnSigning, spec_rank, spec_stands};
use crate::key_verification::PartyKind;
use crate::membership::JoinRule;
use crate::person::SendTo;
use crate::room_list::Membership;
use std::collections::BTreeSet;
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::std_specs::btree::btree_set_wf;

verus! {

/// HA-2. How many rooms go with one invitation at most.
pub const MOST_ROOMS: usize = 200;

/// HA-7. How many invitations an account has notes of at most.
pub const MOST_NOTES: usize = 1024;

/// HA-7. For how many pairs of a person and a room an account remembers at most
/// that nothing more is asked or done by itself.
pub const MOST_SETTLED: usize = 65_536;

/// HA-7. How many sessions the notes name at most, over all uploads.
pub const MOST_WENT: usize = 1_000_000;

/// HA-3. For how many milliseconds after the invitation a ticked room may go along
/// with it: 7 days, that moment itself not among them.
pub const AHEAD_MS: u64 = 604_800_000;

/// HA-8. After how many milliseconds a note ends: 365 days.
pub const NOTE_LASTS_MS: u64 = 31_536_000_000;

/// HA-16. For how many milliseconds after the account joined a room a bundle is
/// taken without a question: 24 hours, that moment itself not among them.
pub const UNASKED_MS: u64 = 86_400_000;

/// HA-16. For how many milliseconds after the joining a bundle that comes while the
/// room is open is taken at once: an hour, that moment itself not among them.
pub const AT_ONCE_MS: u64 = 3_600_000;

// ---------------------------------------------------------------------------
// The invitation's list.
// ---------------------------------------------------------------------------
/// Who may join a room by themselves, from its `m.room.join_rules` as it is now.
pub struct Door {
    /// The rule, `None` where the room's state was not read.
    pub rule: Option<JoinRule>,
    /// The spaces and rooms whose members the event says may join
    /// (`m.room_membership` conditions), whatever the rule.
    pub spaces: Vec<u64>,
}

/// HA-1. Whether a room lets in the members of a space, by naming that space. A
/// room open to everybody does not name it.
pub closed spec fn spec_lets_in(door: Door, space: u64) -> bool {
    match door.rule {
        Some(JoinRule::Restricted) | Some(JoinRule::KnockRestricted) => door.spaces@.contains(
            space,
        ),
        _ => false,
    }
}

/// What is known of one room when somebody is to be invited to a space.
pub struct RoomFacts {
    /// The room.
    pub room: u64,
    /// The account's membership of it, `None` for a room it does not know.
    pub membership: Option<Membership>,
    /// Whether it is encrypted, `None` while that is not known.
    pub encrypted: Option<bool>,
    /// Who may read its history.
    pub visibility: HistoryVisibility,
    /// Who may join it by themselves.
    pub door: Door,
    /// The space lists it, as a member of the space sees the list.
    pub listed: bool,
    /// The account holds a session of it that goes along
    /// ([`session_goes`](crate::history_share::session_goes)).
    pub shareable_key: bool,
}

/// One room of the invitation's list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ListedRoom {
    /// The room.
    pub room: u64,
    /// Its history is to go along.
    pub ticked: bool,
}

/// The invitation's list.
pub struct InviteList {
    /// The rooms, in the space's order.
    pub rooms: Vec<ListedRoom>,
    /// How many more there are, for which there is no room.
    pub left_out: usize,
}

/// HA-1. Whether a room is one whose history can go along with an invitation to
/// `space`.
pub closed spec fn spec_fits(space: u64, facts: RoomFacts) -> bool {
    &&& facts.membership == Some(Membership::Joined)
    &&& facts.encrypted == Some(true)
    &&& facts.visibility is Shared || facts.visibility is WorldReadable
    &&& spec_lets_in(facts.door, space)
    &&& facts.listed
    &&& facts.shareable_key
}

/// HA-2. The rooms that fit, each once, in the order given.
pub closed spec fn spec_fitting(space: u64, rooms: Seq<RoomFacts>) -> Seq<u64>
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_fitting(space, rooms.drop_last());
        let last = rooms.last();
        if spec_fits(space, last) && !before.contains(last.room) {
            before.push(last.room)
        } else {
            before
        }
    }
}

/// Decides which rooms an invitation to `space` lists. `rooms` are the rooms of
/// the space, in the space's order.
///
/// - HA-1: exactly those the account is in, that are encrypted, whose history is
///   open to new members, that let in the members of this very space, that the
///   space lists, and of which the account holds a key that may be shared.
/// - HA-2: each once, in the space's order, the first 200 of them, all ticked, with
///   the number of those left out.
/// - HA-17: the function has no precondition and never panics.
pub fn invite_rooms(space: u64, rooms: &[RoomFacts]) -> (list: InviteList)
    ensures
        ({
            let fitting = spec_fitting(space, rooms@);
            &&& list.rooms@.len() + list.left_out == fitting.len()
            &&& list.rooms@.len() == if fitting.len() <= 200 {
                fitting.len()
            } else {
                200
            }
            &&& forall|a: int|
                0 <= a < list.rooms@.len() ==> #[trigger] list.rooms@[a] == (ListedRoom {
                    room: fitting[a],
                    ticked: true,
                })
        }),
        // HA-1. What is listed fits.
        forall|a: int|
            0 <= a < list.rooms@.len() ==> (#[trigger] list.rooms@[a]).ticked && exists|i: int|
                {
                    &&& 0 <= i < rooms@.len()
                    &&& (#[trigger] rooms@[i]).room == list.rooms@[a].room
                    &&& rooms@[i].membership == Some(Membership::Joined)
                    &&& rooms@[i].encrypted == Some(true)
                    &&& rooms@[i].visibility == HistoryVisibility::Shared || rooms@[i].visibility
                        == HistoryVisibility::WorldReadable
                    &&& rooms@[i].door.rule == Some(JoinRule::Restricted) || rooms@[i].door.rule
                        == Some(JoinRule::KnockRestricted)
                    &&& rooms@[i].door.spaces@.contains(space)
                    &&& rooms@[i].listed
                    &&& rooms@[i].shareable_key
                },
        // HA-1. What fits is listed, unless there is no room for it.
        list.left_out == 0 ==> forall|i: int|
            {
                &&& 0 <= i < rooms@.len()
                &&& (#[trigger] rooms@[i]).membership == Some(Membership::Joined)
                &&& rooms@[i].encrypted == Some(true)
                &&& rooms@[i].visibility == HistoryVisibility::Shared || rooms@[i].visibility
                    == HistoryVisibility::WorldReadable
                &&& rooms@[i].door.rule == Some(JoinRule::Restricted) || rooms@[i].door.rule
                    == Some(JoinRule::KnockRestricted)
                &&& rooms@[i].door.spaces@.contains(space)
                &&& rooms@[i].listed
                &&& rooms@[i].shareable_key
            } ==> list.rooms@.contains(ListedRoom { room: rooms@[i].room, ticked: true }),
        // HA-2.
        list.rooms@.len() <= 200,
        list.left_out > 0 ==> list.rooms@.len() == 200,
        forall|a: int, b: int|
            0 <= a < b < list.rooms@.len() ==> (#[trigger] list.rooms@[a]).room != (
            #[trigger] list.rooms@[b]).room,
{
    let mut listed: Vec<ListedRoom> = Vec::new();
    let mut left_out: usize = 0;
    // The rooms that fit, of those before `i`. A set, since a space may have thousands.
    let mut seen: BTreeSet<u64> = BTreeSet::new();
    let mut i: usize = 0;
    while i < rooms.len()
        invariant
            i <= rooms@.len(),
            btree_set_wf(&seen),
            ({
                let fitting = spec_fitting(space, rooms@.take(i as int));
                &&& forall|room: u64| #[trigger] seen@.contains(room) <==> fitting.contains(room)
                &&& fitting.len() <= i
                &&& listed@.len() + left_out == fitting.len()
                &&& listed@.len() == if fitting.len() <= 200 {
                    fitting.len()
                } else {
                    200
                }
                &&& forall|a: int|
                    0 <= a < listed@.len() ==> #[trigger] listed@[a] == (ListedRoom {
                        room: fitting[a],
                        ticked: true,
                    })
            }),
        decreases rooms@.len() - i,
    {
        proof {
            assert(rooms@.take(i + 1).drop_last() =~= rooms@.take(i as int));
            broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

        }
        if fits(space, &rooms[i]) && seen.insert(rooms[i].room) {
            if listed.len() < MOST_ROOMS {
                listed.push(ListedRoom { room: rooms[i].room, ticked: true });
            } else {
                left_out += 1;
            }
        }
        i += 1;
    }
    proof {
        assert(rooms@.take(i as int) =~= rooms@);
        lemma_fitting(space, rooms@);
        let fitting = spec_fitting(space, rooms@);
        assert forall|a: int| 0 <= a < fitting.len() implies fitting.contains(
            #[trigger] fitting[a],
        ) by {}
        assert forall|room: u64|
            left_out == 0 && #[trigger] fitting.contains(room) implies listed@.contains(
            ListedRoom { room, ticked: true },
        ) by {
            let a = choose|a: int| 0 <= a < fitting.len() && fitting[a] == room;
            assert(listed@[a].room == room);
        }
    }
    InviteList { rooms: listed, left_out }
}

/// HA-1. Whether a room is one whose history can go along with an invitation to
/// `space`.
fn fits(space: u64, facts: &RoomFacts) -> (fits: bool)
    ensures
        fits == spec_fits(space, *facts),
{
    facts.listed && facts.shareable_key && matches!(facts.membership, Some(Membership::Joined))
        && matches!(facts.encrypted, Some(true))
        && matches!(
        facts.visibility,
        HistoryVisibility::Shared | HistoryVisibility::WorldReadable
    )
        && lets_in(&facts.door, space)
}

/// HA-1. Whether a room lets in the members of a space, by naming that space.
fn lets_in(door: &Door, space: u64) -> (lets_in: bool)
    ensures
        lets_in == spec_lets_in(*door, space),
{
    matches!(door.rule, Some(JoinRule::Restricted | JoinRule::KnockRestricted)) && holds(
        &door.spaces,
        space,
    )
}

/// Whether a list has a key.
fn holds(keys: &[u64], key: u64) -> (holds: bool)
    ensures
        holds == keys@.contains(key),
{
    let mut i: usize = 0;
    while i < keys.len()
        invariant
            i <= keys@.len(),
            forall|k: int| 0 <= k < i ==> keys@[k] != key,
        decreases keys@.len() - i,
    {
        if keys[i] == key {
            return true;
        }
        i += 1;
    }
    false
}

// ---------------------------------------------------------------------------
// The notes.
// ---------------------------------------------------------------------------
/// What the user chose on the invitation for the messages that come between the
/// sharing and the day the person joins a ticked room
/// (`security.encryption.share_after_join`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AfterJoin {
    /// Their keys go as soon as the person joins.
    WhenTheyJoin,
    /// They go when the user next writes in the room.
    WithMyNextMessage,
    /// The room's notice asks.
    Ask,
    /// Nothing happens, and nothing is said.
    Never,
}

/// An invitation to a space that the homeserver accepted from this account.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Invitation {
    /// Who was invited.
    pub person: u64,
    /// The space.
    pub space: u64,
    /// The person's identity key as the user had it before them when they invited:
    /// the shell's number for the key, never one number for two.
    pub identity: u64,
    /// What the user chose for later messages.
    pub after_join: AfterJoin,
}

/// What the account notes of one invitation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Note {
    /// Its key, which no other note of the same [`Notes`] ever has.
    pub key: u64,
    /// Who was invited.
    pub person: u64,
    /// The space.
    pub space: u64,
    /// The person's identity key at the invitation.
    pub identity: u64,
    /// What the user chose for later messages. An automatic choice is
    /// [`AfterJoin::Ask`] once they stopped the sending.
    pub after_join: AfterJoin,
    /// When, by this computer's clock, in milliseconds.
    pub invited_ms: u64,
    /// The person has joined the space since.
    pub joined: bool,
}

/// How far one room of an invitation is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RoomStage {
    /// The user did not tick it, or took it back before it went. It never goes by
    /// itself.
    NotTicked,
    /// It is ticked, and nothing of it went yet.
    ToSend,
    /// It is ticked, and its keys went along with the invitation.
    Sent {
        /// The upload they were in, `None` where there was no room to note which
        /// sessions that were.
        upload: Option<u64>,
        /// When, in milliseconds.
        at_ms: u64,
    },
    /// It is ticked, and did not go along: its seven days ended, or it was refused
    /// for a reason that waiting does not cure. It never goes along any more. After
    /// the joining it counts as one whose messages all came later.
    Missed,
}

/// What the account notes of one room of an invitation's list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RoomNote {
    /// The [`Note`] it belongs to.
    pub note: u64,
    /// The room.
    pub room: u64,
    /// How far it is.
    pub stage: RoomStage,
}

/// A person and a room of which nothing more is asked and nothing more goes by
/// itself: the user said not now, or the person was found to have what the
/// account could give them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Settled {
    /// The person.
    pub person: u64,
    /// The room.
    pub room: u64,
}

/// One session of an upload.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Went {
    /// The upload, which is one room's.
    pub upload: u64,
    /// The session.
    pub session: u64,
}

/// The notes as they are written down, sealed with the account's data. The shell
/// writes each interned key as what it stands for, and interns it anew when it
/// reads the list. `key`, `note`, `upload`, `next` and the times are written as
/// they are.
pub struct SavedNotes {
    /// The key that the next note or upload gets.
    pub next: u64,
    /// The invitations, the oldest first.
    pub notes: Vec<Note>,
    /// Their rooms, in the order of the invitations.
    pub rooms: Vec<RoomNote>,
    /// What is settled.
    pub settled: Vec<Settled>,
    /// The sessions of each upload.
    pub went: Vec<Went>,
}

/// The notes of an account, as the rules see them.
pub ghost struct NotesModel {
    /// The key that the next note or upload gets.
    pub next: u64,
    /// The invitations, the oldest first.
    pub notes: Seq<Note>,
    /// Their rooms.
    pub rooms: Seq<RoomNote>,
    /// What is settled.
    pub settled: Seq<Settled>,
    /// The sessions of each upload.
    pub went: Seq<Went>,
}

impl View for SavedNotes {
    type V = NotesModel;

    open spec fn view(&self) -> NotesModel {
        NotesModel {
            next: self.next,
            notes: self.notes@,
            rooms: self.rooms@,
            settled: self.settled@,
            went: self.went@,
        }
    }
}

/// What happened to an account's notes, but for what [`Notes::invited`],
/// [`Notes::sent_ahead`] and [`Notes::joined_room`] take.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NotesInput {
    /// Nothing but time. The shell gives it at each start, before it asks
    /// anything, and once a day.
    Passed,
    /// The person's membership of the space is this now. An invitation that was
    /// declined and one that was taken back are both `Left`.
    SpaceChanged {
        /// The person.
        person: u64,
        /// The space.
        space: u64,
        /// What it is.
        membership: Membership,
        /// Where they are invited: the invitation that stands now is this account's
        /// own. Where they joined: the invitation that the joining answered was. It is
        /// `false` where it is another's or not known, and is not looked at otherwise.
        ours: bool,
    },
    /// The user does not want to share this room with this person now. The shell
    /// gives it for each person that the notice named.
    NotNow {
        /// The person.
        person: u64,
        /// The room.
        room: u64,
    },
    /// The room's keys went to a person who is in the room, by hand or by itself.
    Shared {
        /// The person.
        person: u64,
        /// The room.
        room: u64,
    },
    /// The user stopped the sending of an invitation's rooms. Nothing of it goes by
    /// itself from then on, not after the joining either.
    Stopped {
        /// The note.
        note: u64,
    },
    /// A room could not go along, for a reason that waiting does not cure, such as
    /// a file that the homeserver finds too large.
    CannotGo {
        /// The note.
        note: u64,
        /// The room.
        room: u64,
    },
}

/// Why an invitation is not noted, and no history goes along with it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NotNoted {
    /// Its list has more than 200 rooms.
    TooManyRooms,
    /// Its list names a room twice.
    RoomTwice,
    /// There is no place for it: every note that could give way still has rooms to
    /// send, or as much is settled as may be.
    Full,
}

/// A session whose key the account holds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Held {
    /// The session: the shell's number for it, never one number for two.
    pub session: u64,
    /// Its room, and whether later members may have it.
    pub of: HeldSession,
}

/// HA-6. Whether there is a note with a key.
pub closed spec fn spec_noted(notes: Seq<Note>, key: u64) -> bool {
    exists|i: int| 0 <= i < notes.len() && (#[trigger] notes[i]).key == key
}

/// Whether a person has a note.
pub closed spec fn spec_known(notes: Seq<Note>, person: u64) -> bool {
    exists|i: int| 0 <= i < notes.len() && (#[trigger] notes[i]).person == person
}

/// Whether a note with a key is of a person.
pub closed spec fn spec_note_of(notes: Seq<Note>, key: u64, person: u64) -> bool {
    exists|i: int|
        0 <= i < notes.len() && (#[trigger] notes[i]).key == key && notes[i].person == person
}

/// Whether a room of a note says that the keys were in an upload.
pub closed spec fn spec_used(rooms: Seq<RoomNote>, upload: u64) -> bool {
    exists|i: int|
        0 <= i < rooms.len() && ((#[trigger] rooms[i]).stage matches RoomStage::Sent {
            upload: Some(is),
            ..
        } && is == upload)
}

/// HA-7. Whether an invitation still has rooms to send.
pub closed spec fn spec_sending(rooms: Seq<RoomNote>, key: u64) -> bool {
    exists|i: int|
        0 <= i < rooms.len() && (#[trigger] rooms[i]).note == key && rooms[i].stage is ToSend
}

/// HA-8. Whether the person of a note has every room of it: they are in the
/// space, nothing is left to send, and each room is settled.
pub closed spec fn spec_finished(m: NotesModel, note: Note) -> bool {
    &&& note.joined
    &&& forall|i: int|
        0 <= i < m.rooms.len() && (#[trigger] m.rooms[i]).note == note.key ==> !(
        m.rooms[i].stage is ToSend) && m.settled.contains(
            Settled { person: note.person, room: m.rooms[i].room },
        )
}

/// HA-8. The notes without those that are finished, and without everything that
/// belongs to no note any more.
pub closed spec fn spec_tidied(m: NotesModel) -> NotesModel {
    let notes = m.notes.filter(|note: Note| !spec_finished(m, note));
    let rooms = m.rooms.filter(|room: RoomNote| spec_noted(notes, room.note));
    NotesModel {
        next: m.next,
        notes,
        rooms,
        settled: m.settled.filter(|pair: Settled| spec_known(notes, pair.person)),
        went: m.went.filter(|went: Went| spec_used(rooms, went.upload)),
    }
}

/// HA-3. Whether the seven days of a note are over, in which its rooms may go along
/// with the invitation.
pub closed spec fn spec_week_over(notes: Seq<Note>, key: u64, now_ms: u64) -> bool {
    exists|i: int|
        0 <= i < notes.len() && (#[trigger] notes[i]).key == key && now_ms >= notes[i].invited_ms
            + AHEAD_MS
}

/// HA-3. The rooms with each that is still to go, and whose seven days are over, as
/// one that did not go along.
pub closed spec fn spec_missed(m: NotesModel, now_ms: u64) -> Seq<RoomNote> {
    m.rooms.map_values(
        |room: RoomNote|
            if room.stage is ToSend && spec_week_over(m.notes, room.note, now_ms) {
                RoomNote { stage: RoomStage::Missed, ..room }
            } else {
                room
            },
    )
}

/// HA-3, HA-8. The notes as time leaves them: without those that are a year old, and
/// with what did not go in its seven days as missed.
pub closed spec fn spec_aged(m: NotesModel, now_ms: u64) -> NotesModel {
    spec_tidied(
        NotesModel {
            notes: m.notes.filter(|note: Note| now_ms < note.invited_ms + NOTE_LASTS_MS),
            rooms: spec_missed(m, now_ms),
            ..m
        },
    )
}

/// HA-12. The rooms once one room of a person is not to go along any more.
pub closed spec fn spec_taken_back(m: NotesModel, person: u64, room: u64) -> Seq<RoomNote> {
    Seq::new(
        m.rooms.len(),
        |i: int|
            if m.rooms[i].room == room && m.rooms[i].stage is ToSend && spec_note_of(
                m.notes,
                m.rooms[i].note,
                person,
            ) {
                RoomNote { stage: RoomStage::NotTicked, ..m.rooms[i] }
            } else {
                m.rooms[i]
            },
    )
}

/// HA-11, HA-12. The notes once nothing more is asked of a person and a room, nor
/// goes by itself; with `back`, what was still to go along is taken back too. Where
/// there is no place to remember it, the person's notes end instead.
pub closed spec fn spec_settle(m: NotesModel, person: u64, room: u64, back: bool) -> NotesModel {
    if !spec_known(m.notes, person) {
        m
    } else {
        let rooms = if back {
            spec_taken_back(m, person, room)
        } else {
            m.rooms
        };
        if m.settled.contains(Settled { person, room }) {
            NotesModel { rooms, ..m }
        } else if m.settled.len() >= MOST_SETTLED {
            NotesModel { notes: m.notes.filter(|note: Note| note.person != person), rooms, ..m }
        } else {
            NotesModel { rooms, settled: m.settled.push(Settled { person, room }), ..m }
        }
    }
}

/// HA-8. The notes once the person's membership of the space is this. Somebody who had
/// joined and is invited again has left in between, so their invitation is over too,
/// and so is one in whose place another account's stands, or was when they joined.
pub closed spec fn spec_space_changed(
    m: NotesModel,
    person: u64,
    space: u64,
    membership: Membership,
    ours: bool,
) -> NotesModel {
    match membership {
        Membership::Joined if ours => NotesModel {
            notes: m.notes.map_values(
                |note: Note|
                    if note.person == person && note.space == space {
                        Note { joined: true, ..note }
                    } else {
                        note
                    },
            ),
            ..m
        },
        Membership::Invited if ours => NotesModel {
            notes: m.notes.filter(
                |note: Note| !(note.person == person && note.space == space && note.joined),
            ),
            ..m
        },
        _ => NotesModel {
            notes: m.notes.filter(|note: Note| !(note.person == person && note.space == space)),
            ..m
        },
    }
}

/// HA-9. The notes once the user stopped the sending. What did not go along is not
/// ticked any more, whether it still could or not, and what was to go by itself after
/// the joining is asked about.
pub closed spec fn spec_stopped(m: NotesModel, note: u64) -> NotesModel {
    NotesModel {
        notes: m.notes.map_values(
            |of: Note|
                if of.key == note && (of.after_join is WhenTheyJoin
                    || of.after_join is WithMyNextMessage) {
                    Note { after_join: AfterJoin::Ask, ..of }
                } else {
                    of
                },
        ),
        rooms: m.rooms.map_values(
            |room: RoomNote|
                if room.note == note && (room.stage is ToSend || room.stage is Missed) {
                    RoomNote { stage: RoomStage::NotTicked, ..room }
                } else {
                    room
                },
        ),
        ..m
    }
}

/// HA-3. The notes once a room of a note can't go along any more.
pub closed spec fn spec_given_up(m: NotesModel, note: u64, room: u64) -> NotesModel {
    NotesModel {
        rooms: m.rooms.map_values(
            |of: RoomNote|
                if of.note == note && of.room == room && of.stage is ToSend {
                    RoomNote { stage: RoomStage::Missed, ..of }
                } else {
                    of
                },
        ),
        ..m
    }
}

/// HA-3, HA-8, HA-9, HA-12. The notes after one input.
pub closed spec fn spec_step(m: NotesModel, now_ms: u64, input: NotesInput) -> NotesModel {
    let aged = spec_aged(m, now_ms);
    spec_tidied(
        match input {
            NotesInput::Passed => aged,
            NotesInput::SpaceChanged { person, space, membership, ours } => spec_space_changed(
                aged,
                person,
                space,
                membership,
                ours,
            ),
            NotesInput::NotNow { person, room }
            | NotesInput::Shared { person, room } => spec_settle(aged, person, room, true),
            NotesInput::Stopped { note } => spec_stopped(aged, note),
            NotesInput::CannotGo { note, room } => spec_given_up(aged, note, room),
        },
    )
}

/// HA-6. Whether a list names a room twice.
pub closed spec fn spec_twice(rooms: Seq<ListedRoom>) -> bool {
    exists|i: int, j: int|
        0 <= i < j < rooms.len() && (#[trigger] rooms[i]).room == (#[trigger] rooms[j]).room
}

/// HA-7. Which of the first `n` notes gives way to a new one: the oldest that has
/// nothing left to send.
pub closed spec fn spec_gives_way(m: NotesModel, n: int) -> Option<int>
    decreases n,
{
    if n <= 0 {
        None
    } else {
        match spec_gives_way(m, n - 1) {
            Some(i) => Some(i),
            None => if spec_sending(m.rooms, m.notes[n - 1].key) {
                None
            } else {
                Some(n - 1)
            },
        }
    }
}

/// HA-7. The notes with a place for one more, `None` where there is none.
pub closed spec fn spec_with_place(m: NotesModel) -> Option<NotesModel> {
    if m.notes.len() < MOST_NOTES {
        Some(m)
    } else {
        match spec_gives_way(m, m.notes.len() as int) {
            None => None,
            Some(i) => Some(spec_tidied(NotesModel { notes: m.notes.remove(i), ..m })),
        }
    }
}

/// HA-6. What is settled, with each of these rooms for the person.
pub closed spec fn spec_with_settled(settled: Seq<Settled>, person: u64, rooms: Seq<u64>) -> Seq<
    Settled,
>
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        settled
    } else {
        let before = spec_with_settled(settled, person, rooms.drop_last());
        let pair = Settled { person, room: rooms.last() };
        if before.contains(pair) {
            before
        } else {
            before.push(pair)
        }
    }
}

/// HA-6. The rooms that an invitation settles for the person: those they are in
/// already, but not one that is ticked, whose history they are to get all the same.
pub closed spec fn spec_settled_at_once(rooms: Seq<ListedRoom>, already_in: Seq<u64>) -> Seq<u64> {
    already_in.filter(|room: u64| !rooms.contains(ListedRoom { room, ticked: true }))
}

/// HA-6, HA-7. The notes once an invitation went out, with its key, or why it is
/// not noted. An older note of the same person and space is over either way.
pub closed spec fn spec_invited(
    m: NotesModel,
    now_ms: u64,
    new: Invitation,
    rooms: Seq<ListedRoom>,
    already_in: Seq<u64>,
) -> (NotesModel, Result<u64, NotNoted>) {
    let aged = spec_aged(m, now_ms);
    let before = spec_tidied(
        NotesModel {
            notes: aged.notes.filter(
                |note: Note| !(note.person == new.person && note.space == new.space),
            ),
            ..aged
        },
    );
    if rooms.len() > MOST_ROOMS {
        (before, Err(NotNoted::TooManyRooms))
    } else if spec_twice(rooms) {
        (before, Err(NotNoted::RoomTwice))
    } else if m.next == u64::MAX || before.settled.len() + already_in.len() > MOST_SETTLED {
        (before, Err(NotNoted::Full))
    } else {
        match spec_with_place(before) {
            None => (before, Err(NotNoted::Full)),
            Some(place) => (
                NotesModel {
                    next: (m.next + 1) as u64,
                    notes: place.notes.push(
                        Note {
                            key: m.next,
                            person: new.person,
                            space: new.space,
                            identity: new.identity,
                            after_join: new.after_join,
                            invited_ms: now_ms,
                            joined: false,
                        },
                    ),
                    rooms: place.rooms + rooms.map_values(
                        |room: ListedRoom|
                            RoomNote {
                                note: m.next,
                                room: room.room,
                                stage: if room.ticked {
                                    RoomStage::ToSend
                                } else {
                                    RoomStage::NotTicked
                                },
                            },
                    ),
                    settled: spec_with_settled(
                        place.settled,
                        new.person,
                        spec_settled_at_once(rooms, already_in),
                    ),
                    went: place.went,
                },
                Ok(m.next),
            ),
        }
    }
}

/// HA-9. Whether an upload of a room, sent to these notes' people, is of this
/// room of a note. One whose seven days ended while the messages were under way
/// went all the same.
pub closed spec fn spec_goes_to(room: u64, to: Seq<u64>, of: RoomNote) -> bool {
    of.room == room && (of.stage is ToSend || of.stage is Missed) && to.contains(of.note)
}

/// HA-9. The notes once an upload of a room went to the people of these notes.
/// Where there is no place for its sessions, it is noted without them.
pub closed spec fn spec_sent_ahead(
    m: NotesModel,
    now_ms: u64,
    room: u64,
    to: Seq<u64>,
    sessions: Seq<u64>,
) -> NotesModel {
    let aged = spec_aged(m, now_ms);
    let place = aged.went.len() + sessions.len() <= MOST_WENT && m.next < u64::MAX;
    let upload = if place {
        Some(m.next)
    } else {
        None
    };
    if exists|i: int|
        0 <= i < aged.rooms.len() && spec_goes_to(room, to, #[trigger] aged.rooms[i]) {
        NotesModel {
            next: if place {
                (m.next + 1) as u64
            } else {
                m.next
            },
            notes: aged.notes,
            rooms: aged.rooms.map_values(
                |of: RoomNote|
                    if spec_goes_to(room, to, of) {
                        RoomNote { stage: RoomStage::Sent { upload, at_ms: now_ms }, ..of }
                    } else {
                        of
                    },
            ),
            settled: aged.settled,
            went: if place {
                aged.went + sessions.map_values(|session: u64| Went { upload: m.next, session })
            } else {
                aged.went
            },
        }
    } else {
        aged
    }
}

/// HA-10. Whether an upload of a room went to a person, `None` for one whose
/// sessions were not noted.
pub closed spec fn spec_had(m: NotesModel, person: u64, room: u64, upload: Option<u64>) -> bool {
    exists|i: int|
        {
            &&& 0 <= i < m.rooms.len()
            &&& (#[trigger] m.rooms[i]).room == room
            &&& m.rooms[i].stage matches RoomStage::Sent { upload: is, .. } && is == upload
            &&& spec_note_of(m.notes, m.rooms[i].note, person)
        }
}

/// HA-10. Whether a session that the account holds may be shared for a room and did
/// not go to a person, as far as the notes can tell.
pub closed spec fn spec_is_missing(m: NotesModel, person: u64, room: u64, held: Held) -> bool {
    &&& held.of.room == room
    &&& held.of.shareable
    &&& !spec_had(m, person, room, None)
    &&& !exists|k: int|
        0 <= k < m.went.len() && (#[trigger] m.went[k]).session == held.session && spec_had(
            m,
            person,
            room,
            Some(m.went[k].upload),
        )
}

/// HA-10. The places of the sessions that are missing.
pub closed spec fn spec_missing(m: NotesModel, person: u64, room: u64, held: Seq<Held>) -> Seq<int>
    decreases held.len(),
{
    if held.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_missing(m, person, room, held.drop_last());
        if spec_is_missing(m, person, room, held.last()) {
            before.push(held.len() - 1)
        } else {
            before
        }
    }
}

/// HA-11. The notes once a person is in a room. It is settled where the keys that the
/// account holds are known and nothing of them is missing. What is still to go along
/// with the invitation goes all the same.
pub closed spec fn spec_joined_room(
    m: NotesModel,
    now_ms: u64,
    person: u64,
    room: u64,
    held: Option<Seq<Held>>,
) -> NotesModel {
    let aged = spec_aged(m, now_ms);
    spec_tidied(
        match held {
            Some(held) if spec_missing(aged, person, room, held).len() == 0 => spec_settle(
                aged,
                person,
                room,
                false,
            ),
            _ => aged,
        },
    )
}

/// A list that the shell may not have read.
pub closed spec fn spec_read(held: Option<&[Held]>) -> Option<Seq<Held>> {
    match held {
        Some(held) => Some(held@),
        None => None,
    }
}

/// HA-6, HA-7, HA-15. The notes are such as an account may have: the keys ascend
/// and lie below the counter, no person has two notes for one space, each room
/// belongs to a note, stands in the notes' order and is named once in it, and no
/// list is longer than it may be.
pub closed spec fn spec_sound(m: NotesModel) -> bool {
    &&& m.notes.len() <= 1024
    &&& m.settled.len() <= 65_536
    &&& m.went.len() <= 1_000_000
    &&& forall|i: int, j: int|
        0 <= i < j < m.notes.len() ==> (#[trigger] m.notes[i]).key < (#[trigger] m.notes[j]).key
    &&& forall|i: int| 0 <= i < m.notes.len() ==> (#[trigger] m.notes[i]).key < m.next
    &&& forall|i: int, j: int|
        0 <= i < j < m.notes.len() ==> !((#[trigger] m.notes[i]).person == (
        #[trigger] m.notes[j]).person && m.notes[i].space == m.notes[j].space)
    &&& forall|i: int| 0 <= i < m.rooms.len() ==> spec_noted(m.notes, (#[trigger] m.rooms[i]).note)
    &&& forall|i: int, j: int|
        0 <= i < j < m.rooms.len() ==> (#[trigger] m.rooms[i]).note <= (#[trigger] m.rooms[j]).note
            && !(m.rooms[i].note == m.rooms[j].note && m.rooms[i].room == m.rooms[j].room)
    &&& forall|i: int, j: int|
        0 <= i && j == i + 200 && j < m.rooms.len() ==> (#[trigger] m.rooms[i]).note != (
        #[trigger] m.rooms[j]).note
    &&& forall|i: int|
        0 <= i < m.rooms.len() ==> ((#[trigger] m.rooms[i]).stage matches RoomStage::Sent {
            upload: Some(upload),
            ..
        } ==> upload < m.next)
    &&& forall|i: int|
        0 <= i < m.settled.len() ==> spec_known(m.notes, (#[trigger] m.settled[i]).person)
    &&& forall|i: int| 0 <= i < m.went.len() ==> spec_used(m.rooms, (#[trigger] m.went[i]).upload)
}

// ---------------------------------------------------------------------------
// Whether keys go.
// ---------------------------------------------------------------------------
/// When keys are to go without another question.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Occasion {
    /// Along with the invitation, or once kyubi runs again.
    Ahead,
    /// The person is in the room, and the account sees that.
    TheyJoined,
    /// The user is sending a message in the room, and the person is in it.
    UserWrites,
}

/// What is known when keys are to go without another question, all of it read for
/// this call.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AheadFacts {
    /// What component 186 asks of the room, the person and the account.
    /// `their_membership` is the person's of the room, as it is. `sessions` is how
    /// many would go: all that may be shared, and after a joining those that are
    /// missing ([`Notes::missing`]). `yes` and `same_name` are not looked at: the
    /// user said yes on the invitation, which named the person.
    pub share: ShareFacts,
    /// The account's membership of the space of the note.
    pub own_in_space: Option<Membership>,
    /// The person's membership of the space of the note.
    pub in_space: Option<Membership>,
    /// The person's identity key now, `None` where there is none.
    pub identity: Option<u64>,
    /// The account ignores the person.
    pub ignored: bool,
    /// The space of the note lists the room.
    pub listed: bool,
}

/// Why no keys go. Where several hold, the first of this list is told.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AheadRefusal {
    /// There is no such note of this person: the invitation was declined or taken
    /// back, another account's stands in its place or was the one they joined by, the
    /// person left, or the note ended or is a year old.
    NoNote,
    /// The room is not ticked on the invitation, or its sending was stopped.
    NotTicked,
    /// It is done: along with the invitation the room's keys went before, and after
    /// a joining nothing more goes to this person for this room.
    Done,
    /// The room did not go along with the invitation, and can't any more: seven days
    /// are over, or it was given up ([`NotesInput::CannotGo`]).
    Missed,
    /// The user did not choose that keys go on this occasion, or stopped the
    /// invitation's sending since.
    NotChosen,
    /// By this computer's clock the invitation is still to come, so the clock was set
    /// back. Nothing is written down for it, and once the clock is right it goes on.
    ClockBehind,
    /// The person is not in the space, or the account is not. Along with the
    /// invitation it is enough that the person is invited.
    NotInSpace,
    /// The room does not let in the members of the space, or, along with the
    /// invitation, the space does not list it.
    NotOfSpace,
    /// The person was banned from the room.
    Banned,
    /// The account ignores the person.
    Ignored,
    /// The person's identity is not the one they had at the invitation.
    OtherIdentity,
    /// A share by hand would be refused for this reason.
    Share(ShareRefusal),
    /// A share by hand would have to say something unusual first: the person's
    /// identity is another one than kyubi first saw. Nobody is asked here, so
    /// nothing goes.
    AsksFirst,
}

/// What an [`AheadPermit`] names.
pub ghost struct AheadPermitModel {
    /// The note.
    pub note: u64,
    /// The room whose keys may go.
    pub room: u64,
    /// The person they may go to.
    pub person: u64,
    /// The occasion they go on.
    pub occasion: Occasion,
    /// The person's identity key at the invitation.
    pub identity: u64,
    /// How the user knew the person at the judgement.
    pub known_as: KnownAs,
}

/// What a permit was issued under.
pub ghost struct AheadIssued {
    /// The notes.
    pub notes: NotesModel,
    /// When, by this computer's clock, in milliseconds.
    pub now_ms: u64,
    /// The note.
    pub note: u64,
    /// The occasion.
    pub occasion: Occasion,
    /// The facts.
    pub facts: AheadFacts,
    /// Who may join the room.
    pub door: Door,
    /// The person's devices.
    pub devices: Seq<TheirDevice>,
}

/// The note with a key, if there is one.
pub closed spec fn spec_note(notes: Seq<Note>, key: u64) -> Option<Note>
    decreases notes.len(),
{
    if notes.len() == 0 {
        None
    } else if notes.last().key == key {
        Some(notes.last())
    } else {
        spec_note(notes.drop_last(), key)
    }
}

/// How far a room of a note is, `None` where its list does not have it.
pub closed spec fn spec_stage(rooms: Seq<RoomNote>, note: u64, room: u64) -> Option<RoomStage>
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        None
    } else if rooms.last().note == note && rooms.last().room == room {
        Some(rooms.last().stage)
    } else {
        spec_stage(rooms.drop_last(), note, room)
    }
}

/// HA-14. Whether the user chose that keys go on an occasion.
pub closed spec fn spec_chosen(occasion: Occasion, after_join: AfterJoin) -> bool {
    match occasion {
        Occasion::Ahead => true,
        Occasion::TheyJoined => after_join is WhenTheyJoin,
        Occasion::UserWrites => after_join is WithMyNextMessage,
    }
}

/// HA-3, HA-5, HA-14. What the notes alone say against the keys of a room going to a
/// person on an occasion, at a time.
pub closed spec fn spec_note_refusal(
    m: NotesModel,
    now_ms: u64,
    note: u64,
    person: u64,
    room: u64,
    occasion: Occasion,
) -> Option<AheadRefusal> {
    let ahead = occasion is Ahead;
    match spec_note(m.notes, note) {
        Some(of) if of.person == person && now_ms < of.invited_ms + NOTE_LASTS_MS => {
            match spec_stage(m.rooms, note, room) {
                None | Some(RoomStage::NotTicked) => Some(AheadRefusal::NotTicked),
                Some(stage) => if ahead && stage is Sent || !ahead && m.settled.contains(
                    Settled { person, room },
                ) {
                    Some(AheadRefusal::Done)
                } else if ahead && (stage is Missed || now_ms >= of.invited_ms + AHEAD_MS) {
                    Some(AheadRefusal::Missed)
                } else if !spec_chosen(occasion, of.after_join) {
                    Some(AheadRefusal::NotChosen)
                } else if now_ms < of.invited_ms {
                    Some(AheadRefusal::ClockBehind)
                } else {
                    None
                },
            }
        },
        _ => Some(AheadRefusal::NoNote),
    }
}

/// HA-3, HA-14. What stands against the keys of a room going without another
/// question, before component 186 is asked.
pub closed spec fn spec_own_refusal(
    m: NotesModel,
    now_ms: u64,
    note: u64,
    occasion: Occasion,
    facts: AheadFacts,
    door: Door,
) -> Option<AheadRefusal> {
    let ahead = occasion is Ahead;
    match (
        spec_note_refusal(m, now_ms, note, facts.share.person, facts.share.room, occasion),
        spec_note(m.notes, note),
    ) {
        (Some(why), _) => Some(why),
        (None, Some(of)) => if facts.own_in_space != Some(Membership::Joined) || !(facts.in_space
            == Some(Membership::Joined) && (ahead || of.joined) || ahead && facts.in_space == Some(
            Membership::Invited,
        )) {
            Some(AheadRefusal::NotInSpace)
        } else if !spec_lets_in(door, of.space) || ahead && !facts.listed {
            Some(AheadRefusal::NotOfSpace)
        } else if facts.share.their_membership == Some(Membership::Banned) {
            Some(AheadRefusal::Banned)
        } else if facts.ignored {
            Some(AheadRefusal::Ignored)
        } else if facts.identity != Some(of.identity) {
            Some(AheadRefusal::OtherIdentity)
        } else {
            None
        },
        (None, None) => Some(AheadRefusal::NoNote),
    }
}

/// HA-4. What `share_history` is asked: the facts as they are, but that along with
/// the invitation the person counts as in the room, and with a yes that skips the
/// question, which covers no replaced identity.
pub closed spec fn spec_asked(occasion: Occasion, facts: AheadFacts) -> ShareFacts {
    ShareFacts {
        their_membership: if occasion is Ahead {
            Some(Membership::Joined)
        } else {
            facts.share.their_membership
        },
        same_name: Some(false),
        yes: ShareYes::Skipped,
        ..facts.share
    }
}

/// HA-4. All that component 186 wants of a share that asks nothing, but for the
/// person's membership.
pub closed spec fn spec_share_by_hand_goes(facts: ShareFacts, devices: Seq<TheirDevice>) -> bool {
    &&& facts.whose is Other
    &&& facts.membership == Some(Membership::Joined)
    &&& facts.encrypted == Some(true)
    &&& facts.visibility is Shared || facts.visibility is WorldReadable
    &&& facts.signing is DeviceSigned
    &&& facts.identity is Verified || facts.identity is NotVerified && !(facts.send_to is Verified)
    &&& exists|i: int|
        0 <= i < devices.len() && (#[trigger] devices[i]).signed && !devices[i].blocked
    &&& facts.sessions > 0
}

/// HA-3, HA-4, HA-14. Whether the keys go.
pub closed spec fn spec_goes(issued: AheadIssued) -> bool {
    &&& spec_own_refusal(
        issued.notes,
        issued.now_ms,
        issued.note,
        issued.occasion,
        issued.facts,
        issued.door,
    ) is None
    &&& spec_share_by_hand_goes(issued.facts.share, issued.devices)
    &&& issued.occasion is Ahead || issued.facts.share.their_membership == Some(Membership::Joined)
}

/// HA-5. Whether the notes still let the keys go that a permit was given for.
pub closed spec fn spec_still_goes(permit: AheadPermitModel, m: NotesModel, now_ms: u64) -> bool {
    &&& spec_note_refusal(
        m,
        now_ms,
        permit.note,
        permit.person,
        permit.room,
        permit.occasion,
    ) is None
    &&& spec_note(m.notes, permit.note) matches Some(of) && of.identity == permit.identity
}

/// HA-5. Whether a device gets the file's key by a permit that notes this identity
/// key and says that the user knew the person so, with the notes as they are now.
pub closed spec fn spec_gets(
    permit: AheadPermitModel,
    m: NotesModel,
    now_ms: u64,
    key: Option<u64>,
    identity: PersonIdentity,
    send_to: SendTo,
    device: TheirDevice,
) -> bool {
    &&& spec_still_goes(permit, m, now_ms)
    &&& key == Some(permit.identity)
    &&& match identity {
        PersonIdentity::Verified => true,
        PersonIdentity::NotVerified => !(permit.known_as is Verified) && !(send_to is Verified),
        _ => false,
    }
    &&& device.signed && !device.blocked
}

/// The permission to send one person the keys of one room without another
/// question. Its fields are private and it cannot be copied: only
/// [`Notes::may_go`] makes one, and the call that sends the file's key takes it by
/// value (HA-5). It holds the [`SharePermit`] that component 186 gave for the same
/// facts and gives it to nobody.
pub struct AheadPermit {
    /// What component 186 says to it.
    share: SharePermit,
    /// The note.
    note: u64,
    /// The occasion the keys go on.
    occasion: Occasion,
    /// The person's identity key at the invitation.
    identity: u64,
    /// What it was issued under. Ghost state, erased from the built code.
    _issued: Ghost<AheadIssued>,
}

impl View for AheadPermit {
    type V = AheadPermitModel;

    closed spec fn view(&self) -> AheadPermitModel {
        AheadPermitModel {
            note: self.note,
            room: self.share@.room,
            person: self.share@.person,
            occasion: self.occasion,
            identity: self.identity,
            known_as: self.share@.known_as,
        }
    }
}

impl AheadPermit {
    /// What this permit was issued under.
    pub closed spec fn issued_under(self) -> AheadIssued {
        self._issued@
    }

    /// HA-5. The permit is for the room and the person that were judged, of a note
    /// with the identity they have, and what it was issued under lets the keys go.
    #[verifier::type_invariant]
    spec fn issued_for_this_share(self) -> bool {
        &&& spec_goes(self._issued@)
        &&& self@.note == self._issued@.note
        &&& self@.room == self._issued@.facts.share.room
        &&& self@.person == self._issued@.facts.share.person
        &&& self@.occasion == self._issued@.occasion
        &&& self._issued@.facts.identity == Some(self@.identity)
        &&& !(self@.known_as is Replaced)
    }

    /// The note whose invitation the keys go along with.
    pub fn note(&self) -> (note: u64)
        ensures
            note == self@.note,
            spec_goes(self.issued_under()),
    {
        proof {
            use_type_invariant(self);
        }
        self.note
    }

    /// The room whose keys may go. The call that takes the permit puts the sessions
    /// of this room in the file, by
    /// [`session_goes`](crate::history_share::session_goes).
    pub fn room(&self) -> (room: u64)
        ensures
            room == self@.room,
            spec_goes(self.issued_under()),
    {
        proof {
            use_type_invariant(self);
        }
        self.share.room()
    }

    /// The person they may go to.
    pub fn person(&self) -> (person: u64)
        ensures
            person == self@.person,
            spec_goes(self.issued_under()),
    {
        proof {
            use_type_invariant(self);
        }
        self.share.person()
    }

    /// Decides whether one of the person's devices gets the key of the file. The
    /// shell asks it for each device, with the account's notes, the time and the
    /// identity as they are then.
    ///
    /// - HA-5: only while the notes still let the keys go: the note is there, of this
    ///   person with this identity and less than a year old, and the room is still to
    ///   go along, within the seven days, or after a joining is ticked and not settled.
    ///   While the clock says that the invitation is still to come, no device gets it.
    ///   So what the user or the person ended between the judgement and this call keeps
    ///   the key here.
    /// - HA-5: only while the person's identity key is the one of the invitation, and
    ///   then as a permit of component 186 has it: a device that this identity
    ///   signed and the user did not block, under `verified-devices` only of
    ///   somebody the user verified, and none of a person whom the user knows less
    ///   well now than at the judgement. No device of a person whose identity is
    ///   replaced gets it.
    /// - HA-17: the function has no precondition and never panics.
    pub fn device_gets(
        &self,
        notes: &Notes,
        now_ms: u64,
        key: Option<u64>,
        identity: PersonIdentity,
        send_to: SendTo,
        device: TheirDevice,
    ) -> (gets: bool)
        ensures
            gets == spec_gets(self@, notes@, now_ms, key, identity, send_to, device),
            // HA-5.
            gets <==> {
                // The note is there, and the room still goes on this occasion.
                &&& exists|i: int, j: int|
                    {
                        let of = notes@.notes[i];
                        let room = notes@.rooms[j];
                        &&& 0 <= i < notes@.notes.len()
                        &&& 0 <= j < notes@.rooms.len()
                        &&& (#[trigger] notes@.notes[i]).key == self@.note
                        &&& of.person == self@.person
                        &&& of.identity == self@.identity
                        &&& of.invited_ms <= now_ms
                        &&& (#[trigger] notes@.rooms[j]).note == self@.note
                        &&& room.room == self@.room
                        &&& match self@.occasion {
                            Occasion::Ahead => {
                                &&& room.stage == RoomStage::ToSend
                                &&& now_ms < of.invited_ms + 604_800_000
                            },
                            Occasion::TheyJoined | Occasion::UserWrites => {
                                &&& room.stage != RoomStage::NotTicked
                                &&& now_ms < of.invited_ms + 31_536_000_000
                                &&& of.after_join == if self@.occasion == Occasion::TheyJoined {
                                    AfterJoin::WhenTheyJoin
                                } else {
                                    AfterJoin::WithMyNextMessage
                                }
                                &&& !notes@.settled.contains(
                                    Settled { person: self@.person, room: self@.room },
                                )
                            },
                        }
                    }
                &&& key == Some(self@.identity)
                &&& device.signed
                &&& !device.blocked
                &&& identity == PersonIdentity::Verified || (identity == PersonIdentity::NotVerified
                    && self@.known_as != KnownAs::Verified && send_to != SendTo::Verified)
            },
    {
        proof {
            use_type_invariant(self);
            use_type_invariant(notes);
            lemma_places(notes@, self.note, self@.room);
        }
        if !matches!(key, Some(key) if key == self.identity) || !self.share.device_gets(
            identity,
            send_to,
            device,
        ) {
            return false;
        }
        match note_of(&notes.lists.notes, self.note) {
            Some(of) if of.identity == self.identity => note_refusal(
                &notes.lists,
                now_ms,
                self.note,
                self.share.person(),
                self.share.room(),
                self.occasion,
            ).is_none(),
            _ => false,
        }
    }
}

/// Whether some time is over: `lasts` milliseconds from `from` on, their last moment
/// not among them. It never overflows.
fn is_over(now_ms: u64, from: u64, lasts: u64) -> (over: bool)
    ensures
        over == (now_ms >= from + lasts),
{
    now_ms >= from && now_ms - from >= lasts
}

/// Where the note with a key stands. The keys ascend, so it is looked up by halves.
fn place_of_note(notes: &[Note], key: u64) -> (place: Option<usize>)
    requires
        spec_ascend(notes@),
    ensures
        place matches Some(i) ==> i < notes@.len() && notes@[i as int].key == key,
        place is None ==> forall|i: int|
            0 <= i < notes@.len() ==> (#[trigger] notes@[i]).key != key,
{
    let mut low: usize = 0;
    let mut high: usize = notes.len();
    while low < high
        invariant
            low <= high <= notes@.len(),
            spec_ascend(notes@),
            forall|i: int| 0 <= i < low ==> (#[trigger] notes@[i]).key < key,
            forall|i: int| high <= i < notes@.len() ==> (#[trigger] notes@[i]).key > key,
        decreases high - low,
    {
        let middle = low + (high - low) / 2;
        let there = notes[middle].key;
        if there == key {
            return Some(middle);
        }
        if there < key {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    None
}

/// The note with a key, if there is one.
fn note_of(notes: &[Note], key: u64) -> (note: Option<Note>)
    requires
        spec_ascend(notes@),
    ensures
        note == spec_note(notes@, key),
{
    let place = place_of_note(notes, key);
    proof {
        match place {
            Some(i) => {
                lemma_note_at(notes@, i as int);
            },
            None => {
                lemma_no_note(notes@, key);
            },
        }
    }
    let i = place?;
    Some(notes[i])
}

/// How far a room of a note is, `None` where its list does not have it. The rooms stand
/// in the notes' order, so a note's are looked up by halves, and there are 200 at most.
fn stage_of(rooms: &[RoomNote], note: u64, room: u64) -> (stage: Option<RoomStage>)
    requires
        spec_in_order(rooms@),
    ensures
        stage == spec_stage(rooms@, note, room),
{
    let mut low: usize = 0;
    let mut high: usize = rooms.len();
    while low < high
        invariant
            low <= high <= rooms@.len(),
            spec_in_order(rooms@),
            forall|i: int| 0 <= i < low ==> (#[trigger] rooms@[i]).note < note,
            forall|i: int| high <= i < rooms@.len() ==> (#[trigger] rooms@[i]).note >= note,
        decreases high - low,
    {
        let middle = low + (high - low) / 2;
        if rooms[middle].note < note {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    let mut i: usize = low;
    while i < rooms.len() && rooms[i].note == note
        invariant
            i <= rooms@.len(),
            spec_in_order(rooms@),
            forall|k: int|
                0 <= k < i ==> !((#[trigger] rooms@[k]).note == note && rooms@[k].room == room),
            forall|k: int| i <= k < rooms@.len() ==> (#[trigger] rooms@[k]).note >= note,
        ensures
            i <= rooms@.len(),
            forall|k: int|
                0 <= k < i ==> !((#[trigger] rooms@[k]).note == note && rooms@[k].room == room),
            i < rooms@.len() ==> rooms@[i as int].note > note,
        decreases rooms@.len() - i,
    {
        if rooms[i].room == room {
            proof {
                lemma_stage_at(rooms@, i as int);
            }
            return Some(rooms[i].stage);
        }
        i += 1;
    }
    proof {
        lemma_stage(rooms@, note, room);
    }
    None
}

/// HA-12. Whether a person and a room are settled.
fn is_settled(settled: &[Settled], person: u64, room: u64) -> (is_settled: bool)
    ensures
        is_settled == settled@.contains(Settled { person, room }),
{
    let mut i: usize = 0;
    while i < settled.len()
        invariant
            i <= settled@.len(),
            forall|k: int| 0 <= k < i ==> settled@[k] != (Settled { person, room }),
        decreases settled@.len() - i,
    {
        if settled[i].person == person && settled[i].room == room {
            return true;
        }
        i += 1;
    }
    false
}

/// HA-3, HA-5, HA-14. What the notes alone say against the keys of a room going to a
/// person on an occasion, at a time.
fn note_refusal(
    lists: &SavedNotes,
    now_ms: u64,
    note: u64,
    person: u64,
    room: u64,
    occasion: Occasion,
) -> (why: Option<AheadRefusal>)
    requires
        spec_sound(lists@),
    ensures
        why == spec_note_refusal(lists@, now_ms, note, person, room, occasion),
{
    let of = match note_of(&lists.notes, note) {
        Some(of) if of.person == person && !is_over(now_ms, of.invited_ms, NOTE_LASTS_MS) => of,
        _ => return Some(AheadRefusal::NoNote),
    };
    let stage = match stage_of(&lists.rooms, note, room) {
        None | Some(RoomStage::NotTicked) => return Some(AheadRefusal::NotTicked),
        Some(stage) => stage,
    };
    let chosen = match occasion {
        Occasion::Ahead => {
            if matches!(stage, RoomStage::Sent { .. }) {
                return Some(AheadRefusal::Done);
            }
            if matches!(stage, RoomStage::Missed) || is_over(now_ms, of.invited_ms, AHEAD_MS) {
                return Some(AheadRefusal::Missed);
            }
            true
        },
        Occasion::TheyJoined => matches!(of.after_join, AfterJoin::WhenTheyJoin),
        Occasion::UserWrites => matches!(of.after_join, AfterJoin::WithMyNextMessage),
    };
    if !matches!(occasion, Occasion::Ahead) && is_settled(&lists.settled, person, room) {
        Some(AheadRefusal::Done)
    } else if !chosen {
        Some(AheadRefusal::NotChosen)
    } else if now_ms < of.invited_ms {
        Some(AheadRefusal::ClockBehind)
    } else {
        None
    }
}

/// HA-3, HA-14. What stands against the keys of a room going without another
/// question, before component 186 is asked.
fn own_refusal(
    lists: &SavedNotes,
    now_ms: u64,
    note: u64,
    occasion: Occasion,
    facts: AheadFacts,
    door: &Door,
) -> (why: Option<AheadRefusal>)
    requires
        spec_sound(lists@),
    ensures
        why == spec_own_refusal(lists@, now_ms, note, occasion, facts, *door),
{
    let refusal = note_refusal(lists, now_ms, note, facts.share.person, facts.share.room, occasion);
    if refusal.is_some() {
        return refusal;
    }
    let Some(of) = note_of(&lists.notes, note) else {
        return Some(AheadRefusal::NoNote);
    };
    let ahead = matches!(occasion, Occasion::Ahead);
    let in_space = match facts.in_space {
        Some(Membership::Joined) => ahead || of.joined,
        Some(Membership::Invited) => ahead,
        _ => false,
    };
    if !in_space || !matches!(facts.own_in_space, Some(Membership::Joined)) {
        Some(AheadRefusal::NotInSpace)
    } else if ahead && !facts.listed || !lets_in(door, of.space) {
        Some(AheadRefusal::NotOfSpace)
    } else if matches!(facts.share.their_membership, Some(Membership::Banned)) {
        Some(AheadRefusal::Banned)
    } else if facts.ignored {
        Some(AheadRefusal::Ignored)
    } else if !matches!(facts.identity, Some(identity) if identity == of.identity) {
        Some(AheadRefusal::OtherIdentity)
    } else {
        None
    }
}

/// What a wish to send keys without another question leads to. It is not `Copy`
/// and not `Clone`, since it may carry a permit.
pub enum AheadAnswer {
    /// Nothing goes.
    Refused(AheadRefusal),
    /// The keys go.
    Go(AheadPermit),
}

// ---------------------------------------------------------------------------
// The notice.
// ---------------------------------------------------------------------------
/// What is known of the room whose timeline is on screen.
pub struct RoomNow {
    /// The room.
    pub room: u64,
    /// The account's membership of it.
    pub membership: Option<Membership>,
    /// Whether it is encrypted, `None` while that is not known.
    pub encrypted: Option<bool>,
    /// Who may read its history.
    pub visibility: HistoryVisibility,
    /// Who may join it by themselves.
    pub door: Door,
}

/// What is known of the person of one note, read anew for the notice.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PersonNow {
    /// The note.
    pub note: u64,
    /// Who the person is to the account (KV-13).
    pub whose: PartyKind,
    /// The account ignores them.
    pub ignored: bool,
    /// The account's membership of the space of the note.
    pub own_in_space: Option<Membership>,
    /// The person's membership of that space.
    pub in_space: Option<Membership>,
    /// The person's membership of the room.
    pub in_room: Option<Membership>,
    /// Their identity key, `None` where there is none.
    pub key: Option<u64>,
    /// Their identity.
    pub identity: PersonIdentity,
}

/// One person of the notice.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Lacking {
    /// The note that names them.
    pub note: u64,
    /// The person.
    pub person: u64,
    /// The space they were invited to.
    pub space: u64,
    /// How many sessions did not go to them.
    pub sessions: usize,
    /// When keys of the room last went to them ahead. `None` where nothing at all
    /// went: the notice speaks of all older messages then.
    pub last_ms: Option<u64>,
}

/// HA-13. The later of two times, where there are any.
pub closed spec fn spec_later(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    match (a, b) {
        (None, other) | (other, None) => other,
        (Some(x), Some(y)) => Some(
            if x >= y {
                x
            } else {
                y
            },
        ),
    }
}

/// HA-13. When keys of a room last went ahead to a person, going over `rooms`.
pub closed spec fn spec_last(
    notes: Seq<Note>,
    rooms: Seq<RoomNote>,
    person: u64,
    room: u64,
) -> (last: Option<u64>)
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        None
    } else {
        let one = rooms.last();
        let before = spec_last(notes, rooms.drop_last(), person, room);
        match one.stage {
            RoomStage::Sent { at_ms, .. } if one.room == room && spec_note_of(
                notes,
                one.note,
                person,
            ) => spec_later(before, Some(at_ms)),
            _ => before,
        }
    }
}

/// The facts of a note: the first there are.
pub closed spec fn spec_now(people: Seq<PersonNow>, note: u64) -> Option<PersonNow>
    decreases people.len(),
{
    if people.len() == 0 {
        None
    } else {
        match spec_now(people.drop_last(), note) {
            Some(now) => Some(now),
            None => if people.last().note == note {
                Some(people.last())
            } else {
                None
            },
        }
    }
}

/// HA-13. Whether a room's older messages can be shared at all as things stand.
pub closed spec fn spec_open_room(now: RoomNow) -> bool {
    &&& now.membership == Some(Membership::Joined)
    &&& now.encrypted == Some(true)
    &&& now.visibility is Shared || now.visibility is WorldReadable
}

/// HA-13. Whether the notice asks about a room for a note at a time, by what the user
/// chose: a ticked room, or another that lets in the space's members; but not where the
/// keys are to go without a question, along with the invitation while they still can,
/// or after the joining. They do not once the room lets in the space no more. While the
/// clock is behind the invitation nothing goes along with it, so it is asked about.
/// After "never" nothing is asked.
pub closed spec fn spec_asks(
    note: Note,
    now_ms: u64,
    stage: Option<RoomStage>,
    lets_in: bool,
) -> bool {
    let ticked = stage matches Some(stage) && !(stage is NotTicked);
    let ahead = stage == Some(RoomStage::ToSend) && note.invited_ms <= now_ms && now_ms
        < note.invited_ms + AHEAD_MS;
    let goes = lets_in && (ahead || ticked && (note.after_join is WhenTheyJoin
        || note.after_join is WithMyNextMessage));
    !(note.after_join is Never) && (ticked || lets_in) && !goes
}

/// HA-13. Whether the notice of a room names the person of a note.
pub closed spec fn spec_lacks(
    m: NotesModel,
    now_ms: u64,
    now: RoomNow,
    note: Note,
    person: PersonNow,
    held: Seq<Held>,
) -> bool {
    &&& note.joined
    &&& now_ms < note.invited_ms + NOTE_LASTS_MS
    &&& person.own_in_space == Some(Membership::Joined)
    &&& person.in_space == Some(Membership::Joined)
    &&& person.in_room == Some(Membership::Joined)
    &&& person.whose is Other
    &&& !person.ignored
    &&& person.key == Some(note.identity)
    &&& person.identity is Verified || person.identity is NotVerified
    &&& spec_asks(
        note,
        now_ms,
        spec_stage(m.rooms, note.key, now.room),
        spec_lets_in(now.door, note.space),
    )
    &&& !m.settled.contains(Settled { person: note.person, room: now.room })
    &&& spec_missing(m, note.person, now.room, held).len() > 0
}

/// Whether a person is among those of the notice.
pub closed spec fn spec_named(shown: Seq<Lacking>, person: u64) -> bool {
    exists|i: int| 0 <= i < shown.len() && (#[trigger] shown[i]).person == person
}

/// HA-13. The people of the notice, going over the first `n` notes.
pub closed spec fn spec_shown(
    m: NotesModel,
    now_ms: u64,
    now: RoomNow,
    people: Seq<PersonNow>,
    held: Seq<Held>,
    n: int,
) -> Seq<Lacking>
    decreases n,
{
    if n <= 0 {
        Seq::empty()
    } else {
        let before = spec_shown(m, now_ms, now, people, held, n - 1);
        let note = m.notes[n - 1];
        match spec_now(people, note.key) {
            Some(person) if spec_open_room(now) && spec_lacks(m, now_ms, now, note, person, held)
                && !spec_named(before, note.person) => before.push(
                Lacking {
                    note: note.key,
                    person: note.person,
                    space: note.space,
                    sessions: spec_missing(m, note.person, now.room, held).len() as usize,
                    last_ms: spec_last(m.notes, m.rooms, note.person, now.room),
                },
            ),
            _ => before,
        }
    }
}

// ---------------------------------------------------------------------------
// The notes a second time: who and what is in the lists before and after.
// ---------------------------------------------------------------------------
/// HA-3. Whether a room was among those from before as it is now, but that one which
/// was still to go counts as missed from the end of its seven days on.
pub closed spec fn spec_as_was(before: NotesModel, now_ms: u64, r: RoomNote) -> bool {
    let week_over = exists|i: int|
        0 <= i < before.notes.len() && (#[trigger] before.notes[i]).key == r.note && now_ms
            >= before.notes[i].invited_ms + 604_800_000;
    ||| before.rooms.contains(r) && !(r.stage is ToSend && week_over)
    ||| r.stage is Missed && week_over && before.rooms.contains(
        RoomNote { stage: RoomStage::ToSend, ..r },
    )
}

/// Whether a room was among those from before, ticked and not gone.
pub closed spec fn spec_was_to_go(before: NotesModel, r: RoomNote) -> bool {
    before.rooms.contains(RoomNote { stage: RoomStage::ToSend, ..r }) || before.rooms.contains(
        RoomNote { stage: RoomStage::Missed, ..r },
    )
}

/// Whether a note was among those from before as it is now, but that its person may
/// have joined the space since.
pub closed spec fn spec_note_as_was(before: NotesModel, n: Note) -> bool {
    before.notes.contains(n) || n.joined && before.notes.contains(Note { joined: false, ..n })
}

/// HA-9. Whether a note that asks was among those from before with an automatic choice.
pub closed spec fn spec_was_automatic(before: NotesModel, n: Note) -> bool {
    n.after_join is Ask && (before.notes.contains(Note { after_join: AfterJoin::WhenTheyJoin, ..n })
        || before.notes.contains(Note { after_join: AfterJoin::WithMyNextMessage, ..n }))
}

/// HA-6, HA-8. Nothing is made up: each note and each room that is there was there
/// before, but that a person joined the space, an automatic choice was stopped, or a
/// room does not go any more; and no note is a year old.
pub closed spec fn spec_nothing_new(before: NotesModel, now_ms: u64, after: NotesModel) -> bool {
    &&& after.next == before.next
    &&& forall|n: Note| #[trigger]
        after.notes.contains(n) ==> {
            &&& now_ms < n.invited_ms + 31_536_000_000
            &&& spec_note_as_was(before, n) || spec_was_automatic(before, n)
        }
    &&& forall|r: RoomNote| #[trigger]
        after.rooms.contains(r) ==> spec_as_was(before, now_ms, r) || (r.stage is NotTicked
            || r.stage is Missed) && spec_was_to_go(before, r)
    &&& forall|w: Went| #[trigger] after.went.contains(w) ==> before.went.contains(w)
}

/// HA-8. Whether the person of a note has every room of it by a time: they joined the
/// space, each room is settled, and none can still go along.
pub closed spec fn spec_has_all(before: NotesModel, now_ms: u64, n: Note) -> bool {
    n.joined && forall|r: RoomNote| #[trigger]
        before.rooms.contains(r) && r.note == n.key ==> before.settled.contains(
            Settled { person: n.person, room: r.room },
        ) && (r.stage == RoomStage::ToSend ==> now_ms >= n.invited_ms + 604_800_000)
}

/// HA-8. A note that is young and not finished before is still there, as it was.
pub closed spec fn spec_stays(before: NotesModel, now_ms: u64, after: NotesModel, n: Note) -> bool {
    before.notes.contains(n) && now_ms < n.invited_ms + 31_536_000_000 && !spec_has_all(
        before,
        now_ms,
        n,
    ) ==> after.notes.contains(n)
}

/// HA-3, HA-8, HA-9, HA-12. What one input does, by who is in the lists.
pub closed spec fn spec_step_in_words(
    before: NotesModel,
    now_ms: u64,
    input: NotesInput,
    after: NotesModel,
) -> bool {
    &&& spec_nothing_new(before, now_ms, after)
    &&& match input {
        NotesInput::Passed => {
            &&& forall|n: Note| #[trigger] after.notes.contains(n) ==> before.notes.contains(n)
            &&& forall|n: Note| #[trigger] spec_stays(before, now_ms, after, n)
            &&& forall|r: RoomNote| #[trigger]
                after.rooms.contains(r) ==> spec_as_was(before, now_ms, r)
        },
        NotesInput::SpaceChanged { person, space, membership, ours } => {
            // Nobody else's invitation, nor this person's to another space, is touched.
            &&& forall|n: Note|
                n.person != person || n.space != space ==> (#[trigger] after.notes.contains(n)
                    ==> before.notes.contains(n)) && spec_stays(before, now_ms, after, n)
            &&& forall|n: Note| #[trigger]
                after.notes.contains(n) && n.person == person && n.space == space ==> {
                    // Declined, taken back, left or banned, or invited by another, whether they
                    // joined by that or not: it is over.
                    &&& ours
                    &&& membership == Membership::Joined || membership == Membership::Invited
                    &&& n.joined <==> membership == Membership::Joined
                }
            &&& forall|n: Note| #[trigger]
                after.notes.contains(n) ==> spec_note_as_was(
                    before,
                    n,
                )
            // They took this account's own invitation: the note says so.
            &&& forall|n: Note|
                {
                    &&& membership == Membership::Joined && ours
                    &&& n.person == person && n.space == space
                    &&& #[trigger] before.notes.contains(n)
                    &&& now_ms < n.invited_ms + 31_536_000_000
                    &&& !spec_has_all(before, now_ms, Note { joined: true, ..n })
                } ==> after.notes.contains(
                    Note { joined: true, ..n },
                )
            // The invitation that stands is this account's own: so does the note.
            &&& forall|n: Note|
                membership == Membership::Invited && ours && !n.joined ==> #[trigger] spec_stays(
                    before,
                    now_ms,
                    after,
                    n,
                )
            &&& forall|r: RoomNote| #[trigger]
                after.rooms.contains(r) ==> spec_as_was(before, now_ms, r)
        },
        NotesInput::NotNow { person, room } | NotesInput::Shared { person, room } => {
            &&& forall|n: Note| #[trigger] after.notes.contains(n) ==> before.notes.contains(n)
            &&& forall|n: Note| #[trigger]
                after.notes.contains(n) && n.person == person ==> {
                    &&& after.settled.contains(Settled { person, room })
                    &&& !after.rooms.contains(
                        RoomNote { note: n.key, room, stage: RoomStage::ToSend },
                    )
                }
                // Other rooms and other people are left as they were.
            &&& forall|p: Settled| #[trigger]
                after.settled.contains(p) ==> before.settled.contains(p) || p == (Settled {
                    person,
                    room,
                })
            &&& forall|n: Note, r: RoomNote| #[trigger]
                after.notes.contains(n) && #[trigger] after.rooms.contains(r) && r.note == n.key
                    && (n.person != person || r.room != room) ==> spec_as_was(before, now_ms, r)
        },
        NotesInput::Stopped { note } => {
            // Nothing of the note goes by itself after a joining any more: it asks, or was
            // never to say anything. Every other note is as it was.
            &&& forall|n: Note| #[trigger]
                after.notes.contains(n) ==> if n.key == note {
                    &&& n.after_join == AfterJoin::Ask || n.after_join == AfterJoin::Never
                    &&& before.notes.contains(n) || spec_was_automatic(before, n)
                } else {
                    before.notes.contains(n)
                }
            &&& forall|n: Note| n.key != note ==> #[trigger] spec_stays(before, now_ms, after, n)
            &&& forall|r: RoomNote| #[trigger]
                after.rooms.contains(r) ==> if r.note == note {
                    r.stage is NotTicked || r.stage is Sent && before.rooms.contains(r)
                } else {
                    spec_as_was(before, now_ms, r)
                }
        },
        NotesInput::CannotGo { note, room } => {
            &&& forall|n: Note| #[trigger] after.notes.contains(n) ==> before.notes.contains(n)
            &&& forall|r: RoomNote| #[trigger]
                after.rooms.contains(r) ==> if r.note == note && r.room == room {
                    // It was to go and is missed, or is as it was.
                    !(r.stage is ToSend) && (before.rooms.contains(r) || r.stage is Missed
                        && spec_was_to_go(before, r))
                } else {
                    spec_as_was(before, now_ms, r)
                }
            &&& forall|p: Settled| #[trigger]
                after.settled.contains(p) ==> before.settled.contains(p)
        },
    }
}

/// HA-3, HA-8. No room is lost while its note lasts, and what is noted as sent or as
/// not ticked stays so.
pub closed spec fn spec_rooms_last(before: NotesModel, after: NotesModel) -> bool {
    forall|n: Note, r: RoomNote| #[trigger]
        after.notes.contains(n) && #[trigger] before.rooms.contains(r) && r.note == n.key
            ==> after.rooms.contains(r) || (r.stage is ToSend || r.stage is Missed) && exists|
            stage: RoomStage,
        | #[trigger]
            after.rooms.contains(RoomNote { stage, ..r })
}

/// HA-6, HA-7. What noting an invitation does, by who is in the lists.
pub closed spec fn spec_invited_in_words(
    before: NotesModel,
    now_ms: u64,
    new: Invitation,
    rooms: Seq<ListedRoom>,
    already_in: Seq<u64>,
    after: NotesModel,
    noted: Result<u64, NotNoted>,
) -> bool {
    // An older invitation of the person to the space is over, whatever comes of it.
    &&& forall|n: Note| #[trigger]
        after.notes.contains(n) && n.person == new.person && n.space == new.space ==> noted == Ok::<
            u64,
            NotNoted,
        >(n.key)
    &&& noted is Ok ==> rooms.len() <= 200 && !spec_twice(rooms)
    &&& noted == Err::<u64, NotNoted>(NotNoted::TooManyRooms) <==> rooms.len() > 200
    &&& noted == Err::<u64, NotNoted>(NotNoted::RoomTwice) <==> rooms.len() <= 200 && spec_twice(
        rooms,
    )
    &&& noted == Err::<u64, NotNoted>(NotNoted::Full) ==> before.next == u64::MAX
        || before.notes.len() == 1024 || before.settled.len() + already_in.len() > 65_536
    &&& noted is Err ==> after.next == before.next && forall|n: Note| #[trigger]
        after.notes.contains(n) ==> before.notes.contains(
            n,
        )
    // Who loses a place had nothing left that could still go along.
    &&& forall|n: Note|
        n.person != new.person || n.space != new.space ==> #[trigger] spec_stays(
            before,
            now_ms,
            after,
            n,
        ) || (before.notes.len() == 1024 && noted is Ok && !(spec_sending(before.rooms, n.key)
            && now_ms < n.invited_ms + 604_800_000))
    &&& noted matches Ok(key) ==> {
        &&& key == before.next
        &&& after.next == before.next + 1
        &&& after.notes.last() == (Note {
            key,
            person: new.person,
            space: new.space,
            identity: new.identity,
            after_join: new.after_join,
            invited_ms: now_ms,
            joined: false,
        })
        &&& forall|n: Note| #[trigger]
            after.notes.contains(n) ==> n.key == key || before.notes.contains(n)
        &&& forall|i: int|
            0 <= i < rooms.len() ==> after.rooms.contains(
                RoomNote {
                    note: key,
                    room: (#[trigger] rooms[i]).room,
                    stage: if rooms[i].ticked {
                        RoomStage::ToSend
                    } else {
                        RoomStage::NotTicked
                    },
                },
            )
        &&& forall|r: RoomNote| #[trigger]
            after.rooms.contains(r) ==> if r.note == key {
                rooms.contains(ListedRoom { room: r.room, ticked: r.stage is ToSend })
            } else {
                spec_as_was(before, now_ms, r)
            }
            // They are in it, and its history was not to go: they came another way. A ticked
            // one is left open.
        &&& forall|i: int|
            0 <= i < already_in.len() && !rooms.contains(
                ListedRoom { room: already_in[i], ticked: true },
            ) ==> after.settled.contains(
                Settled { person: new.person, room: #[trigger] already_in[i] },
            )
        &&& forall|p: Settled| #[trigger]
            after.settled.contains(p) ==> before.settled.contains(p) || p.person == new.person
                && already_in.contains(p.room) && !rooms.contains(
                ListedRoom { room: p.room, ticked: true },
            )
    }
}

/// HA-9. What the end of an upload does, by what is in the lists.
pub closed spec fn spec_sent_in_words(
    before: NotesModel,
    now_ms: u64,
    room: u64,
    to: Seq<u64>,
    sessions: Seq<u64>,
    after: NotesModel,
) -> bool {
    &&& forall|n: Note| #[trigger] after.notes.contains(n) ==> before.notes.contains(n)
    &&& forall|n: Note| #[trigger]
        spec_stays(
            before,
            now_ms,
            after,
            n,
        )
    // Nothing of this room is left to send to them, and everything else is as it was.
    &&& forall|r: RoomNote| #[trigger]
        after.rooms.contains(r) ==> {
            ||| spec_as_was(before, now_ms, r) && !((r.stage is ToSend || r.stage is Missed)
                && r.room == room && to.contains(r.note))
            ||| {
                &&& r.room == room
                &&& to.contains(r.note)
                &&& spec_was_to_go(before, r)
                &&& r.stage matches RoomStage::Sent { upload, at_ms } && at_ms == now_ms && (
                upload matches Some(upload) ==> {
                    &&& upload == before.next
                    &&& forall|session: u64|
                        sessions.contains(session) <==> #[trigger] after.went.contains(
                            Went { upload, session },
                        )
                }) && (upload is None ==> before.next == u64::MAX || before.went.len()
                    + sessions.len() > 1_000_000)
            }
        }
}

// ---------------------------------------------------------------------------
// What the shell calls.
// ---------------------------------------------------------------------------
/// What an account wrote down of its own invitations to spaces and of the keys
/// that went with them. Nothing in it comes from a homeserver but that a person's
/// membership changed. Only [`Notes::none`] and [`Notes::restored`] make one, and
/// after each call that changed them the shell writes down [`Notes::saved`].
pub struct Notes {
    /// The lists.
    lists: SavedNotes,
}

impl View for Notes {
    type V = NotesModel;

    closed spec fn view(&self) -> NotesModel {
        self.lists@
    }
}

impl Notes {
    /// HA-6, HA-7. The notes are such as an account may have.
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        spec_sound(self@)
    }

    /// No notes, for an account that never had one.
    pub fn none() -> (notes: Notes)
        ensures
            notes@.next == 0,
            notes@.notes.len() == 0,
            notes@.rooms.len() == 0,
            notes@.settled.len() == 0,
            notes@.went.len() == 0,
    {
        Notes {
            lists: SavedNotes {
                next: 0,
                notes: Vec::new(),
                rooms: Vec::new(),
                settled: Vec::new(),
                went: Vec::new(),
            },
        }
    }

    /// The notes from what was written down. Give [`NotesInput::Passed`] next, and
    /// then what each person's membership of the space is.
    ///
    /// - HA-15: exactly what was written, or `None` for lists that no account can
    ///   have. The shell goes on without notes then: nothing goes and nothing is
    ///   asked.
    /// - HA-17: the function has no precondition and never panics.
    pub fn restored(saved: SavedNotes) -> (notes: Option<Notes>)
        ensures
            notes is Some <==> spec_sound(saved@),
            // HA-15.
            notes matches Some(notes) ==> notes@ == saved@,
    {
        let checked = stand_in_order(&saved.notes, saved.next) && saved.settled.len()
            <= MOST_SETTLED && saved.went.len() <= MOST_WENT && rooms_stand(
            &saved.rooms,
            &saved.notes,
            saved.next,
        ) && settled_belongs(&saved.settled, &saved.notes) && went_belongs(
            &saved.went,
            &saved.rooms,
        );
        if checked {
            Some(Notes { lists: saved })
        } else {
            None
        }
    }

    /// The lists, for a call that changes them and puts them back.
    fn taken(&mut self) -> (lists: SavedNotes)
        ensures
            lists@ == old(self)@,
            spec_sound(lists@),
    {
        let mut taken = Notes::none();
        core::mem::swap(self, &mut taken);
        proof {
            use_type_invariant(&taken);
        }
        taken.lists
    }

    /// What is written down, and what the shell shows of the sending: a room is
    /// done once it is [`RoomStage::Sent`].
    ///
    /// - HA-15: all of it.
    pub fn saved(&self) -> (saved: &SavedNotes)
        ensures
            saved@ == self@,
            spec_sound(saved@),
    {
        proof {
            use_type_invariant(self);
        }
        &self.lists
    }

    /// Notes an invitation, once the homeserver accepted it and before any key goes.
    /// `rooms` are those of [`invite_rooms`] with the ticks as the user left them,
    /// and `already_in` every room that the account and the person are both in at that
    /// moment, whether it is on the list or not.
    ///
    /// - HA-6: the note has the person, the space, the identity and the choice, and
    ///   each room of the list with its tick. An older note of the same person and
    ///   space ends. The rooms the person is in already are settled, unless they are
    ///   ticked: they did not come to them by this invitation. A ticked one goes along
    ///   like any other, and [`Notes::joined_room`] settles it once nothing of it is
    ///   missing.
    /// - HA-7: there are at most 1,024 notes. For one more the oldest that has nothing
    ///   left to send goes. Where every note has, the new one is not noted.
    /// - HA-17: the function has no precondition and never panics.
    ///
    /// # Errors
    ///
    /// The first [`NotNoted`] of its list that holds: no history goes along, and the
    /// user is told.
    pub fn invited(
        &mut self,
        now_ms: u64,
        new: Invitation,
        rooms: &[ListedRoom],
        already_in: &[u64],
    ) -> (noted: Result<u64, NotNoted>)
        ensures
            (final(self)@, noted) == spec_invited(old(self)@, now_ms, new, rooms@, already_in@),
            spec_sound(old(self)@),
            spec_sound(final(self)@),
            // HA-6, HA-7.
            spec_invited_in_words(
                old(self)@,
                now_ms,
                new,
                rooms@,
                already_in@,
                final(self)@,
                noted,
            ),
    {
        let mut lists = self.taken();
        let ghost m = lists@;
        let ghost aged = spec_aged(m, now_ms);
        let ghost other = |note: Note| !(note.person == new.person && note.space == new.space);
        let ghost less = NotesModel { notes: aged.notes.filter(other), ..aged };
        age(&mut lists, now_ms);
        let (person, space, only_joined) = (new.person, new.space, false);
        let notes = notes_but(&lists.notes, person, space, only_joined);
        let whole = notes.len() == lists.notes.len();
        lists.notes = notes;
        proof {
            lemma_filter_same(
                aged.notes,
                |note: Note|
                    !(note.person == person && note.space == space && (only_joined
                        ==> note.joined)),
                other,
            );
            lemma_fewer_ordered(aged, other);
            lemma_filter_whole(aged.notes, other);
            lemma_tidied_sound(less);
        }
        tidy(&mut lists, whole);
        let ghost before = lists@;
        let noted = if rooms.len() > MOST_ROOMS {
            Err(NotNoted::TooManyRooms)
        } else if is_twice(rooms) {
            Err(NotNoted::RoomTwice)
        } else if lists.next == u64::MAX || already_in.len() > MOST_SETTLED - lists.settled.len()
            || !make_place(&mut lists) {
            Err(NotNoted::Full)
        } else {
            let key = lists.next;
            lists.next = key + 1;
            lists.notes.push(
                Note {
                    key,
                    person: new.person,
                    space: new.space,
                    identity: new.identity,
                    after_join: new.after_join,
                    invited_ms: now_ms,
                    joined: false,
                },
            );
            list_rooms(&mut lists.rooms, key, rooms);
            settle_at_once(&mut lists.settled, new.person, rooms, already_in);
            Ok(key)
        };
        proof {
            lemma_invited_words(m, now_ms, new, rooms@, already_in@);
        }
        *self = Notes { lists };
        noted
    }

    /// Notes that one upload of a room went to the people of these notes, along with
    /// their invitations, or with an invitation to the room itself. The shell gives it
    /// as soon as the messages with the file's key are out, and again
    /// [`Notes::joined_room`] for each of them who is in the room by then.
    ///
    /// - HA-9: each of these notes that had the room ticked and not sent has it as sent
    ///   now, with the sessions of the upload, also where the seven days ended while the
    ///   messages were under way. Nothing else changes. Where the notes would name more
    ///   than a million sessions, it is noted without them.
    /// - HA-17: the function has no precondition and never panics.
    pub fn sent_ahead(&mut self, now_ms: u64, room: u64, to: &[u64], sessions: &[u64])
        ensures
            final(self)@ == spec_sent_ahead(old(self)@, now_ms, room, to@, sessions@),
            spec_sound(old(self)@),
            spec_sound(final(self)@),
            // HA-9.
            spec_sent_in_words(old(self)@, now_ms, room, to@, sessions@, final(self)@),
            spec_rooms_last(old(self)@, final(self)@),
    {
        let mut lists = self.taken();
        let ghost m = lists@;
        let ghost aged = spec_aged(m, now_ms);
        age(&mut lists, now_ms);
        let place = lists.went.len() <= MOST_WENT && sessions.len() <= MOST_WENT - lists.went.len()
            && lists.next < u64::MAX;
        let next = lists.next;
        let upload = if place {
            Some(next)
        } else {
            None
        };
        let went = mark_sent(&mut lists, now_ms, room, to, upload);
        if went && place {
            note_sessions(&mut lists.went, next, sessions);
            lists.next = next + 1;
        }
        proof {
            lemma_sent_words(m, now_ms, room, to@, sessions@);
        }
        *self = Notes { lists };
    }

    /// Notes that a person is in a room. The shell gives it when it sees them join,
    /// when it sees them join the space for each of the note's rooms they are in, at a
    /// start for each person of a note and each room it finds them in, and again after
    /// [`Notes::sent_ahead`]. `held` are the sessions of the room as the account's store
    /// has them then, `None` where they could not be read, or not all of them, or while the
    /// room's keys in the account's backup have not been fetched.
    ///
    /// - HA-11: where nothing is missing the pair is settled for good, so messages that
    ///   come later, which reach the person by themselves, never look like a gap.
    ///   Otherwise nothing is settled: not while the keys are not known, and not because
    ///   the person has not joined a space of a note yet, since the joining of the room
    ///   can be seen before that of the space. The notice or the user's choice says what
    ///   follows.
    /// - HA-17: the function has no precondition and never panics.
    pub fn joined_room(&mut self, now_ms: u64, person: u64, room: u64, held: Option<&[Held]>)
        ensures
            final(self)@ == spec_joined_room(old(self)@, now_ms, person, room, spec_read(held)),
            spec_sound(old(self)@),
            spec_sound(final(self)@),
            // HA-11.
            spec_nothing_new(old(self)@, now_ms, final(self)@),
            forall|n: Note| #[trigger]
                final(self)@.notes.contains(n) ==> old(self)@.notes.contains(n),
            forall|n: Note|
                n.person != person ==> #[trigger] spec_stays(old(self)@, now_ms, final(self)@, n),
            forall|r: RoomNote| #[trigger]
                final(self)@.rooms.contains(r) ==> spec_as_was(old(self)@, now_ms, r),
            spec_rooms_last(old(self)@, final(self)@),
            // What is not settled lacks something, or the keys were not read.
            forall|n: Note| #[trigger]
                final(self)@.notes.contains(n) && n.person == person
                    && !final(self)@.settled.contains(Settled { person, room }) ==> (
                held matches Some(held) ==> exists|i: int|
                    0 <= i < held@.len() && spec_is_missing(
                        final(self)@,
                        person,
                        room,
                        #[trigger] held@[i],
                    )),
            // What is settled now was, or lacks nothing of keys that were read.
            forall|p: Settled| #[trigger]
                final(self)@.settled.contains(p) ==> old(self)@.settled.contains(p) || p == (
                Settled { person, room }) && (held matches Some(held) && forall|i: int|
                    0 <= i < held@.len() ==> !spec_is_missing(
                        old(self)@,
                        person,
                        room,
                        #[trigger] held@[i],
                    )),
    {
        let mut lists = self.taken();
        let ghost m = lists@;
        let ghost aged = spec_aged(m, now_ms);
        age(&mut lists, now_ms);
        let lacks_nothing = match held {
            Some(held) => {
                let gone = went_to(&lists, person, room);
                places_missing(Ghost(aged), Ghost(person), room, held, gone.as_ref()).is_empty()
            },
            None => false,
        };
        proof {
            lemma_aged_sound(m, now_ms);
            lemma_joined_words(m, now_ms, person, room, spec_read(held));
        }
        if lacks_nothing {
            let whole = settle(&mut lists, person, room, false);
            tidy(&mut lists, whole);
            proof {
                lemma_tidied_sound(spec_settle(aged, person, room, false));
            }
        }
        *self = Notes { lists };
    }

    /// Takes one input.
    ///
    /// - HA-3: a room that did not go along within seven days of the invitation, or that
    ///   was given up, is missed: it never goes along any more.
    /// - HA-8: an invitation that was declined or taken back, or in whose place another
    ///   account's stands or stood when the person joined, and a person who left the
    ///   space or was banned from it, end the note, with everything that has not gone
    ///   yet. So does a year, and that the person has every room of the list.
    /// - HA-9: once the user stopped an invitation's sending, nothing of it goes by
    ///   itself any more. What had not gone is not ticked any more, and with an
    ///   automatic choice for later messages the notice asks instead.
    /// - HA-12: not now, and a share with a person in the room, settle the person and the
    ///   room: nothing more is asked of them or goes by itself, for as long as the
    ///   person has a note.
    /// - HA-17: the function has no precondition and never panics.
    pub fn step(&mut self, now_ms: u64, input: NotesInput)
        ensures
            final(self)@ == spec_step(old(self)@, now_ms, input),
            spec_sound(old(self)@),
            spec_sound(final(self)@),
            // HA-3, HA-8, HA-9, HA-12.
            spec_step_in_words(old(self)@, now_ms, input, final(self)@),
            spec_rooms_last(old(self)@, final(self)@),
    {
        let mut lists = self.taken();
        let ghost m = lists@;
        let ghost aged = spec_aged(m, now_ms);
        age(&mut lists, now_ms);
        let whole = match input {
            NotesInput::Passed => true,
            NotesInput::SpaceChanged { person, space, membership, ours } => change_space(
                &mut lists,
                person,
                space,
                membership,
                ours,
            ),
            NotesInput::NotNow { person, room } | NotesInput::Shared { person, room } => settle(
                &mut lists,
                person,
                room,
                true,
            ),
            NotesInput::Stopped { note } => {
                stop(&mut lists, note);
                true
            },
            NotesInput::CannotGo { note, room } => {
                give_up(&mut lists, note, room);
                true
            },
        };
        proof {
            lemma_after_ordered(aged, input);
        }
        if !matches!(input, NotesInput::Passed) {
            tidy(&mut lists, whole);
        }
        proof {
            lemma_aged_sound(m, now_ms);
            lemma_tidied_sound(spec_after(aged, input));
            lemma_step_words(m, now_ms, input);
        }
        *self = Notes { lists };
    }

    /// Decides whether the keys of a room go to the person of a note without another
    /// question, along with the invitation or after they joined. The shell asks before
    /// it collects the keys, and again after the upload with everything read anew: only
    /// the second permit lets the key of the file go. `door` is of the room of the
    /// facts.
    ///
    /// - HA-3: refused exactly when an [`AheadRefusal`] holds, and the first of the list
    ///   that does is told. Along with the invitation a room goes only within seven days
    ///   of it, and on no occasion does one go while the clock says that the invitation is
    ///   still to come.
    /// - HA-4: everything that component 186 wants of a share by hand is wanted here, of
    ///   the same function; only that along with the invitation the person is invited to
    ///   the space or in it, in place of being in the room. Where it would have to ask,
    ///   nothing goes.
    /// - HA-5: the permit is for this room and this person, with the identity noted.
    /// - HA-14: after a joining the keys go only for a ticked room, on the occasion the
    ///   user chose, while the person is in the space and in the room and the room lets
    ///   in that space, and only until the pair is settled.
    /// - HA-17: the function has no precondition and never panics.
    pub fn may_go(
        &self,
        now_ms: u64,
        note: u64,
        occasion: Occasion,
        facts: AheadFacts,
        door: &Door,
        devices: &[TheirDevice],
    ) -> (answer: AheadAnswer)
        ensures
    // HA-3. What stands against it before component 186 is asked.

            match spec_own_refusal(self@, now_ms, note, occasion, facts, *door) {
                Some(why) => answer == AheadAnswer::Refused(why),
                None => match answer {
                    AheadAnswer::Go(_) => true,
                    AheadAnswer::Refused(AheadRefusal::Share(why)) => {
                        // HA-4. It holds, and none before it in component 186's list does.
                        let asked = spec_asked(occasion, facts);
                        &&& spec_stands(asked, devices@, why)
                        &&& forall|other: ShareRefusal| #[trigger]
                            spec_stands(asked, devices@, other) ==> spec_rank(why) <= spec_rank(
                                other,
                            )
                    },
                    AheadAnswer::Refused(AheadRefusal::AsksFirst) => forall|other: ShareRefusal|
                        !#[trigger] spec_stands(spec_asked(occasion, facts), devices@, other),
                    AheadAnswer::Refused(_) => false,
                },
            },
            // HA-3, HA-4, HA-14. All that has to hold before a key goes, in one place.
            answer is Go <==> {
                // The account's own note names the person, the identity, the space and the
                // room.
                &&& exists|i: int, j: int|
                    {
                        let of = self@.notes[i];
                        let room = self@.rooms[j];
                        &&& 0 <= i < self@.notes.len()
                        &&& 0 <= j < self@.rooms.len()
                        &&& (#[trigger] self@.notes[i]).key == note
                        &&& of.person == facts.share.person
                        &&& facts.identity == Some(of.identity)
                        &&& of.invited_ms <= now_ms
                        &&& door.spaces@.contains(of.space)
                        &&& (#[trigger] self@.rooms[j]).note == note
                        &&& room.room == facts.share.room
                        &&& match occasion {
                            Occasion::Ahead => {
                                &&& room.stage == RoomStage::ToSend
                                &&& now_ms < of.invited_ms + 604_800_000
                                &&& facts.in_space == Some(Membership::Invited) || facts.in_space
                                    == Some(Membership::Joined)
                                &&& facts.listed
                                &&& facts.share.their_membership != Some(Membership::Banned)
                            },
                            Occasion::TheyJoined | Occasion::UserWrites => {
                                &&& room.stage != RoomStage::NotTicked
                                &&& now_ms < of.invited_ms + 31_536_000_000
                                &&& of.after_join == if occasion == Occasion::TheyJoined {
                                    AfterJoin::WhenTheyJoin
                                } else {
                                    AfterJoin::WithMyNextMessage
                                }
                                &&& of.joined
                                &&& facts.in_space == Some(Membership::Joined)
                                &&& facts.share.their_membership == Some(Membership::Joined)
                                &&& !self@.settled.contains(
                                    Settled { person: of.person, room: facts.share.room },
                                )
                            },
                        }
                    }
                &&& door.rule == Some(JoinRule::Restricted) || door.rule == Some(
                    JoinRule::KnockRestricted,
                )
                &&& facts.own_in_space == Some(Membership::Joined)
                &&& !facts.ignored
                &&& facts.share.whose == PartyKind::Other
                &&& facts.share.membership == Some(Membership::Joined)
                &&& facts.share.encrypted == Some(true)
                &&& facts.share.visibility == HistoryVisibility::Shared || facts.share.visibility
                    == HistoryVisibility::WorldReadable
                &&& facts.share.signing == OwnSigning::DeviceSigned
                &&& facts.share.identity == PersonIdentity::Verified || (facts.share.identity
                    == PersonIdentity::NotVerified && facts.share.send_to != SendTo::Verified)
                &&& exists|d: int|
                    0 <= d < devices@.len() && (#[trigger] devices@[d]).signed
                        && !devices@[d].blocked
                &&& facts.share.sessions > 0
            },
            // HA-5.
            answer matches AheadAnswer::Go(permit) ==> {
                &&& permit@.note == note
                &&& permit@.room == facts.share.room
                &&& permit@.person == facts.share.person
                &&& permit@.occasion == occasion
                &&& facts.identity == Some(permit@.identity)
                &&& permit@.known_as == if facts.share.identity == PersonIdentity::Verified {
                    KnownAs::Verified
                } else {
                    KnownAs::NotVerified
                }
                &&& permit.issued_under() == (AheadIssued {
                    notes: self@,
                    now_ms,
                    note,
                    occasion,
                    facts,
                    door: *door,
                    devices: devices@,
                })
            },
    {
        proof {
            use_type_invariant(self);
        }
        let ghost issued = AheadIssued {
            notes: self@,
            now_ms,
            note,
            occasion,
            facts,
            door: *door,
            devices: devices@,
        };
        proof {
            lemma_goes(self@, now_ms, note, occasion, facts, *door, devices@);
        }
        if let Some(why) = own_refusal(&self.lists, now_ms, note, occasion, facts, door) {
            return AheadAnswer::Refused(why);
        }
        let identity = match note_of(&self.lists.notes, note) {
            Some(of) => of.identity,
            None => return AheadAnswer::Refused(AheadRefusal::NoNote),
        };
        let asked = ShareFacts {
            their_membership: if matches!(occasion, Occasion::Ahead) {
                Some(Membership::Joined)
            } else {
                facts.share.their_membership
            },
            same_name: Some(false),
            yes: ShareYes::Skipped,
            ..facts.share
        };
        let answer = share_history(asked, devices);
        match answer {
            ShareAnswer::Refused(why) => AheadAnswer::Refused(AheadRefusal::Share(why)),
            ShareAnswer::Ask(_) => AheadAnswer::Refused(AheadRefusal::AsksFirst),
            ShareAnswer::Go(share) => AheadAnswer::Go(
                AheadPermit { share, note, occasion, identity, _issued: Ghost(issued) },
            ),
        }
    }

    /// Which of the sessions that the account holds may be shared for a room and did not
    /// go to a person: their places in `held`. The shell fills the file by it for a
    /// share after a joining, and counts [`ShareFacts::sessions`] by it.
    ///
    /// - HA-10: exactly the room's shareable ones that were in no upload of the room that
    ///   went to the person. Where one went whose sessions are not noted, nothing is said
    ///   to be missing.
    /// - HA-17: the function has no precondition and never panics.
    pub fn missing(&self, person: u64, room: u64, held: &[Held]) -> (places: Vec<usize>)
        ensures
            places@.map_values(|place: usize| place as int) == spec_missing(
                self@,
                person,
                room,
                held@,
            ),
            // HA-10.
            forall|a: int, b: int| 0 <= a < b < places@.len() ==> places@[a] < places@[b],
            forall|i: usize| #[trigger]
                places@.contains(i) <==> i < held@.len() && spec_is_missing(
                    self@,
                    person,
                    room,
                    held@[i as int],
                ),
    {
        proof {
            use_type_invariant(self);
        }
        let gone = went_to(&self.lists, person, room);
        let places = places_missing(Ghost(self@), Ghost(person), room, held, gone.as_ref());
        proof {
            lemma_missing(self@, person, room, held@);
            let is = places@.map_values(|place: usize| place as int);
            assert forall|a: int, b: int| 0 <= a < b < places@.len() implies places@[a]
                < places@[b] by {
                assert(is[a] < is[b]);
            }
            assert forall|i: usize| #[trigger]
                places@.contains(i) <==> i < held@.len() && spec_is_missing(
                    self@,
                    person,
                    room,
                    held@[i as int],
                ) by {
                if places@.contains(i) {
                    let a = choose|a: int| 0 <= a < places@.len() && places@[a] == i;
                    assert(is[a] == i as int);
                }
                if is.contains(i as int) {
                    let a = choose|a: int| 0 <= a < is.len() && is[a] == i as int;
                }
            }
        }
        places
    }

    /// Decides of whom the notice over a room's composer speaks. They are one notice,
    /// and where there are none there is no notice. The shell asks whenever the notes or
    /// one of the facts changed, for a room whose timeline is on screen, and once a day.
    ///
    /// - HA-13: exactly those whom a note of the account names, who are in that note's
    ///   space and in the room, whose identity is the one noted and not in question, to
    ///   whom something the account may share did not go, and of whom the user has not
    ///   said not now. A room that is not on the list counts where it lets in the
    ///   space's members. Nothing is shown where the user chose never, nor where the
    ///   keys are to go by themselves. A room that was to go along keeps the notice
    ///   back for the seven days in which it can, and no longer, nor while the clock is
    ///   behind the invitation. Each person is named once, in the order of the notes.
    /// - HA-17: the function has no precondition and never panics.
    pub fn shown(&self, now_ms: u64, now: &RoomNow, people: &[PersonNow], held: &[Held]) -> (shown:
        Vec<Lacking>)
        ensures
            shown@ == spec_shown(self@, now_ms, *now, people@, held@, self@.notes.len() as int),
            // HA-13. Everybody it names is somebody to ask about.
            forall|a: int|
                0 <= a < shown@.len() ==> exists|i: int, p: int|
                    {
                        let of = self@.notes[i];
                        let person = people@[p];
                        &&& 0 <= i < self@.notes.len()
                        &&& 0 <= p < people@.len()
                        &&& (#[trigger] self@.notes[i]).key == (#[trigger] shown@[a]).note
                        &&& of.person == shown@[a].person
                        &&& of.space == shown@[a].space
                        &&& of.joined
                        &&& of.after_join != AfterJoin::Never
                        &&& now_ms < of.invited_ms + 31_536_000_000
                        &&& (#[trigger] people@[p]).note == of.key
                        &&& person.whose == PartyKind::Other
                        &&& !person.ignored
                        &&& person.own_in_space == Some(Membership::Joined)
                        &&& person.in_space == Some(Membership::Joined)
                        &&& person.in_room == Some(Membership::Joined)
                        &&& person.key == Some(of.identity)
                        &&& person.identity == PersonIdentity::Verified || person.identity
                            == PersonIdentity::NotVerified
                        &&& !self@.settled.contains(Settled { person: of.person, room: now.room })
                    },
            forall|a: int|
                0 <= a < shown@.len() ==> {
                    &&& (#[trigger] shown@[a]).sessions > 0
                    &&& exists|k: int|
                        0 <= k < held@.len() && spec_is_missing(
                            self@,
                            shown@[a].person,
                            now.room,
                            #[trigger] held@[k],
                        )
                    // Nothing at all went to them.
                    &&& shown@[a].last_ms is None <==> forall|j: int|
                        0 <= j < self@.rooms.len() && (#[trigger] self@.rooms[j]).room == now.room
                            && spec_note_of(self@.notes, self@.rooms[j].note, shown@[a].person)
                            ==> !(self@.rooms[j].stage is Sent)
                },
            // HA-13. A person is named once.
            forall|a: int, b: int|
                0 <= a < b < shown@.len() ==> (#[trigger] shown@[a]).person != (
                #[trigger] shown@[b]).person,
            // HA-13. Nothing where nothing could be shared.
            shown@.len() > 0 ==> {
                &&& now.membership == Some(Membership::Joined)
                &&& now.encrypted == Some(true)
                &&& now.visibility == HistoryVisibility::Shared || now.visibility
                    == HistoryVisibility::WorldReadable
            },
    {
        proof {
            use_type_invariant(self);
        }
        let ghost m = self@;
        let mut shown: Vec<Lacking> = Vec::new();
        proof {
            lemma_shown(m, now_ms, *now, people@, held@, m.notes.len() as int);
        }
        if !open_room(now) {
            return shown;
        }
        let notes = &self.lists.notes;
        let facts = facts_of(notes, people);
        let here = entries_of(&self.lists.rooms, now.room);
        let quiet = settled_in(&self.lists.settled, now.room);
        // Where the sessions of the room's uploads stand. Looked for once it matters: a
        // million may be noted, and mostly nobody is left to ask about.
        let mut runs: Option<Vec<Run>> = None;
        let mut last: Option<Counted> = None;
        let mut i: usize = 0;
        while i < notes.len()
            invariant
                i <= m.notes.len(),
                spec_sound(m),
                m == self@,
                *notes == self.lists.notes,
                spec_open_room(*now),
                facts@.len() == m.notes.len(),
                forall|k: int|
                    0 <= k < facts@.len() ==> #[trigger] facts@[k] == spec_now(
                        people@,
                        m.notes[k].key,
                    ),
                here@ == m.rooms.filter(|of: RoomNote| of.room == now.room),
                btree_set_wf(&quiet),
                forall|person: u64| #[trigger]
                    quiet@.contains(person) <==> m.settled.contains(
                        Settled { person, room: now.room },
                    ),
                runs matches Some(runs) ==> spec_runs(
                    runs@,
                    m.went,
                    |upload: u64| spec_used(here@, upload),
                ) && spec_counted(m, now.room, held@, runs@, last),
                runs is None ==> last is None,
                shown@ == spec_shown(m, now_ms, *now, people@, held@, i as int),
            decreases m.notes.len() - i,
        {
            let note = notes[i];
            let asked = match facts[i] {
                Some(person) => may_lack(&self.lists, now_ms, now, &note, &person)
                    && !quiet.contains(&note.person) && !is_named(&shown, note.person),
                None => false,
            };
            if asked {
                if runs.is_none() {
                    let uploads = uploads_of(&here);
                    runs = Some(runs_of(&self.lists.went, &uploads));
                }
                if let Some(runs) = &runs {
                    let sessions = count_missing(
                        &self.lists,
                        &here,
                        runs,
                        note.person,
                        now.room,
                        held,
                        &mut last,
                    );
                    proof {
                        lemma_last_here(m.notes, m.rooms, note.person, now.room);
                    }
                    if sessions > 0 {
                        shown.push(
                            Lacking {
                                note: note.key,
                                person: note.person,
                                space: note.space,
                                sessions,
                                last_ms: last_sent(notes, &here, note.person, now.room),
                            },
                        );
                    }
                }
            }
            i += 1;
        }
        proof {
            assert forall|a: int| 0 <= a < shown@.len() implies {
                let one = #[trigger] shown@[a];
                &&& one.sessions > 0
                &&& exists|k: int|
                    0 <= k < held@.len() && spec_is_missing(
                        m,
                        one.person,
                        now.room,
                        #[trigger] held@[k],
                    )
            } by {
                let one = shown@[a];
                let places = spec_missing(m, one.person, now.room, held@);
                lemma_missing(m, one.person, now.room, held@);
                assert(held@.len() == held.len());
                assert(places.contains(places[0]));
            }
            lemma_last_for_all(m.notes, m.rooms, now.room);
        }
        shown
    }
}

/// HA-13. Whether a room's older messages can be shared at all as things stand.
fn open_room(now: &RoomNow) -> (open: bool)
    ensures
        open == spec_open_room(*now),
{
    matches!(now.membership, Some(Membership::Joined)) && matches!(now.encrypted, Some(true))
        && matches!(now.visibility, HistoryVisibility::Shared | HistoryVisibility::WorldReadable)
}

/// HA-13. Whether the notice asks about a room for a note at a time, by what the user
/// chose.
fn asks(note: &Note, now_ms: u64, stage: Option<RoomStage>, lets_in: bool) -> (asks: bool)
    ensures
        asks == spec_asks(*note, now_ms, stage, lets_in),
{
    let ticked = !matches!(stage, None | Some(RoomStage::NotTicked));
    let ahead = matches!(stage, Some(RoomStage::ToSend)) && note.invited_ms <= now_ms && !is_over(
        now_ms,
        note.invited_ms,
        AHEAD_MS,
    );
    let by_itself =
        matches!(
        note.after_join,
        AfterJoin::WhenTheyJoin | AfterJoin::WithMyNextMessage
    );
    !matches!(note.after_join, AfterJoin::Never) && (ticked || lets_in) && !(lets_in && (ahead
        || ticked && by_itself))
}

/// HA-13. All that the notice wants of the person of a note, but that they lack something,
/// that the pair is not settled, and that they are not named yet.
fn may_lack(
    lists: &SavedNotes,
    now_ms: u64,
    now: &RoomNow,
    note: &Note,
    person: &PersonNow,
) -> (may_lack: bool)
    requires
        spec_sound(lists@),
    ensures
        forall|held: Seq<Held>| #[trigger]
            spec_lacks(lists@, now_ms, *now, *note, *person, held) <==> may_lack
                && !lists@.settled.contains(Settled { person: note.person, room: now.room })
                && spec_missing(lists@, note.person, now.room, held).len() > 0,
{
    note.joined && !is_over(now_ms, note.invited_ms, NOTE_LASTS_MS)
        && matches!(
        person.own_in_space,
        Some(Membership::Joined)
    )
        && matches!(person.in_space, Some(Membership::Joined))
        && matches!(
        person.in_room,
        Some(Membership::Joined)
    )
        && matches!(person.whose, PartyKind::Other) && !person.ignored
        && matches!(person.key, Some(key) if key == note.identity)
        && matches!(
        person.identity,
        PersonIdentity::Verified | PersonIdentity::NotVerified
    )
        && asks(
        note,
        now_ms,
        stage_of(&lists.rooms, note.key, now.room),
        lets_in(&now.door, note.space),
    )
}

/// The facts of each note: the first there are.
fn facts_of(notes: &[Note], people: &[PersonNow]) -> (facts: Vec<Option<PersonNow>>)
    requires
        spec_ascend(notes@),
    ensures
        facts@.len() == notes@.len(),
        forall|k: int|
            0 <= k < facts@.len() ==> #[trigger] facts@[k] == spec_now(people@, notes@[k].key),
{
    let mut facts: Vec<Option<PersonNow>> = Vec::new();
    let mut i: usize = 0;
    while i < notes.len()
        invariant
            i <= notes@.len(),
            facts@.len() == i,
            forall|k: int| 0 <= k < i ==> #[trigger] facts@[k] == None::<PersonNow>,
        decreases notes@.len() - i,
    {
        facts.push(None);
        i += 1;
    }
    let mut at: usize = 0;
    while at < people.len()
        invariant
            at <= people@.len(),
            spec_ascend(notes@),
            facts@.len() == notes@.len(),
            forall|k: int|
                0 <= k < facts@.len() ==> #[trigger] facts@[k] == spec_now(
                    people@.take(at as int),
                    notes@[k].key,
                ),
        decreases people@.len() - at,
    {
        let ghost before = facts@;
        let place = place_of_note(notes, people[at].note);
        if let Some(place) = place {
            if facts[place].is_none() {
                facts.set(place, Some(people[at]));
            }
        }
        proof {
            assert(people@.take(at + 1).drop_last() =~= people@.take(at as int));
        }
        at += 1;
    }
    proof {
        assert(people@.take(at as int) =~= people@);
    }
    facts
}

/// What the notes say of one room.
fn entries_of(rooms: &[RoomNote], room: u64) -> (here: Vec<RoomNote>)
    ensures
        here@ == rooms@.filter(|of: RoomNote| of.room == room),
{
    let ghost keep = |of: RoomNote| of.room == room;
    let mut here: Vec<RoomNote> = Vec::new();
    let mut i: usize = 0;
    while i < rooms.len()
        invariant
            i <= rooms@.len(),
            keep == |of: RoomNote| of.room == room,
            here@ == rooms@.take(i as int).filter(keep),
        decreases rooms@.len() - i,
    {
        proof {
            lemma_filter_step(rooms@, i as int, keep);
        }
        if rooms[i].room == room {
            here.push(rooms[i]);
        }
        i += 1;
    }
    proof {
        assert(rooms@.take(i as int) =~= rooms@);
    }
    here
}

/// HA-12. The people for whom a room is settled.
fn settled_in(settled: &[Settled], room: u64) -> (people: BTreeSet<u64>)
    ensures
        btree_set_wf(&people),
        forall|person: u64| #[trigger]
            people@.contains(person) <==> settled@.contains(Settled { person, room }),
{
    let mut people: BTreeSet<u64> = BTreeSet::new();
    let mut i: usize = 0;
    while i < settled.len()
        invariant
            i <= settled@.len(),
            btree_set_wf(&people),
            forall|person: u64| #[trigger]
                people@.contains(person) <==> settled@.take(i as int).contains(
                    Settled { person, room },
                ),
        decreases settled@.len() - i,
    {
        proof {
            assert(settled@.take(i + 1) =~= settled@.take(i as int).push(settled@[i as int]));
            broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

        }
        if settled[i].room == room {
            people.insert(settled[i].person);
        }
        i += 1;
    }
    proof {
        assert(settled@.take(i as int) =~= settled@);
    }
    people
}

/// Whether a person is among those of the notice.
fn is_named(shown: &[Lacking], person: u64) -> (named: bool)
    ensures
        named == spec_named(shown@, person),
{
    let mut i: usize = 0;
    while i < shown.len()
        invariant
            i <= shown@.len(),
            forall|k: int| 0 <= k < i ==> (#[trigger] shown@[k]).person != person,
        decreases shown@.len() - i,
    {
        if shown[i].person == person {
            return true;
        }
        i += 1;
    }
    false
}

/// Whether a note with a key is of a person.
fn is_note_of(notes: &[Note], key: u64, person: u64) -> (is: bool)
    requires
        spec_ascend(notes@),
    ensures
        is == spec_note_of(notes@, key, person),
{
    let place = place_of_note(notes, key);
    proof {
        if let Some(place) = place {
        }
    }
    match place {
        Some(place) => notes[place].person == person,
        None => false,
    }
}

/// HA-13. When keys of a room last went ahead to a person, going over `rooms`.
fn last_sent(notes: &[Note], rooms: &[RoomNote], person: u64, room: u64) -> (last: Option<u64>)
    requires
        spec_ascend(notes@),
    ensures
        last == spec_last(notes@, rooms@, person, room),
{
    let mut last: Option<u64> = None;
    let mut i: usize = 0;
    while i < rooms.len()
        invariant
            i <= rooms@.len(),
            spec_ascend(notes@),
            last == spec_last(notes@, rooms@.take(i as int), person, room),
        decreases rooms@.len() - i,
    {
        proof {
            assert(rooms@.take(i + 1).drop_last() =~= rooms@.take(i as int));
        }
        let one = rooms[i];
        if let RoomStage::Sent { at_ms, .. } = one.stage {
            if one.room == room && is_note_of(notes, one.note, person) {
                last =
                match last {
                    Some(before) if before >= at_ms => Some(before),
                    _ => Some(at_ms),
                };
            }
        }
        i += 1;
    }
    proof {
        assert(rooms@.take(i as int) =~= rooms@);
    }
    last
}

// ---------------------------------------------------------------------------
// What went to a person.
// ---------------------------------------------------------------------------
/// Sessions of one upload that stand side by side in the notes. The sessions of an upload
/// are noted together, so there is mostly one run for each.
#[derive(Clone, Copy)]
struct Run {
    /// The upload.
    upload: u64,
    /// The place of the first of them.
    from: usize,
    /// The place after the last of them.
    to: usize,
}

/// The runs of the uploads that a condition keeps.
fn runs_of(went: &[Went], uploads: &BTreeSet<u64>) -> (runs: Vec<Run>)
    requires
        btree_set_wf(uploads),
    ensures
        spec_runs(runs@, went@, |upload: u64| uploads@.contains(upload)),
{
    let mut runs: Vec<Run> = Vec::new();
    if uploads.is_empty() {
        return runs;
    }
    let mut i: usize = 0;
    while i < went.len()
        invariant
            i <= went@.len(),
            btree_set_wf(uploads),
            forall|r: int| 0 <= r < runs@.len() ==> spec_run_of(#[trigger] runs@[r], went@),
            forall|k: int|
                0 <= k < i && uploads@.contains((#[trigger] went@[k]).upload) ==> spec_in_a_run(
                    runs@,
                    k,
                ),
        decreases went@.len() - i,
    {
        let from = i;
        let upload = went[i].upload;
        i += 1;
        while i < went.len() && went[i].upload == upload
            invariant
                from < i <= went@.len(),
                forall|k: int| from <= k < i ==> (#[trigger] went@[k]).upload == upload,
            decreases went@.len() - i,
        {
            i += 1;
        }
        let ghost before = runs@;
        if uploads.contains(&upload) {
            runs.push(Run { upload, from, to: i });
        }
        proof {
            assert forall|k: int|
                0 <= k < i && uploads@.contains((#[trigger] went@[k]).upload) implies spec_in_a_run(
                runs@,
                k,
            ) by {
                if k < from {
                    let r = choose|r: int|
                        0 <= r < before.len() && (#[trigger] before[r]).from <= k < before[r].to;
                    assert(runs@[r] == before[r]);
                } else {
                    assert(runs@[before.len() as int].from <= k);
                }
            }
        }
    }
    runs
}

/// HA-10. The uploads of a room that went to a person, going over `rooms`; `None` where one
/// went whose sessions are not noted.
fn uploads_to(notes: &[Note], rooms: &[RoomNote], person: u64, room: u64) -> (uploads: Option<
    BTreeSet<u64>,
>)
    requires
        spec_ascend(notes@),
    ensures
        match uploads {
            None => spec_had_by(notes@, rooms@, person, room, None),
            Some(uploads) => {
                &&& btree_set_wf(&uploads)
                &&& !spec_had_by(notes@, rooms@, person, room, None)
                &&& forall|upload: u64| #[trigger]
                    uploads@.contains(upload) <==> spec_had_by(
                        notes@,
                        rooms@,
                        person,
                        room,
                        Some(upload),
                    )
            },
        },
{
    let mut uploads: BTreeSet<u64> = BTreeSet::new();
    let mut i: usize = 0;
    while i < rooms.len()
        invariant
            i <= rooms@.len(),
            spec_ascend(notes@),
            btree_set_wf(&uploads),
            !spec_had_by(notes@, rooms@.take(i as int), person, room, None),
            forall|upload: u64| #[trigger]
                uploads@.contains(upload) <==> spec_had_by(
                    notes@,
                    rooms@.take(i as int),
                    person,
                    room,
                    Some(upload),
                ),
        decreases rooms@.len() - i,
    {
        proof {
            lemma_had_step(notes@, rooms@, i as int, person, room);
        }
        let one = rooms[i];
        if let RoomStage::Sent { upload, .. } = one.stage {
            if one.room == room && is_note_of(notes, one.note, person) {
                uploads.insert(upload?);
            }
        }
        i += 1;
    }
    proof {
        assert(rooms@.take(i as int) =~= rooms@);
    }
    Some(uploads)
}

/// The sessions that some of the uploads of these runs had.
fn sessions_of(went: &[Went], runs: &[Run], uploads: &BTreeSet<u64>) -> (sessions: BTreeSet<u64>)
    requires
        btree_set_wf(uploads),
        forall|r: int| 0 <= r < runs@.len() ==> spec_run_of(#[trigger] runs@[r], went@),
        forall|k: int|
            0 <= k < went@.len() && uploads@.contains((#[trigger] went@[k]).upload)
                ==> spec_in_a_run(runs@, k),
    ensures
        btree_set_wf(&sessions),
        forall|session: u64| #[trigger]
            sessions@.contains(session) <==> exists|k: int|
                0 <= k < went@.len() && (#[trigger] went@[k]).session == session
                    && uploads@.contains(went@[k].upload),
{
    let mut sessions: BTreeSet<u64> = BTreeSet::new();
    let mut r: usize = 0;
    while r < runs.len()
        invariant
            r <= runs@.len(),
            btree_set_wf(uploads),
            btree_set_wf(&sessions),
            forall|q: int| 0 <= q < runs@.len() ==> spec_run_of(#[trigger] runs@[q], went@),
            forall|session: u64| #[trigger]
                sessions@.contains(session) ==> exists|k: int|
                    0 <= k < went@.len() && (#[trigger] went@[k]).session == session
                        && uploads@.contains(went@[k].upload),
            forall|q: int, k: int|
                0 <= q < r && (#[trigger] runs@[q]).from <= k < runs@[q].to && uploads@.contains(
                    (#[trigger] went@[k]).upload,
                ) ==> sessions@.contains(went@[k].session),
        decreases runs@.len() - r,
    {
        let run = runs[r];
        if uploads.contains(&run.upload) {
            let mut k: usize = run.from;
            let ghost before = sessions@;
            while k < run.to
                invariant
                    run.from <= k <= run.to <= went@.len(),
                    spec_run_of(run, went@),
                    uploads@.contains(run.upload),
                    btree_set_wf(&sessions),
                    forall|session: u64| #[trigger]
                        before.contains(session) ==> sessions@.contains(session),
                    forall|session: u64| #[trigger]
                        sessions@.contains(session) ==> exists|k: int|
                            0 <= k < went@.len() && (#[trigger] went@[k]).session == session
                                && uploads@.contains(went@[k].upload),
                    forall|j: int|
                        run.from <= j < k ==> sessions@.contains((#[trigger] went@[j]).session),
                decreases run.to - k,
            {
                sessions.insert(went[k].session);
                k += 1;
            }
        }
        r += 1;
    }
    sessions
}

/// HA-10. The sessions of a room that went to a person, `None` where that can't be told.
fn went_to(lists: &SavedNotes, person: u64, room: u64) -> (gone: Option<BTreeSet<u64>>)
    requires
        spec_ascend(lists@.notes),
    ensures
        spec_gone(lists@, person, room, gone),
{
    proof {
        lemma_had_by(lists@, person, room);
    }
    match uploads_to(&lists.notes, &lists.rooms, person, room) {
        None => None,
        Some(uploads) => {
            let runs = runs_of(&lists.went, &uploads);
            Some(sessions_of(&lists.went, &runs, &uploads))
        },
    }
}

/// How many sessions are missing for whoever got these of the runs.
struct Counted {
    /// Which of the runs went.
    which: Vec<bool>,
    /// How many are missing.
    sessions: usize,
}

/// Which of the runs are of these uploads.
fn runs_among(runs: &[Run], uploads: &BTreeSet<u64>) -> (which: Vec<bool>)
    requires
        btree_set_wf(uploads),
    ensures
        which@.len() == runs@.len(),
        forall|r: int|
            0 <= r < runs@.len() ==> which@[r] == uploads@.contains((#[trigger] runs@[r]).upload),
{
    let mut which: Vec<bool> = Vec::new();
    let mut r: usize = 0;
    while r < runs.len()
        invariant
            r <= runs@.len(),
            btree_set_wf(uploads),
            which@.len() == r,
            forall|q: int|
                0 <= q < r ==> which@[q] == uploads@.contains((#[trigger] runs@[q]).upload),
        decreases runs@.len() - r,
    {
        which.push(uploads.contains(&runs[r].upload));
        r += 1;
    }
    which
}

/// Whether two lists of yes and no are the same.
fn same_marks(one: &[bool], other: &[bool]) -> (same: bool)
    ensures
        same == (one@ == other@),
{
    if one.len() != other.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < one.len()
        invariant
            i <= one@.len() == other@.len(),
            forall|k: int| 0 <= k < i ==> one@[k] == other@[k],
        decreases one@.len() - i,
    {
        if one[i] != other[i] {
            return false;
        }
        i += 1;
    }
    proof {
        assert(one@ =~= other@);
    }
    true
}

/// HA-10, HA-13. How many sessions are missing for a person, with what the notes say of
/// the room, and the runs of its uploads, at hand. `last` keeps the answer for the next
/// person: who was invited along with this one mostly got the same.
fn count_missing(
    lists: &SavedNotes,
    here: &[RoomNote],
    runs: &[Run],
    person: u64,
    room: u64,
    held: &[Held],
    last: &mut Option<Counted>,
) -> (sessions: usize)
    requires
        spec_ascend(lists@.notes),
        here@ == lists@.rooms.filter(|of: RoomNote| of.room == room),
        spec_runs(runs@, lists@.went, |upload: u64| spec_used(here@, upload)),
        spec_counted(lists@, room, held@, runs@, *old(last)),
    ensures
        sessions == spec_missing(lists@, person, room, held@).len(),
        spec_counted(lists@, room, held@, runs@, *final(last)),
{
    let ghost m = lists@;
    proof {
        lemma_had_here(m.notes, m.rooms, here@, person, room);
        lemma_had_by(m, person, room);
    }
    let Some(uploads) = uploads_to(&lists.notes, here, person, room) else {
        proof {
            lemma_nothing_missing(m, person, room, held@);
        }
        return 0;
    };
    proof {
        assert forall|upload: u64| #[trigger] uploads@.contains(upload) implies spec_used(
            here@,
            upload,
        ) by {
            let i = choose|i: int|
                {
                    &&& 0 <= i < here@.len()
                    &&& (#[trigger] here@[i]).room == room
                    &&& here@[i].stage matches RoomStage::Sent { upload: is, .. } && is == Some(
                        upload,
                    )
                    &&& spec_note_of(m.notes, here@[i].note, person)
                };
            assert(here@[i].stage is Sent);
        }
    }
    let which = runs_among(runs, &uploads);
    proof {
        assert(spec_got(m, person, room, runs@, which@));
        lemma_got_the_same(m, room, held@, runs@, here@, which@);
    }
    if let Some(counted) = last {
        if same_marks(&counted.which, &which) {
            return counted.sessions;
        }
    }
    let gone = sessions_of(&lists.went, runs, &uploads);
    let sessions = places_missing(Ghost(m), Ghost(person), room, held, Some(&gone)).len();
    *last = Some(Counted { which, sessions });
    sessions
}

/// HA-10. The places of the sessions that are missing, by those that went.
fn places_missing(
    Ghost(m): Ghost<NotesModel>,
    Ghost(person): Ghost<u64>,
    room: u64,
    held: &[Held],
    gone: Option<&BTreeSet<u64>>,
) -> (places: Vec<usize>)
    requires
        spec_gone(
            m,
            person,
            room,
            match gone {
                Some(gone) => Some(*gone),
                None => None,
            },
        ),
    ensures
        places@.map_values(|place: usize| place as int) == spec_missing(m, person, room, held@),
        places@.len() == spec_missing(m, person, room, held@).len(),
{
    let ghost as_int = |place: usize| place as int;
    let mut places: Vec<usize> = Vec::new();
    let Some(gone) = gone else {
        proof {
            lemma_nothing_missing(m, person, room, held@);
        }
        return places;
    };
    let mut i: usize = 0;
    while i < held.len()
        invariant
            i <= held@.len(),
            btree_set_wf(gone),
            spec_gone(m, person, room, Some(*gone)),
            as_int == |place: usize| place as int,
            places@.map_values(as_int) == spec_missing(m, person, room, held@.take(i as int)),
        decreases held@.len() - i,
    {
        proof {
            assert(held@.take(i + 1).drop_last() =~= held@.take(i as int));
        }
        let one = held[i];
        if one.of.room == room && one.of.shareable && !gone.contains(&one.session) {
            places.push(i);
        }
        i += 1;
    }
    proof {
        assert(held@.take(i as int) =~= held@);
    }
    places
}

// ---------------------------------------------------------------------------
// What lists that were written down have to be.
// ---------------------------------------------------------------------------
/// HA-15. Whether the notes are such as an account may have.
fn stand_in_order(notes: &[Note], next: u64) -> (stand: bool)
    ensures
        stand <==> {
            &&& notes@.len() <= 1024
            &&& spec_ascend(notes@)
            &&& forall|i: int| 0 <= i < notes@.len() ==> (#[trigger] notes@[i]).key < next
            &&& forall|i: int, j: int|
                0 <= i < j < notes@.len() ==> !((#[trigger] notes@[i]).person == (
                #[trigger] notes@[j]).person && notes@[i].space == notes@[j].space)
        },
{
    if notes.len() > MOST_NOTES {
        return false;
    }
    let mut seen: BTreeSet<(u64, u64)> = BTreeSet::new();
    let mut i: usize = 0;
    while i < notes.len()
        invariant
            i <= notes@.len(),
            btree_set_wf(&seen),
            forall|person: u64, space: u64| #[trigger]
                seen@.contains((person, space)) <==> exists|k: int|
                    0 <= k < i && (#[trigger] notes@[k]).person == person && notes@[k].space
                        == space,
            forall|a: int, b: int|
                0 <= a < b < i ==> (#[trigger] notes@[a]).key < (#[trigger] notes@[b]).key,
            forall|a: int| 0 <= a < i ==> (#[trigger] notes@[a]).key < next,
            forall|a: int, b: int|
                0 <= a < b < i ==> !((#[trigger] notes@[a]).person == (#[trigger] notes@[b]).person
                    && notes@[a].space == notes@[b].space),
        decreases notes@.len() - i,
    {
        let one = notes[i];
        if one.key >= next || i > 0 && notes[i - 1].key >= one.key {
            return false;
        }
        if !seen.insert((one.person, one.space)) {
            return false;
        }
        i += 1;
    }
    true
}

/// HA-15. Whether the rooms are such as an account with these notes may have.
fn rooms_stand(rooms: &[RoomNote], notes: &[Note], next: u64) -> (stand: bool)
    requires
        spec_ascend(notes@),
    ensures
        stand <==> {
            &&& forall|i: int|
                0 <= i < rooms@.len() ==> spec_noted(notes@, (#[trigger] rooms@[i]).note)
            &&& spec_in_order(rooms@)
            &&& forall|i: int, j: int|
                0 <= i && j == i + 200 && j < rooms@.len() ==> (#[trigger] rooms@[i]).note != (
                #[trigger] rooms@[j]).note
            &&& forall|i: int|
                0 <= i < rooms@.len() ==> ((#[trigger] rooms@[i]).stage matches RoomStage::Sent {
                    upload: Some(upload),
                    ..
                } ==> upload < next)
        },
{
    let mut seen: BTreeSet<(u64, u64)> = BTreeSet::new();
    let mut i: usize = 0;
    while i < rooms.len()
        invariant
            i <= rooms@.len(),
            spec_ascend(notes@),
            btree_set_wf(&seen),
            forall|note: u64, room: u64| #[trigger]
                seen@.contains((note, room)) <==> exists|k: int|
                    0 <= k < i && (#[trigger] rooms@[k]).note == note && rooms@[k].room == room,
            forall|a: int| 0 <= a < i ==> spec_noted(notes@, (#[trigger] rooms@[a]).note),
            forall|a: int, b: int|
                0 <= a < b < i ==> (#[trigger] rooms@[a]).note <= (#[trigger] rooms@[b]).note && !(
                rooms@[a].note == rooms@[b].note && rooms@[a].room == rooms@[b].room),
            forall|a: int, b: int|
                0 <= a && b == a + 200 && b < i ==> (#[trigger] rooms@[a]).note != (
                #[trigger] rooms@[b]).note,
            forall|a: int|
                0 <= a < i ==> ((#[trigger] rooms@[a]).stage matches RoomStage::Sent {
                    upload: Some(upload),
                    ..
                } ==> upload < next),
        decreases rooms@.len() - i,
    {
        let one = rooms[i];
        if let RoomStage::Sent { upload: Some(upload), .. } = one.stage {
            if upload >= next {
                return false;
            }
        }
        if i > 0 && rooms[i - 1].note > one.note || i >= MOST_ROOMS && rooms[i - MOST_ROOMS].note
            == one.note {
            return false;
        }
        if !seen.insert((one.note, one.room)) {
            return false;
        }
        let place = place_of_note(notes, one.note);
        if place.is_none() {
            return false;
        }
        i += 1;
    }
    true
}

/// HA-15. Whether everything that is settled is of a person of these notes.
fn settled_belongs(settled: &[Settled], notes: &[Note]) -> (belongs: bool)
    ensures
        belongs <==> forall|i: int|
            0 <= i < settled@.len() ==> spec_known(notes@, (#[trigger] settled@[i]).person),
{
    let people = people_of(notes);
    let mut i: usize = 0;
    while i < settled.len()
        invariant
            i <= settled@.len(),
            btree_set_wf(&people),
            forall|person: u64| #[trigger] people@.contains(person) <==> spec_known(notes@, person),
            forall|k: int| 0 <= k < i ==> spec_known(notes@, (#[trigger] settled@[k]).person),
        decreases settled@.len() - i,
    {
        if !people.contains(&settled[i].person) {
            return false;
        }
        i += 1;
    }
    true
}

/// HA-15. Whether every session is of an upload that these rooms name.
fn went_belongs(went: &[Went], rooms: &[RoomNote]) -> (belongs: bool)
    ensures
        belongs <==> forall|i: int|
            0 <= i < went@.len() ==> spec_used(rooms@, (#[trigger] went@[i]).upload),
{
    let uploads = uploads_of(rooms);
    let mut i: usize = 0;
    while i < went.len()
        invariant
            i <= went@.len(),
            btree_set_wf(&uploads),
            forall|upload: u64| #[trigger] uploads@.contains(upload) <==> spec_used(rooms@, upload),
            forall|k: int| 0 <= k < i ==> spec_used(rooms@, (#[trigger] went@[k]).upload),
        decreases went@.len() - i,
    {
        // The sessions of one upload stand together, so mostly the one before says it.
        let as_before = i > 0 && went[i - 1].upload == went[i].upload;
        if !as_before && !uploads.contains(&went[i].upload) {
            return false;
        }
        i += 1;
    }
    true
}

// ---------------------------------------------------------------------------
// What the calls that change the notes are made of.
// ---------------------------------------------------------------------------
/// HA-3, HA-8. Leaves of the notes what time does. It goes over the rooms once, and over
/// everything else only where a note ended.
fn age(lists: &mut SavedNotes, now_ms: u64)
    requires
        spec_sound(old(lists)@),
    ensures
        final(lists)@ == spec_aged(old(lists)@, now_ms),
        spec_sound(final(lists)@),
{
    let ghost m = lists@;
    let ghost young = |note: Note| now_ms < note.invited_ms + NOTE_LASTS_MS;
    mark_missed(lists, now_ms);
    let notes = young_notes(&lists.notes, now_ms);
    let whole = notes.len() == lists.notes.len();
    lists.notes = notes;
    proof {
        lemma_late(m, now_ms);
        lemma_filter_whole(m.notes, young);
    }
    tidy(lists, whole);
    proof {
        lemma_aged_sound(m, now_ms);
    }
}

/// HA-3. Notes the rooms as missed that are still to go and whose seven days are over.
fn mark_missed(lists: &mut SavedNotes, now_ms: u64)
    requires
        spec_ascend(old(lists)@.notes),
    ensures
        final(lists)@ == (NotesModel { rooms: spec_missed(old(lists)@, now_ms), ..old(lists)@ }),
{
    let ghost m = lists@;
    let ghost missed = spec_missed(m, now_ms);
    let mut i: usize = 0;
    while i < lists.rooms.len()
        invariant
            i <= lists.rooms@.len() == m.rooms.len(),
            missed == spec_missed(m, now_ms),
            spec_ascend(m.notes),
            lists@ == (NotesModel { rooms: lists.rooms@, ..m }),
            forall|k: int| 0 <= k < i ==> #[trigger] lists.rooms@[k] == missed[k],
            forall|k: int| i <= k < m.rooms.len() ==> #[trigger] lists.rooms@[k] == m.rooms[k],
        decreases m.rooms.len() - i,
    {
        let room = lists.rooms[i];
        if matches!(room.stage, RoomStage::ToSend) {
            let place = place_of_note(&lists.notes, room.note);
            if let Some(at) = place {
                if is_over(now_ms, lists.notes[at].invited_ms, AHEAD_MS) {
                    lists.rooms.set(i, RoomNote { stage: RoomStage::Missed, ..room });
                }
            }
        }
        i += 1;
    }
    proof {
        assert(lists.rooms@ =~= missed);
    }
}

/// HA-8. The notes that are not a year old.
fn young_notes(notes: &[Note], now_ms: u64) -> (young: Vec<Note>)
    ensures
        young@ == notes@.filter(|note: Note| now_ms < note.invited_ms + NOTE_LASTS_MS),
{
    let ghost keep = |note: Note| now_ms < note.invited_ms + NOTE_LASTS_MS;
    let mut young: Vec<Note> = Vec::new();
    let mut i: usize = 0;
    while i < notes.len()
        invariant
            i <= notes@.len(),
            keep == |note: Note| now_ms < note.invited_ms + NOTE_LASTS_MS,
            young@ == notes@.take(i as int).filter(keep),
        decreases notes@.len() - i,
    {
        proof {
            lemma_filter_step(notes@, i as int, keep);
        }
        if !is_over(now_ms, notes[i].invited_ms, NOTE_LASTS_MS) {
            young.push(notes[i]);
        }
        i += 1;
    }
    proof {
        assert(notes@.take(i as int) =~= notes@);
    }
    young
}

/// HA-8. Leaves out the notes that are finished, and everything that belongs to no note
/// any more. `whole` says that no note is gone yet: where none is finished either, there
/// is nothing to leave out.
fn tidy(lists: &mut SavedNotes, whole: bool)
    requires
        spec_ascend(old(lists)@.notes),
        whole ==> spec_whole(old(lists)@),
    ensures
        final(lists)@ == spec_tidied(old(lists)@),
{
    let ghost m = lists@;
    let done = finished(lists);
    if whole && !some_true(&done) {
        proof {
            assert forall|i: int| 0 <= i < m.notes.len() implies !spec_finished(
                m,
                #[trigger] m.notes[i],
            ) by {
                assert(!done@[i]);
            }
            lemma_nothing_to_tidy(m);
        }
        return;
    }
    let notes = unfinished(lists, &done);
    proof {
        let places = lemma_filter_places(m.notes, |note: Note| !spec_finished(m, note));
        assert forall|i: int, j: int| 0 <= i < j < notes@.len() implies (#[trigger] notes@[i]).key
            < (#[trigger] notes@[j]).key by {
            assert(m.notes[places[i]].key < m.notes[places[j]].key);
        }
    }
    let rooms = rooms_of(&lists.rooms, &notes);
    let settled = settled_of(&lists.settled, &notes);
    let went = went_of(&lists.went, &rooms);
    *lists = SavedNotes { next: lists.next, notes, rooms, settled, went };
}

/// HA-8. What a change of the person's membership of the space does to the notes. Tells
/// whether each of them is still there.
fn change_space(
    lists: &mut SavedNotes,
    person: u64,
    space: u64,
    membership: Membership,
    ours: bool,
) -> (whole: bool)
    ensures
        final(lists)@ == spec_space_changed(old(lists)@, person, space, membership, ours),
        whole ==> final(lists)@.notes.len() == old(lists)@.notes.len(),
{
    let ghost m = lists@;
    if ours && matches!(membership, Membership::Joined) {
        let ghost joined = spec_space_changed(m, person, space, membership, ours).notes;
        let mut i: usize = 0;
        while i < lists.notes.len()
            invariant
                i <= lists.notes@.len() == m.notes.len(),
                joined == spec_space_changed(m, person, space, Membership::Joined, true).notes,
                lists@ == (NotesModel { notes: lists.notes@, ..m }),
                forall|k: int| 0 <= k < i ==> #[trigger] lists.notes@[k] == joined[k],
                forall|k: int| i <= k < m.notes.len() ==> #[trigger] lists.notes@[k] == m.notes[k],
            decreases m.notes.len() - i,
        {
            let note = lists.notes[i];
            if note.person == person && note.space == space {
                lists.notes.set(i, Note { joined: true, ..note });
            }
            i += 1;
        }
        proof {
            assert(lists.notes@ =~= joined);
        }
        return true;
    }
    let only_joined = ours && matches!(membership, Membership::Invited);
    let notes = notes_but(&lists.notes, person, space, only_joined);
    proof {
        let but = |note: Note|
            !(note.person == person && note.space == space && (only_joined ==> note.joined));
        if only_joined {
            lemma_filter_same(
                m.notes,
                but,
                |note: Note| !(note.person == person && note.space == space && note.joined),
            );
        } else {
            lemma_filter_same(
                m.notes,
                but,
                |note: Note| !(note.person == person && note.space == space),
            );
        }
    }
    let whole = notes.len() == lists.notes.len();
    lists.notes = notes;
    whole
}

/// The notes but those of a person for a space, or of these only those that say that the
/// person joined.
fn notes_but(notes: &[Note], person: u64, space: u64, only_joined: bool) -> (left: Vec<Note>)
    ensures
        left@ == notes@.filter(
            |note: Note|
                !(note.person == person && note.space == space && (only_joined ==> note.joined)),
        ),
{
    let ghost keep = |note: Note|
        !(note.person == person && note.space == space && (only_joined ==> note.joined));
    let mut left: Vec<Note> = Vec::new();
    let mut i: usize = 0;
    while i < notes.len()
        invariant
            i <= notes@.len(),
            keep == |note: Note|
                !(note.person == person && note.space == space && (only_joined ==> note.joined)),
            left@ == notes@.take(i as int).filter(keep),
        decreases notes@.len() - i,
    {
        proof {
            lemma_filter_step(notes@, i as int, keep);
        }
        let note = notes[i];
        if note.person != person || note.space != space || only_joined && !note.joined {
            left.push(note);
        }
        i += 1;
    }
    proof {
        assert(notes@.take(i as int) =~= notes@);
    }
    left
}

/// The notes of everybody else.
fn notes_of_others(notes: &[Note], person: u64) -> (left: Vec<Note>)
    ensures
        left@ == notes@.filter(|note: Note| note.person != person),
{
    let ghost keep = |note: Note| note.person != person;
    let mut left: Vec<Note> = Vec::new();
    let mut i: usize = 0;
    while i < notes.len()
        invariant
            i <= notes@.len(),
            keep == |note: Note| note.person != person,
            left@ == notes@.take(i as int).filter(keep),
        decreases notes@.len() - i,
    {
        proof {
            lemma_filter_step(notes@, i as int, keep);
        }
        if notes[i].person != person {
            left.push(notes[i]);
        }
        i += 1;
    }
    proof {
        assert(notes@.take(i as int) =~= notes@);
    }
    left
}

/// HA-11, HA-12. Settles a person and a room; with `back`, what was still to go along is
/// taken back too. Tells whether each note is still there.
fn settle(lists: &mut SavedNotes, person: u64, room: u64, back: bool) -> (whole: bool)
    requires
        spec_ascend(old(lists)@.notes),
    ensures
        final(lists)@ == spec_settle(old(lists)@, person, room, back),
        whole ==> final(lists)@.notes == old(lists)@.notes,
{
    let ghost m = lists@;
    if !is_known(&lists.notes, person) {
        return true;
    }
    if back {
        take_back(lists, person, room);
    }
    if is_settled(&lists.settled, person, room) {
        return true;
    }
    if lists.settled.len() >= MOST_SETTLED {
        let notes = notes_of_others(&lists.notes, person);
        lists.notes = notes;
        return false;
    }
    lists.settled.push(Settled { person, room });
    true
}

/// Whether a person has a note.
fn is_known(notes: &[Note], person: u64) -> (known: bool)
    ensures
        known == spec_known(notes@, person),
{
    let mut i: usize = 0;
    while i < notes.len()
        invariant
            i <= notes@.len(),
            forall|k: int| 0 <= k < i ==> (#[trigger] notes@[k]).person != person,
        decreases notes@.len() - i,
    {
        if notes[i].person == person {
            return true;
        }
        i += 1;
    }
    false
}

/// HA-12. A room of a person is not to go along any more.
fn take_back(lists: &mut SavedNotes, person: u64, room: u64)
    requires
        spec_ascend(old(lists)@.notes),
    ensures
        final(lists)@ == (NotesModel {
            rooms: spec_taken_back(old(lists)@, person, room),
            ..old(lists)@
        }),
{
    let ghost m = lists@;
    let ghost back = spec_taken_back(m, person, room);
    let mut i: usize = 0;
    while i < lists.rooms.len()
        invariant
            i <= lists.rooms@.len() == m.rooms.len(),
            back == spec_taken_back(m, person, room),
            spec_ascend(m.notes),
            lists@ == (NotesModel { rooms: lists.rooms@, ..m }),
            forall|k: int| 0 <= k < i ==> #[trigger] lists.rooms@[k] == back[k],
            forall|k: int| i <= k < m.rooms.len() ==> #[trigger] lists.rooms@[k] == m.rooms[k],
        decreases m.rooms.len() - i,
    {
        let of = lists.rooms[i];
        if of.room == room && matches!(of.stage, RoomStage::ToSend) && is_note_of(
            &lists.notes,
            of.note,
            person,
        ) {
            lists.rooms.set(i, RoomNote { stage: RoomStage::NotTicked, ..of });
        }
        i += 1;
    }
    proof {
        assert(lists.rooms@ =~= back);
    }
}

/// HA-9. The user stopped the sending of a note.
fn stop(lists: &mut SavedNotes, note: u64)
    ensures
        final(lists)@ == spec_stopped(old(lists)@, note),
{
    let ghost m = lists@;
    let ghost stopped = spec_stopped(m, note);
    let mut i: usize = 0;
    while i < lists.notes.len()
        invariant
            i <= lists.notes@.len() == m.notes.len(),
            stopped == spec_stopped(m, note),
            lists@ == (NotesModel { notes: lists.notes@, ..m }),
            forall|k: int| 0 <= k < i ==> #[trigger] lists.notes@[k] == stopped.notes[k],
            forall|k: int| i <= k < m.notes.len() ==> #[trigger] lists.notes@[k] == m.notes[k],
        decreases m.notes.len() - i,
    {
        let of = lists.notes[i];
        if of.key == note
            && matches!(
            of.after_join,
            AfterJoin::WhenTheyJoin | AfterJoin::WithMyNextMessage
        ) {
            lists.notes.set(i, Note { after_join: AfterJoin::Ask, ..of });
        }
        i += 1;
    }
    proof {
        assert(lists.notes@ =~= stopped.notes);
    }
    let mut j: usize = 0;
    while j < lists.rooms.len()
        invariant
            j <= lists.rooms@.len() == m.rooms.len(),
            stopped == spec_stopped(m, note),
            lists@ == (NotesModel { notes: stopped.notes, rooms: lists.rooms@, ..m }),
            forall|k: int| 0 <= k < j ==> #[trigger] lists.rooms@[k] == stopped.rooms[k],
            forall|k: int| j <= k < m.rooms.len() ==> #[trigger] lists.rooms@[k] == m.rooms[k],
        decreases m.rooms.len() - j,
    {
        let room = lists.rooms[j];
        if room.note == note && matches!(room.stage, RoomStage::ToSend | RoomStage::Missed) {
            lists.rooms.set(j, RoomNote { stage: RoomStage::NotTicked, ..room });
        }
        j += 1;
    }
    proof {
        assert(lists.rooms@ =~= stopped.rooms);
    }
}

/// HA-3. A room of a note can't go along any more.
fn give_up(lists: &mut SavedNotes, note: u64, room: u64)
    ensures
        final(lists)@ == spec_given_up(old(lists)@, note, room),
{
    let ghost m = lists@;
    let ghost given_up = spec_given_up(m, note, room).rooms;
    let mut i: usize = 0;
    while i < lists.rooms.len()
        invariant
            i <= lists.rooms@.len() == m.rooms.len(),
            given_up == spec_given_up(m, note, room).rooms,
            lists@ == (NotesModel { rooms: lists.rooms@, ..m }),
            forall|k: int| 0 <= k < i ==> #[trigger] lists.rooms@[k] == given_up[k],
            forall|k: int| i <= k < m.rooms.len() ==> #[trigger] lists.rooms@[k] == m.rooms[k],
        decreases m.rooms.len() - i,
    {
        let of = lists.rooms[i];
        if of.note == note && of.room == room && matches!(of.stage, RoomStage::ToSend) {
            lists.rooms.set(i, RoomNote { stage: RoomStage::Missed, ..of });
        }
        i += 1;
    }
    proof {
        assert(lists.rooms@ =~= given_up);
    }
}

/// Which notes are among those with these keys.
fn named_notes(notes: &[Note], keys: &[u64]) -> (named: Vec<bool>)
    requires
        spec_ascend(notes@),
    ensures
        named@.len() == notes@.len(),
        forall|i: int|
            0 <= i < named@.len() ==> #[trigger] named@[i] == keys@.contains(notes@[i].key),
{
    let mut named: Vec<bool> = Vec::new();
    let mut i: usize = 0;
    while i < notes.len()
        invariant
            i <= notes@.len(),
            named@.len() == i,
            forall|k: int| 0 <= k < i ==> !#[trigger] named@[k],
        decreases notes@.len() - i,
    {
        named.push(false);
        i += 1;
    }
    let mut at: usize = 0;
    while at < keys.len()
        invariant
            at <= keys@.len(),
            spec_ascend(notes@),
            named@.len() == notes@.len(),
            forall|k: int|
                0 <= k < named@.len() ==> #[trigger] named@[k] == keys@.take(at as int).contains(
                    notes@[k].key,
                ),
        decreases keys@.len() - at,
    {
        let ghost before = named@;
        let place = place_of_note(notes, keys[at]);
        if let Some(place) = place {
            named.set(place, true);
        }
        proof {
            assert(keys@.take(at + 1) =~= keys@.take(at as int).push(keys@[at as int]));
            broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

        }
        at += 1;
    }
    proof {
        assert(keys@.take(at as int) =~= keys@);
    }
    named
}

/// HA-9. Notes an upload of a room as sent for the people of these notes. Tells whether
/// it went to anybody whose note had the room ticked and not sent.
fn mark_sent(
    lists: &mut SavedNotes,
    now_ms: u64,
    room: u64,
    to: &[u64],
    upload: Option<u64>,
) -> (went: bool)
    requires
        spec_sound(old(lists)@),
    ensures
        final(lists)@ == (NotesModel {
            rooms: spec_marked(old(lists)@.rooms, now_ms, room, to@, upload),
            ..old(lists)@
        }),
        went <==> exists|i: int|
            0 <= i < old(lists)@.rooms.len() && spec_goes_to(
                room,
                to@,
                #[trigger] old(lists)@.rooms[i],
            ),
        !went ==> final(lists)@.rooms == old(lists)@.rooms,
{
    let ghost m = lists@;
    let ghost marked = spec_marked(m.rooms, now_ms, room, to@, upload);
    let named = named_notes(&lists.notes, to);
    let mut went = false;
    let mut i: usize = 0;
    while i < lists.rooms.len()
        invariant
            i <= lists.rooms@.len() == m.rooms.len(),
            marked == spec_marked(m.rooms, now_ms, room, to@, upload),
            spec_sound(m),
            named@.len() == m.notes.len(),
            forall|k: int|
                0 <= k < named@.len() ==> #[trigger] named@[k] == to@.contains(m.notes[k].key),
            lists@ == (NotesModel { rooms: lists.rooms@, ..m }),
            went <==> exists|k: int| 0 <= k < i && spec_goes_to(room, to@, #[trigger] m.rooms[k]),
            forall|k: int| 0 <= k < i ==> #[trigger] lists.rooms@[k] == marked[k],
            forall|k: int| i <= k < m.rooms.len() ==> #[trigger] lists.rooms@[k] == m.rooms[k],
        decreases m.rooms.len() - i,
    {
        let of = lists.rooms[i];
        if of.room == room && matches!(of.stage, RoomStage::ToSend | RoomStage::Missed) {
            if let Some(place) = place_of_note(&lists.notes, of.note) {
                if named[place] {
                    lists.rooms.set(
                        i,
                        RoomNote { stage: RoomStage::Sent { upload, at_ms: now_ms }, ..of },
                    );
                    went = true;
                }
            }
        }
        i += 1;
    }
    proof {
        assert(lists.rooms@ =~= marked);
        if !went {
        }
    }
    went
}

/// HA-9. Notes the sessions of an upload.
fn note_sessions(went: &mut Vec<Went>, upload: u64, sessions: &[u64])
    ensures
        final(went)@ == old(went)@ + sessions@.map_values(|session: u64| Went { upload, session }),
{
    let ghost before = went@;
    let ghost more = sessions@.map_values(|session: u64| Went { upload, session });
    let mut i: usize = 0;
    while i < sessions.len()
        invariant
            i <= sessions@.len(),
            more == sessions@.map_values(|session: u64| Went { upload, session }),
            went@ == before + more.take(i as int),
        decreases sessions@.len() - i,
    {
        went.push(Went { upload, session: sessions[i] });
        i += 1;
    }
}

/// Whether a room is listed twice.
fn is_twice(rooms: &[ListedRoom]) -> (twice: bool)
    ensures
        twice == spec_twice(rooms@),
{
    let mut seen: BTreeSet<u64> = BTreeSet::new();
    let mut i: usize = 0;
    while i < rooms.len()
        invariant
            i <= rooms@.len(),
            btree_set_wf(&seen),
            forall|room: u64| #[trigger]
                seen@.contains(room) <==> exists|k: int|
                    0 <= k < i && (#[trigger] rooms@[k]).room == room,
            forall|a: int, b: int|
                0 <= a < b < i ==> (#[trigger] rooms@[a]).room != (#[trigger] rooms@[b]).room,
        decreases rooms@.len() - i,
    {
        if !seen.insert(rooms[i].room) {
            return true;
        }
        i += 1;
    }
    false
}

/// The keys of the notes with a room that is still to go.
fn sending_notes(rooms: &[RoomNote]) -> (keys: BTreeSet<u64>)
    ensures
        btree_set_wf(&keys),
        forall|key: u64| #[trigger] keys@.contains(key) <==> spec_sending(rooms@, key),
{
    let mut keys: BTreeSet<u64> = BTreeSet::new();
    let mut i: usize = 0;
    while i < rooms.len()
        invariant
            i <= rooms@.len(),
            btree_set_wf(&keys),
            forall|key: u64| #[trigger]
                keys@.contains(key) <==> exists|k: int|
                    0 <= k < i && (#[trigger] rooms@[k]).note == key && rooms@[k].stage is ToSend,
        decreases rooms@.len() - i,
    {
        if matches!(rooms[i].stage, RoomStage::ToSend) {
            keys.insert(rooms[i].note);
        }
        i += 1;
    }
    keys
}

/// HA-7. Makes a place for one more note, and tells whether there is one.
fn make_place(lists: &mut SavedNotes) -> (is_place: bool)
    requires
        spec_sound(old(lists)@),
    ensures
        match spec_with_place(old(lists)@) {
            Some(place) => is_place && final(lists)@ == place,
            None => !is_place && final(lists)@ == old(lists)@,
        },
{
    if lists.notes.len() < MOST_NOTES {
        return true;
    }
    let ghost m = lists@;
    let sending = sending_notes(&lists.rooms);
    let mut i: usize = 0;
    proof {
        lemma_gives_way(m, m.notes.len() as int);
    }
    while i < lists.notes.len()
        invariant
            i <= m.notes.len(),
            m == lists@,
            btree_set_wf(&sending),
            forall|key: u64| #[trigger] sending@.contains(key) <==> spec_sending(m.rooms, key),
            forall|k: int| 0 <= k < i ==> #[trigger] spec_sending(m.rooms, m.notes[k].key),
        ensures
            i <= m.notes.len(),
            forall|k: int| 0 <= k < i ==> #[trigger] spec_sending(m.rooms, m.notes[k].key),
            i < m.notes.len() ==> !spec_sending(m.rooms, m.notes[i as int].key),
        decreases m.notes.len() - i,
    {
        if !sending.contains(&lists.notes[i].key) {
            break;
        }
        i += 1;
    }
    if i >= lists.notes.len() {
        return false;
    }
    lists.notes.remove(i);
    tidy(lists, false);
    true
}

/// HA-6. Notes the rooms of an invitation, with their ticks.
fn list_rooms(noted: &mut Vec<RoomNote>, note: u64, rooms: &[ListedRoom])
    ensures
        final(noted)@ == old(noted)@ + rooms@.map_values(
            |room: ListedRoom|
                RoomNote {
                    note,
                    room: room.room,
                    stage: if room.ticked {
                        RoomStage::ToSend
                    } else {
                        RoomStage::NotTicked
                    },
                },
        ),
{
    let ghost before = noted@;
    let ghost more = rooms@.map_values(
        |room: ListedRoom|
            RoomNote {
                note,
                room: room.room,
                stage: if room.ticked {
                    RoomStage::ToSend
                } else {
                    RoomStage::NotTicked
                },
            },
    );
    let mut i: usize = 0;
    while i < rooms.len()
        invariant
            i <= rooms@.len() == more.len(),
            forall|k: int|
                0 <= k < more.len() ==> #[trigger] more[k] == (RoomNote {
                    note,
                    room: rooms@[k].room,
                    stage: if rooms@[k].ticked {
                        RoomStage::ToSend
                    } else {
                        RoomStage::NotTicked
                    },
                }),
            noted@ == before + more.take(i as int),
        decreases rooms@.len() - i,
    {
        let stage = if rooms[i].ticked {
            RoomStage::ToSend
        } else {
            RoomStage::NotTicked
        };
        noted.push(RoomNote { note, room: rooms[i].room, stage });
        i += 1;
    }
}

/// HA-6. Settles the rooms that the person is in already and whose history is not to go.
fn settle_at_once(settled: &mut Vec<Settled>, person: u64, rooms: &[ListedRoom], already_in: &[u64])
    ensures
        final(settled)@ == spec_with_settled(
            old(settled)@,
            person,
            spec_settled_at_once(rooms@, already_in@),
        ),
{
    let ghost before = settled@;
    let ghost at_once = |room: u64| !rooms@.contains(ListedRoom { room, ticked: true });
    let mut ticked: BTreeSet<u64> = BTreeSet::new();
    let mut i: usize = 0;
    while i < rooms.len()
        invariant
            i <= rooms@.len(),
            btree_set_wf(&ticked),
            forall|room: u64| #[trigger]
                ticked@.contains(room) <==> exists|k: int|
                    0 <= k < i && #[trigger] rooms@[k] == (ListedRoom { room, ticked: true }),
        decreases rooms@.len() - i,
    {
        if rooms[i].ticked {
            ticked.insert(rooms[i].room);
        }
        i += 1;
    }
    let mut known: BTreeSet<u64> = BTreeSet::new();
    let mut j: usize = 0;
    while j < settled.len()
        invariant
            j <= settled@.len(),
            settled@ == before,
            btree_set_wf(&known),
            forall|room: u64| #[trigger]
                known@.contains(room) <==> exists|k: int|
                    0 <= k < j && #[trigger] before[k] == (Settled { person, room }),
        decreases settled@.len() - j,
    {
        if settled[j].person == person {
            known.insert(settled[j].room);
        }
        j += 1;
    }
    let mut at: usize = 0;
    while at < already_in.len()
        invariant
            at <= already_in@.len(),
            at_once == |room: u64| !rooms@.contains(ListedRoom { room, ticked: true }),
            btree_set_wf(&ticked),
            btree_set_wf(&known),
            forall|room: u64| #[trigger] ticked@.contains(room) == !at_once(room),
            forall|room: u64| #[trigger]
                known@.contains(room) == settled@.contains(Settled { person, room }),
            settled@ == spec_with_settled(
                before,
                person,
                already_in@.take(at as int).filter(at_once),
            ),
        decreases already_in@.len() - at,
    {
        let room = already_in[at];
        proof {
            lemma_filter_step(already_in@, at as int, at_once);
            let so_far = already_in@.take(at as int).filter(at_once);
            assert(so_far.push(room).drop_last() =~= so_far);
            broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

        }
        if !ticked.contains(&room) && known.insert(room) {
            settled.push(Settled { person, room });
        }
        at += 1;
    }
    proof {
        assert(already_in@.take(at as int) =~= already_in@);
    }
}

/// Whether one of these is true.
fn some_true(marks: &[bool]) -> (some: bool)
    ensures
        some <==> marks@.contains(true),
{
    let mut i: usize = 0;
    while i < marks.len()
        invariant
            i <= marks@.len(),
            forall|k: int| 0 <= k < i ==> !#[trigger] marks@[k],
        decreases marks@.len() - i,
    {
        if marks[i] {
            return true;
        }
        i += 1;
    }
    false
}

/// HA-8. Which notes hold on by themselves or by a room that is still to go: their person
/// has not joined the space, or some of it can go along yet.
fn held_by_sending(lists: &SavedNotes) -> (holds: Vec<bool>)
    requires
        spec_ascend(lists@.notes),
    ensures
        holds@.len() == lists@.notes.len(),
        forall|i: int|
            0 <= i < holds@.len() ==> #[trigger] holds@[i] == spec_holds(
                lists@,
                i,
                lists@.rooms.len() as int,
                0,
            ),
{
    let ghost m = lists@;
    let mut holds: Vec<bool> = Vec::new();
    let mut i: usize = 0;
    while i < lists.notes.len()
        invariant
            i <= m.notes.len(),
            m == lists@,
            holds@.len() == i,
            forall|k: int| 0 <= k < i ==> #[trigger] holds@[k] == spec_holds(m, k, 0, 0),
        decreases m.notes.len() - i,
    {
        holds.push(!lists.notes[i].joined);
        i += 1;
    }
    let mut at: usize = 0;
    while at < lists.rooms.len()
        invariant
            at <= m.rooms.len(),
            m == lists@,
            spec_ascend(m.notes),
            holds@.len() == m.notes.len(),
            forall|k: int|
                0 <= k < holds@.len() ==> #[trigger] holds@[k] == spec_holds(m, k, at as int, 0),
        decreases m.rooms.len() - at,
    {
        let room = lists.rooms[at];
        let ghost before = holds@;
        let place = if matches!(room.stage, RoomStage::ToSend) {
            place_of_note(&lists.notes, room.note)
        } else {
            None
        };
        if let Some(place) = place {
            holds.set(place, true);
        }
        at += 1;
    }
    holds
}

/// HA-8. Which notes are finished.
fn finished(lists: &SavedNotes) -> (done: Vec<bool>)
    requires
        spec_ascend(lists@.notes),
    ensures
        done@.len() == lists@.notes.len(),
        forall|i: int|
            0 <= i < done@.len() ==> #[trigger] done@[i] == spec_finished(lists@, lists@.notes[i]),
{
    let ghost m = lists@;
    let ghost all = m.rooms.len() as int;
    let mut holds = held_by_sending(lists);
    let open = some_false(&holds);
    let mut at: usize = 0;
    if open {
        let settled = pairs_of(&lists.settled);
        while at < lists.rooms.len()
            invariant
                at <= m.rooms.len(),
                m == lists@,
                all == m.rooms.len(),
                spec_ascend(m.notes),
                btree_set_wf(&settled),
                forall|person: u64, room: u64| #[trigger]
                    settled@.contains((person, room)) <==> m.settled.contains(
                        Settled { person, room },
                    ),
                holds@.len() == m.notes.len(),
                forall|k: int|
                    0 <= k < holds@.len() ==> #[trigger] holds@[k] == spec_holds(
                        m,
                        k,
                        all,
                        at as int,
                    ),
            decreases m.rooms.len() - at,
        {
            let room = lists.rooms[at];
            let ghost before = holds@;
            let place = place_of_note(&lists.notes, room.note);
            if let Some(place) = place {
                if !holds[place] && !settled.contains(&(lists.notes[place].person, room.room)) {
                    holds.set(place, true);
                }
            }
            at += 1;
        }
    }
    let mut done: Vec<bool> = Vec::new();
    let mut i: usize = 0;
    while i < holds.len()
        invariant
            i <= holds@.len() == m.notes.len(),
            m == lists@,
            all == m.rooms.len(),
            0 <= at <= all,
            at < all ==> forall|k: int| 0 <= k < holds@.len() ==> #[trigger] holds@[k],
            forall|k: int|
                0 <= k < holds@.len() ==> #[trigger] holds@[k] == spec_holds(m, k, all, at as int),
            done@.len() == i,
            forall|k: int| 0 <= k < i ==> #[trigger] done@[k] == spec_finished(m, m.notes[k]),
        decreases holds@.len() - i,
    {
        proof {
            assert(holds@[i as int] == spec_holds(m, i as int, all, at as int));
        }
        done.push(!holds[i]);
        i += 1;
    }
    done
}

/// Whether one of these is false.
fn some_false(marks: &[bool]) -> (some: bool)
    ensures
        some <==> marks@.contains(false),
{
    let mut i: usize = 0;
    while i < marks.len()
        invariant
            i <= marks@.len(),
            forall|k: int| 0 <= k < i ==> #[trigger] marks@[k],
        decreases marks@.len() - i,
    {
        if !marks[i] {
            return true;
        }
        i += 1;
    }
    false
}

/// HA-12. What is settled, as a set: a look through the list for each room of each note
/// would take too long.
fn pairs_of(settled: &[Settled]) -> (pairs: BTreeSet<(u64, u64)>)
    ensures
        btree_set_wf(&pairs),
        forall|person: u64, room: u64| #[trigger]
            pairs@.contains((person, room)) <==> settled@.contains(Settled { person, room }),
{
    let mut pairs: BTreeSet<(u64, u64)> = BTreeSet::new();
    let mut i: usize = 0;
    while i < settled.len()
        invariant
            i <= settled@.len(),
            btree_set_wf(&pairs),
            forall|person: u64, room: u64| #[trigger]
                pairs@.contains((person, room)) <==> settled@.take(i as int).contains(
                    Settled { person, room },
                ),
        decreases settled@.len() - i,
    {
        proof {
            assert(settled@.take(i + 1) =~= settled@.take(i as int).push(settled@[i as int]));
            broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

        }
        pairs.insert((settled[i].person, settled[i].room));
        i += 1;
    }
    proof {
        assert(settled@.take(i as int) =~= settled@);
    }
    pairs
}

/// HA-8. The notes that are not finished.
fn unfinished(lists: &SavedNotes, done: &[bool]) -> (notes: Vec<Note>)
    requires
        done@.len() == lists@.notes.len(),
        forall|i: int|
            0 <= i < done@.len() ==> #[trigger] done@[i] == spec_finished(lists@, lists@.notes[i]),
    ensures
        notes@ == lists@.notes.filter(|note: Note| !spec_finished(lists@, note)),
{
    let ghost m = lists@;
    let ghost keep = |note: Note| !spec_finished(m, note);
    let mut notes: Vec<Note> = Vec::new();
    let mut i: usize = 0;
    while i < lists.notes.len()
        invariant
            i <= m.notes.len(),
            m == lists@,
            keep == |note: Note| !spec_finished(m, note),
            done@.len() == m.notes.len(),
            forall|k: int|
                0 <= k < done@.len() ==> #[trigger] done@[k] == spec_finished(m, m.notes[k]),
            notes@ == m.notes.take(i as int).filter(keep),
        decreases m.notes.len() - i,
    {
        proof {
            lemma_filter_step(m.notes, i as int, keep);
        }
        if !done[i] {
            notes.push(lists.notes[i]);
        }
        i += 1;
    }
    proof {
        assert(m.notes.take(i as int) =~= m.notes);
    }
    notes
}

/// HA-8. The rooms of these notes.
fn rooms_of(rooms: &[RoomNote], notes: &[Note]) -> (left: Vec<RoomNote>)
    requires
        spec_ascend(notes@),
    ensures
        left@ == rooms@.filter(|room: RoomNote| spec_noted(notes@, room.note)),
{
    let ghost keep = |room: RoomNote| spec_noted(notes@, room.note);
    let mut left: Vec<RoomNote> = Vec::new();
    let mut i: usize = 0;
    while i < rooms.len()
        invariant
            i <= rooms@.len(),
            spec_ascend(notes@),
            keep == |room: RoomNote| spec_noted(notes@, room.note),
            left@ == rooms@.take(i as int).filter(keep),
        decreases rooms@.len() - i,
    {
        proof {
            lemma_filter_step(rooms@, i as int, keep);
        }
        if place_of_note(notes, rooms[i].note).is_some() {
            left.push(rooms[i]);
        }
        i += 1;
    }
    proof {
        assert(rooms@.take(i as int) =~= rooms@);
    }
    left
}

/// The people of these notes.
fn people_of(notes: &[Note]) -> (people: BTreeSet<u64>)
    ensures
        btree_set_wf(&people),
        forall|person: u64| #[trigger] people@.contains(person) <==> spec_known(notes@, person),
{
    let mut people: BTreeSet<u64> = BTreeSet::new();
    let mut i: usize = 0;
    while i < notes.len()
        invariant
            i <= notes@.len(),
            btree_set_wf(&people),
            forall|person: u64| #[trigger]
                people@.contains(person) <==> exists|k: int|
                    0 <= k < i && (#[trigger] notes@[k]).person == person,
        decreases notes@.len() - i,
    {
        people.insert(notes[i].person);
        i += 1;
    }
    people
}

/// HA-8. What is settled of the people of these notes.
fn settled_of(settled: &[Settled], notes: &[Note]) -> (left: Vec<Settled>)
    ensures
        left@ == settled@.filter(|pair: Settled| spec_known(notes@, pair.person)),
{
    let ghost keep = |pair: Settled| spec_known(notes@, pair.person);
    let people = people_of(notes);
    let mut left: Vec<Settled> = Vec::new();
    let mut i: usize = 0;
    while i < settled.len()
        invariant
            i <= settled@.len(),
            btree_set_wf(&people),
            forall|person: u64| #[trigger] people@.contains(person) <==> spec_known(notes@, person),
            keep == |pair: Settled| spec_known(notes@, pair.person),
            left@ == settled@.take(i as int).filter(keep),
        decreases settled@.len() - i,
    {
        proof {
            lemma_filter_step(settled@, i as int, keep);
        }
        if people.contains(&settled[i].person) {
            left.push(settled[i]);
        }
        i += 1;
    }
    proof {
        assert(settled@.take(i as int) =~= settled@);
    }
    left
}

/// The uploads that these rooms name.
fn uploads_of(rooms: &[RoomNote]) -> (uploads: BTreeSet<u64>)
    ensures
        btree_set_wf(&uploads),
        forall|upload: u64| #[trigger] uploads@.contains(upload) <==> spec_used(rooms@, upload),
{
    let mut uploads: BTreeSet<u64> = BTreeSet::new();
    let mut i: usize = 0;
    while i < rooms.len()
        invariant
            i <= rooms@.len(),
            btree_set_wf(&uploads),
            forall|upload: u64| #[trigger]
                uploads@.contains(upload) <==> exists|k: int|
                    0 <= k < i && ((#[trigger] rooms@[k]).stage matches RoomStage::Sent {
                        upload: Some(is),
                        ..
                    } && is == upload),
        decreases rooms@.len() - i,
    {
        if let RoomStage::Sent { upload: Some(upload), .. } = rooms[i].stage {
            uploads.insert(upload);
        }
        i += 1;
    }
    uploads
}

/// HA-8. The sessions of the uploads that these rooms name. The sessions of one upload
/// were noted together, so the answer for the last one mostly serves the next too.
fn went_of(went: &[Went], rooms: &[RoomNote]) -> (left: Vec<Went>)
    ensures
        left@ == went@.filter(|went: Went| spec_used(rooms@, went.upload)),
{
    let ghost keep = |went: Went| spec_used(rooms@, went.upload);
    let uploads = uploads_of(rooms);
    let mut left: Vec<Went> = Vec::new();
    let mut last: Option<(u64, bool)> = None;
    let mut i: usize = 0;
    while i < went.len()
        invariant
            i <= went@.len(),
            btree_set_wf(&uploads),
            forall|upload: u64| #[trigger] uploads@.contains(upload) <==> spec_used(rooms@, upload),
            last matches Some((upload, used)) ==> used == spec_used(rooms@, upload),
            keep == |went: Went| spec_used(rooms@, went.upload),
            left@ == went@.take(i as int).filter(keep),
        decreases went@.len() - i,
    {
        proof {
            lemma_filter_step(went@, i as int, keep);
        }
        let one = went[i];
        let used = match last {
            Some((upload, used)) if upload == one.upload => used,
            _ => uploads.contains(&one.upload),
        };
        last = Some((one.upload, used));
        if used {
            left.push(one);
        }
        i += 1;
    }
    proof {
        assert(went@.take(i as int) =~= went@);
    }
    left
}

// ---------------------------------------------------------------------------
// What came with somebody else's invitation.
// ---------------------------------------------------------------------------
/// An invitation to a space that the account accepted. The account keeps the last
/// one of each space, from the moment it accepts until it leaves the space. Where a
/// list has several of one space, the last of them counts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AcceptedSpace {
    /// The space.
    pub space: u64,
    /// Who invited the account.
    pub by: u64,
    /// The identity key they had when it accepted.
    pub identity: u64,
    /// The account is still in the space.
    pub still_in: bool,
}

/// What is known of an offer when the shell asks whether to take it without a
/// question, all of it read for this call.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct UnaskedFacts {
    /// What decides whether it may be shown and approved at all (HX-14).
    pub now: OfferFacts,
    /// The sender's identity key now, `None` where there is none.
    pub key: Option<u64>,
    /// How long ago this device joined the room, in whole milliseconds by its own
    /// clock. `None` where another device of the account joined it, where that is not
    /// known, or where the clock says that it is still to come. A time that the
    /// homeserver gives never counts.
    pub joined_ms_ago: Option<u64>,
    /// Whether somebody had invited the account to the room itself when it joined,
    /// `None` where that is not known.
    pub invited_to_room: Option<bool>,
    /// The room's timeline, and whether the user opened it for this offer to be taken.
    pub open: RoomOpen,
}

/// Whether the timeline of an offer's room is open.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RoomOpen {
    /// It is not.
    No,
    /// It is, and the user has not opened it since the offer came: it was open then,
    /// or kyubi opened it by itself.
    Before,
    /// It is, by an act of the user after the offer came.
    After,
}

/// Whether an offer is taken without a question.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Unasked {
    /// It is not: it stays an offer, and waits for a yes.
    Ask,
    /// It is, but only once the user opens the room, or opens it again. Nothing is
    /// fetched before.
    WhenOpened,
    /// It is, now. The shell gives an
    /// [`OfferInput::Approved`](crate::history_share::OfferInput::Approved) with this
    /// as `shown_as`, so everything component 186 asks of an approval holds too.
    Take(KnownAs),
}

/// HA-16. Whether an offer belongs to an invitation to a space that the account
/// accepted, the last one there is of that space.
pub closed spec fn spec_belongs(
    offer: Offer,
    facts: UnaskedFacts,
    door: Door,
    accepted: Seq<AcceptedSpace>,
) -> bool {
    exists|i: int|
        {
            &&& 0 <= i < accepted.len()
            &&& (#[trigger] accepted[i]).by == offer.sender
            &&& facts.key == Some(accepted[i].identity)
            &&& accepted[i].still_in
            &&& spec_lets_in(door, accepted[i].space)
            &&& forall|j: int|
                i < j < accepted.len() ==> (#[trigger] accepted[j]).space != accepted[i].space
        }
}

/// HA-16. Whether an offer is taken without a question.
pub closed spec fn spec_unasked(
    offer: Offer,
    facts: UnaskedFacts,
    door: Door,
    accepted: Seq<AcceptedSpace>,
) -> Unasked {
    let known_as = match facts.now.identity {
        PersonIdentity::Verified => Some(KnownAs::Verified),
        PersonIdentity::NotVerified => Some(KnownAs::NotVerified),
        _ => None,
    };
    let taken = {
        &&& offer.phase is Waiting
        &&& !offer.declined
        &&& facts.now.whose is Other
        &&& facts.now.membership == Some(Membership::Joined)
        &&& facts.now.their_membership == Some(Membership::Joined)
        &&& !facts.now.ignored
        &&& facts.now.device is Signed
        &&& facts.joined_ms_ago matches Some(ago) && ago < UNASKED_MS
        &&& facts.invited_to_room == Some(false)
        &&& spec_belongs(offer, facts, door, accepted)
    };
    match known_as {
        Some(known_as) if taken => match (facts.open, facts.joined_ms_ago) {
            (RoomOpen::After, _) => Unasked::Take(known_as),
            (RoomOpen::Before, Some(ago)) if ago < AT_ONCE_MS => Unasked::Take(known_as),
            _ => Unasked::WhenOpened,
        },
        _ => Unasked::Ask,
    }
}

/// Decides whether an offer that came to the account is taken without a question.
/// The shell asks for each offer of a room when the user opens the room, and for one
/// that arrives while the room is open. `door` is of the offer's room.
///
/// - HA-16: exactly an offer that waits, whose sender the user never answered not now
///   for this room, for a room that this device joined less than 24 hours ago by its own
///   clock, without an invitation to the room itself, and that lets in the members of a
///   space to which this very sender invited the account, which accepted and is still
///   there; from a device that the sender's identity signed, with the identity key they
///   had at the accepting, which is neither changed nor replaced; while both are in the
///   room, the sender is not ignored and is no account kyubi holds. Nothing is fetched
///   but after the user opened the room with the offer there, or while it is open and
///   the joining is less than an hour ago.
/// - HA-17: the function has no precondition and never panics.
pub fn taken_unasked(
    offer: &Offer,
    facts: &UnaskedFacts,
    door: &Door,
    accepted: &[AcceptedSpace],
) -> (unasked: Unasked)
    ensures
        unasked == spec_unasked(*offer, *facts, *door, accepted@),
        // HA-16.
        !(unasked is Ask) <==> {
            &&& offer.phase == OfferPhase::Waiting
            &&& !offer.declined
            &&& facts.now.whose == PartyKind::Other
            &&& facts.now.membership == Some(Membership::Joined)
            &&& facts.now.their_membership == Some(Membership::Joined)
            &&& !facts.now.ignored
            &&& facts.now.device == SenderDevice::Signed
            &&& facts.now.identity == PersonIdentity::Verified || facts.now.identity
                == PersonIdentity::NotVerified
            &&& facts.joined_ms_ago matches Some(ago) && ago < 86_400_000
            &&& facts.invited_to_room matches Some(invited) && !invited
            &&& door.rule == Some(JoinRule::Restricted) || door.rule == Some(
                JoinRule::KnockRestricted,
            )
            &&& exists|i: int|
                0 <= i < accepted@.len() && (#[trigger] accepted@[i]).by == offer.sender
                    && accepted@[i].still_in && facts.key == Some(accepted@[i].identity)
                    && door.spaces@.contains(accepted@[i].space) && !exists|j: int|
                    i < j < accepted@.len() && (#[trigger] accepted@[j]).space == accepted@[i].space
        },
        // HA-16. Nothing is fetched before the user opens the room, but in the hour after
        // the joining.
        !(unasked is Ask) ==> (unasked is Take <==> facts.open == RoomOpen::After || facts.open
            == RoomOpen::Before && (facts.joined_ms_ago matches Some(ago) && ago < 3_600_000)),
        unasked matches Unasked::Take(known_as) ==> known_as == if facts.now.identity
            == PersonIdentity::Verified {
            KnownAs::Verified
        } else {
            KnownAs::NotVerified
        },
{
    let known_as = match facts.now.identity {
        PersonIdentity::Verified => KnownAs::Verified,
        PersonIdentity::NotVerified => KnownAs::NotVerified,
        _ => return Unasked::Ask,
    };
    let ago = match facts.joined_ms_ago {
        Some(ago) if ago < UNASKED_MS => ago,
        _ => return Unasked::Ask,
    };
    if !matches!(offer.phase, OfferPhase::Waiting) || offer.declined
        || !matches!(
        facts.now.whose,
        PartyKind::Other
    )
        || !matches!(facts.now.membership, Some(Membership::Joined))
        || !matches!(
        facts.now.their_membership,
        Some(Membership::Joined)
    )
        || facts.now.ignored || !matches!(facts.now.device, SenderDevice::Signed)
        || !matches!(
        facts.invited_to_room,
        Some(false)
    ) || !belongs(
        offer,
        facts,
        door,
        accepted,
    ) {
        return Unasked::Ask;
    }
    match facts.open {
        RoomOpen::After => Unasked::Take(known_as),
        RoomOpen::Before if ago < AT_ONCE_MS => Unasked::Take(known_as),
        _ => Unasked::WhenOpened,
    }
}

/// HA-16. Whether an offer belongs to an invitation to a space that the account
/// accepted, the last one there is of that space.
fn belongs(
    offer: &Offer,
    facts: &UnaskedFacts,
    door: &Door,
    accepted: &[AcceptedSpace],
) -> (belongs: bool)
    ensures
        belongs == spec_belongs(*offer, *facts, *door, accepted@),
{
    let Some(key) = facts.key else {
        return false;
    };
    let mut i: usize = 0;
    while i < accepted.len()
        invariant
            i <= accepted@.len(),
            facts.key == Some(key),
            forall|k: int|
                0 <= k < i ==> !((#[trigger] accepted@[k]).by == offer.sender && facts.key == Some(
                    accepted@[k].identity,
                ) && accepted@[k].still_in && spec_lets_in(*door, accepted@[k].space) && forall|
                    j: int,
                |
                    k < j < accepted@.len() ==> (#[trigger] accepted@[j]).space
                        != accepted@[k].space),
        decreases accepted@.len() - i,
    {
        let one = accepted[i];
        if one.by == offer.sender && one.identity == key && one.still_in && lets_in(door, one.space)
            && last_of_space(accepted, i) {
            return true;
        }
        i += 1;
    }
    false
}

/// HA-16. Whether no later record is of the space of this one.
fn last_of_space(accepted: &[AcceptedSpace], at: usize) -> (last: bool)
    requires
        at < accepted@.len(),
    ensures
        last <==> forall|j: int|
            at < j < accepted@.len() ==> (#[trigger] accepted@[j]).space
                != accepted@[at as int].space,
{
    let len = accepted.len();
    let mut j: usize = at + 1;
    while j < len
        invariant
            len == accepted@.len(),
            at < j <= accepted@.len(),
            forall|k: int|
                at < k < j ==> (#[trigger] accepted@[k]).space != accepted@[at as int].space,
        decreases accepted@.len() - j,
    {
        if accepted[j].space == accepted[at].space {
            return false;
        }
        j += 1;
    }
    true
}

// ---------------------------------------------------------------------------
// The rules a second time.
// ---------------------------------------------------------------------------
/// One call that changes the notes, for what holds over any run of them.
pub ghost enum NotesCall {
    /// [`Notes::step`].
    Step(u64, NotesInput),
    /// [`Notes::invited`].
    Invited(u64, Invitation, Seq<ListedRoom>, Seq<u64>),
    /// [`Notes::sent_ahead`].
    SentAhead(u64, u64, Seq<u64>, Seq<u64>),
    /// [`Notes::joined_room`].
    JoinedRoom(u64, u64, u64, Option<Seq<Held>>),
}

/// The notes after one call.
pub closed spec fn spec_called(m: NotesModel, call: NotesCall) -> NotesModel {
    match call {
        NotesCall::Step(now_ms, input) => spec_step(m, now_ms, input),
        NotesCall::Invited(now_ms, new, rooms, already_in) => spec_invited(
            m,
            now_ms,
            new,
            rooms,
            already_in,
        ).0,
        NotesCall::SentAhead(now_ms, room, to, sessions) => spec_sent_ahead(
            m,
            now_ms,
            room,
            to,
            sessions,
        ),
        NotesCall::JoinedRoom(now_ms, person, room, held) => spec_joined_room(
            m,
            now_ms,
            person,
            room,
            held,
        ),
    }
}

/// The notes after a run of calls.
pub closed spec fn spec_run(m: NotesModel, calls: Seq<NotesCall>) -> NotesModel
    decreases calls.len(),
{
    if calls.len() == 0 {
        m
    } else {
        spec_called(spec_run(m, calls.drop_last()), calls.last())
    }
}

/// HA-13. Whether a call leaves open what the ticked room of a note means for its person,
/// by the notes before it. These end it: *Not now*, a share with them in the room, a stop
/// of the invitation, a joining with the keys read that finds nothing missing, and an
/// invitation to another space that finds them in the room and does not tick it.
pub closed spec fn spec_leaves_open(
    m: NotesModel,
    call: NotesCall,
    key: u64,
    person: u64,
    room: u64,
) -> bool {
    match call {
        NotesCall::Step(_, NotesInput::NotNow { person: who, room: of })
        | NotesCall::Step(_, NotesInput::Shared { person: who, room: of }) => who != person || of
            != room,
        NotesCall::Step(_, NotesInput::Stopped { note }) => note != key,
        NotesCall::Step(..) => true,
        NotesCall::Invited(_, new, rooms, already_in) => new.person != person
            || !already_in.contains(room) || rooms.contains(ListedRoom { room, ticked: true }),
        NotesCall::SentAhead(..) => true,
        NotesCall::JoinedRoom(now_ms, who, of, held) => who != person || of != room || (
        held matches Some(held) ==> spec_missing(spec_aged(m, now_ms), person, room, held).len()
            > 0),
    }
}

/// HA-13. Whether each call of a run leaves it open.
pub closed spec fn spec_stays_open(
    m: NotesModel,
    calls: Seq<NotesCall>,
    key: u64,
    person: u64,
    room: u64,
) -> bool
    decreases calls.len(),
{
    calls.len() == 0 || spec_stays_open(m, calls.drop_last(), key, person, room)
        && spec_leaves_open(spec_run(m, calls.drop_last()), calls.last(), key, person, room)
}

/// HA-1, HA-2 in values. Space 5. The rooms 3, 1 and 2 fit, and 3 is listed twice.
/// Each of the others lacks one thing: it names another space, is open to
/// everybody, is not encrypted, or not known to be, is closed to new members, is
/// not listed, has no key, or the account is not in it.
proof fn lemma_ha1_the_list_in_values(names: Door, another: Door, open: Door)
    requires
        names.rule == Some(JoinRule::Restricted),
        names.spaces@ == seq![6u64, 5u64],
        another.rule == Some(JoinRule::Restricted),
        another.spaces@ == seq![6u64],
        open.rule == Some(JoinRule::Public),
        open.spaces@ == seq![5u64],
    ensures
        ({
            let fits = |room: u64|
                RoomFacts {
                    room,
                    membership: Some(Membership::Joined),
                    encrypted: Some(true),
                    visibility: HistoryVisibility::Shared,
                    door: names,
                    listed: true,
                    shareable_key: true,
                };
            let one = fits(4);
            &&& spec_fits(5, one)
            &&& spec_fits(5, RoomFacts { visibility: HistoryVisibility::WorldReadable, ..one })
            &&& spec_fits(6, one)
            // One thing at a time.
            &&& !spec_fits(7, one)
            &&& !spec_fits(5, RoomFacts { door: another, ..one })
            &&& !spec_fits(5, RoomFacts { door: open, ..one })
            &&& !spec_fits(5, RoomFacts { encrypted: Some(false), ..one })
            &&& !spec_fits(5, RoomFacts { encrypted: None, ..one })
            &&& !spec_fits(5, RoomFacts { visibility: HistoryVisibility::Invited, ..one })
            &&& !spec_fits(5, RoomFacts { visibility: HistoryVisibility::Joined, ..one })
            &&& !spec_fits(5, RoomFacts { visibility: HistoryVisibility::Unknown, ..one })
            &&& !spec_fits(5, RoomFacts { listed: false, ..one })
            &&& !spec_fits(5, RoomFacts { shareable_key: false, ..one })
            &&& !spec_fits(5, RoomFacts { membership: Some(Membership::Invited), ..one })
            &&& !spec_fits(
                5,
                RoomFacts { membership: None, ..one },
            )
            // In the space's order, not by number, and each once.
            &&& spec_fitting(
                5,
                seq![fits(3), RoomFacts { listed: false, ..fits(4) }, fits(1), fits(3), fits(2)],
            ) == seq![3u64, 1u64, 2u64]
        }),
{
    assert(names.spaces@[0] == 6 && names.spaces@[1] == 5);
    assert(open.spaces@[0] == 5);
    let fits = |room: u64|
        RoomFacts {
            room,
            membership: Some(Membership::Joined),
            encrypted: Some(true),
            visibility: HistoryVisibility::Shared,
            door: names,
            listed: true,
            shareable_key: true,
        };
    let bad = RoomFacts { listed: false, ..fits(4) };
    let all = seq![fits(3), bad, fits(1), fits(3), fits(2)];
    assert(all.drop_last() =~= seq![fits(3), bad, fits(1), fits(3)]);
    assert(all.drop_last().drop_last() =~= seq![fits(3), bad, fits(1)]);
    assert(all.drop_last().drop_last().drop_last() =~= seq![fits(3), bad]);
    assert(all.drop_last().drop_last().drop_last().drop_last() =~= seq![fits(3)]);
    assert(seq![fits(3)].drop_last() =~= Seq::<RoomFacts>::empty());
    reveal_with_fuel(spec_fitting, 7);
    assert(spec_fitting(5, seq![fits(3)]) =~= seq![3u64]);
    assert(spec_fitting(5, seq![fits(3), bad]) =~= seq![3u64]);
    assert(spec_fitting(5, seq![fits(3), bad, fits(1)]) =~= seq![3u64, 1u64]);
    assert(seq![3u64, 1u64][0] == 3);
    assert(spec_fitting(5, seq![fits(3), bad, fits(1), fits(3)]) =~= seq![3u64, 1u64]);
    assert(spec_fitting(5, all) =~= seq![3u64, 1u64, 2u64]);
}

/// HA-2. A room that stands later in the space never takes the place of an earlier
/// one: what the first `n` rooms give is the beginning of what all give, so what is
/// left out of the first 200 is what comes last.
pub proof fn lemma_ha2_the_first_ones_stay(space: u64, rooms: Seq<RoomFacts>, n: int)
    requires
        0 <= n <= rooms.len(),
    ensures
        spec_fitting(space, rooms.take(n)).is_prefix_of(spec_fitting(space, rooms)),
    decreases rooms.len(),
{
    if n == rooms.len() {
        assert(rooms.take(n) =~= rooms);
    } else {
        lemma_ha2_the_first_ones_stay(space, rooms.drop_last(), n);
        assert(rooms.drop_last().take(n) =~= rooms.take(n));
    }
}

/// Five rooms of one invitation, and one invitation of somebody else: person 3 was
/// invited to space 5 with the identity 9. Room 6 went, 7 is still to go, 8 was not
/// ticked, 9 missed its time, and 10 went too and is settled.
spec fn spec_a_note(after_join: AfterJoin, joined: bool) -> NotesModel {
    NotesModel {
        next: 50,
        notes: seq![
            Note { key: 1, person: 3, space: 5, identity: 9, after_join, invited_ms: 1000, joined },
            Note {
                key: 2,
                person: 4,
                space: 5,
                identity: 19,
                after_join: AfterJoin::Ask,
                invited_ms: 1000,
                joined: true,
            },
        ],
        rooms: seq![
            RoomNote { note: 1, room: 6, stage: RoomStage::Sent { upload: Some(40), at_ms: 2000 } },
            RoomNote { note: 1, room: 7, stage: RoomStage::ToSend },
            RoomNote { note: 1, room: 8, stage: RoomStage::NotTicked },
            RoomNote { note: 1, room: 9, stage: RoomStage::Missed },
            RoomNote {
                note: 1,
                room: 10,
                stage: RoomStage::Sent { upload: Some(41), at_ms: 2000 },
            },
            RoomNote { note: 2, room: 6, stage: RoomStage::NotTicked },
        ],
        settled: seq![Settled { person: 3, room: 10 }],
        went: seq![Went { upload: 40, session: 60 }, Went { upload: 41, session: 61 }],
    }
}

/// Facts for person 3 and a room under which nothing of its own stands against the
/// keys.
spec fn spec_good_facts(
    room: u64,
    in_space: Membership,
    in_room: Option<Membership>,
) -> AheadFacts {
    AheadFacts {
        share: ShareFacts {
            room,
            person: 3,
            whose: PartyKind::Other,
            membership: Some(Membership::Joined),
            encrypted: Some(true),
            visibility: HistoryVisibility::Shared,
            their_membership: in_room,
            signing: OwnSigning::DeviceSigned,
            identity: PersonIdentity::NotVerified,
            send_to: SendTo::CrossSigned,
            sessions: 2,
            more_in_backup: false,
            same_name: None,
            yes: ShareYes::NotAsked,
        },
        own_in_space: Some(Membership::Joined),
        in_space: Some(in_space),
        identity: Some(9),
        ignored: false,
        listed: true,
    }
}

/// HA-3 in values, along with the invitation. The person is invited to the space
/// and was never in the room.
proof fn lemma_ha3_along_with_the_invitation_in_values(door: Door, another: Door)
    requires
        door.rule == Some(JoinRule::KnockRestricted),
        door.spaces@ == seq![5u64],
        another.rule == Some(JoinRule::KnockRestricted),
        another.spaces@ == seq![6u64],
    ensures
        ({
            let m = spec_a_note(AfterJoin::Never, false);
            let good = spec_good_facts(7, Membership::Invited, None);
            let at = |now_ms: u64| spec_own_refusal(m, now_ms, 1, Occasion::Ahead, good, door);
            let refused = |facts: AheadFacts|
                spec_own_refusal(m, 5000, 1, Occasion::Ahead, facts, door);
            // Whatever was chosen for later.
            &&& refused(good) is None
            &&& refused(AheadFacts { in_space: Some(Membership::Joined), ..good }) is None
            &&& refused(
                spec_good_facts(7, Membership::Joined, Some(Membership::Joined)),
            ) is None
            // For seven days from 1,000 on, and one that missed its time never.
            &&& at(1000) is None
            &&& at(604_800_999) is None
            &&& at(604_801_000) == Some(AheadRefusal::Missed)
            &&& at(31_536_000_999) == Some(AheadRefusal::Missed)
            &&& at(31_536_001_000) == Some(AheadRefusal::NoNote)
            &&& refused(spec_good_facts(9, Membership::Invited, None)) == Some(
                AheadRefusal::Missed,
            )
            // Not while the clock is behind the invitation.
            &&& at(999) == Some(AheadRefusal::ClockBehind)
            &&& at(0) == Some(
                AheadRefusal::ClockBehind,
            )
            // Not of this person, not of this note, not a room of the list, not ticked,
            // gone before.
            &&& spec_own_refusal(m, 5000, 2, Occasion::Ahead, good, door) == Some(
                AheadRefusal::NoNote,
            )
            &&& spec_own_refusal(m, 5000, 3, Occasion::Ahead, good, door) == Some(
                AheadRefusal::NoNote,
            )
            &&& refused(spec_good_facts(11, Membership::Invited, None)) == Some(
                AheadRefusal::NotTicked,
            )
            &&& refused(spec_good_facts(8, Membership::Invited, None)) == Some(
                AheadRefusal::NotTicked,
            )
            &&& refused(spec_good_facts(6, Membership::Invited, None)) == Some(
                AheadRefusal::Done,
            )
            // Declined or taken back, or the account is not there to see it.
            &&& refused(spec_good_facts(7, Membership::Left, None)) == Some(
                AheadRefusal::NotInSpace,
            )
            &&& refused(AheadFacts { in_space: None, ..good }) == Some(AheadRefusal::NotInSpace)
            &&& refused(AheadFacts { own_in_space: Some(Membership::Left), ..good }) == Some(
                AheadRefusal::NotInSpace,
            )
            // The room.
            &&& spec_own_refusal(m, 5000, 1, Occasion::Ahead, good, another) == Some(
                AheadRefusal::NotOfSpace,
            )
            &&& refused(AheadFacts { listed: false, ..good }) == Some(AheadRefusal::NotOfSpace)
            &&& refused(spec_good_facts(7, Membership::Invited, Some(Membership::Banned))) == Some(
                AheadRefusal::Banned,
            )
            // The person.
            &&& refused(AheadFacts { ignored: true, ..good }) == Some(AheadRefusal::Ignored)
            &&& refused(AheadFacts { identity: Some(10), ..good }) == Some(
                AheadRefusal::OtherIdentity,
            )
            &&& refused(AheadFacts { identity: None, ..good }) == Some(AheadRefusal::OtherIdentity)
        }),
{
    reveal_with_fuel(spec_note, 3);
    reveal_with_fuel(spec_stage, 7);
    assert(door.spaces@[0] == 5);
}

/// HA-14 in values. What goes by itself after the person joined the space and the
/// room, by each choice and on each occasion.
proof fn lemma_ha14_by_itself_in_values(door: Door, another: Door)
    requires
        door.rule == Some(JoinRule::Restricted),
        door.spaces@ == seq![5u64],
        another.rule == Some(JoinRule::Invite),
        another.spaces@ == seq![5u64],
    ensures
        ({
            let good = |room: u64|
                spec_good_facts(room, Membership::Joined, Some(Membership::Joined));
            let refused = |chosen: AfterJoin, occasion: Occasion, facts: AheadFacts|
                spec_own_refusal(
                    spec_a_note(chosen, true),
                    9_000_000_000,
                    1,
                    occasion,
                    facts,
                    door,
                );
            // One choice, one occasion.
            &&& refused(AfterJoin::WhenTheyJoin, Occasion::TheyJoined, good(6)) is None
            &&& refused(AfterJoin::WithMyNextMessage, Occasion::UserWrites, good(6)) is None
            &&& refused(AfterJoin::WhenTheyJoin, Occasion::UserWrites, good(6)) == Some(
                AheadRefusal::NotChosen,
            )
            &&& refused(AfterJoin::WithMyNextMessage, Occasion::TheyJoined, good(6)) == Some(
                AheadRefusal::NotChosen,
            )
            &&& forall|occasion: Occasion|
                occasion != Occasion::Ahead ==> #[trigger] refused(
                    AfterJoin::Ask,
                    occasion,
                    good(6),
                ) == Some(AheadRefusal::NotChosen) && refused(AfterJoin::Never, occasion, good(6))
                    == Some(
                    AheadRefusal::NotChosen,
                )
            // A ticked room of which nothing went goes too, long after its seven days, and one
            // that missed them. One that was not ticked never does, nor one that is not on the
            // list, nor one that is settled.
            &&& refused(AfterJoin::WhenTheyJoin, Occasion::TheyJoined, good(7)) is None
            &&& refused(AfterJoin::WhenTheyJoin, Occasion::TheyJoined, good(9)) is None
            &&& refused(AfterJoin::WithMyNextMessage, Occasion::UserWrites, good(9)) is None
            &&& forall|chosen: AfterJoin, occasion: Occasion| #[trigger]
                refused(chosen, occasion, good(8)) == Some(AheadRefusal::NotTicked)
            &&& forall|chosen: AfterJoin, occasion: Occasion| #[trigger]
                refused(chosen, occasion, good(11)) == Some(AheadRefusal::NotTicked)
            &&& refused(AfterJoin::WhenTheyJoin, Occasion::TheyJoined, good(10)) == Some(
                AheadRefusal::Done,
            )
            // Invited is not joined, neither now nor in the note.
            &&& refused(
                AfterJoin::WhenTheyJoin,
                Occasion::TheyJoined,
                spec_good_facts(6, Membership::Invited, Some(Membership::Joined)),
            ) == Some(AheadRefusal::NotInSpace)
            &&& spec_own_refusal(
                spec_a_note(AfterJoin::WhenTheyJoin, false),
                5000,
                1,
                Occasion::TheyJoined,
                good(6),
                door,
            ) == Some(
                AheadRefusal::NotInSpace,
            )
            // The room does not let in the space any more; that it is not listed is nothing.
            &&& spec_own_refusal(
                spec_a_note(AfterJoin::WhenTheyJoin, true),
                5000,
                1,
                Occasion::TheyJoined,
                good(6),
                another,
            ) == Some(AheadRefusal::NotOfSpace)
            &&& refused(
                AfterJoin::WhenTheyJoin,
                Occasion::TheyJoined,
                AheadFacts { listed: false, ..good(6) },
            ) is None
            &&& refused(
                AfterJoin::WhenTheyJoin,
                Occasion::TheyJoined,
                AheadFacts { identity: Some(19), ..good(6) },
            ) == Some(
                AheadRefusal::OtherIdentity,
            )
            // While the clock is behind the invitation nothing goes, from its moment on it does.
            &&& spec_own_refusal(
                spec_a_note(AfterJoin::WhenTheyJoin, true),
                999,
                1,
                Occasion::TheyJoined,
                good(6),
                door,
            ) == Some(AheadRefusal::ClockBehind)
            &&& spec_own_refusal(
                spec_a_note(AfterJoin::WithMyNextMessage, true),
                999,
                1,
                Occasion::UserWrites,
                good(6),
                door,
            ) == Some(AheadRefusal::ClockBehind)
            &&& spec_own_refusal(
                spec_a_note(AfterJoin::WhenTheyJoin, true),
                1000,
                1,
                Occasion::TheyJoined,
                good(6),
                door,
            ) is None
            // After a year nothing goes, whether the note was ended or not.
            &&& spec_own_refusal(
                spec_a_note(AfterJoin::WhenTheyJoin, true),
                31_536_001_000,
                1,
                Occasion::TheyJoined,
                good(6),
                door,
            ) == Some(AheadRefusal::NoNote)
        }),
{
    reveal_with_fuel(spec_note, 3);
    reveal_with_fuel(spec_stage, 7);
    assert(door.spaces@[0] == 5);
    assert(spec_a_note(AfterJoin::WhenTheyJoin, true).settled[0] == Settled {
        person: 3,
        room: 10,
    });
}

/// HA-3. A room goes along with the invitation within seven days or never: once it is
/// missed, stopped or sent, no run of calls makes it one that is still to go, whatever
/// their order and whatever the clock says at each.
pub proof fn lemma_ha3_never_again(
    m: NotesModel,
    calls: Seq<NotesCall>,
    note: u64,
    room: u64,
    now_ms: u64,
    facts: AheadFacts,
    door: Door,
)
    requires
        note < m.next,
        !m.rooms.contains(RoomNote { note, room, stage: RoomStage::ToSend }),
        facts.share.room == room,
    ensures
        spec_own_refusal(spec_run(m, calls), now_ms, note, Occasion::Ahead, facts, door) is Some,
{
    lemma_never_again(m, calls, note, room);
    lemma_stage(spec_run(m, calls).rooms, note, room);
}

/// HA-3. After any call at a time when the seven days are over, or once the room was
/// given up, the room is not to go along any more. With [`lemma_ha3_never_again`] this
/// holds for good, also where the clock is set back later.
pub proof fn lemma_ha3_too_late_is_noted(
    m: NotesModel,
    now_ms: u64,
    input: NotesInput,
    note: Note,
    room: u64,
)
    requires
        m.notes.contains(note),
        now_ms >= note.invited_ms + 604_800_000 || input == (NotesInput::CannotGo {
            note: note.key,
            room,
        }),
    ensures
        !spec_step(m, now_ms, input).rooms.contains(
            RoomNote { note: note.key, room, stage: RoomStage::ToSend },
        ),
{
    let r = RoomNote { note: note.key, room, stage: RoomStage::ToSend };
    let after = spec_step(m, now_ms, input);
    let aged = spec_aged(m, now_ms);
    if after.rooms.contains(r) {
        lemma_step_to_send(m, now_ms, input, r);
        lemma_aged(m, now_ms);
        lemma_missed(m, now_ms);
        let i = choose|i: int| 0 <= i < m.notes.len() && m.notes[i] == note;
        assert(m.notes[i].key == note.key);
        if now_ms >= note.invited_ms + 604_800_000 {
            assert(spec_week_over(m.notes, note.key, now_ms));
        }
    }
}

/// HA-3, HA-5, HA-14. While the clock is behind the invitation nothing goes, on no
/// occasion and to no device, also not by a permit from before. Nothing is written down
/// for it: what would go once the clock is right still does, after the time was given in
/// between.
pub proof fn lemma_ha3_a_clock_behind(
    m: NotesModel,
    now_ms: u64,
    note: Note,
    right_ms: u64,
    occasion: Occasion,
    facts: AheadFacts,
    door: Door,
)
    requires
        spec_sound(m),
        m.notes.contains(note),
        now_ms < note.invited_ms,
    ensures
        spec_own_refusal(m, now_ms, note.key, occasion, facts, door) is Some,
        forall|
            permit: AheadPermitModel,
            key: Option<u64>,
            identity: PersonIdentity,
            send_to: SendTo,
            device: TheirDevice,
        |
            permit.note == note.key ==> !#[trigger] spec_gets(
                permit,
                m,
                now_ms,
                key,
                identity,
                send_to,
                device,
            ),
        spec_own_refusal(m, right_ms, note.key, occasion, facts, door) is None ==> spec_own_refusal(
            spec_step(m, now_ms, NotesInput::Passed),
            right_ms,
            note.key,
            occasion,
            facts,
            door,
        ) is None,
{
    let aged = spec_aged(m, now_ms);
    let after = spec_step(m, now_ms, NotesInput::Passed);
    let room = facts.share.room;
    lemma_has(m.notes, note);
    lemma_note(m.notes, note.key);
    lemma_one_key(m, spec_note(m.notes, note.key)->0, note);
    if spec_own_refusal(m, right_ms, note.key, occasion, facts, door) is None {
        lemma_stage(m.rooms, note.key, room);
        let r = RoomNote { note: note.key, room, stage: spec_stage(m.rooms, note.key, room)->0 };
        let late = NotesModel { rooms: spec_missed(m, now_ms), ..m };
        lemma_week(m, now_ms, note);
        lemma_missed(m, now_ms);
        lemma_aged(m, now_ms);
        lemma_tidied(aged);
        assert(!spec_week_over(m.notes, note.key, now_ms));
        assert(spec_as_was(m, now_ms, r));
        assert(late.rooms.contains(r));
        let i = choose|i: int| 0 <= i < late.rooms.len() && late.rooms[i] == r;
        assert(late.rooms[i].note == note.key);
        assert(!spec_finished(late, note));
        assert(aged.notes.contains(note));
        lemma_aged_finished(m, now_ms, note);
        assert(after.notes.contains(note));
        lemma_has(aged.notes, note);
        lemma_has(after.notes, note);
        assert(after.rooms.contains(r));
        // The lists still have one note with this key, and one entry for the room.
        lemma_note(after.notes, note.key);
        let of = spec_note(after.notes, note.key)->0;
        assert(m.notes.contains(of));
        lemma_one_key(m, of, note);
        lemma_stage(after.rooms, note.key, room);
        let j = choose|j: int| 0 <= j < after.rooms.len() && after.rooms[j] == r;
        assert(after.rooms[j].note == note.key);
        let is = RoomNote {
            note: note.key,
            room,
            stage: spec_stage(after.rooms, note.key, room)->0,
        };
        assert(aged.rooms.contains(is));
        assert(m.rooms.contains(is));
        lemma_one_room(m, is, r);
        assert(after.settled.contains(Settled { person: note.person, room }) ==> m.settled.contains(
            Settled { person: note.person, room },
        ));
    }
}

/// HA-4. What component 186 is asked differs from the facts in the membership along
/// with an invitation, and in what the user is asked, and in nothing else.
proof fn lemma_ha4_what_is_asked(facts: AheadFacts)
    ensures
        spec_asked(Occasion::Ahead, facts) == (ShareFacts {
            their_membership: Some(Membership::Joined),
            same_name: Some(false),
            yes: ShareYes::Skipped,
            ..facts.share
        }),
        forall|occasion: Occasion|
            occasion != Occasion::Ahead ==> #[trigger] spec_asked(occasion, facts) == (ShareFacts {
                same_name: Some(false),
                yes: ShareYes::Skipped,
                ..facts.share
            }),
{
}

/// HA-5 in values. The person was invited with the identity key 9, and the notes still
/// let the keys go.
proof fn lemma_ha5_which_device_in_values(
    verified: AheadPermitModel,
    not_verified: AheadPermitModel,
    m: NotesModel,
    now_ms: u64,
)
    requires
        verified.identity == 9,
        verified.known_as == KnownAs::Verified,
        not_verified.identity == 9,
        not_verified.known_as == KnownAs::NotVerified,
        spec_still_goes(verified, m, now_ms),
        spec_still_goes(not_verified, m, now_ms),
    ensures
        ({
            let good = TheirDevice { signed: true, blocked: false };
            let key = Some(9u64);
            let gets = |permit: AheadPermitModel, identity: PersonIdentity, send_to: SendTo|
                spec_gets(permit, m, now_ms, key, identity, send_to, good);
            &&& gets(not_verified, PersonIdentity::NotVerified, SendTo::CrossSigned)
            &&& gets(not_verified, PersonIdentity::Verified, SendTo::Verified)
            &&& gets(
                verified,
                PersonIdentity::Verified,
                SendTo::Verified,
            )
            // The setting was made stricter since, or the person is known less well.
            &&& !gets(not_verified, PersonIdentity::NotVerified, SendTo::Verified)
            &&& !gets(
                verified,
                PersonIdentity::NotVerified,
                SendTo::CrossSigned,
            )
            // Replaced, changed or gone, for whomever.
            &&& forall|permit: AheadPermitModel, send_to: SendTo|
                !#[trigger] gets(permit, PersonIdentity::Replaced, send_to) && !gets(
                    permit,
                    PersonIdentity::Changed,
                    send_to,
                ) && !gets(
                    permit,
                    PersonIdentity::Missing,
                    send_to,
                )
                // Another key or none, however well the user knows whoever has it now, and a
                // device that is not signed or is blocked, whatever the setting.
            &&& forall|send_to: SendTo|
                {
                    let one = |key: Option<u64>, device: TheirDevice|
                        spec_gets(
                            verified,
                            m,
                            now_ms,
                            key,
                            PersonIdentity::Verified,
                            send_to,
                            device,
                        );
                    &&& #[trigger] spec_gets(
                        verified,
                        m,
                        now_ms,
                        key,
                        PersonIdentity::Verified,
                        send_to,
                        good,
                    )
                    &&& !one(Some(10), good)
                    &&& !one(None, good)
                    &&& !one(key, TheirDevice { signed: false, blocked: false })
                    &&& !one(key, TheirDevice { signed: true, blocked: true })
                }
        }),
{
}

/// HA-5 in values. A permit for person 3 and a room of the note 1, with the notes as
/// they are when the messages go.
proof fn lemma_ha5_the_notes_in_values(permit: AheadPermitModel)
    requires
        permit.note == 1,
        permit.person == 3,
        permit.identity == 9,
    ensures
        ({
            let m = spec_a_note(AfterJoin::WhenTheyJoin, true);
            let goes = |room: u64, occasion: Occasion, now_ms: u64|
                spec_still_goes(AheadPermitModel { room, occasion, ..permit }, m, now_ms);
            // Still to go, for seven days. Not where it went, was stopped or given up since.
            &&& goes(7, Occasion::Ahead, 1000)
            &&& !goes(7, Occasion::Ahead, 999)
            &&& !goes(6, Occasion::TheyJoined, 999)
            &&& goes(7, Occasion::Ahead, 604_800_999)
            &&& !goes(7, Occasion::Ahead, 604_801_000)
            &&& !goes(6, Occasion::Ahead, 5000)
            &&& !goes(8, Occasion::Ahead, 5000)
            &&& !goes(
                9,
                Occasion::Ahead,
                5000,
            )
            // After the joining until it is settled, for a year.
            &&& goes(6, Occasion::TheyJoined, 31_536_000_999)
            &&& goes(7, Occasion::TheyJoined, 5000)
            &&& goes(9, Occasion::TheyJoined, 5000)
            &&& !goes(6, Occasion::TheyJoined, 31_536_001_000)
            &&& !goes(8, Occasion::TheyJoined, 5000)
            &&& !goes(10, Occasion::TheyJoined, 5000)
            &&& !goes(
                6,
                Occasion::UserWrites,
                5000,
            )
            // Another note, person or identity under the same number.
            &&& !spec_still_goes(
                AheadPermitModel { note: 2, room: 6, occasion: Occasion::TheyJoined, ..permit },
                m,
                5000,
            )
            &&& !spec_still_goes(
                AheadPermitModel { person: 4, room: 6, occasion: Occasion::TheyJoined, ..permit },
                m,
                5000,
            )
            &&& !spec_still_goes(
                AheadPermitModel {
                    identity: 10,
                    room: 6,
                    occasion: Occasion::TheyJoined,
                    ..permit
                },
                m,
                5000,
            )
        }),
{
    reveal_with_fuel(spec_note, 3);
    reveal_with_fuel(spec_stage, 7);
    assert(spec_a_note(AfterJoin::WhenTheyJoin, true).settled[0] == Settled {
        person: 3,
        room: 10,
    });
}

/// HA-5. What the person or the user ended after a permit was given keeps the key here,
/// whatever the shell says of the person and their devices: an invitation declined,
/// taken back or replaced by another account's, also where they joined by that, *Not
/// now*, and a stop, whatever the occasion.
pub proof fn lemma_ha5_what_ended_keeps_the_key(
    m: NotesModel,
    then_ms: u64,
    input: NotesInput,
    permit: AheadPermitModel,
    note: Note,
    now_ms: u64,
    key: Option<u64>,
    identity: PersonIdentity,
    send_to: SendTo,
    device: TheirDevice,
)
    requires
        spec_sound(m),
        m.notes.contains(note),
        permit.note == note.key,
        permit.person == note.person,
        match input {
            NotesInput::Passed => false,
            NotesInput::SpaceChanged { person, space, membership, ours } => person == note.person
                && space == note.space && !(ours && (membership == Membership::Joined || membership
                == Membership::Invited)),
            NotesInput::NotNow { person, room } | NotesInput::Shared { person, room } => person
                == note.person && room == permit.room,
            NotesInput::Stopped { note } => note == permit.note,
            NotesInput::CannotGo { note, room } => note == permit.note && room == permit.room
                && permit.occasion == Occasion::Ahead,
        },
    ensures
        !spec_gets(permit, spec_step(m, then_ms, input), now_ms, key, identity, send_to, device),
{
    let after = spec_step(m, then_ms, input);
    lemma_note(after.notes, note.key);
    lemma_stage(after.rooms, note.key, permit.room);
    if let Some(of) = spec_note(after.notes, note.key) {
        lemma_step_notes(m, then_ms, input, of);
        if input is Stopped {
            lemma_stopped_notes(m, then_ms, permit.note);
        } else if m.notes.contains(of) {
            lemma_one_key(m, of, note);
        } else {
            lemma_one_key(m, Note { joined: false, ..of }, note);
        }
        if let Some(stage) = spec_stage(after.rooms, note.key, permit.room) {
            let r = RoomNote { note: note.key, room: permit.room, stage };
            lemma_step_room(m, then_ms, input, of, r);
        }
    }
}

/// HA-6 in values. The invitation ticks room 6 and not room 7, and the person is in 6, 7
/// and 8 already. Room 6 stays open, 7 and 8 are settled, and 8 is not said twice.
proof fn lemma_ha6_who_is_in_already_in_values(settled: Seq<Settled>)
    requires
        settled == seq![Settled { person: 3, room: 8 }],
    ensures
        ({
            let rooms = seq![
                ListedRoom { room: 6, ticked: true },
                ListedRoom { room: 7, ticked: false },
            ];
            let at_once = spec_settled_at_once(rooms, seq![6u64, 7u64, 8u64]);
            &&& at_once == seq![7u64, 8u64]
            &&& spec_with_settled(settled, 3, at_once) == seq![
                Settled { person: 3, room: 8 },
                Settled { person: 3, room: 7 },
            ]
        }),
{
    let rooms = seq![ListedRoom { room: 6, ticked: true }, ListedRoom { room: 7, ticked: false }];
    let already_in = seq![6u64, 7u64, 8u64];
    let keep = |room: u64| !rooms.contains(ListedRoom { room, ticked: true });
    assert(rooms[0] == ListedRoom { room: 6, ticked: true });
    assert(!keep(6) && keep(7) && keep(8));
    reveal(Seq::filter);
    assert(already_in.drop_last() =~= seq![6u64, 7u64]);
    assert(already_in.drop_last().drop_last() =~= seq![6u64]);
    assert(seq![6u64].drop_last() =~= Seq::<u64>::empty());
    assert(Seq::<u64>::empty().filter(keep) =~= Seq::<u64>::empty());
    assert(seq![6u64].filter(keep) =~= Seq::<u64>::empty());
    assert(seq![6u64, 7u64].filter(keep) =~= seq![7u64]);
    assert(already_in.filter(keep) =~= seq![7u64, 8u64]);
    reveal_with_fuel(spec_with_settled, 3);
    assert(seq![7u64, 8u64].drop_last() =~= seq![7u64]);
    assert(seq![7u64].drop_last() =~= Seq::<u64>::empty());
    assert(settled[0].room == 8);
    let more = settled.push(Settled { person: 3, room: 7 });
    assert(more[0] == Settled { person: 3, room: 8 });
    assert(more =~= seq![Settled { person: 3, room: 8 }, Settled { person: 3, room: 7 }]);
}

/// HA-7. The note that gives way is the oldest that has nothing left to send, and
/// where each has something, none does and the new invitation is not noted.
pub proof fn lemma_ha7_who_gives_way(m: NotesModel)
    requires
        m.notes.len() == 1024,
    ensures
        forall|i: int|
            {
                &&& 0 <= i < 1024
                &&& !#[trigger] spec_sending(m.rooms, m.notes[i].key)
                &&& forall|j: int| 0 <= j < i ==> #[trigger] spec_sending(m.rooms, m.notes[j].key)
            } ==> spec_with_place(m) == Some(
                spec_tidied(NotesModel { notes: m.notes.remove(i), ..m }),
            ),
        (forall|j: int| 0 <= j < 1024 ==> #[trigger] spec_sending(m.rooms, m.notes[j].key))
            ==> spec_with_place(m) is None,
{
    lemma_gives_way(m, 1024);
}

/// HA-7. What [`spec_gives_way`] answers for the first `n` notes.
proof fn lemma_gives_way(m: NotesModel, n: int)
    requires
        0 <= n <= m.notes.len(),
    ensures
        match spec_gives_way(m, n) {
            Some(i) => {
                &&& 0 <= i < n
                &&& !spec_sending(m.rooms, m.notes[i].key)
                &&& forall|j: int| 0 <= j < i ==> #[trigger] spec_sending(m.rooms, m.notes[j].key)
            },
            None => forall|j: int| 0 <= j < n ==> #[trigger] spec_sending(m.rooms, m.notes[j].key),
        },
    decreases n,
{
    if n > 0 {
        lemma_gives_way(m, n - 1);
    }
}

/// HA-8. Once the invitation was declined or taken back, another account's stands in
/// its place, or the person joined by another account's or left or was banned, nothing
/// goes for it any more, whatever the shell asks and whatever its facts say.
pub proof fn lemma_ha8_over_is_over(
    m: NotesModel,
    now_ms: u64,
    note: Note,
    membership: Membership,
    ours: bool,
    later_ms: u64,
    occasion: Occasion,
    facts: AheadFacts,
    door: Door,
)
    requires
        spec_sound(m),
        m.notes.contains(note),
        membership == Membership::Left || membership == Membership::Banned || (membership
            == Membership::Invited || membership == Membership::Joined) && !ours,
    ensures
        ({
            let after = spec_step(
                m,
                now_ms,
                NotesInput::SpaceChanged {
                    person: note.person,
                    space: note.space,
                    membership,
                    ours,
                },
            );
            spec_own_refusal(after, later_ms, note.key, occasion, facts, door) == Some(
                AheadRefusal::NoNote,
            )
        }),
{
    let input = NotesInput::SpaceChanged {
        person: note.person,
        space: note.space,
        membership,
        ours,
    };
    let after = spec_step(m, now_ms, input);
    let aged = spec_aged(m, now_ms);
    let i = choose|i: int| 0 <= i < m.notes.len() && m.notes[i] == note;
    assert forall|j: int| 0 <= j < after.notes.len() implies (#[trigger] after.notes[j]).key
        != note.key by {
        lemma_step_notes(m, now_ms, input, after.notes[j]);
        let n = after.notes[j];
        assert(after.notes.contains(n));
    }
    lemma_no_note(after.notes, note.key);
}

/// HA-6, HA-8. A note that is gone never comes back under its key, over any run of
/// calls: a new invitation is a new note.
pub proof fn lemma_ha8_what_is_gone_stays_gone(m: NotesModel, calls: Seq<NotesCall>, key: u64)
    requires
        key < m.next,
        !spec_noted(m.notes, key),
    ensures
        !spec_noted(spec_run(m, calls).notes, key),
        key < spec_run(m, calls).next,
    decreases calls.len(),
{
    if calls.len() > 0 {
        lemma_ha8_what_is_gone_stays_gone(m, calls.drop_last(), key);
        lemma_call_keys(spec_run(m, calls.drop_last()), calls.last(), key);
    }
}

/// HA-8 in values. The year, and that the person has every room.
proof fn lemma_ha8_when_a_note_ends_in_values()
    ensures
        ({
            let m = spec_a_note(AfterJoin::Ask, true);
            let note = m.notes[0];
            let has_all = NotesModel {
                rooms: seq![m.rooms[0], m.rooms[2]],
                settled: seq![Settled { person: 3, room: 8 }, Settled { person: 3, room: 6 }],
                ..m
            };
            // One moment short of a year after 1,000.
            &&& 31_536_000_999 < note.invited_ms + NOTE_LASTS_MS
            &&& 31_536_001_000 >= note.invited_ms + NOTE_LASTS_MS
            &&& !spec_finished(m, note)
            &&& spec_finished(
                has_all,
                note,
            )
            // Not before they are in the space, nor while a room is open or still to go.
            &&& !spec_finished(has_all, Note { joined: false, ..note })
            &&& !spec_finished(
                NotesModel { settled: seq![Settled { person: 3, room: 8 }], ..has_all },
                note,
            )
            &&& !spec_finished(
                NotesModel {
                    settled: seq![Settled { person: 4, room: 8 }, has_all.settled[1]],
                    ..has_all
                },
                note,
            )
            &&& !spec_finished(
                NotesModel {
                    rooms: has_all.rooms.push(m.rooms[1]),
                    settled: has_all.settled.push(Settled { person: 3, room: 7 }),
                    ..has_all
                },
                note,
            )
            // One that missed its time holds the note until it is settled.
            &&& !spec_finished(
                NotesModel { rooms: has_all.rooms.push(m.rooms[3]), ..has_all },
                note,
            )
            &&& spec_finished(
                NotesModel {
                    rooms: has_all.rooms.push(m.rooms[3]),
                    settled: has_all.settled.push(Settled { person: 3, room: 9 }),
                    ..has_all
                },
                note,
            )
        }),
{
    let m = spec_a_note(AfterJoin::Ask, true);
    let note = m.notes[0];
    let has_all = NotesModel {
        rooms: seq![m.rooms[0], m.rooms[2]],
        settled: seq![Settled { person: 3, room: 8 }, Settled { person: 3, room: 6 }],
        ..m
    };
    assert(m.rooms[1].stage is ToSend && m.rooms[1].note == note.key);
    assert(has_all.settled[0] == Settled { person: 3, room: 8 });
    assert(has_all.settled[1] == Settled { person: 3, room: 6 });
    assert(has_all.rooms[0].room == 6 && has_all.rooms[1].room == 8);
    assert(has_all.rooms.push(m.rooms[1])[2].stage is ToSend);
    let missed = NotesModel { rooms: has_all.rooms.push(m.rooms[3]), ..has_all };
    assert(missed.rooms[2].room == 9 && missed.rooms[2].note == note.key);
    let done = NotesModel {
        settled: has_all.settled.push(Settled { person: 3, room: 9 }),
        ..missed
    };
    assert(done.settled[0].room == 8 && done.settled[1].room == 6 && done.settled[2].room == 9);
    assert(done.settled.contains(done.settled[0]) && done.settled.contains(done.settled[1])
        && done.settled.contains(done.settled[2]));
}

/// HA-9. Once the user stopped the sending, nothing of the invitation goes by itself any
/// more: not along with it, not when the person joins and not when the user writes, be
/// the room one that went or not, whatever run of calls follows and whatever the time.
pub proof fn lemma_ha9_stopped_is_stopped(
    m: NotesModel,
    now_ms: u64,
    note: u64,
    calls: Seq<NotesCall>,
    later_ms: u64,
    occasion: Occasion,
    facts: AheadFacts,
    door: Door,
)
    requires
        note < m.next,
    ensures
        spec_own_refusal(
            spec_run(spec_step(m, now_ms, NotesInput::Stopped { note }), calls),
            later_ms,
            note,
            occasion,
            facts,
            door,
        ) is Some,
{
    let stopped = spec_step(m, now_ms, NotesInput::Stopped { note });
    let after = spec_run(stopped, calls);
    let room = facts.share.room;
    lemma_step_next(m, now_ms, NotesInput::Stopped { note });
    lemma_stopped_rooms(m, now_ms, note);
    lemma_stopped_notes(m, now_ms, note);
    lemma_never_again(stopped, calls, note, room);
    lemma_asks_for_good(stopped, calls, note);
    lemma_stage(after.rooms, note, room);
    lemma_note(after.notes, note);
}

/// HA-9 in values. What a stop of the invitation of person 3 leaves: room 6 and room 10
/// went, the others are not ticked any more, and the choice is to ask, or never still.
/// The invitation of person 4 is as it was.
proof fn lemma_ha9_a_stop_in_values()
    ensures
        ({
            let left = |after_join: AfterJoin| spec_stopped(spec_a_note(after_join, true), 1);
            &&& left(AfterJoin::WhenTheyJoin).notes[0].after_join == AfterJoin::Ask
            &&& left(AfterJoin::WithMyNextMessage).notes[0].after_join == AfterJoin::Ask
            &&& left(AfterJoin::Ask).notes[0].after_join == AfterJoin::Ask
            &&& left(AfterJoin::Never).notes[0].after_join == AfterJoin::Never
            &&& forall|after_join: AfterJoin|
                {
                    let m = spec_a_note(after_join, true);
                    let after = #[trigger] left(after_join);
                    &&& after.notes.len() == 2 && after.rooms.len() == 6
                    &&& after.notes[0].person == 3 && after.notes[0].joined
                    &&& after.notes[1] == m.notes[1]
                    &&& after.rooms[0] == m.rooms[0]
                    &&& after.rooms[1] == (RoomNote {
                        note: 1,
                        room: 7,
                        stage: RoomStage::NotTicked,
                    })
                    &&& after.rooms[2] == m.rooms[2]
                    &&& after.rooms[3] == (RoomNote {
                        note: 1,
                        room: 9,
                        stage: RoomStage::NotTicked,
                    })
                    &&& after.rooms[4] == m.rooms[4]
                    &&& after.rooms[5] == m.rooms[5]
                    &&& after.settled == m.settled && after.went == m.went
                }
                // Somebody else's automatic choice stays.
            &&& spec_stopped(spec_a_note(AfterJoin::WhenTheyJoin, true), 2).notes[0].after_join
                == AfterJoin::WhenTheyJoin
        }),
{
}

/// HA-10. What went to a person is not missing for them, and what did not still is:
/// the sessions of an upload count for whom it went to, and for nobody else.
pub proof fn lemma_ha10_what_went_is_not_missing(
    m: NotesModel,
    now_ms: u64,
    room: u64,
    to: Seq<u64>,
    sessions: Seq<u64>,
    note: Note,
    held: Held,
)
    requires
        spec_sound(m),
        m.notes.contains(note),
        now_ms < note.invited_ms + NOTE_LASTS_MS,
        !spec_has_all(m, now_ms, note),
    ensures
        ({
            let after = spec_sent_ahead(m, now_ms, room, to, sessions);
            let first = to.contains(note.key) && spec_was_to_go(
                m,
                RoomNote { note: note.key, room, stage: RoomStage::ToSend },
            );
            &&& first && sessions.contains(held.session) ==> !spec_is_missing(
                after,
                note.person,
                room,
                held,
            )
            &&& !sessions.contains(held.session) && m.next < u64::MAX && m.went.len()
                + sessions.len() <= MOST_WENT && spec_is_missing(m, note.person, room, held)
                ==> spec_is_missing(after, note.person, room, held)
        }),
{
    lemma_what_went(m, now_ms, room, to, sessions, note, held);
}

/// HA-11, HA-12, HA-14. What is settled stays so for every invitation there was then,
/// over any run of calls: such a person is not asked about again for the room, and
/// nothing more goes to them by itself.
pub proof fn lemma_ha12_settled_for_good(
    m: NotesModel,
    calls: Seq<NotesCall>,
    person: u64,
    room: u64,
)
    requires
        forall|n: Note| #[trigger]
            m.notes.contains(n) && n.person == person ==> m.settled.contains(
                Settled { person, room },
            ),
        forall|n: Note| #[trigger] m.notes.contains(n) ==> n.key < m.next,
    ensures
        ({
            let after = spec_run(m, calls);
            forall|n: Note| #[trigger]
                after.notes.contains(n) && n.person == person && n.key < m.next ==> {
                    &&& after.settled.contains(Settled { person, room })
                    &&& forall|now_ms: u64, occasion: Occasion, facts: AheadFacts, door: Door|
                        occasion != Occasion::Ahead && facts.share.room == room
                            && facts.share.person == person ==> #[trigger] spec_own_refusal(
                            after,
                            now_ms,
                            n.key,
                            occasion,
                            facts,
                            door,
                        ) is Some
                    &&& forall|now_ms: u64, now: RoomNow, who: PersonNow, held: Seq<Held>|
                        now.room == room ==> !#[trigger] spec_lacks(
                            after,
                            now_ms,
                            now,
                            n,
                            who,
                            held,
                        )
                }
        }),
{
    lemma_settled_run(m, calls, person, room);
    let after = spec_run(m, calls);
    assert forall|n: Note| #[trigger]
        after.notes.contains(n) && n.person == person && n.key < m.next implies {
        &&& after.settled.contains(Settled { person, room })
        &&& forall|now_ms: u64, occasion: Occasion, facts: AheadFacts, door: Door|
            occasion != Occasion::Ahead && facts.share.room == room && facts.share.person == person
                ==> #[trigger] spec_own_refusal(after, now_ms, n.key, occasion, facts, door) is Some
        &&& forall|now_ms: u64, now: RoomNow, who: PersonNow, held: Seq<Held>|
            now.room == room ==> !#[trigger] spec_lacks(after, now_ms, now, n, who, held)
    } by {
        assert forall|now_ms: u64, occasion: Occasion, facts: AheadFacts, door: Door|
            occasion != Occasion::Ahead && facts.share.room == room && facts.share.person
                == person implies #[trigger] spec_own_refusal(
            after,
            now_ms,
            n.key,
            occasion,
            facts,
            door,
        ) is Some by {
            lemma_note(after.notes, n.key);
            if let Some(of) = spec_note(after.notes, n.key) {
                if of.person == person {
                    assert(after.notes.contains(of));
                }
            }
        }
    }
}

/// HA-11 in values. Person 3 got session 60 of room 6 and lacks 62; the invitation of
/// person 3 is not accepted yet. What is not read settles nothing, nor does a gap,
/// whether the space's joining was seen or not; that nothing is missing does.
proof fn lemma_ha11_what_settles_in_values(joined: bool)
    ensures
        ({
            let m = spec_a_note(AfterJoin::Ask, joined);
            let pair = Settled { person: 3, room: 6 };
            let after = |held: Option<Seq<Held>>| spec_joined_room(m, 5000, 3, 6, held);
            &&& !after(None).settled.contains(pair)
            &&& !after(Some(spec_held(62, true))).settled.contains(pair)
            &&& after(Some(spec_held(60, true))).settled.contains(pair)
            &&& after(Some(spec_held(62, false))).settled.contains(pair)
        }),
{
    lemma_what_settles(joined);
}

/// HA-13 in values. Room 6 of space 5, and the account holds the sessions 60 and 62
/// of it. Person 3 got 60 at 2,000 and lacks 62; person 4, for whom the room was not
/// ticked, lacks both and got nothing. A notice names the two.
proof fn lemma_ha13_the_notice_in_values(now: RoomNow, closed: RoomNow, another: RoomNow)
    requires
        now.room == 6,
        now.membership == Some(Membership::Joined),
        now.encrypted == Some(true),
        now.visibility == HistoryVisibility::Shared,
        now.door.rule == Some(JoinRule::Restricted),
        now.door.spaces@ == seq![5u64],
        closed == (RoomNow { visibility: HistoryVisibility::Joined, ..now }),
        another.door.rule == Some(JoinRule::Invite),
        another == (RoomNow { door: another.door, ..now }),
    ensures
        ({
            let m = spec_a_note(AfterJoin::Ask, true);
            let with = |chosen: AfterJoin| spec_a_note(chosen, true);
            let who = |note: u64, key: u64|
                PersonNow {
                    note,
                    whose: PartyKind::Other,
                    ignored: false,
                    own_in_space: Some(Membership::Joined),
                    in_space: Some(Membership::Joined),
                    in_room: Some(Membership::Joined),
                    key: Some(key),
                    identity: PersonIdentity::NotVerified,
                };
            let three = who(1, 9);
            let four = who(2, 19);
            let held = |session: u64, shareable: bool|
                Held { session, of: HeldSession { room: 6, shareable } };
            let two = seq![held(60, true), held(62, true)];
            let first = Lacking { note: 1, person: 3, space: 5, sessions: 1, last_ms: Some(2000) };
            let second = Lacking { note: 2, person: 4, space: 5, sessions: 2, last_ms: None };
            let shown = |chosen: AfterJoin, people: Seq<PersonNow>|
                spec_shown(with(chosen), 5000, now, people, two, 2);
            &&& shown(AfterJoin::Ask, seq![four, three]) == seq![
                first,
                second,
            ]
            // Without facts nobody is named, and nothing where nothing can be shared.
            &&& shown(AfterJoin::Ask, seq![four]) == seq![second]
            &&& spec_shown(m, 5000, closed, seq![four, three], two, 2) == Seq::<
                Lacking,
            >::empty()
            // Session 60 alone went to 3; one that may not be shared is no gap.
            &&& spec_shown(m, 5000, now, seq![four, three], seq![held(60, true)], 2) == seq![
                Lacking { sessions: 1, ..second },
            ]
            &&& spec_shown(m, 5000, now, seq![four, three], seq![held(62, false)], 2) == Seq::<
                Lacking,
            >::empty()
            // Another identity, or one in question, holds the notice back.
            &&& shown(AfterJoin::Ask, seq![who(1, 10)]) == Seq::<Lacking>::empty()
            &&& shown(
                AfterJoin::Ask,
                seq![PersonNow { identity: PersonIdentity::Changed, ..three }],
            ) == Seq::<Lacking>::empty()
            &&& shown(
                AfterJoin::Ask,
                seq![PersonNow { identity: PersonIdentity::Replaced, ..three }],
            ) == Seq::<
                Lacking,
            >::empty()
            // Not in the space, or not in the room.
            &&& shown(AfterJoin::Ask, seq![PersonNow { in_space: Some(Membership::Left), ..three }])
                == Seq::<Lacking>::empty()
            &&& shown(
                AfterJoin::Ask,
                seq![PersonNow { in_room: Some(Membership::Invited), ..three }],
            ) == Seq::<
                Lacking,
            >::empty()
            // Never is never. What is to go by itself is not asked about, unless it can't.
            &&& shown(AfterJoin::Never, seq![three]) == Seq::<Lacking>::empty()
            &&& shown(AfterJoin::WhenTheyJoin, seq![three]) == Seq::<Lacking>::empty()
            &&& shown(AfterJoin::WithMyNextMessage, seq![three]) == Seq::<Lacking>::empty()
            &&& spec_shown(with(AfterJoin::WhenTheyJoin), 5000, another, seq![four, three], two, 2)
                == seq![first]
            // A note that is a year old names nobody.
            &&& spec_shown(m, 31_536_001_000, now, seq![four, three], two, 2) == Seq::<
                Lacking,
            >::empty()
        }),
{
    hide(spec_missing);
    hide(spec_last);
    hide(spec_stage);
    reveal_with_fuel(spec_shown, 3);
    reveal_with_fuel(spec_now, 3);
    assert(now.door.spaces@[0] == 5);
    assert forall|chosen: AfterJoin| true implies {
        let m = #[trigger] spec_a_note(chosen, true);
        &&& m.notes.len() == 2 && m.notes[0].key == 1 && m.notes[1].key == 2
        &&& spec_missing(m, 3, 6, spec_held(60, true).push(spec_one_held(62, true))) == seq![1int]
        &&& spec_missing(m, 4, 6, spec_held(60, true).push(spec_one_held(62, true))) == seq![
            0int,
            1,
        ]
        &&& spec_missing(m, 3, 6, spec_held(60, true)) == Seq::<int>::empty()
        &&& spec_missing(m, 4, 6, spec_held(60, true)) == seq![0int]
        &&& spec_missing(m, 3, 6, spec_held(62, false)) == Seq::<int>::empty()
        &&& spec_missing(m, 4, 6, spec_held(62, false)) == Seq::<int>::empty()
        &&& spec_last(m.notes, m.rooms, 3, 6) == Some(2000u64)
        &&& spec_last(m.notes, m.rooms, 4, 6) is None
        &&& spec_stage(m.rooms, 1, 6) == Some(RoomStage::Sent { upload: Some(40), at_ms: 2000 })
        &&& spec_stage(m.rooms, 2, 6) == Some(RoomStage::NotTicked)
        &&& !m.settled.contains(Settled { person: 3, room: 6 })
        &&& !m.settled.contains(Settled { person: 4, room: 6 })
    } by {
        lemma_shown_facts(chosen);
    }
    assert(seq![spec_one_held(60, true), spec_one_held(62, true)] =~= spec_held(60, true).push(
        spec_one_held(62, true),
    ));
    let first = Lacking { note: 1, person: 3, space: 5, sessions: 1, last_ms: Some(2000) };
    assert(Seq::<Lacking>::empty().push(first)[0].person == 3);
    assert forall|x: PersonNow, note: u64| #[trigger]
        spec_now(Seq::<PersonNow>::empty().push(x), note) == if x.note == note {
            Some(x)
        } else {
            None
        } by {
        assert(Seq::<PersonNow>::empty().push(x).drop_last() =~= Seq::<PersonNow>::empty());
    }
    assert forall|x: PersonNow, y: PersonNow, note: u64| #[trigger]
        spec_now(Seq::<PersonNow>::empty().push(x).push(y), note) == if x.note == note {
            Some(x)
        } else if y.note == note {
            Some(y)
        } else {
            None
        } by {
        let one = Seq::<PersonNow>::empty().push(x);
        assert(one.push(y).drop_last() =~= one);
    }
}

/// One session of room 6.
spec fn spec_one_held(session: u64, shareable: bool) -> Held {
    Held { session, of: HeldSession { room: 6, shareable } }
}

/// The list of one session of room 6.
spec fn spec_held(session: u64, shareable: bool) -> Seq<Held> {
    seq![spec_one_held(session, shareable)]
}

/// HA-13. What the notes of [`spec_a_note`] say of room 6.
proof fn lemma_shown_facts(chosen: AfterJoin)
    ensures
        ({
            let m = spec_a_note(chosen, true);
            &&& m.notes.len() == 2 && m.notes[0].key == 1 && m.notes[1].key == 2
            &&& spec_missing(m, 3, 6, spec_held(60, true).push(spec_one_held(62, true))) == seq![
                1int,
            ]
            &&& spec_missing(m, 4, 6, spec_held(60, true).push(spec_one_held(62, true))) == seq![
                0int,
                1,
            ]
            &&& spec_missing(m, 3, 6, spec_held(60, true)) == Seq::<int>::empty()
            &&& spec_missing(m, 4, 6, spec_held(60, true)) == seq![0int]
            &&& spec_missing(m, 3, 6, spec_held(62, false)) == Seq::<int>::empty()
            &&& spec_missing(m, 4, 6, spec_held(62, false)) == Seq::<int>::empty()
            &&& spec_last(m.notes, m.rooms, 3, 6) == Some(2000u64)
            &&& spec_last(m.notes, m.rooms, 4, 6) is None
            &&& spec_stage(m.rooms, 1, 6) == Some(RoomStage::Sent { upload: Some(40), at_ms: 2000 })
            &&& spec_stage(m.rooms, 2, 6) == Some(RoomStage::NotTicked)
            &&& !m.settled.contains(Settled { person: 3, room: 6 })
            &&& !m.settled.contains(Settled { person: 4, room: 6 })
        }),
{
    let m = spec_a_note(chosen, true);
    let one = spec_held(60, true);
    let two = one.push(spec_one_held(62, true));
    let none = spec_held(62, false);
    reveal_with_fuel(spec_missing, 3);
    reveal_with_fuel(spec_last, 7);
    reveal_with_fuel(spec_stage, 7);
    assert(m.notes[0].person == 3 && m.notes[1].person == 4);
    assert(spec_note_of(m.notes, 1, 3) && !spec_note_of(m.notes, 1, 4));
    assert(!spec_note_of(m.notes, 2, 3) && spec_note_of(m.notes, 2, 4));
    assert(m.rooms[0].room == 6);
    assert(spec_had(m, 3, 6, Some(40)));
    assert(m.went[0].session == 60 && m.went[0].upload == 40);
    assert(m.went[1].session == 61);
    assert(!spec_is_missing(m, 3, 6, one[0]));
    assert(spec_is_missing(m, 3, 6, two[1]));
    assert(spec_is_missing(m, 4, 6, two[0]) && spec_is_missing(m, 4, 6, two[1]));
    assert(two.drop_last() =~= one);
    assert(one.drop_last() =~= Seq::<Held>::empty());
    assert(none.drop_last() =~= Seq::<Held>::empty());
    assert(spec_missing(m, 3, 6, two) =~= seq![1int]);
    assert(spec_missing(m, 4, 6, two) =~= seq![0int, 1]);
    assert(spec_missing(m, 4, 6, one) =~= seq![0int]);
}

/// HA-13. Whether a room is asked about, by the choice, the tick, the time and the door,
/// in every case. The note is from the moment 1,000.
proof fn lemma_ha13_what_is_asked_about_in_values(note: Note, went: RoomStage)
    requires
        went is Sent,
        note.invited_ms == 1000,
    ensures
        ({
            let at = |after_join: AfterJoin, now_ms: u64, stage: Option<RoomStage>, lets_in: bool|
                spec_asks(Note { after_join, ..note }, now_ms, stage, lets_in);
            let asks = |after_join: AfterJoin, stage: Option<RoomStage>, lets_in: bool|
                at(after_join, 5000, stage, lets_in);
            let ticked = Some(went);
            let missed = Some(RoomStage::Missed);
            let to_send = Some(RoomStage::ToSend);
            &&& asks(AfterJoin::Ask, ticked, true)
            &&& asks(AfterJoin::Ask, ticked, false)
            &&& asks(AfterJoin::Ask, missed, true)
            &&& asks(AfterJoin::Ask, missed, false)
            &&& asks(AfterJoin::Ask, None, true)
            &&& asks(AfterJoin::Ask, Some(RoomStage::NotTicked), true)
            &&& !asks(AfterJoin::Ask, Some(RoomStage::NotTicked), false)
            &&& !asks(AfterJoin::Ask, None, false)
            &&& forall|now_ms: u64, stage: Option<RoomStage>, lets_in: bool|
                !#[trigger] at(
                    AfterJoin::Never,
                    now_ms,
                    stage,
                    lets_in,
                )
                // It is still to go along with the invitation, for seven days and no longer.
            &&& !asks(AfterJoin::Ask, to_send, true)
            &&& !at(AfterJoin::Ask, 604_800_999, to_send, true)
            &&& at(
                AfterJoin::Ask,
                604_801_000,
                to_send,
                true,
            )
            // Nor before the invitation, by a clock that was set back.
            &&& !at(AfterJoin::Ask, 1000, to_send, true)
            &&& at(AfterJoin::Ask, 999, to_send, true)
            &&& asks(
                AfterJoin::Ask,
                to_send,
                false,
            )
            // It goes by itself, whether it went before or missed its time.
            &&& !asks(AfterJoin::WhenTheyJoin, ticked, true)
            &&& !asks(AfterJoin::WithMyNextMessage, ticked, true)
            &&& !asks(AfterJoin::WhenTheyJoin, missed, true)
            &&& !asks(AfterJoin::WithMyNextMessage, missed, true)
            &&& forall|now_ms: u64|
                !#[trigger] at(
                    AfterJoin::WhenTheyJoin,
                    now_ms,
                    to_send,
                    true,
                )
                // It can't, or was not ticked: the notice at most.
            &&& asks(AfterJoin::WhenTheyJoin, ticked, false)
            &&& asks(AfterJoin::WithMyNextMessage, ticked, false)
            &&& asks(AfterJoin::WhenTheyJoin, missed, false)
            &&& asks(AfterJoin::WhenTheyJoin, Some(RoomStage::NotTicked), true)
            &&& asks(AfterJoin::WithMyNextMessage, None, true)
            &&& !asks(AfterJoin::WhenTheyJoin, Some(RoomStage::NotTicked), false)
            &&& !asks(AfterJoin::WithMyNextMessage, None, false)
        }),
{
}

/// HA-13. A person who came by the space of a note, as the shell tells it for the notice
/// and for a sending: they joined it by the note, are in it and in the room, and are who
/// was invited; and the space lists the room, which lets in its members.
pub closed spec fn spec_came_by_the_space(
    note: Note,
    now_ms: u64,
    now: RoomNow,
    who: PersonNow,
    facts: AheadFacts,
) -> bool {
    &&& note.joined
    &&& now_ms < note.invited_ms + 31_536_000_000
    &&& spec_lets_in(now.door, note.space)
    &&& who.whose == PartyKind::Other
    &&& !who.ignored
    &&& who.own_in_space == Some(Membership::Joined)
    &&& who.in_space == Some(Membership::Joined)
    &&& who.in_room == Some(Membership::Joined)
    &&& who.key == Some(note.identity)
    &&& who.identity == PersonIdentity::Verified || who.identity
        == PersonIdentity::NotVerified
    // The same, as `may_go` is told it.
    &&& facts.share.room == now.room
    &&& facts.share.person == note.person
    &&& facts.share.their_membership == who.in_room
    &&& facts.own_in_space == who.own_in_space
    &&& facts.in_space == who.in_space
    &&& facts.identity == who.key
    &&& !facts.ignored
    &&& facts.listed
}

/// HA-13. With *Ask me*, of a ticked room that a person who came by the space is in, and
/// of which they lack something, exactly one speaks for them at any time: either the
/// notes and the facts of the space let the keys still go along with the invitation, or
/// the notice names them. So it is where the room is still to go, was missed or went
/// before. That the keys then go is not said: component 186 may refuse them, and a space
/// that no longer lists the room does, and then there is neither until the seven days
/// are over.
pub proof fn lemma_ha13_keys_or_a_notice(
    m: NotesModel,
    now_ms: u64,
    note: Note,
    now: RoomNow,
    who: PersonNow,
    held: Seq<Held>,
    facts: AheadFacts,
    stage: RoomStage,
)
    requires
        spec_sound(m),
        m.notes.contains(note),
        note.after_join == AfterJoin::Ask,
        // A ticked room of the note.
        m.rooms.contains(RoomNote { note: note.key, room: now.room, stage }),
        stage != RoomStage::NotTicked,
        !m.settled.contains(Settled { person: note.person, room: now.room }),
        spec_missing(m, note.person, now.room, held).len() > 0,
        spec_came_by_the_space(note, now_ms, now, who, facts),
    ensures
        spec_own_refusal(m, now_ms, note.key, Occasion::Ahead, facts, now.door) is None
            <==> !spec_lacks(m, now_ms, now, note, who, held),
{
    lemma_the_entry(m, note, now.room, stage);
}

/// HA-6, HA-11, HA-13, HA-14. From the invitation on, for a room that was ticked on it,
/// whether the person was in the room already then or not: as long as the user answered
/// and stopped nothing, and no joining with the keys read found that nothing is missing,
/// the pair is open. So with *Ask me*, once they joined the space and lack something,
/// exactly one speaks for them, the sending along with the invitation or the notice; and
/// with an automatic choice the keys go on its occasion, as far as the notes and the
/// facts of the space decide it.
pub proof fn lemma_ha13_from_the_invitation_on(
    m: NotesModel,
    then_ms: u64,
    new: Invitation,
    rooms: Seq<ListedRoom>,
    already_in: Seq<u64>,
    calls: Seq<NotesCall>,
    now_ms: u64,
    note: Note,
    now: RoomNow,
    who: PersonNow,
    held: Seq<Held>,
    facts: AheadFacts,
)
    requires
        ({
            let (first, noted) = spec_invited(m, then_ms, new, rooms, already_in);
            let after = spec_run(first, calls);
            let pair = Settled { person: new.person, room: now.room };
            &&& spec_sound(m)
            &&& noted == Ok::<u64, NotNoted>(note.key)
            &&& rooms.contains(
                ListedRoom { room: now.room, ticked: true },
            )
            // Nothing from before the invitation holds for the pair, such as a *Not now*.
            &&& !m.settled.contains(pair)
            &&& spec_stays_open(
                first,
                calls,
                note.key,
                new.person,
                now.room,
            )
            // The note still stands, in notes such as each call leaves them.
            &&& spec_sound(after)
            &&& after.notes.contains(note)
            &&& spec_missing(after, note.person, now.room, held).len() > 0
        }),
        spec_came_by_the_space(note, now_ms, now, who, facts),
    ensures
        ({
            let after = spec_run(spec_invited(m, then_ms, new, rooms, already_in).0, calls);
            let refused = |occasion: Occasion|
                spec_own_refusal(after, now_ms, note.key, occasion, facts, now.door);
            &&& note.person == new.person
            &&& !after.settled.contains(Settled { person: new.person, room: now.room })
            &&& match note.after_join {
                AfterJoin::Ask => refused(Occasion::Ahead) is None <==> !spec_lacks(
                    after,
                    now_ms,
                    now,
                    note,
                    who,
                    held,
                ),
                AfterJoin::WhenTheyJoin => now_ms >= note.invited_ms ==> refused(
                    Occasion::TheyJoined,
                ) is None,
                AfterJoin::WithMyNextMessage => now_ms >= note.invited_ms ==> refused(
                    Occasion::UserWrites,
                ) is None,
                AfterJoin::Never => true,
            }
        }),
{
    let first = spec_invited(m, then_ms, new, rooms, already_in).0;
    let after = spec_run(first, calls);
    lemma_invited_open(m, then_ms, new, rooms, already_in, now.room);
    lemma_run_open(first, calls, note.key, new.person, now.room);
    lemma_has(after.notes, note);
    let i = choose|i: int|
        0 <= i < after.rooms.len() && (#[trigger] after.rooms[i]).note == note.key
            && after.rooms[i].room == now.room;
    let r = after.rooms[i];
    assert(after.rooms.contains(r));
    lemma_the_entry(after, note, now.room, r.stage);
}

/// HA-15 in values. Which lists are taken back, and which are not.
proof fn lemma_ha15_lists_in_values()
    ensures
        ({
            let m = spec_a_note(AfterJoin::Ask, true);
            &&& spec_sound(m)
            &&& !spec_sound(
                NotesModel { next: 2, ..m },
            )
            // The same key, person and space twice.
            &&& !spec_sound(NotesModel { notes: seq![m.notes[1], m.notes[0]], ..m })
            &&& !spec_sound(
                NotesModel { notes: seq![m.notes[0], Note { person: 3, ..m.notes[1] }], ..m },
            )
            // A room, a settled pair and an upload that belong to nothing.
            &&& !spec_sound(NotesModel { notes: seq![m.notes[0]], ..m })
            &&& !spec_sound(NotesModel { settled: seq![Settled { person: 8, room: 10 }], ..m })
            &&& !spec_sound(NotesModel { went: seq![Went { upload: 42, session: 61 }], ..m })
            &&& !spec_sound(
                NotesModel { rooms: seq![m.rooms[0], m.rooms[0]].add(m.rooms.skip(1)), ..m },
            )
        }),
{
    lemma_lists_values();
}

/// HA-16. The day is over at 24 hours sharp, and what is not known of the joining, as
/// with a clock that is behind or a joining on another device, gives no day at all. Nor
/// does a joining that an invitation to the room led to. One that comes while the room
/// is open is taken for an hour, and then once the user opens the room again.
proof fn lemma_ha16_the_edge(
    offer: Offer,
    facts: UnaskedFacts,
    door: Door,
    accepted: Seq<AcceptedSpace>,
)
    requires
        spec_unasked(offer, facts, door, accepted) is Take,
    ensures
        ({
            let ago = |ms: Option<u64>, open: RoomOpen|
                spec_unasked(
                    offer,
                    UnaskedFacts { joined_ms_ago: ms, open, ..facts },
                    door,
                    accepted,
                );
            &&& ago(Some(0), RoomOpen::After) is Take
            &&& ago(Some(86_399_999), RoomOpen::After) is Take
            &&& ago(Some(86_400_000), RoomOpen::After) == Unasked::Ask
            &&& ago(None, RoomOpen::After) == Unasked::Ask
            &&& ago(None, RoomOpen::Before) == Unasked::Ask
            &&& ago(Some(0), RoomOpen::Before) is Take
            &&& ago(Some(3_599_999), RoomOpen::Before) is Take
            &&& ago(Some(3_600_000), RoomOpen::Before) == Unasked::WhenOpened
            &&& ago(Some(86_399_999), RoomOpen::Before) == Unasked::WhenOpened
            &&& ago(Some(0), RoomOpen::No) == Unasked::WhenOpened
            &&& spec_unasked(
                offer,
                UnaskedFacts { invited_to_room: Some(true), ..facts },
                door,
                accepted,
            ) == Unasked::Ask
            &&& spec_unasked(offer, UnaskedFacts { invited_to_room: None, ..facts }, door, accepted)
                == Unasked::Ask
            &&& spec_unasked(offer, UnaskedFacts { key: None, ..facts }, door, accepted)
                == Unasked::Ask
            &&& spec_unasked(Offer { declined: true, ..offer }, facts, door, accepted)
                == Unasked::Ask
            &&& spec_unasked(offer, facts, door, Seq::empty()) == Unasked::Ask
        }),
{
    let i = choose|i: int|
        {
            &&& 0 <= i < accepted.len()
            &&& (#[trigger] accepted[i]).by == offer.sender
            &&& facts.key == Some(accepted[i].identity)
            &&& accepted[i].still_in
            &&& spec_lets_in(door, accepted[i].space)
            &&& forall|j: int|
                i < j < accepted.len() ==> (#[trigger] accepted[j]).space != accepted[i].space
        };
    assert(accepted[i].by == offer.sender);
}

/// HA-16 in values. Of several records of space 5 the last one decides: it may be of
/// somebody else, or end the invitation that an earlier one names. One of another space
/// changes nothing.
proof fn lemma_ha16_the_last_one_counts(offer: Offer, facts: UnaskedFacts, door: Door)
    requires
        offer.sender == 3,
        facts.key == Some(9u64),
        door.rule == Some(JoinRule::Restricted),
        door.spaces@ == seq![5u64],
    ensures
        ({
            let by_them = AcceptedSpace { space: 5, by: 3, identity: 9, still_in: true };
            let by_another = AcceptedSpace { by: 4, ..by_them };
            let left = AcceptedSpace { still_in: false, ..by_them };
            let belongs = |accepted: Seq<AcceptedSpace>| spec_belongs(offer, facts, door, accepted);
            &&& belongs(seq![by_them])
            &&& belongs(seq![by_another, by_them])
            &&& belongs(seq![by_them, AcceptedSpace { space: 6, ..by_another }])
            &&& !belongs(seq![by_them, by_another])
            &&& !belongs(seq![by_them, left])
            &&& !belongs(seq![AcceptedSpace { identity: 10, ..by_them }])
            &&& !belongs(seq![AcceptedSpace { space: 6, ..by_them }])
        }),
{
    let by_them = AcceptedSpace { space: 5, by: 3, identity: 9, still_in: true };
    let by_another = AcceptedSpace { by: 4, ..by_them };
    let left = AcceptedSpace { still_in: false, ..by_them };
    assert(door.spaces@[0] == 5);
    assert(seq![by_them][0].by == 3);
    assert(seq![by_another, by_them][1].by == 3);
    assert(seq![by_them, AcceptedSpace { space: 6, ..by_another }][0].by == 3);
    assert(seq![by_them, by_another][1].space == 5);
    assert(seq![by_them, left][1].space == 5);
}

// ---------------------------------------------------------------------------
// What the lemmas above rest on.
// ---------------------------------------------------------------------------
/// What is left of a list by a condition: exactly the items that meet it.
proof fn lemma_filter<A>(items: Seq<A>, keep: spec_fn(A) -> bool)
    ensures
        items.filter(keep).len() <= items.len(),
        forall|x: A| #[trigger] items.filter(keep).contains(x) <==> items.contains(x) && keep(x),
    decreases items.len(),
{
    reveal(Seq::filter);
    if items.len() > 0 {
        let before = items.drop_last();
        let left = items.filter(keep);
        lemma_filter(before, keep);
        broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

        assert(items =~= before.push(items.last()));
        assert forall|x: A| #[trigger] left.contains(x) <==> items.contains(x) && keep(x) by {
            assert(before.filter(keep).contains(x) <==> before.contains(x) && keep(x));
        }
    }
}

/// HA-8. What tidying leaves, by who is in the lists.
proof fn lemma_tidied(m: NotesModel)
    ensures
        ({
            let t = spec_tidied(m);
            &&& t.next == m.next
            &&& forall|n: Note| #[trigger]
                t.notes.contains(n) <==> m.notes.contains(n) && !spec_finished(m, n)
            &&& forall|r: RoomNote| #[trigger]
                t.rooms.contains(r) <==> m.rooms.contains(r) && spec_noted(t.notes, r.note)
            &&& forall|p: Settled| #[trigger]
                t.settled.contains(p) <==> m.settled.contains(p) && spec_known(t.notes, p.person)
            &&& forall|w: Went| #[trigger]
                t.went.contains(w) <==> m.went.contains(w) && spec_used(t.rooms, w.upload)
        }),
{
    let t = spec_tidied(m);
    lemma_filter(m.notes, |note: Note| !spec_finished(m, note));
    lemma_filter(m.rooms, |room: RoomNote| spec_noted(t.notes, room.note));
    lemma_filter(m.settled, |pair: Settled| spec_known(t.notes, pair.person));
    lemma_filter(m.went, |went: Went| spec_used(t.rooms, went.upload));
}

/// Whether a note is there, by its key, its person and both.
proof fn lemma_has(notes: Seq<Note>, n: Note)
    requires
        notes.contains(n),
    ensures
        spec_noted(notes, n.key),
        spec_known(notes, n.person),
        spec_note_of(notes, n.key, n.person),
{
    let i = choose|i: int| 0 <= i < notes.len() && notes[i] == n;
    assert(notes[i].key == n.key);
}

/// HA-3. What time makes of the rooms, by which are in the list.
proof fn lemma_missed(m: NotesModel, now_ms: u64)
    ensures
        ({
            let t = spec_missed(m, now_ms);
            &&& t.len() == m.rooms.len()
            &&& forall|i: int|
                0 <= i < t.len() ==> (#[trigger] t[i]).note == m.rooms[i].note && t[i].room
                    == m.rooms[i].room && (t[i] == m.rooms[i] || t[i].stage is Missed
                    && m.rooms[i].stage is ToSend)
            &&& forall|r: RoomNote| #[trigger] t.contains(r) <==> spec_as_was(m, now_ms, r)
        }),
{
    let t = spec_missed(m, now_ms);
    assert forall|r: RoomNote| #[trigger] t.contains(r) <==> spec_as_was(m, now_ms, r) by {
        if t.contains(r) {
            let i = choose|i: int| 0 <= i < t.len() && t[i] == r;
            assert(m.rooms.contains(m.rooms[i]));
        }
        if spec_as_was(m, now_ms, r) {
            let was = if m.rooms.contains(r) && !(r.stage is ToSend && spec_week_over(
                m.notes,
                r.note,
                now_ms,
            )) {
                r
            } else {
                RoomNote { stage: RoomStage::ToSend, ..r }
            };
            let i = choose|i: int| 0 <= i < m.rooms.len() && m.rooms[i] == was;
            assert(t[i] == r);
        }
    }
}

/// HA-8. That a person has every room of a note by a time is the same said either way.
proof fn lemma_has_all(m: NotesModel, now_ms: u64, n: Note)
    requires
        spec_sound(m),
        m.notes.contains(n),
    ensures
        spec_has_all(m, now_ms, n) <==> spec_finished(
            NotesModel { rooms: spec_missed(m, now_ms), ..m },
            n,
        ),
{
    let late = NotesModel { rooms: spec_missed(m, now_ms), ..m };
    lemma_missed(m, now_ms);
    lemma_week(m, now_ms, n);
    if spec_has_all(m, now_ms, n) {
        assert forall|i: int|
            0 <= i < late.rooms.len() && (#[trigger] late.rooms[i]).note == n.key implies !(
        late.rooms[i].stage is ToSend) && m.settled.contains(
            Settled { person: n.person, room: late.rooms[i].room },
        ) by {
            assert(m.rooms.contains(m.rooms[i]));
        }
    }
    if spec_finished(late, n) {
        assert forall|r: RoomNote| #[trigger]
            m.rooms.contains(r) && r.note == n.key implies m.settled.contains(
            Settled { person: n.person, room: r.room },
        ) && (r.stage == RoomStage::ToSend ==> now_ms >= n.invited_ms + 604_800_000) by {
            let i = choose|i: int| 0 <= i < m.rooms.len() && m.rooms[i] == r;
            assert(late.rooms[i].note == n.key);
        }
    }
}

/// HA-3. The seven days of a note of a sound list are its own.
proof fn lemma_week(m: NotesModel, now_ms: u64, n: Note)
    requires
        spec_sound(m),
        m.notes.contains(n),
    ensures
        spec_week_over(m.notes, n.key, now_ms) <==> now_ms >= n.invited_ms + 604_800_000,
{
    let i = choose|i: int| 0 <= i < m.notes.len() && m.notes[i] == n;
    assert(m.notes[i].key == n.key);
    if spec_week_over(m.notes, n.key, now_ms) {
        let k = choose|k: int|
            0 <= k < m.notes.len() && (#[trigger] m.notes[k]).key == n.key && now_ms
                >= m.notes[k].invited_ms + AHEAD_MS;
        assert(m.notes.contains(m.notes[k]));
        lemma_one_key(m, m.notes[k], n);
    }
}

/// HA-8. What ageing leaves, by who is in the lists.
proof fn lemma_aged(m: NotesModel, now_ms: u64)
    ensures
        ({
            let t = spec_aged(m, now_ms);
            let late = NotesModel { rooms: spec_missed(m, now_ms), ..m };
            &&& t.next == m.next
            &&& forall|n: Note| #[trigger]
                t.notes.contains(n) <==> m.notes.contains(n) && now_ms < n.invited_ms
                    + NOTE_LASTS_MS && !spec_finished(late, n)
            &&& forall|r: RoomNote| #[trigger]
                t.rooms.contains(r) <==> spec_as_was(m, now_ms, r) && spec_noted(t.notes, r.note)
            &&& forall|p: Settled| #[trigger]
                t.settled.contains(p) <==> m.settled.contains(p) && spec_known(t.notes, p.person)
            &&& forall|w: Went| #[trigger]
                t.went.contains(w) <==> m.went.contains(w) && spec_used(t.rooms, w.upload)
        }),
{
    let young = |note: Note| now_ms < note.invited_ms + NOTE_LASTS_MS;
    let late = NotesModel { rooms: spec_missed(m, now_ms), ..m };
    let a = NotesModel { notes: m.notes.filter(young), ..late };
    lemma_missed(m, now_ms);
    lemma_filter(m.notes, young);
    lemma_tidied(a);
    assert forall|n: Note| spec_finished(a, n) == #[trigger] spec_finished(late, n) by {}
}

/// A note that ageing left is as finished as it was.
proof fn lemma_aged_finished(m: NotesModel, now_ms: u64, n: Note)
    requires
        spec_aged(m, now_ms).notes.contains(n),
    ensures
        !spec_finished(spec_aged(m, now_ms), n),
{
    let a = spec_aged(m, now_ms);
    lemma_aged(m, now_ms);
    lemma_missed(m, now_ms);
    lemma_tidied_finished(NotesModel { rooms: spec_missed(m, now_ms), ..m }, a, n);
}

/// A note of `t` that is not finished in `m` is not finished in `t`, where `t` has
/// all of its rooms and nothing settled that was not.
proof fn lemma_tidied_finished(m: NotesModel, t: NotesModel, n: Note)
    requires
        t.notes.contains(n),
        !spec_finished(m, n),
        forall|r: RoomNote| #[trigger]
            t.rooms.contains(r) <==> m.rooms.contains(r) && spec_noted(t.notes, r.note),
        forall|p: Settled| #[trigger] t.settled.contains(p) ==> m.settled.contains(p),
    ensures
        !spec_finished(t, n),
{
    if n.joined {
        lemma_has(t.notes, n);
        let i = choose|i: int|
            0 <= i < m.rooms.len() && (#[trigger] m.rooms[i]).note == n.key && !(!(
            m.rooms[i].stage is ToSend) && m.settled.contains(
                Settled { person: n.person, room: m.rooms[i].room },
            ));
        let r = m.rooms[i];
        assert(m.rooms.contains(r));
        assert(t.rooms.contains(r));
        let k = choose|k: int| 0 <= k < t.rooms.len() && t.rooms[k] == r;
        assert(t.rooms[k].note == n.key);
    }
}

/// HA-8. What a change of a person's membership of a space leaves of the notes.
proof fn lemma_space_changed(
    m: NotesModel,
    person: u64,
    space: u64,
    membership: Membership,
    ours: bool,
)
    ensures
        ({
            let t = spec_space_changed(m, person, space, membership, ours);
            let is = |n: Note| n.person == person && n.space == space;
            &&& t.next == m.next && t.rooms == m.rooms && t.settled == m.settled && t.went == m.went
            &&& membership is Joined && ours ==> t.notes.len() == m.notes.len() && forall|i: int|
                0 <= i < m.notes.len() ==> #[trigger] t.notes[i] == if m.notes[i].person == person
                    && m.notes[i].space == space {
                    Note { joined: true, ..m.notes[i] }
                } else {
                    m.notes[i]
                }
            &&& membership is Invited && ours ==> forall|n: Note| #[trigger]
                t.notes.contains(n) <==> m.notes.contains(n) && !(n.person == person && n.space
                    == space && n.joined)
            &&& !(ours && (membership is Joined || membership is Invited)) ==> forall|n: Note|
             #[trigger]
                t.notes.contains(n) <==> m.notes.contains(n) && !(n.person == person && n.space
                    == space)
        }),
{
    lemma_filter(
        m.notes,
        |note: Note| !(note.person == person && note.space == space && note.joined),
    );
    lemma_filter(m.notes, |note: Note| !(note.person == person && note.space == space));
}

/// HA-8, HA-9. A note that is there after an input was there, but that its person joined,
/// or its automatic choice was stopped.
proof fn lemma_step_notes(m: NotesModel, now_ms: u64, input: NotesInput, n: Note)
    requires
        spec_step(m, now_ms, input).notes.contains(n),
    ensures
        now_ms < n.invited_ms + NOTE_LASTS_MS,
        spec_note_as_was(m, n) || input is Stopped && spec_was_automatic(m, n),
        !(input is SpaceChanged || input is Stopped) ==> m.notes.contains(n),
        input matches NotesInput::Stopped { note } && n.key != note ==> m.notes.contains(n),
        input matches NotesInput::SpaceChanged { person, space, membership, ours } ==> {
            &&& n.person != person || n.space != space ==> m.notes.contains(n)
            &&& n.person == person && n.space == space ==> {
                &&& ours && (membership is Joined || membership is Invited)
                &&& n.joined <==> membership is Joined
            }
        },
{
    let aged = spec_aged(m, now_ms);
    lemma_aged(m, now_ms);
    match input {
        NotesInput::Passed => {
            lemma_tidied(aged);
        },
        NotesInput::SpaceChanged { person, space, membership, ours } => {
            let t = spec_space_changed(aged, person, space, membership, ours);
            lemma_tidied(t);
            lemma_space_changed(aged, person, space, membership, ours);
            assert(t.notes.contains(n));
            if membership is Joined && ours {
                let i = choose|i: int| 0 <= i < t.notes.len() && t.notes[i] == n;
                assert(aged.notes.contains(aged.notes[i]));
                assert(aged.notes[i] == n || aged.notes[i] == Note { joined: false, ..n });
            } else {
                assert(aged.notes.contains(n));
            }
        },
        NotesInput::NotNow { person, room } | NotesInput::Shared { person, room } => {
            lemma_tidied(spec_settle(aged, person, room, true));
            lemma_settle(aged, person, room, true);
        },
        NotesInput::Stopped { note } => {
            let t = spec_stopped(aged, note);
            lemma_tidied(t);
            assert(t.notes.contains(n));
            let i = choose|i: int| 0 <= i < t.notes.len() && t.notes[i] == n;
            let was = aged.notes[i];
            assert(aged.notes.contains(was));
            assert(was == Note { after_join: was.after_join, ..n });
        },
        NotesInput::CannotGo { note, room } => {
            lemma_tidied(spec_given_up(aged, note, room));
        },
    }
}

/// HA-12. What settling a person and a room does, by who is in the lists.
proof fn lemma_settle(m: NotesModel, person: u64, room: u64, back: bool)
    ensures
        ({
            let t = spec_settle(m, person, room, back);
            let pair = Settled { person, room };
            &&& t.next == m.next && t.went == m.went
            &&& forall|n: Note| #[trigger]
                t.notes.contains(n) ==> m.notes.contains(n) && (n.person == person
                    ==> t.settled.contains(pair))
            &&& forall|n: Note| #[trigger]
                m.notes.contains(n) && n.person != person ==> t.notes.contains(n)
            &&& forall|p: Settled| #[trigger]
                t.settled.contains(p) ==> m.settled.contains(p) || p == pair
            &&& forall|p: Settled| #[trigger] m.settled.contains(p) ==> t.settled.contains(p)
            &&& t.rooms.len() == m.rooms.len()
            &&& forall|i: int|
                0 <= i < m.rooms.len() ==> {
                    let r = #[trigger] t.rooms[i];
                    &&& r.note == m.rooms[i].note && r.room == m.rooms[i].room
                    &&& r == m.rooms[i] || r.stage is NotTicked && r.room == room && spec_note_of(
                        m.notes,
                        r.note,
                        person,
                    )
                    &&& back && r.room == room && spec_note_of(m.notes, r.note, person) ==> !(
                    r.stage is ToSend)
                    &&& !back ==> r == m.rooms[i]
                }
        }),
{
    let t = spec_settle(m, person, room, back);
    let pair = Settled { person, room };
    lemma_filter(m.notes, |note: Note| note.person != person);
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    assert forall|i: int| 0 <= i < m.rooms.len() implies {
        let r = #[trigger] t.rooms[i];
        &&& r.note == m.rooms[i].note && r.room == m.rooms[i].room
        &&& r == m.rooms[i] || r.stage is NotTicked && r.room == room && spec_note_of(
            m.notes,
            r.note,
            person,
        )
        &&& back && r.room == room && spec_note_of(m.notes, r.note, person) ==> !(r.stage is ToSend)
        &&& !back ==> r == m.rooms[i]
    } by {
        let r = t.rooms[i];
        if spec_note_of(m.notes, r.note, person) {
            let k = choose|k: int|
                0 <= k < m.notes.len() && (#[trigger] m.notes[k]).key == r.note && m.notes[k].person
                    == person;
            assert(spec_known(m.notes, person)) by {
                assert(m.notes[k].person == person);
            }
        }
    }
    assert forall|n: Note| #[trigger] t.notes.contains(n) implies m.notes.contains(n) && (n.person
        == person ==> t.settled.contains(pair)) by {
        if !spec_known(m.notes, person) && n.person == person {
            lemma_has(m.notes, n);
        }
    }
}

/// The note with a key, where the lists have none.
proof fn lemma_no_note(notes: Seq<Note>, key: u64)
    requires
        forall|j: int| 0 <= j < notes.len() ==> (#[trigger] notes[j]).key != key,
    ensures
        spec_note(notes, key) is None,
        !spec_noted(notes, key),
    decreases notes.len(),
{
    if notes.len() > 0 {
        assert(notes.last() == notes[notes.len() - 1]);
        assert forall|j: int| 0 <= j < notes.drop_last().len() implies (
        #[trigger] notes.drop_last()[j]).key != key by {
            assert(notes[j].key != key);
        }
        lemma_no_note(notes.drop_last(), key);
    }
}

/// The note with a key is one of the list with that key, and there is one where the
/// list has any.
proof fn lemma_note(notes: Seq<Note>, key: u64)
    ensures
        spec_note(notes, key) matches Some(n) ==> n.key == key && notes.contains(n),
        spec_note(notes, key) is Some <==> spec_noted(notes, key),
    decreases notes.len(),
{
    if notes.len() > 0 {
        let before = notes.drop_last();
        lemma_note(before, key);
        assert(notes.last() == notes[notes.len() - 1]);
        if let Some(n) = spec_note(before, key) {
            let i = choose|i: int| 0 <= i < before.len() && before[i] == n;
            assert(notes[i] == n);
        }
        if spec_noted(notes, key) && notes.last().key != key {
            let i = choose|i: int| 0 <= i < notes.len() && (#[trigger] notes[i]).key == key;
            assert(before[i].key == key);
        }
    }
}

/// How far a room of a note is, is what the list says of it.
proof fn lemma_stage(rooms: Seq<RoomNote>, note: u64, room: u64)
    ensures
        spec_stage(rooms, note, room) matches Some(stage) ==> rooms.contains(
            RoomNote { note, room, stage },
        ),
        spec_stage(rooms, note, room) is Some <==> exists|i: int|
            0 <= i < rooms.len() && (#[trigger] rooms[i]).note == note && rooms[i].room == room,
    decreases rooms.len(),
{
    if rooms.len() > 0 {
        let before = rooms.drop_last();
        lemma_stage(before, note, room);
        assert(rooms.last() == rooms[rooms.len() - 1]);
        if let Some(stage) = spec_stage(before, note, room) {
            let is = RoomNote { note, room, stage };
            let i = choose|i: int| 0 <= i < before.len() && before[i] == is;
            assert(rooms[i] == is);
        }
        if exists|i: int|
            0 <= i < rooms.len() && (#[trigger] rooms[i]).note == note && rooms[i].room == room {
            let i = choose|i: int|
                0 <= i < rooms.len() && (#[trigger] rooms[i]).note == note && rooms[i].room == room;
            if i < before.len() {
                assert(before[i].note == note);
            }
        }
    }
}

/// HA-9. No room of a note that was stopped is ticked and not gone.
proof fn lemma_stopped_rooms(m: NotesModel, now_ms: u64, note: u64)
    ensures
        ({
            let after = spec_step(m, now_ms, NotesInput::Stopped { note });
            forall|r: RoomNote| #[trigger]
                after.rooms.contains(r) && r.note == note ==> !(r.stage is ToSend
                    || r.stage is Missed)
        }),
{
    let aged = spec_aged(m, now_ms);
    let t = spec_stopped(aged, note);
    let after = spec_step(m, now_ms, NotesInput::Stopped { note });
    lemma_tidied(t);
    assert forall|r: RoomNote| #[trigger] after.rooms.contains(r) && r.note == note implies !(
    r.stage is ToSend || r.stage is Missed) by {
        let i = choose|i: int| 0 <= i < t.rooms.len() && t.rooms[i] == r;
        assert(t.rooms[i] == r);
    }
}

/// HA-9. A note that was stopped asks, or was never to say anything.
proof fn lemma_stopped_notes(m: NotesModel, now_ms: u64, note: u64)
    ensures
        ({
            let after = spec_step(m, now_ms, NotesInput::Stopped { note });
            forall|n: Note| #[trigger]
                after.notes.contains(n) && n.key == note ==> n.after_join is Ask
                    || n.after_join is Never
        }),
{
    let t = spec_stopped(spec_aged(m, now_ms), note);
    let after = spec_step(m, now_ms, NotesInput::Stopped { note });
    lemma_tidied(t);
    assert forall|n: Note| #[trigger]
        after.notes.contains(n) && n.key == note implies n.after_join is Ask
        || n.after_join is Never by {
        let i = choose|i: int| 0 <= i < t.notes.len() && t.notes[i] == n;
        assert(t.notes[i] == n);
    }
}

/// HA-9. A note without an automatic choice never has one again, over any run.
proof fn lemma_asks_for_good(m: NotesModel, calls: Seq<NotesCall>, key: u64)
    requires
        key < m.next,
        forall|n: Note| #[trigger]
            m.notes.contains(n) && n.key == key ==> n.after_join is Ask || n.after_join is Never,
    ensures
        key < spec_run(m, calls).next,
        forall|n: Note| #[trigger]
            spec_run(m, calls).notes.contains(n) && n.key == key ==> n.after_join is Ask
                || n.after_join is Never,
    decreases calls.len(),
{
    if calls.len() > 0 {
        let before = spec_run(m, calls.drop_last());
        lemma_asks_for_good(m, calls.drop_last(), key);
        lemma_call_next(before, calls.last());
        assert forall|n: Note| #[trigger]
            spec_run(m, calls).notes.contains(n) && n.key == key implies n.after_join is Ask
            || n.after_join is Never by {
            lemma_call_notes(before, calls.last(), n);
        }
    }
}

/// HA-7. What making a place leaves.
proof fn lemma_with_place(m: NotesModel)
    ensures
        spec_with_place(m) matches Some(t) ==> {
            &&& t.next == m.next
            &&& t.notes.len() < 1024 || m.notes.len() > 1024
            &&& forall|n: Note| #[trigger] t.notes.contains(n) ==> m.notes.contains(n)
            &&& forall|p: Settled| #[trigger] t.settled.contains(p) ==> m.settled.contains(p)
            &&& forall|p: Settled| #[trigger]
                m.settled.contains(p) && spec_known(t.notes, p.person) ==> t.settled.contains(p)
        },
{
    if m.notes.len() >= MOST_NOTES {
        lemma_gives_way(m, m.notes.len() as int);
        if let Some(i) = spec_gives_way(m, m.notes.len() as int) {
            let t = NotesModel { notes: m.notes.remove(i), ..m };
            lemma_tidied(t);
            assert forall|n: Note| #[trigger] t.notes.contains(n) implies m.notes.contains(n) by {
                let j = choose|j: int| 0 <= j < t.notes.len() && t.notes[j] == n;
                assert(m.notes[if j < i {
                    j
                } else {
                    j + 1
                }] == n);
            }
            lemma_filter(t.notes, |note: Note| !spec_finished(t, note));
        }
    }
}

/// HA-6. What is settled with some rooms more.
proof fn lemma_with_settled(settled: Seq<Settled>, person: u64, rooms: Seq<u64>)
    ensures
        ({
            let t = spec_with_settled(settled, person, rooms);
            &&& t.len() <= settled.len() + rooms.len()
            &&& forall|p: Settled| #[trigger]
                t.contains(p) <==> settled.contains(p) || p.person == person && rooms.contains(
                    p.room,
                )
        }),
    decreases rooms.len(),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if rooms.len() > 0 {
        let fewer = rooms.drop_last();
        lemma_with_settled(settled, person, fewer);
        assert(rooms =~= fewer.push(rooms.last()));
    }
}

/// HA-6, HA-8, HA-9. After any call a note is one from before, but that its person may
/// have joined or its choice may ask now, or the new one of an invitation.
proof fn lemma_call_notes(m: NotesModel, call: NotesCall, n: Note)
    requires
        spec_called(m, call).notes.contains(n),
    ensures
        m.next <= spec_called(m, call).next,
        n.key == m.next && m.next < spec_called(m, call).next || exists|was: Note| #[trigger]
            m.notes.contains(was) && was.key == n.key && was.person == n.person && (was.after_join
                == n.after_join || n.after_join is Ask),
{
    match call {
        NotesCall::Step(now_ms, input) => {
            lemma_step_notes(m, now_ms, input, n);
            lemma_step_next(m, now_ms, input);
            assert(m.notes.contains(n) || m.notes.contains(Note { joined: false, ..n })
                || m.notes.contains(Note { after_join: AfterJoin::WhenTheyJoin, ..n })
                || m.notes.contains(Note { after_join: AfterJoin::WithMyNextMessage, ..n }));
        },
        NotesCall::Invited(now_ms, new, rooms, already_in) => {
            let aged = spec_aged(m, now_ms);
            let other = |note: Note| !(note.person == new.person && note.space == new.space);
            let less = NotesModel { notes: aged.notes.filter(other), ..aged };
            let before = spec_tidied(less);
            lemma_aged(m, now_ms);
            lemma_filter(aged.notes, other);
            lemma_tidied(less);
            lemma_with_place(before);
            broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

        },
        NotesCall::SentAhead(now_ms, room, to, sessions) => {
            lemma_aged(m, now_ms);
        },
        NotesCall::JoinedRoom(now_ms, person, room, held) => {
            lemma_joined_room(m, now_ms, person, room, held);
        },
    }
}

/// The counter after an input.
proof fn lemma_step_next(m: NotesModel, now_ms: u64, input: NotesInput)
    ensures
        spec_step(m, now_ms, input).next == m.next,
{
}

/// HA-11. What a joining leaves of the notes.
proof fn lemma_joined_room(
    m: NotesModel,
    now_ms: u64,
    person: u64,
    room: u64,
    held: Option<Seq<Held>>,
)
    ensures
        ({
            let after = spec_joined_room(m, now_ms, person, room, held);
            &&& after.next == m.next
            &&& forall|n: Note| #[trigger] after.notes.contains(n) ==> m.notes.contains(n)
        }),
{
    let aged = spec_aged(m, now_ms);
    lemma_aged(m, now_ms);
    lemma_settle(aged, person, room, false);
    lemma_tidied(aged);
    lemma_tidied(spec_settle(aged, person, room, false));
}

/// HA-8. A key below the counter that names no note names none after a call.
proof fn lemma_call_keys(m: NotesModel, call: NotesCall, key: u64)
    requires
        key < m.next,
        !spec_noted(m.notes, key),
    ensures
        !spec_noted(spec_called(m, call).notes, key),
        key < spec_called(m, call).next,
{
    let after = spec_called(m, call);
    lemma_call_next(m, call);
    if spec_noted(after.notes, key) {
        let i = choose|i: int| 0 <= i < after.notes.len() && (#[trigger] after.notes[i]).key == key;
        let n = after.notes[i];
        assert(after.notes.contains(n));
        lemma_call_notes(m, call, n);
        let was = choose|was: Note| #[trigger]
            m.notes.contains(was) && was.key == n.key && was.person == n.person;
        lemma_has(m.notes, was);
    }
}

/// The counter never goes back.
proof fn lemma_call_next(m: NotesModel, call: NotesCall)
    ensures
        m.next <= spec_called(m, call).next,
{
    match call {
        NotesCall::Step(now_ms, input) => {
            lemma_step_next(m, now_ms, input);
        },
        NotesCall::Invited(..) | NotesCall::SentAhead(..) => {},
        NotesCall::JoinedRoom(now_ms, person, room, held) => {
            lemma_joined_room(m, now_ms, person, room, held);
        },
    }
}

/// HA-12. A person and a room that are settled for the notes with a key below `k`
/// still are after a call.
proof fn lemma_settled_call(m: NotesModel, call: NotesCall, k: u64, person: u64, room: u64)
    requires
        k <= m.next,
        forall|n: Note| #[trigger]
            m.notes.contains(n) && n.person == person && n.key < k ==> m.settled.contains(
                Settled { person, room },
            ),
    ensures
        forall|n: Note| #[trigger]
            spec_called(m, call).notes.contains(n) && n.person == person && n.key < k
                ==> spec_called(m, call).settled.contains(Settled { person, room }),
{
    let pair = Settled { person, room };
    let after = spec_called(m, call);
    assert forall|n: Note| #[trigger]
        after.notes.contains(n) && n.person == person && n.key < k implies after.settled.contains(
        pair,
    ) by {
        lemma_call_notes(m, call, n);
        assert(m.settled.contains(pair)) by {
            let was = choose|was: Note| #[trigger]
                m.notes.contains(was) && was.key == n.key && was.person == n.person;
            assert(m.notes.contains(was));
        }
        lemma_has(after.notes, n);
        match call {
            NotesCall::Step(now_ms, input) => {
                lemma_step_settled(m, now_ms, input, n, pair);
            },
            NotesCall::Invited(now_ms, new, rooms, already_in) => {
                lemma_invited_settled(m, now_ms, new, rooms, already_in, n, pair);
            },
            NotesCall::SentAhead(now_ms, room, to, sessions) => {
                lemma_aged(m, now_ms);
            },
            NotesCall::JoinedRoom(now_ms, who, where_, held) => {
                let aged = spec_aged(m, now_ms);
                lemma_aged(m, now_ms);
                lemma_settle(aged, who, where_, false);
                lemma_tidied(aged);
                lemma_tidied(spec_settle(aged, who, where_, false));
                lemma_joined_settled(m, now_ms, who, where_, held, n, pair);
            },
        }
    }
}

/// HA-12. What is settled of a person who has a note after an input was not lost.
proof fn lemma_step_settled(m: NotesModel, now_ms: u64, input: NotesInput, n: Note, pair: Settled)
    requires
        m.settled.contains(pair),
        spec_step(m, now_ms, input).notes.contains(n),
        n.person == pair.person,
    ensures
        spec_step(m, now_ms, input).settled.contains(pair),
{
    let aged = spec_aged(m, now_ms);
    let after = spec_step(m, now_ms, input);
    lemma_aged(m, now_ms);
    lemma_has(after.notes, n);
    assert(spec_known(aged.notes, pair.person) ==> aged.settled.contains(pair));
    match input {
        NotesInput::Passed => {
            lemma_tidied(aged);
            lemma_has(aged.notes, n);
        },
        NotesInput::SpaceChanged { person, space, membership, ours } => {
            let t = spec_space_changed(aged, person, space, membership, ours);
            lemma_tidied(t);
            lemma_space_changed(aged, person, space, membership, ours);
            if membership is Joined && ours {
                let i = choose|i: int| 0 <= i < t.notes.len() && t.notes[i] == n;
                assert(aged.notes.contains(aged.notes[i]));
                lemma_has(aged.notes, aged.notes[i]);
            } else {
                lemma_has(aged.notes, n);
            }
        },
        NotesInput::NotNow { person, room } | NotesInput::Shared { person, room } => {
            let t = spec_settle(aged, person, room, true);
            lemma_tidied(t);
            lemma_settle(aged, person, room, true);
            lemma_has(aged.notes, n);
            assert(t.settled.contains(pair));
        },
        NotesInput::Stopped { note } => {
            let t = spec_stopped(aged, note);
            lemma_tidied(t);
            assert(t.notes.contains(n));
            let i = choose|i: int| 0 <= i < t.notes.len() && t.notes[i] == n;
            assert(aged.notes.contains(aged.notes[i]));
            lemma_has(aged.notes, aged.notes[i]);
        },
        NotesInput::CannotGo { note, room } => {
            lemma_tidied(spec_given_up(aged, note, room));
            lemma_has(aged.notes, n);
        },
    }
}

/// HA-12. The same for a joining.
proof fn lemma_joined_settled(
    m: NotesModel,
    now_ms: u64,
    person: u64,
    room: u64,
    held: Option<Seq<Held>>,
    n: Note,
    pair: Settled,
)
    requires
        m.settled.contains(pair),
        spec_joined_room(m, now_ms, person, room, held).notes.contains(n),
        n.person == pair.person,
    ensures
        spec_joined_room(m, now_ms, person, room, held).settled.contains(pair),
{
    let aged = spec_aged(m, now_ms);
    lemma_has(spec_joined_room(m, now_ms, person, room, held).notes, n);
    lemma_aged(m, now_ms);
    lemma_settle(aged, person, room, false);
    lemma_tidied(aged);
    lemma_tidied(spec_settle(aged, person, room, false));
    lemma_has(aged.notes, n);
    assert(aged.settled.contains(pair));
    assert(spec_settle(aged, person, room, false).settled.contains(pair));
}

/// HA-12. The same for an invitation, for a note from before it.
proof fn lemma_invited_settled(
    m: NotesModel,
    now_ms: u64,
    new: Invitation,
    rooms: Seq<ListedRoom>,
    already_in: Seq<u64>,
    n: Note,
    pair: Settled,
)
    requires
        m.settled.contains(pair),
        spec_invited(m, now_ms, new, rooms, already_in).0.notes.contains(n),
        n.key < m.next,
        n.person == pair.person,
    ensures
        spec_invited(m, now_ms, new, rooms, already_in).0.settled.contains(pair),
{
    let aged = spec_aged(m, now_ms);
    let other = |note: Note| !(note.person == new.person && note.space == new.space);
    let less = NotesModel { notes: aged.notes.filter(other), ..aged };
    let before = spec_tidied(less);
    lemma_aged(m, now_ms);
    lemma_filter(aged.notes, other);
    lemma_tidied(less);
    lemma_with_place(before);
    let (after, noted) = spec_invited(m, now_ms, new, rooms, already_in);
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    assert(spec_known(aged.notes, pair.person) ==> aged.settled.contains(pair));
    assert(less.settled == aged.settled);
    assert(spec_known(before.notes, pair.person) && less.settled.contains(pair)
        ==> before.settled.contains(pair));
    if noted is Ok {
        let place = spec_with_place(before)->0;
        assert(place.notes.contains(n));
        assert(before.notes.contains(n));
        assert(aged.notes.contains(n));
        lemma_has(place.notes, n);
        lemma_has(before.notes, n);
        lemma_has(aged.notes, n);
        lemma_with_settled(place.settled, new.person, spec_settled_at_once(rooms, already_in));
    } else {
        lemma_has(before.notes, n);
        assert(aged.notes.contains(n));
        lemma_has(aged.notes, n);
    }
}

/// HA-12. Over a run.
proof fn lemma_settled_run(m: NotesModel, calls: Seq<NotesCall>, person: u64, room: u64)
    requires
        forall|n: Note| #[trigger]
            m.notes.contains(n) && n.person == person ==> m.settled.contains(
                Settled { person, room },
            ),
    ensures
        m.next <= spec_run(m, calls).next,
        forall|n: Note| #[trigger]
            spec_run(m, calls).notes.contains(n) && n.person == person && n.key < m.next
                ==> spec_run(m, calls).settled.contains(Settled { person, room }),
    decreases calls.len(),
{
    if calls.len() > 0 {
        let before = spec_run(m, calls.drop_last());
        lemma_settled_run(m, calls.drop_last(), person, room);
        lemma_call_next(before, calls.last());
        lemma_settled_call(before, calls.last(), m.next, person, room);
    }
}

/// HA-6. Two notes of a sound list with one key are one.
proof fn lemma_one_key(m: NotesModel, a: Note, b: Note)
    requires
        spec_sound(m),
        m.notes.contains(a),
        m.notes.contains(b),
        a.key == b.key,
    ensures
        a == b,
{
    let i = choose|i: int| 0 <= i < m.notes.len() && m.notes[i] == a;
    let j = choose|j: int| 0 <= j < m.notes.len() && m.notes[j] == b;
    if i < j {
        assert(m.notes[i].key < m.notes[j].key);
    } else if j < i {
        assert(m.notes[j].key < m.notes[i].key);
    }
}

/// HA-10. What the end of an upload makes of what is missing for a person.
proof fn lemma_what_went(
    m: NotesModel,
    now_ms: u64,
    room: u64,
    to: Seq<u64>,
    sessions: Seq<u64>,
    note: Note,
    held: Held,
)
    requires
        spec_sound(m),
        m.notes.contains(note),
        now_ms < note.invited_ms + NOTE_LASTS_MS,
        !spec_has_all(m, now_ms, note),
    ensures
        ({
            let after = spec_sent_ahead(m, now_ms, room, to, sessions);
            let first = to.contains(note.key) && spec_was_to_go(
                m,
                RoomNote { note: note.key, room, stage: RoomStage::ToSend },
            );
            &&& first && sessions.contains(held.session) ==> !spec_is_missing(
                after,
                note.person,
                room,
                held,
            )
            &&& !sessions.contains(held.session) && m.next < u64::MAX && m.went.len()
                + sessions.len() <= MOST_WENT && spec_is_missing(m, note.person, room, held)
                ==> spec_is_missing(after, note.person, room, held)
        }),
{
    let after = spec_sent_ahead(m, now_ms, room, to, sessions);
    let aged = spec_aged(m, now_ms);
    let person = note.person;
    let to_go = RoomNote { note: note.key, room, stage: RoomStage::ToSend };
    let missed = RoomNote { stage: RoomStage::Missed, ..to_go };
    lemma_aged(m, now_ms);
    lemma_has_all(m, now_ms, note);
    lemma_aged_len(m, now_ms);
    lemma_has(aged.notes, note);
    let place = aged.went.len() + sessions.len() <= MOST_WENT && m.next < u64::MAX;
    let upload = if place {
        Some(m.next)
    } else {
        None
    };
    if to.contains(note.key) && spec_was_to_go(m, to_go) && sessions.contains(held.session) {
        assert(aged.rooms.contains(to_go) || aged.rooms.contains(missed));
        let i = choose|i: int|
            0 <= i < aged.rooms.len() && (aged.rooms[i] == to_go || aged.rooms[i] == missed);
        assert(spec_goes_to(room, to, aged.rooms[i]));
        assert(after.rooms[i] == RoomNote {
            stage: RoomStage::Sent { upload, at_ms: now_ms },
            ..to_go
        });
        assert(spec_had(after, person, room, upload));
        if place {
            let s = choose|s: int| 0 <= s < sessions.len() && sessions[s] == held.session;
            let k = aged.went.len() + s;
            assert(after.went[k] == Went { upload: m.next, session: held.session });
        }
    }
    if !sessions.contains(held.session) && m.next < u64::MAX && m.went.len() + sessions.len()
        <= MOST_WENT && spec_is_missing(m, person, room, held) {
        assert(place);
        assert forall|u: Option<u64>|
            u != upload && #[trigger] spec_had(after, person, room, u) implies spec_had(
            m,
            person,
            room,
            u,
        ) by {
            let i = choose|i: int|
                {
                    &&& 0 <= i < after.rooms.len()
                    &&& (#[trigger] after.rooms[i]).room == room
                    &&& after.rooms[i].stage matches RoomStage::Sent { upload: is, .. } && is == u
                    &&& spec_note_of(after.notes, after.rooms[i].note, person)
                };
            assert(aged.rooms[i] == after.rooms[i]);
            assert(aged.rooms.contains(aged.rooms[i]));
            assert(m.rooms.contains(aged.rooms[i]));
            let j = choose|j: int| 0 <= j < m.rooms.len() && m.rooms[j] == aged.rooms[i];
            let k = choose|k: int|
                0 <= k < aged.notes.len() && (#[trigger] aged.notes[k]).key == after.rooms[i].note
                    && aged.notes[k].person == person;
            assert(aged.notes.contains(aged.notes[k]));
            lemma_has(m.notes, aged.notes[k]);
            assert(m.rooms[j].room == room);
        }
        assert forall|k: int|
            0 <= k < after.went.len() && (#[trigger] after.went[k]).session
                == held.session implies !spec_had(
            after,
            person,
            room,
            Some(after.went[k].upload),
        ) by {
            if k < aged.went.len() {
                let w = aged.went[k];
                assert(after.went[k] == w);
                assert(aged.went.contains(w));
                assert(m.went.contains(w));
                let j = choose|j: int| 0 <= j < m.went.len() && m.went[j] == w;
                assert(m.went[j].session == held.session);
                assert(spec_used(m.rooms, w.upload));
                assert(w.upload < m.next);
            } else if exists|i: int|
                0 <= i < aged.rooms.len() && spec_goes_to(room, to, #[trigger] aged.rooms[i]) {
                assert(after.went[k].session == sessions[k - aged.went.len()]);
            }
        }
    }
}

/// HA-3. A room that is still to go after an input was so before, and its seven days
/// were not over.
proof fn lemma_step_to_send(m: NotesModel, now_ms: u64, input: NotesInput, r: RoomNote)
    requires
        spec_step(m, now_ms, input).rooms.contains(r),
        r.stage is ToSend,
    ensures
        m.rooms.contains(r),
        !spec_week_over(m.notes, r.note, now_ms),
        input != (NotesInput::CannotGo { note: r.note, room: r.room }),
{
    let aged = spec_aged(m, now_ms);
    let t = match input {
        NotesInput::Passed => aged,
        NotesInput::SpaceChanged { person, space, membership, ours } => spec_space_changed(
            aged,
            person,
            space,
            membership,
            ours,
        ),
        NotesInput::NotNow { person, room } | NotesInput::Shared { person, room } => spec_settle(
            aged,
            person,
            room,
            true,
        ),
        NotesInput::Stopped { note } => spec_stopped(aged, note),
        NotesInput::CannotGo { note, room } => spec_given_up(aged, note, room),
    };
    lemma_tidied(t);
    let i = choose|i: int| 0 <= i < t.rooms.len() && t.rooms[i] == r;
    if let NotesInput::NotNow { person, room }
    | NotesInput::Shared { person, room } = input {
        lemma_settle(aged, person, room, true);
    }
    assert(t.rooms[i] == r);
    assert(aged.rooms[i] == r);
    assert(aged.rooms.contains(r));
    lemma_aged(m, now_ms);
}

/// HA-5. What an input that ends something leaves of a room of a note that is still
/// there.
proof fn lemma_step_room(m: NotesModel, now_ms: u64, input: NotesInput, n: Note, r: RoomNote)
    requires
        spec_step(m, now_ms, input).notes.contains(n),
        spec_step(m, now_ms, input).rooms.contains(r),
        r.note == n.key,
    ensures
        match input {
            NotesInput::NotNow { person, room } | NotesInput::Shared { person, room } => n.person
                == person && r.room == room ==> !(r.stage is ToSend) && spec_step(
                m,
                now_ms,
                input,
            ).settled.contains(Settled { person, room }),
            NotesInput::Stopped { note } => note == r.note ==> !(r.stage is ToSend),
            NotesInput::CannotGo { note, room } => note == r.note && room == r.room ==> !(
            r.stage is ToSend),
            _ => true,
        },
{
    let aged = spec_aged(m, now_ms);
    match input {
        NotesInput::NotNow { person, room } | NotesInput::Shared { person, room } => {
            let t = spec_settle(aged, person, room, true);
            lemma_tidied(t);
            lemma_settle(aged, person, room, true);
            lemma_has(spec_step(m, now_ms, input).notes, n);
            assert(t.notes.contains(n));
            if n.person == person && r.room == room {
                assert(t.settled.contains(Settled { person, room }));
                let i = choose|i: int| 0 <= i < t.rooms.len() && t.rooms[i] == r;
                assert(t.rooms[i] == r);
                lemma_has(aged.notes, n);
            }
        },
        NotesInput::Stopped { note } => {
            lemma_stopped_rooms(m, now_ms, note);
        },
        NotesInput::CannotGo { note, room } => {
            if r.stage is ToSend {
                lemma_step_to_send(m, now_ms, input, r);
            }
        },
        _ => {},
    }
}

/// HA-3. A room of an older note that is still to go after a call was so before.
proof fn lemma_call_to_send(m: NotesModel, call: NotesCall, r: RoomNote)
    requires
        spec_called(m, call).rooms.contains(r),
        r.stage is ToSend,
        r.note < m.next,
    ensures
        m.rooms.contains(r),
{
    match call {
        NotesCall::Step(now_ms, input) => {
            lemma_step_to_send(m, now_ms, input, r);
        },
        NotesCall::Invited(now_ms, new, rooms, already_in) => {
            let aged = spec_aged(m, now_ms);
            let other = |note: Note| !(note.person == new.person && note.space == new.space);
            let less = NotesModel { notes: aged.notes.filter(other), ..aged };
            let before = spec_tidied(less);
            lemma_aged(m, now_ms);
            lemma_tidied(less);
            let (after, noted) = spec_invited(m, now_ms, new, rooms, already_in);
            if noted is Ok {
                let place = spec_with_place(before)->0;
                let k = choose|k: int| 0 <= k < after.rooms.len() && after.rooms[k] == r;
                assert(k < place.rooms.len());
                assert(place.rooms[k] == r);
                assert(place.rooms.contains(r));
                if before.notes.len() >= MOST_NOTES {
                    let i = spec_gives_way(before, before.notes.len() as int)->0;
                    lemma_tidied(NotesModel { notes: before.notes.remove(i), ..before });
                }
            }
            assert(before.rooms.contains(r));
            assert(aged.rooms.contains(r));
        },
        NotesCall::SentAhead(now_ms, room, to, sessions) => {
            let aged = spec_aged(m, now_ms);
            let after = spec_sent_ahead(m, now_ms, room, to, sessions);
            lemma_aged(m, now_ms);
            let k = choose|k: int| 0 <= k < after.rooms.len() && after.rooms[k] == r;
            assert(aged.rooms[k] == r);
            assert(aged.rooms.contains(r));
        },
        NotesCall::JoinedRoom(now_ms, person, room, held) => {
            let aged = spec_aged(m, now_ms);
            lemma_aged(m, now_ms);
            lemma_tidied(aged);
            lemma_tidied(spec_settle(aged, person, room, false));
            lemma_settle(aged, person, room, false);
            assert(spec_settle(aged, person, room, false).rooms =~= aged.rooms);
            assert(aged.rooms.contains(r));
        },
    }
}

/// HA-3. Over a run.
proof fn lemma_never_again(m: NotesModel, calls: Seq<NotesCall>, note: u64, room: u64)
    requires
        note < m.next,
        !m.rooms.contains(RoomNote { note, room, stage: RoomStage::ToSend }),
    ensures
        note < spec_run(m, calls).next,
        !spec_run(m, calls).rooms.contains(RoomNote { note, room, stage: RoomStage::ToSend }),
    decreases calls.len(),
{
    if calls.len() > 0 {
        let before = spec_run(m, calls.drop_last());
        let r = RoomNote { note, room, stage: RoomStage::ToSend };
        lemma_never_again(m, calls.drop_last(), note, room);
        lemma_call_next(before, calls.last());
        if spec_run(m, calls).rooms.contains(r) {
            lemma_call_to_send(before, calls.last(), r);
        }
    }
}

/// Two entries of a sound list for one note and one room are one.
proof fn lemma_one_room(m: NotesModel, a: RoomNote, b: RoomNote)
    requires
        spec_sound(m),
        m.rooms.contains(a),
        m.rooms.contains(b),
        a.note == b.note,
        a.room == b.room,
    ensures
        a == b,
{
    let i = choose|i: int| 0 <= i < m.rooms.len() && m.rooms[i] == a;
    let j = choose|j: int| 0 <= j < m.rooms.len() && m.rooms[j] == b;
    if i < j {
        assert(m.rooms[i].note <= m.rooms[j].note);
    } else if j < i {
        assert(m.rooms[j].note <= m.rooms[i].note);
    }
}

/// HA-13. What the notes say of a room of a note is this one entry.
proof fn lemma_the_entry(m: NotesModel, note: Note, room: u64, stage: RoomStage)
    requires
        spec_sound(m),
        m.notes.contains(note),
        m.rooms.contains(RoomNote { note: note.key, room, stage }),
    ensures
        spec_note(m.notes, note.key) == Some(note),
        spec_stage(m.rooms, note.key, room) == Some(stage),
{
    let r = RoomNote { note: note.key, room, stage };
    lemma_note(m.notes, note.key);
    lemma_has(m.notes, note);
    lemma_one_key(m, spec_note(m.notes, note.key)->0, note);
    let j = choose|j: int| 0 <= j < m.rooms.len() && m.rooms[j] == r;
    assert(m.rooms[j].note == note.key && m.rooms[j].room == room);
    lemma_stage(m.rooms, note.key, room);
    lemma_one_room(
        m,
        r,
        RoomNote { note: note.key, room, stage: spec_stage(m.rooms, note.key, room)->0 },
    );
}

/// HA-13. A room is on the list of a note.
spec fn spec_on_the_list(rooms: Seq<RoomNote>, key: u64, room: u64) -> bool {
    exists|i: int|
        0 <= i < rooms.len() && (#[trigger] rooms[i]).note == key && rooms[i].room == room
}

/// HA-13. The ticked room of a note is open for its person: nothing is settled, and as
/// long as there is the note, the room is on its list and ticked.
spec fn spec_open(m: NotesModel, key: u64, person: u64, room: u64) -> bool {
    &&& key < m.next
    &&& !m.settled.contains(Settled { person, room })
    &&& forall|n: Note| #[trigger] m.notes.contains(n) && n.key == key ==> n.person == person
    &&& forall|i: int|
        0 <= i < m.rooms.len() && (#[trigger] m.rooms[i]).note == key && m.rooms[i].room == room
            ==> !(m.rooms[i].stage is NotTicked)
    &&& spec_noted(m.notes, key) ==> spec_on_the_list(m.rooms, key, room)
}

/// HA-13. It stays open where rooms change their stage alone, and not to one that is not
/// ticked, and nothing is settled for it.
proof fn lemma_mapped_open(m: NotesModel, t: NotesModel, key: u64, person: u64, room: u64)
    requires
        spec_open(m, key, person, room),
        m.next <= t.next,
        !t.settled.contains(Settled { person, room }),
        forall|n: Note| #[trigger] t.notes.contains(n) && n.key == key ==> n.person == person,
        spec_noted(t.notes, key) ==> spec_noted(m.notes, key),
        t.rooms.len() == m.rooms.len(),
        forall|i: int|
            0 <= i < m.rooms.len() ==> (#[trigger] t.rooms[i]).note == m.rooms[i].note
                && t.rooms[i].room == m.rooms[i].room && (m.rooms[i].note == key && m.rooms[i].room
                == room && t.rooms[i].stage is NotTicked ==> m.rooms[i].stage is NotTicked),
    ensures
        spec_open(t, key, person, room),
{
    assert forall|i: int|
        0 <= i < t.rooms.len() && (#[trigger] t.rooms[i]).note == key && t.rooms[i].room
            == room implies !(t.rooms[i].stage is NotTicked) by {
        assert(m.rooms[i].note == key);
    }
    if spec_noted(t.notes, key) {
        let i = choose|i: int|
            0 <= i < m.rooms.len() && (#[trigger] m.rooms[i]).note == key && m.rooms[i].room
                == room;
        assert(t.rooms[i].note == key);
    }
}

/// HA-13. Tidying leaves it open.
proof fn lemma_tidied_open(m: NotesModel, key: u64, person: u64, room: u64)
    requires
        spec_open(m, key, person, room),
    ensures
        spec_open(spec_tidied(m), key, person, room),
{
    let t = spec_tidied(m);
    lemma_tidied(m);
    assert forall|i: int|
        0 <= i < t.rooms.len() && (#[trigger] t.rooms[i]).note == key && t.rooms[i].room
            == room implies !(t.rooms[i].stage is NotTicked) by {
        assert(t.rooms.contains(t.rooms[i]));
        let j = choose|j: int| 0 <= j < m.rooms.len() && m.rooms[j] == t.rooms[i];
        assert(m.rooms[j].note == key);
    }
    if spec_noted(t.notes, key) {
        let k = choose|k: int| 0 <= k < t.notes.len() && (#[trigger] t.notes[k]).key == key;
        assert(t.notes.contains(t.notes[k]));
        lemma_has(m.notes, t.notes[k]);
        let i = choose|i: int|
            0 <= i < m.rooms.len() && (#[trigger] m.rooms[i]).note == key && m.rooms[i].room
                == room;
        assert(m.rooms.contains(m.rooms[i]));
        assert(t.rooms.contains(m.rooms[i]));
        let j = choose|j: int| 0 <= j < t.rooms.len() && t.rooms[j] == m.rooms[i];
        assert(t.rooms[j].note == key);
    }
}

/// HA-13. Fewer notes leave it open.
proof fn lemma_fewer_open(
    m: NotesModel,
    keep: spec_fn(Note) -> bool,
    key: u64,
    person: u64,
    room: u64,
)
    requires
        spec_open(m, key, person, room),
    ensures
        spec_open(NotesModel { notes: m.notes.filter(keep), ..m }, key, person, room),
{
    let t = NotesModel { notes: m.notes.filter(keep), ..m };
    lemma_filter(m.notes, keep);
    if spec_noted(t.notes, key) {
        let k = choose|k: int| 0 <= k < t.notes.len() && (#[trigger] t.notes[k]).key == key;
        assert(t.notes.contains(t.notes[k]));
        lemma_has(m.notes, t.notes[k]);
    }
    lemma_mapped_open(m, t, key, person, room);
}

/// HA-13. Time leaves it open.
proof fn lemma_aged_open(m: NotesModel, now_ms: u64, key: u64, person: u64, room: u64)
    requires
        spec_open(m, key, person, room),
    ensures
        spec_open(spec_aged(m, now_ms), key, person, room),
{
    let late = NotesModel { rooms: spec_missed(m, now_ms), ..m };
    let young = |note: Note| now_ms < note.invited_ms + NOTE_LASTS_MS;
    lemma_mapped_open(m, late, key, person, room);
    lemma_fewer_open(late, young, key, person, room);
    lemma_tidied_open(NotesModel { notes: m.notes.filter(young), ..late }, key, person, room);
}

/// HA-13. What settles another pair leaves it open.
proof fn lemma_settle_open(
    m: NotesModel,
    who: u64,
    of: u64,
    back: bool,
    key: u64,
    person: u64,
    room: u64,
)
    requires
        spec_open(m, key, person, room),
        who != person || of != room,
    ensures
        spec_open(spec_settle(m, who, of, back), key, person, room),
{
    let t = spec_settle(m, who, of, back);
    lemma_settle(m, who, of, back);
    if spec_noted(t.notes, key) {
        let k = choose|k: int| 0 <= k < t.notes.len() && (#[trigger] t.notes[k]).key == key;
        assert(t.notes.contains(t.notes[k]));
        lemma_has(m.notes, t.notes[k]);
    }
    assert forall|i: int| 0 <= i < m.rooms.len() implies (#[trigger] t.rooms[i]).note
        == m.rooms[i].note && t.rooms[i].room == m.rooms[i].room && (m.rooms[i].note == key
        && m.rooms[i].room == room && t.rooms[i].stage is NotTicked
        ==> m.rooms[i].stage is NotTicked) by {
        if m.rooms[i].note == key && spec_note_of(m.notes, key, who) {
            let k = choose|k: int|
                0 <= k < m.notes.len() && (#[trigger] m.notes[k]).key == key && m.notes[k].person
                    == who;
            assert(m.notes.contains(m.notes[k]));
        }
    }
    lemma_mapped_open(m, t, key, person, room);
}

/// HA-13. An input that does not end it leaves it open.
proof fn lemma_step_open(
    m: NotesModel,
    now_ms: u64,
    input: NotesInput,
    key: u64,
    person: u64,
    room: u64,
)
    requires
        spec_open(m, key, person, room),
        spec_leaves_open(m, NotesCall::Step(now_ms, input), key, person, room),
    ensures
        spec_open(spec_step(m, now_ms, input), key, person, room),
{
    let aged = spec_aged(m, now_ms);
    lemma_aged_open(m, now_ms, key, person, room);
    let t = match input {
        NotesInput::Passed => aged,
        NotesInput::SpaceChanged { person: who, space, membership, ours } => {
            let t = spec_space_changed(aged, who, space, membership, ours);
            lemma_space_changed(aged, who, space, membership, ours);
            assert forall|n: Note| #[trigger] t.notes.contains(n) implies exists|was: Note|
             #[trigger]
                aged.notes.contains(was) && was.key == n.key && was.person == n.person by {
                if membership is Joined && ours {
                    let i = choose|i: int| 0 <= i < t.notes.len() && t.notes[i] == n;
                    assert(aged.notes.contains(aged.notes[i]));
                } else {
                    assert(aged.notes.contains(n));
                }
            }
            t
        },
        NotesInput::NotNow { person: who, room: of }
        | NotesInput::Shared { person: who, room: of } => {
            lemma_settle_open(aged, who, of, true, key, person, room);
            spec_settle(aged, who, of, true)
        },
        NotesInput::Stopped { note } => {
            let t = spec_stopped(aged, note);
            assert forall|n: Note| #[trigger] t.notes.contains(n) implies exists|was: Note|
             #[trigger]
                aged.notes.contains(was) && was.key == n.key && was.person == n.person by {
                let i = choose|i: int| 0 <= i < t.notes.len() && t.notes[i] == n;
                assert(aged.notes.contains(aged.notes[i]));
            }
            t
        },
        NotesInput::CannotGo { note, room } => spec_given_up(aged, note, room),
    };
    if input is SpaceChanged || input is Stopped {
        if spec_noted(t.notes, key) {
            let k = choose|k: int| 0 <= k < t.notes.len() && (#[trigger] t.notes[k]).key == key;
            assert(t.notes.contains(t.notes[k]));
            let was = choose|was: Note| #[trigger]
                aged.notes.contains(was) && was.key == key && was.person == t.notes[k].person;
            lemma_has(aged.notes, was);
        }
        lemma_mapped_open(aged, t, key, person, room);
    }
    if input is CannotGo {
        lemma_mapped_open(aged, t, key, person, room);
    }
    lemma_tidied_open(t, key, person, room);
}

/// HA-13. A later invitation that does not end it leaves it open.
proof fn lemma_invited_later_open(
    m: NotesModel,
    now_ms: u64,
    new: Invitation,
    rooms: Seq<ListedRoom>,
    already_in: Seq<u64>,
    key: u64,
    person: u64,
    room: u64,
)
    requires
        spec_open(m, key, person, room),
        spec_leaves_open(m, NotesCall::Invited(now_ms, new, rooms, already_in), key, person, room),
    ensures
        spec_open(spec_invited(m, now_ms, new, rooms, already_in).0, key, person, room),
{
    let aged = spec_aged(m, now_ms);
    let other = |note: Note| !(note.person == new.person && note.space == new.space);
    let less = NotesModel { notes: aged.notes.filter(other), ..aged };
    let before = spec_tidied(less);
    lemma_aged_open(m, now_ms, key, person, room);
    lemma_fewer_open(aged, other, key, person, room);
    lemma_tidied_open(less, key, person, room);
    let (after, noted) = spec_invited(m, now_ms, new, rooms, already_in);
    if noted is Ok {
        let place = spec_with_place(before)->0;
        lemma_with_place(before);
        if before.notes.len() >= MOST_NOTES {
            let i = spec_gives_way(before, before.notes.len() as int)->0;
            let cut = NotesModel { notes: before.notes.remove(i), ..before };
            lemma_gives_way(before, before.notes.len() as int);
            assert forall|n: Note| #[trigger] cut.notes.contains(n) implies before.notes.contains(
                n,
            ) by {
                let j = choose|j: int| 0 <= j < cut.notes.len() && cut.notes[j] == n;
                assert(before.notes[if j < i {
                    j
                } else {
                    j + 1
                }] == n);
            }
            if spec_noted(cut.notes, key) {
                let k = choose|k: int|
                    0 <= k < cut.notes.len() && (#[trigger] cut.notes[k]).key == key;
                assert(cut.notes.contains(cut.notes[k]));
                lemma_has(before.notes, cut.notes[k]);
            }
            lemma_mapped_open(before, cut, key, person, room);
            lemma_tidied_open(cut, key, person, room);
        }
        assert(spec_open(place, key, person, room));
        lemma_with_settled(place.settled, new.person, spec_settled_at_once(rooms, already_in));
        lemma_filter(already_in, |room: u64| !rooms.contains(ListedRoom { room, ticked: true }));
        broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

        if spec_noted(after.notes, key) {
            let k = choose|k: int|
                0 <= k < after.notes.len() && (#[trigger] after.notes[k]).key == key;
            assert(k < place.notes.len());
            assert(place.notes[k].key == key);
            let i = choose|i: int|
                0 <= i < place.rooms.len() && (#[trigger] place.rooms[i]).note == key
                    && place.rooms[i].room == room;
            assert(after.rooms[i] == place.rooms[i]);
        }
        assert forall|i: int|
            0 <= i < after.rooms.len() && (#[trigger] after.rooms[i]).note == key
                && after.rooms[i].room == room implies !(after.rooms[i].stage is NotTicked) by {
            assert(i < place.rooms.len());
            assert(after.rooms[i] == place.rooms[i]);
        }
    }
}

/// HA-6, HA-13. A ticked room of an invitation is open once it is noted, also where the
/// person is in it already, if nothing from before is settled for the pair.
proof fn lemma_invited_open(
    m: NotesModel,
    now_ms: u64,
    new: Invitation,
    rooms: Seq<ListedRoom>,
    already_in: Seq<u64>,
    room: u64,
)
    requires
        spec_sound(m),
        spec_invited(m, now_ms, new, rooms, already_in).1 is Ok,
        rooms.contains(ListedRoom { room, ticked: true }),
        !m.settled.contains(Settled { person: new.person, room }),
    ensures
        spec_open(
            spec_invited(m, now_ms, new, rooms, already_in).0,
            spec_invited(m, now_ms, new, rooms, already_in).1->Ok_0,
            new.person,
            room,
        ),
{
    let aged = spec_aged(m, now_ms);
    let other = |note: Note| !(note.person == new.person && note.space == new.space);
    let less = NotesModel { notes: aged.notes.filter(other), ..aged };
    let before = spec_tidied(less);
    let (after, noted) = spec_invited(m, now_ms, new, rooms, already_in);
    let key = m.next;
    let place = spec_with_place(before)->0;
    lemma_aged(m, now_ms);
    lemma_filter(aged.notes, other);
    lemma_tidied(less);
    lemma_with_place(before);
    if before.notes.len() >= MOST_NOTES {
        let i = spec_gives_way(before, before.notes.len() as int)->0;
        lemma_tidied(NotesModel { notes: before.notes.remove(i), ..before });
    }
    // Nothing from before has the new key.

    assert forall|i: int| 0 <= i < place.rooms.len() implies (#[trigger] place.rooms[i]).note
        < key by {
        let r = place.rooms[i];
        assert(place.rooms.contains(r));
        assert(before.rooms.contains(r));
        assert(aged.rooms.contains(r));
        let was = if m.rooms.contains(r) {
            r
        } else {
            RoomNote { stage: RoomStage::ToSend, ..r }
        };
        let k = choose|k: int| 0 <= k < m.rooms.len() && m.rooms[k] == was;
        assert(spec_noted(m.notes, m.rooms[k].note));
    }
    assert forall|n: Note| #[trigger] place.notes.contains(n) implies n.key < key by {
        assert(before.notes.contains(n));
        assert(m.notes.contains(n));
    }
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    lemma_with_settled(place.settled, new.person, spec_settled_at_once(rooms, already_in));
    lemma_filter(already_in, |room: u64| !rooms.contains(ListedRoom { room, ticked: true }));
    // Its only entry for the room is the ticked one.
    let j = choose|j: int| 0 <= j < rooms.len() && rooms[j] == (ListedRoom { room, ticked: true });
    assert(after.rooms[place.rooms.len() + j] == RoomNote {
        note: key,
        room,
        stage: RoomStage::ToSend,
    });
    assert forall|i: int|
        0 <= i < after.rooms.len() && (#[trigger] after.rooms[i]).note == key && after.rooms[i].room
            == room implies !(after.rooms[i].stage is NotTicked) by {
        if i < place.rooms.len() {
            assert(after.rooms[i] == place.rooms[i]);
        } else {
            let k = i - place.rooms.len();
            assert(rooms[k].room == rooms[j].room);
        }
    }
}

/// HA-13. Over a run.
proof fn lemma_run_open(m: NotesModel, calls: Seq<NotesCall>, key: u64, person: u64, room: u64)
    requires
        spec_open(m, key, person, room),
        spec_stays_open(m, calls, key, person, room),
    ensures
        spec_open(spec_run(m, calls), key, person, room),
    decreases calls.len(),
{
    if calls.len() > 0 {
        let before = spec_run(m, calls.drop_last());
        lemma_run_open(m, calls.drop_last(), key, person, room);
        match calls.last() {
            NotesCall::Step(now_ms, input) => {
                lemma_step_open(before, now_ms, input, key, person, room);
            },
            NotesCall::Invited(now_ms, new, rooms, already_in) => {
                lemma_invited_later_open(before, now_ms, new, rooms, already_in, key, person, room);
            },
            NotesCall::SentAhead(now_ms, of, to, sessions) => {
                let aged = spec_aged(before, now_ms);
                let t = spec_sent_ahead(before, now_ms, of, to, sessions);
                lemma_aged_open(before, now_ms, key, person, room);
                lemma_aged(before, now_ms);
                lemma_mapped_open(aged, t, key, person, room);
            },
            NotesCall::JoinedRoom(now_ms, who, of, held) => {
                let aged = spec_aged(before, now_ms);
                lemma_aged_open(before, now_ms, key, person, room);
                if held matches Some(held) && spec_missing(aged, who, of, held).len() == 0 {
                    lemma_settle_open(aged, who, of, false, key, person, room);
                    lemma_tidied_open(spec_settle(aged, who, of, false), key, person, room);
                } else {
                    lemma_tidied_open(aged, key, person, room);
                }
            },
        }
    }
}

/// HA-11. What is missing by the notes is so by what time leaves of them.
proof fn lemma_aged_missing(m: NotesModel, now_ms: u64, person: u64, room: u64, held: Held)
    requires
        spec_is_missing(m, person, room, held),
    ensures
        spec_is_missing(spec_aged(m, now_ms), person, room, held),
{
    let aged = spec_aged(m, now_ms);
    lemma_aged(m, now_ms);
    assert forall|u: Option<u64>| #[trigger] spec_had(aged, person, room, u) implies spec_had(
        m,
        person,
        room,
        u,
    ) by {
        let i = choose|i: int|
            {
                &&& 0 <= i < aged.rooms.len()
                &&& (#[trigger] aged.rooms[i]).room == room
                &&& aged.rooms[i].stage matches RoomStage::Sent { upload: is, .. } && is == u
                &&& spec_note_of(aged.notes, aged.rooms[i].note, person)
            };
        assert(aged.rooms.contains(aged.rooms[i]));
        let j = choose|j: int| 0 <= j < m.rooms.len() && m.rooms[j] == aged.rooms[i];
        let k = choose|k: int|
            0 <= k < aged.notes.len() && (#[trigger] aged.notes[k]).key == aged.rooms[i].note
                && aged.notes[k].person == person;
        assert(aged.notes.contains(aged.notes[k]));
        lemma_has(m.notes, aged.notes[k]);
        assert(m.rooms[j].room == room);
    }
    assert forall|k: int|
        0 <= k < aged.went.len() && (#[trigger] aged.went[k]).session
            == held.session implies !spec_had(aged, person, room, Some(aged.went[k].upload)) by {
        assert(aged.went.contains(aged.went[k]));
        let j = choose|j: int| 0 <= j < m.went.len() && m.went[j] == aged.went[k];
        assert(m.went[j].session == held.session);
    }
}

/// HA-11 in values, with the witnesses it needs.
proof fn lemma_what_settles(joined: bool)
    ensures
        ({
            let m = spec_a_note(AfterJoin::Ask, joined);
            let pair = Settled { person: 3, room: 6 };
            let after = |held: Option<Seq<Held>>| spec_joined_room(m, 5000, 3, 6, held);
            &&& !after(None).settled.contains(pair)
            &&& !after(Some(spec_held(62, true))).settled.contains(pair)
            &&& after(Some(spec_held(60, true))).settled.contains(pair)
            &&& after(Some(spec_held(62, false))).settled.contains(pair)
        }),
{
    let m = spec_a_note(AfterJoin::Ask, joined);
    let aged = spec_aged(m, 5000);
    let late = NotesModel { rooms: spec_missed(m, 5000), ..m };
    let settled = spec_settle(aged, 3, 6, false);
    let pair = Settled { person: 3, room: 6 };
    let one = m.notes[0];
    let went = Went { upload: 40, session: 60 };
    let sent = m.rooms[0];
    let to_go = m.rooms[1];
    reveal_with_fuel(spec_missing, 2);
    lemma_aged(m, 5000);
    lemma_missed(m, 5000);
    lemma_tidied(aged);
    lemma_tidied(settled);
    lemma_settle(aged, 3, 6, false);
    assert(!m.settled.contains(pair));
    assert(m.notes[0].person == 3 && m.notes[1].person == 4);
    // The note stays, since room 7 is still to go.
    assert(!spec_week_over(m.notes, 1, 5000));
    assert(m.rooms.contains(to_go) && m.rooms.contains(sent));
    assert(late.rooms[1] == to_go);
    assert(!spec_finished(late, one));
    assert(m.notes.contains(one));
    assert(aged.notes.contains(one));
    lemma_has(aged.notes, one);
    assert(aged.rooms.contains(sent) && aged.rooms.contains(to_go));
    // What went is still known.
    let i = choose|i: int| 0 <= i < aged.rooms.len() && aged.rooms[i] == sent;
    assert(aged.rooms[i].room == 6);
    assert(spec_had(aged, 3, 6, Some(40)));
    assert(spec_used(aged.rooms, 40));
    assert(m.went[0] == went);
    assert(aged.went.contains(went));
    let k = choose|k: int| 0 <= k < aged.went.len() && aged.went[k] == went;
    assert(aged.went[k].session == 60);
    assert(!spec_is_missing(aged, 3, 6, spec_one_held(60, true)));
    // And 62 did not go.
    lemma_shown_facts_of_three(joined);
    lemma_aged_missing(m, 5000, 3, 6, spec_one_held(62, true));
    assert(spec_held(62, true).last() == spec_one_held(62, true));
    assert(spec_held(60, true).last() == spec_one_held(60, true));
    assert(spec_held(60, true).drop_last() =~= Seq::<Held>::empty());
    assert(spec_held(62, false).drop_last() =~= Seq::<Held>::empty());
    assert(spec_missing(aged, 3, 6, spec_held(62, true)).len() > 0);
    // The pair is settled, and the note that room 7 holds keeps it.
    assert(settled.settled.contains(pair));
    assert(settled.notes.contains(one)) by {
        assert(settled.notes =~= aged.notes) by {
            assert(aged.settled.len() <= m.settled.len()) by {
                lemma_aged_len(m, 5000);
            }
        }
    }
    let j = choose|j: int| 0 <= j < aged.rooms.len() && aged.rooms[j] == to_go;
    assert(settled.rooms[j] == to_go);
    assert(!spec_finished(settled, one));
    lemma_has(spec_tidied(settled).notes, one);
}

/// HA-11. Session 62 of room 6 did not go to person 3, whether they joined or not.
proof fn lemma_shown_facts_of_three(joined: bool)
    ensures
        spec_is_missing(spec_a_note(AfterJoin::Ask, joined), 3, 6, spec_one_held(62, true)),
{
    let m = spec_a_note(AfterJoin::Ask, joined);
    assert(m.went[0].session == 60 && m.went[1].session == 61);
    assert forall|i: int| 0 <= i < m.rooms.len() && (#[trigger] m.rooms[i]).room == 6 implies !(
    m.rooms[i].stage matches RoomStage::Sent { upload: None, .. }) by {}
}

/// HA-8. Ageing makes no list longer.
proof fn lemma_aged_len(m: NotesModel, now_ms: u64)
    ensures
        spec_aged(m, now_ms).notes.len() <= m.notes.len(),
        spec_aged(m, now_ms).settled.len() <= m.settled.len(),
        spec_aged(m, now_ms).went.len() <= m.went.len(),
{
    let young = |note: Note| now_ms < note.invited_ms + NOTE_LASTS_MS;
    lemma_filter(m.notes, young);
    lemma_tidied_len(
        NotesModel { notes: m.notes.filter(young), rooms: spec_missed(m, now_ms), ..m },
    );
}

/// HA-8. Tidying makes no list longer.
proof fn lemma_tidied_len(m: NotesModel)
    ensures
        spec_tidied(m).notes.len() <= m.notes.len(),
        spec_tidied(m).settled.len() <= m.settled.len(),
        spec_tidied(m).went.len() <= m.went.len(),
{
    let t = spec_tidied(m);
    lemma_filter(m.notes, |note: Note| !spec_finished(m, note));
    lemma_filter(m.settled, |pair: Settled| spec_known(t.notes, pair.person));
    lemma_filter(m.went, |went: Went| spec_used(t.rooms, went.upload));
}

/// HA-15 in values, with the witnesses it needs.
proof fn lemma_lists_values()
    ensures
        ({
            let m = spec_a_note(AfterJoin::Ask, true);
            &&& spec_sound(m)
            &&& !spec_sound(NotesModel { next: 2, ..m })
            &&& !spec_sound(NotesModel { notes: seq![m.notes[1], m.notes[0]], ..m })
            &&& !spec_sound(
                NotesModel { notes: seq![m.notes[0], Note { person: 3, ..m.notes[1] }], ..m },
            )
            &&& !spec_sound(NotesModel { notes: seq![m.notes[0]], ..m })
            &&& !spec_sound(NotesModel { settled: seq![Settled { person: 8, room: 10 }], ..m })
            &&& !spec_sound(NotesModel { went: seq![Went { upload: 42, session: 61 }], ..m })
            &&& !spec_sound(
                NotesModel { rooms: seq![m.rooms[0], m.rooms[0]].add(m.rooms.skip(1)), ..m },
            )
        }),
{
    let m = spec_a_note(AfterJoin::Ask, true);
    assert(m.notes[0].key == 1 && m.notes[0].person == 3);
    assert(m.notes[1].key == 2 && m.notes[1].person == 4);
    assert(m.rooms[0].stage matches RoomStage::Sent { upload: Some(u), .. } && u == 40);
    assert(m.rooms[4].stage matches RoomStage::Sent { upload: Some(u), .. } && u == 41);
    assert forall|i: int| 0 <= i < m.rooms.len() implies spec_noted(
        m.notes,
        (#[trigger] m.rooms[i]).note,
    ) by {}
    assert forall|i: int| 0 <= i < m.went.len() implies spec_used(
        m.rooms,
        (#[trigger] m.went[i]).upload,
    ) by {}
    assert(spec_known(m.notes, m.settled[0].person));
    let late = NotesModel { next: 2, ..m };
    assert(late.notes[1].key == 2);
    let turned = NotesModel { notes: seq![m.notes[1], m.notes[0]], ..m };
    assert(turned.notes[0].key == 2 && turned.notes[1].key == 1);
    let twice = NotesModel { notes: seq![m.notes[0], Note { person: 3, ..m.notes[1] }], ..m };
    assert(twice.notes[0].person == twice.notes[1].person);
    let one = NotesModel { notes: seq![m.notes[0]], ..m };
    assert(one.rooms[5].note == 2);
    let stranger = NotesModel { settled: seq![Settled { person: 8, room: 10 }], ..m };
    assert(stranger.settled[0].person == 8);
    let loose = NotesModel { went: seq![Went { upload: 42, session: 61 }], ..m };
    assert(loose.went[0].upload == 42);
    let doubled = NotesModel { rooms: seq![m.rooms[0], m.rooms[0]].add(m.rooms.skip(1)), ..m };
    assert(doubled.rooms[0] == doubled.rooms[1]);
}

// ---------------------------------------------------------------------------
// What the bodies rest on.
// ---------------------------------------------------------------------------
/// HA-3, HA-4, HA-14. All that has to hold before a key goes, in one place: what
/// [`Notes::may_go`] promises of [`AheadAnswer::Go`].
proof fn lemma_goes(
    m: NotesModel,
    now_ms: u64,
    note: u64,
    occasion: Occasion,
    facts: AheadFacts,
    door: Door,
    devices: Seq<TheirDevice>,
)
    requires
        spec_sound(m),
    ensures
        spec_goes(AheadIssued { notes: m, now_ms, note, occasion, facts, door, devices }) <==> {
            &&& exists|i: int, j: int|
                {
                    let of = m.notes[i];
                    let room = m.rooms[j];
                    &&& 0 <= i < m.notes.len()
                    &&& 0 <= j < m.rooms.len()
                    &&& (#[trigger] m.notes[i]).key == note
                    &&& of.person == facts.share.person
                    &&& facts.identity == Some(of.identity)
                    &&& of.invited_ms <= now_ms
                    &&& door.spaces@.contains(of.space)
                    &&& (#[trigger] m.rooms[j]).note == note
                    &&& room.room == facts.share.room
                    &&& match occasion {
                        Occasion::Ahead => {
                            &&& room.stage == RoomStage::ToSend
                            &&& now_ms < of.invited_ms + 604_800_000
                            &&& facts.in_space == Some(Membership::Invited) || facts.in_space
                                == Some(Membership::Joined)
                            &&& facts.listed
                            &&& facts.share.their_membership != Some(Membership::Banned)
                        },
                        Occasion::TheyJoined | Occasion::UserWrites => {
                            &&& room.stage != RoomStage::NotTicked
                            &&& now_ms < of.invited_ms + 31_536_000_000
                            &&& of.after_join == if occasion == Occasion::TheyJoined {
                                AfterJoin::WhenTheyJoin
                            } else {
                                AfterJoin::WithMyNextMessage
                            }
                            &&& of.joined
                            &&& facts.in_space == Some(Membership::Joined)
                            &&& facts.share.their_membership == Some(Membership::Joined)
                            &&& !m.settled.contains(
                                Settled { person: of.person, room: facts.share.room },
                            )
                        },
                    }
                }
            &&& door.rule == Some(JoinRule::Restricted) || door.rule == Some(
                JoinRule::KnockRestricted,
            )
            &&& facts.own_in_space == Some(Membership::Joined)
            &&& !facts.ignored
            &&& facts.share.whose == PartyKind::Other
            &&& facts.share.membership == Some(Membership::Joined)
            &&& facts.share.encrypted == Some(true)
            &&& facts.share.visibility == HistoryVisibility::Shared || facts.share.visibility
                == HistoryVisibility::WorldReadable
            &&& facts.share.signing == OwnSigning::DeviceSigned
            &&& facts.share.identity == PersonIdentity::Verified || (facts.share.identity
                == PersonIdentity::NotVerified && facts.share.send_to != SendTo::Verified)
            &&& exists|d: int|
                0 <= d < devices.len() && (#[trigger] devices[d]).signed && !devices[d].blocked
            &&& facts.share.sessions > 0
        },
{
    lemma_places(m, note, facts.share.room);
}

/// HA-6. The keys of the notes ascend.
spec fn spec_ascend(notes: Seq<Note>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < notes.len() ==> (#[trigger] notes[i]).key < (#[trigger] notes[j]).key
}

/// HA-6. The rooms stand in the notes' order, and each once for a note.
spec fn spec_in_order(rooms: Seq<RoomNote>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < rooms.len() ==> (#[trigger] rooms[i]).note <= (#[trigger] rooms[j]).note && !(
        rooms[i].note == rooms[j].note && rooms[i].room == rooms[j].room)
}

/// The note that stands at a place is the one with its key.
proof fn lemma_note_at(notes: Seq<Note>, i: int)
    requires
        spec_ascend(notes),
        0 <= i < notes.len(),
    ensures
        spec_note(notes, notes[i].key) == Some(notes[i]),
{
    lemma_note(notes, notes[i].key);
    let n = spec_note(notes, notes[i].key)->0;
    let j = choose|j: int| 0 <= j < notes.len() && notes[j] == n;
    if i < j {
    } else if j < i {
    }
}

/// The room that stands at a place is the one its note and its key lead to.
proof fn lemma_stage_at(rooms: Seq<RoomNote>, i: int)
    requires
        spec_in_order(rooms),
        0 <= i < rooms.len(),
    ensures
        spec_stage(rooms, rooms[i].note, rooms[i].room) == Some(rooms[i].stage),
{
    let r = rooms[i];
    lemma_stage(rooms, r.note, r.room);
    let is = RoomNote { stage: spec_stage(rooms, r.note, r.room)->0, ..r };
    let j = choose|j: int| 0 <= j < rooms.len() && rooms[j] == is;
    if i < j {
    } else if j < i {
    }
}

/// HA-3. What the notes say of a note and of a room of it, by the places where the two
/// stand.
proof fn lemma_places(m: NotesModel, note: u64, room: u64)
    requires
        spec_sound(m),
    ensures
        forall|i: int|
            0 <= i < m.notes.len() && (#[trigger] m.notes[i]).key == note ==> spec_note(
                m.notes,
                note,
            ) == Some(m.notes[i]),
        spec_note(m.notes, note) matches Some(of) ==> exists|i: int|
            0 <= i < m.notes.len() && #[trigger] m.notes[i] == of && of.key == note,
        forall|j: int|
            0 <= j < m.rooms.len() && (#[trigger] m.rooms[j]).note == note && m.rooms[j].room
                == room ==> spec_stage(m.rooms, note, room) == Some(m.rooms[j].stage),
        spec_stage(m.rooms, note, room) matches Some(stage) ==> exists|j: int|
            0 <= j < m.rooms.len() && #[trigger] m.rooms[j] == (RoomNote { note, room, stage }),
{
    lemma_note(m.notes, note);
    lemma_stage(m.rooms, note, room);
}

/// HA-1, HA-2. The rooms that fit are those of the list that do, and each is there once.
proof fn lemma_fitting(space: u64, rooms: Seq<RoomFacts>)
    ensures
        ({
            let fitting = spec_fitting(space, rooms);
            &&& forall|room: u64| #[trigger]
                fitting.contains(room) ==> exists|i: int|
                    0 <= i < rooms.len() && (#[trigger] rooms[i]).room == room && spec_fits(
                        space,
                        rooms[i],
                    )
            &&& forall|i: int|
                0 <= i < rooms.len() && spec_fits(space, #[trigger] rooms[i]) ==> fitting.contains(
                    rooms[i].room,
                )
            &&& forall|a: int, b: int|
                0 <= a < b < fitting.len() ==> #[trigger] fitting[a] != #[trigger] fitting[b]
        }),
    decreases rooms.len(),
{
    if rooms.len() > 0 {
        let before = rooms.drop_last();
        let fitting = spec_fitting(space, rooms);
        let fewer = spec_fitting(space, before);
        lemma_fitting(space, before);
        broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

        assert forall|i: int|
            0 <= i < rooms.len() && spec_fits(space, #[trigger] rooms[i]) implies fitting.contains(
            rooms[i].room,
        ) by {
            if i < before.len() {
                assert(before[i] == rooms[i]);
            }
        }
    }
}

/// What is left of nothing is nothing.
proof fn lemma_filter_none<A>(items: Seq<A>, keep: spec_fn(A) -> bool)
    ensures
        items.take(0).filter(keep) == Seq::<A>::empty(),
{
}

/// What one more item adds to what a condition leaves of a list.
proof fn lemma_filter_step<A>(items: Seq<A>, i: int, keep: spec_fn(A) -> bool)
    requires
        0 <= i < items.len(),
    ensures
        items.take(i + 1).filter(keep) == if keep(items[i]) {
            items.take(i).filter(keep).push(items[i])
        } else {
            items.take(i).filter(keep)
        },
{
    reveal(Seq::filter);
    assert(items.take(i + 1).drop_last() =~= items.take(i));
}

/// Where a condition leaves as many as there are, it leaves the list.
proof fn lemma_filter_whole<A>(items: Seq<A>, keep: spec_fn(A) -> bool)
    ensures
        items.filter(keep).len() == items.len() <==> forall|i: int|
            0 <= i < items.len() ==> keep(#[trigger] items[i]),
        items.filter(keep).len() == items.len() ==> items.filter(keep) == items,
    decreases items.len(),
{
    reveal(Seq::filter);
    if items.len() > 0 {
        let fewer = items.drop_last();
        lemma_filter_whole(fewer, keep);
        if forall|i: int| 0 <= i < items.len() ==> keep(#[trigger] items[i]) {
        }
        if items.filter(keep).len() == items.len() {
            assert forall|i: int| 0 <= i < items.len() implies keep(#[trigger] items[i]) by {
                if i < fewer.len() {
                    assert(fewer[i] == items[i]);
                }
            }
        }
    }
}

/// Where the items stood that a condition leaves: they keep their order.
proof fn lemma_filter_places<A>(items: Seq<A>, keep: spec_fn(A) -> bool) -> (places: Seq<int>)
    ensures
        places.len() == items.filter(keep).len(),
        forall|i: int|
            0 <= i < places.len() ==> 0 <= #[trigger] places[i] < items.len() && items[places[i]]
                == items.filter(keep)[i],
        forall|i: int, j: int|
            0 <= i < j < places.len() ==> #[trigger] places[i] < #[trigger] places[j],
        forall|i: int, j: int|
            0 <= i < j < places.len() ==> #[trigger] places[j] - #[trigger] places[i] >= j - i,
    decreases items.len(),
{
    reveal(Seq::filter);
    if items.len() == 0 {
        Seq::empty()
    } else {
        let fewer = items.drop_last();
        let before = lemma_filter_places(fewer, keep);
        if keep(items.last()) {
            let last = before.len() - 1;
            assert forall|i: int| 0 <= i < before.len() implies items.len() - 1
                - #[trigger] before[i] >= before.len() - i by {
                if i < last {
                    assert(before[last] - before[i] >= last - i);
                }
            }
            before.push(items.len() - 1)
        } else {
            before
        }
    }
}

/// Two conditions that say the same of each item leave the same.
proof fn lemma_filter_same<A>(items: Seq<A>, one: spec_fn(A) -> bool, other: spec_fn(A) -> bool)
    requires
        forall|i: int| 0 <= i < items.len() ==> one(#[trigger] items[i]) == other(items[i]),
    ensures
        items.filter(one) == items.filter(other),
    decreases items.len(),
{
    reveal(Seq::filter);
    if items.len() > 0 {
        let fewer = items.drop_last();
        lemma_filter_same(fewer, one, other);
    }
}

/// HA-8. Whether a note holds on: its person has not joined the space, one of the first
/// `sent` rooms is still to go, or one of the first `looked` is not settled.
spec fn spec_holds(m: NotesModel, i: int, sent: int, looked: int) -> bool {
    let note = m.notes[i];
    ||| !note.joined
    ||| exists|k: int|
        0 <= k < sent && (#[trigger] m.rooms[k]).note == note.key && m.rooms[k].stage is ToSend
    ||| exists|k: int|
        0 <= k < looked && (#[trigger] m.rooms[k]).note == note.key && !m.settled.contains(
            Settled { person: note.person, room: m.rooms[k].room },
        )
}

/// What one more room does to whether a note holds on.
proof fn lemma_holds_more(m: NotesModel, i: int, sent: int, looked: int)
    requires
        0 <= i < m.notes.len(),
        0 <= sent <= m.rooms.len(),
        0 <= looked <= m.rooms.len(),
    ensures
        ({
            let note = m.notes[i];
            let room = m.rooms[sent];
            sent < m.rooms.len() ==> spec_holds(m, i, sent + 1, looked) == (spec_holds(
                m,
                i,
                sent,
                looked,
            ) || room.note == note.key && room.stage is ToSend)
        }),
        ({
            let note = m.notes[i];
            let room = m.rooms[looked];
            looked < m.rooms.len() ==> spec_holds(m, i, sent, looked + 1) == (spec_holds(
                m,
                i,
                sent,
                looked,
            ) || room.note == note.key && !m.settled.contains(
                Settled { person: note.person, room: room.room },
            ))
        }),
{
}

/// A note is finished where nothing holds it.
proof fn lemma_finished(m: NotesModel, i: int, looked: int)
    requires
        0 <= i < m.notes.len(),
        0 <= looked <= m.rooms.len(),
        looked < m.rooms.len() ==> spec_holds(m, i, m.rooms.len() as int, looked),
    ensures
        spec_finished(m, m.notes[i]) == !spec_holds(m, i, m.rooms.len() as int, looked),
{
    let note = m.notes[i];
    if spec_finished(m, note) {
    }
}

/// Two notes with one key stand at one place.
proof fn lemma_one_place(notes: Seq<Note>, i: int, j: int)
    requires
        spec_ascend(notes),
        0 <= i < notes.len(),
        0 <= j < notes.len(),
    ensures
        notes[i].key == notes[j].key <==> i == j,
{
    if i < j {
    } else if j < i {
    }
}

/// HA-6, HA-7. What stands in the lists stands in order, whatever a note may miss:
/// [`spec_sound`] but for that everything belongs to a note.
spec fn spec_ordered(m: NotesModel) -> bool {
    &&& m.notes.len() <= 1024
    &&& m.settled.len() <= 65_536
    &&& m.went.len() <= 1_000_000
    &&& spec_ascend(m.notes)
    &&& forall|i: int| 0 <= i < m.notes.len() ==> (#[trigger] m.notes[i]).key < m.next
    &&& forall|i: int, j: int|
        0 <= i < j < m.notes.len() ==> !((#[trigger] m.notes[i]).person == (
        #[trigger] m.notes[j]).person && m.notes[i].space == m.notes[j].space)
    &&& spec_in_order(m.rooms)
    &&& forall|i: int, j: int|
        0 <= i && j == i + 200 && j < m.rooms.len() ==> (#[trigger] m.rooms[i]).note != (
        #[trigger] m.rooms[j]).note
    &&& forall|i: int|
        0 <= i < m.rooms.len() ==> ((#[trigger] m.rooms[i]).stage matches RoomStage::Sent {
            upload: Some(upload),
            ..
        } ==> upload < m.next)
}

/// HA-6. Everything in the lists belongs to a note.
spec fn spec_whole(m: NotesModel) -> bool {
    &&& forall|i: int| 0 <= i < m.rooms.len() ==> spec_noted(m.notes, (#[trigger] m.rooms[i]).note)
    &&& forall|i: int|
        0 <= i < m.settled.len() ==> spec_known(m.notes, (#[trigger] m.settled[i]).person)
    &&& forall|i: int| 0 <= i < m.went.len() ==> spec_used(m.rooms, (#[trigger] m.went[i]).upload)
}

/// The two halves of a sound list.
proof fn lemma_sound(m: NotesModel)
    ensures
        spec_sound(m) <==> spec_ordered(m) && spec_whole(m),
{
}

/// HA-8. Tidying changes nothing where everything belongs to a note and none is finished.
proof fn lemma_nothing_to_tidy(m: NotesModel)
    requires
        spec_whole(m),
        forall|i: int| 0 <= i < m.notes.len() ==> !spec_finished(m, #[trigger] m.notes[i]),
    ensures
        spec_tidied(m) == m,
{
    lemma_filter_whole(m.notes, |note: Note| !spec_finished(m, note));
    lemma_filter_whole(m.rooms, |room: RoomNote| spec_noted(m.notes, room.note));
    lemma_filter_whole(m.settled, |pair: Settled| spec_known(m.notes, pair.person));
    lemma_filter_whole(m.went, |went: Went| spec_used(m.rooms, went.upload));
}

/// HA-6 to HA-8. What tidying leaves of lists that stand in order is sound.
proof fn lemma_tidied_sound(m: NotesModel)
    requires
        spec_ordered(m),
    ensures
        spec_sound(spec_tidied(m)),
{
    let t = spec_tidied(m);
    let notes = lemma_filter_places(m.notes, |note: Note| !spec_finished(m, note));
    let rooms = lemma_filter_places(m.rooms, |room: RoomNote| spec_noted(t.notes, room.note));
    assert(spec_ordered(t)) by {
        assert forall|i: int, j: int| 0 <= i < j < t.notes.len() implies {
            &&& (#[trigger] t.notes[i]).key < (#[trigger] t.notes[j]).key
            &&& !(t.notes[i].person == t.notes[j].person && t.notes[i].space == t.notes[j].space)
        } by {
            assert(m.notes[notes[i]].key < m.notes[notes[j]].key);
        }
        assert forall|i: int| 0 <= i < t.notes.len() implies (#[trigger] t.notes[i]).key
            < t.next by {
            assert(m.notes[notes[i]].key < m.next);
        }
        assert forall|i: int, j: int| 0 <= i < j < t.rooms.len() implies (
        #[trigger] t.rooms[i]).note <= (#[trigger] t.rooms[j]).note && !(t.rooms[i].note
            == t.rooms[j].note && t.rooms[i].room == t.rooms[j].room) by {
            assert(m.rooms[rooms[i]].note <= m.rooms[rooms[j]].note);
        }
        assert forall|i: int, j: int| 0 <= i && j == i + 200 && j < t.rooms.len() implies (
        #[trigger] t.rooms[i]).note != (#[trigger] t.rooms[j]).note by {
            let (a, b) = (rooms[i], rooms[j]);
            assert(a + 200 < b ==> m.rooms[a + 200].note <= m.rooms[b].note);
        }
        assert forall|i: int| 0 <= i < t.rooms.len() implies ((
        #[trigger] t.rooms[i]).stage matches RoomStage::Sent { upload: Some(upload), .. } ==> upload
            < t.next) by {
            assert(m.rooms[rooms[i]] == t.rooms[i]);
        }
    }
}

/// HA-6, HA-8. Fewer notes stand in order too.
proof fn lemma_fewer_ordered(m: NotesModel, keep: spec_fn(Note) -> bool)
    requires
        spec_ordered(m),
    ensures
        spec_ordered(NotesModel { notes: m.notes.filter(keep), ..m }),
{
    let t = NotesModel { notes: m.notes.filter(keep), ..m };
    let notes = lemma_filter_places(m.notes, keep);
    assert forall|i: int, j: int| 0 <= i < j < t.notes.len() implies {
        &&& (#[trigger] t.notes[i]).key < (#[trigger] t.notes[j]).key
        &&& !(t.notes[i].person == t.notes[j].person && t.notes[i].space == t.notes[j].space)
    } by {
        assert(m.notes[notes[i]].key < m.notes[notes[j]].key);
    }
    assert forall|i: int| 0 <= i < t.notes.len() implies (#[trigger] t.notes[i]).key < t.next by {
        assert(m.notes[notes[i]].key < m.next);
    }
}

/// HA-6. Rooms that change how far they are, but to nothing that went, leave sound lists
/// sound.
proof fn lemma_restaged(m: NotesModel, rooms: Seq<RoomNote>)
    requires
        spec_sound(m),
        rooms.len() == m.rooms.len(),
        forall|i: int|
            0 <= i < rooms.len() ==> (#[trigger] rooms[i]).note == m.rooms[i].note && rooms[i].room
                == m.rooms[i].room && (rooms[i] == m.rooms[i] || !(rooms[i].stage is Sent) && !(
            m.rooms[i].stage is Sent)),
    ensures
        spec_sound(NotesModel { rooms, ..m }),
{
    let t = NotesModel { rooms, ..m };
    assert forall|i: int| 0 <= i < t.went.len() implies spec_used(
        rooms,
        (#[trigger] t.went[i]).upload,
    ) by {
        let k = choose|k: int|
            0 <= k < m.rooms.len() && ((#[trigger] m.rooms[k]).stage matches RoomStage::Sent {
                upload: Some(is),
                ..
            } && is == m.went[i].upload);
        assert(rooms[k] == m.rooms[k]);
    }
}

/// HA-6. Everything still belongs to a note where the notes keep their keys and people.
proof fn lemma_still_whole(m: NotesModel, t: NotesModel)
    requires
        spec_whole(m),
        t.notes.len() == m.notes.len(),
        forall|i: int|
            0 <= i < t.notes.len() ==> (#[trigger] t.notes[i]).key == m.notes[i].key
                && t.notes[i].person == m.notes[i].person,
        t.settled == m.settled,
        t.went == m.went,
        t.rooms.len() == m.rooms.len(),
        forall|i: int|
            0 <= i < t.rooms.len() ==> (#[trigger] t.rooms[i]).note == m.rooms[i].note && (
            t.rooms[i] == m.rooms[i] || !(m.rooms[i].stage is Sent)),
    ensures
        spec_whole(t),
{
    assert forall|key: u64| spec_noted(m.notes, key) implies #[trigger] spec_noted(
        t.notes,
        key,
    ) by {
        let i = choose|i: int| 0 <= i < m.notes.len() && (#[trigger] m.notes[i]).key == key;
        assert(t.notes[i].key == key);
    }
    assert forall|person: u64| spec_known(m.notes, person) implies #[trigger] spec_known(
        t.notes,
        person,
    ) by {
        let i = choose|i: int| 0 <= i < m.notes.len() && (#[trigger] m.notes[i]).person == person;
        assert(t.notes[i].person == person);
    }
    assert forall|upload: u64| spec_used(m.rooms, upload) implies #[trigger] spec_used(
        t.rooms,
        upload,
    ) by {
        let k = choose|k: int|
            0 <= k < m.rooms.len() && ((#[trigger] m.rooms[k]).stage matches RoomStage::Sent {
                upload: Some(is),
                ..
            } && is == upload);
        assert(t.rooms[k] == m.rooms[k]);
    }
}

/// Whether the sessions of a run stand where it says, and are all of its upload.
spec fn spec_run_of(run: Run, went: Seq<Went>) -> bool {
    &&& run.from <= run.to <= went.len()
    &&& forall|k: int| run.from <= k < run.to ==> (#[trigger] went[k]).upload == run.upload
}

/// Whether a place lies in one of the runs.
spec fn spec_in_a_run(runs: Seq<Run>, k: int) -> bool {
    exists|r: int| 0 <= r < runs.len() && (#[trigger] runs[r]).from <= k < runs[r].to
}

/// Whether the runs hold every session of the uploads that a condition keeps.
spec fn spec_runs(runs: Seq<Run>, went: Seq<Went>, kept: spec_fn(u64) -> bool) -> bool {
    &&& forall|r: int| 0 <= r < runs.len() ==> spec_run_of(#[trigger] runs[r], went)
    &&& forall|k: int|
        0 <= k < went.len() && kept((#[trigger] went[k]).upload) ==> spec_in_a_run(runs, k)
}

/// HA-10. [`spec_had`] of lists that stand alone.
spec fn spec_had_by(
    notes: Seq<Note>,
    rooms: Seq<RoomNote>,
    person: u64,
    room: u64,
    upload: Option<u64>,
) -> bool {
    exists|i: int|
        {
            &&& 0 <= i < rooms.len()
            &&& (#[trigger] rooms[i]).room == room
            &&& rooms[i].stage matches RoomStage::Sent { upload: is, .. } && is == upload
            &&& spec_note_of(notes, rooms[i].note, person)
        }
}

/// The two are the same.
proof fn lemma_had_by(m: NotesModel, person: u64, room: u64)
    ensures
        forall|upload: Option<u64>| #[trigger]
            spec_had(m, person, room, upload) <==> spec_had_by(
                m.notes,
                m.rooms,
                person,
                room,
                upload,
            ),
{
}

/// HA-10. Whether these are the sessions of a room that went to a person, `None` where one
/// upload went whose sessions are not noted.
spec fn spec_gone(m: NotesModel, person: u64, room: u64, gone: Option<BTreeSet<u64>>) -> bool {
    match gone {
        None => spec_had(m, person, room, None),
        Some(gone) => {
            &&& btree_set_wf(&gone)
            &&& !spec_had(m, person, room, None)
            &&& forall|session: u64| #[trigger]
                gone@.contains(session) <==> exists|k: int|
                    0 <= k < m.went.len() && (#[trigger] m.went[k]).session == session && spec_had(
                        m,
                        person,
                        room,
                        Some(m.went[k].upload),
                    )
        },
    }
}

/// HA-10. What one more room does to what went to a person.
proof fn lemma_had_step(notes: Seq<Note>, rooms: Seq<RoomNote>, i: int, person: u64, room: u64)
    requires
        0 <= i < rooms.len(),
    ensures
        forall|upload: Option<u64>| #[trigger]
            spec_had_by(notes, rooms.take(i + 1), person, room, upload) <==> spec_had_by(
                notes,
                rooms.take(i),
                person,
                room,
                upload,
            ) || rooms[i].room == room && (rooms[i].stage matches RoomStage::Sent { upload: is, .. }
                && is == upload) && spec_note_of(notes, rooms[i].note, person),
        rooms[i].room == room && (rooms[i].stage matches RoomStage::Sent { upload: None, .. })
            && spec_note_of(notes, rooms[i].note, person) ==> spec_had_by(
            notes,
            rooms,
            person,
            room,
            None,
        ),
{
    let (more, before) = (rooms.take(i + 1), rooms.take(i));
    assert(more[i] == rooms[i]);
}

/// HA-10. What went of a room is said by the entries of this room alone.
proof fn lemma_had_here(
    notes: Seq<Note>,
    rooms: Seq<RoomNote>,
    here: Seq<RoomNote>,
    person: u64,
    room: u64,
)
    requires
        here == rooms.filter(|of: RoomNote| of.room == room),
    ensures
        forall|upload: Option<u64>| #[trigger]
            spec_had_by(notes, here, person, room, upload) <==> spec_had_by(
                notes,
                rooms,
                person,
                room,
                upload,
            ),
{
    lemma_filter(rooms, |of: RoomNote| of.room == room);
    assert forall|upload: Option<u64>| #[trigger]
        spec_had_by(notes, here, person, room, upload) <==> spec_had_by(
            notes,
            rooms,
            person,
            room,
            upload,
        ) by {
        if spec_had_by(notes, here, person, room, upload) {
            let k = choose|k: int|
                {
                    &&& 0 <= k < here.len()
                    &&& (#[trigger] here[k]).room == room
                    &&& here[k].stage matches RoomStage::Sent { upload: is, .. } && is == upload
                    &&& spec_note_of(notes, here[k].note, person)
                };
            assert(here.contains(here[k]));
            let j = choose|j: int| 0 <= j < rooms.len() && rooms[j] == here[k];
        }
        if spec_had_by(notes, rooms, person, room, upload) {
            let k = choose|k: int|
                {
                    &&& 0 <= k < rooms.len()
                    &&& (#[trigger] rooms[k]).room == room
                    &&& rooms[k].stage matches RoomStage::Sent { upload: is, .. } && is == upload
                    &&& spec_note_of(notes, rooms[k].note, person)
                };
            assert(here.contains(rooms[k]));
            let j = choose|j: int| 0 <= j < here.len() && here[j] == rooms[k];
        }
    }
}

/// HA-10. Nothing is missing where an upload went whose sessions are not noted.
proof fn lemma_nothing_missing(m: NotesModel, person: u64, room: u64, held: Seq<Held>)
    requires
        spec_had(m, person, room, None),
    ensures
        spec_missing(m, person, room, held) == Seq::<int>::empty(),
    decreases held.len(),
{
    if held.len() > 0 {
        lemma_nothing_missing(m, person, room, held.drop_last());
    }
}

/// HA-10. The places that are missing ascend, and are those of the sessions that are.
proof fn lemma_missing(m: NotesModel, person: u64, room: u64, held: Seq<Held>)
    ensures
        ({
            let places = spec_missing(m, person, room, held);
            &&& places.len() <= held.len()
            &&& forall|a: int, b: int|
                0 <= a < b < places.len() ==> #[trigger] places[a] < #[trigger] places[b]
            &&& forall|i: int| #[trigger]
                places.contains(i) <==> 0 <= i < held.len() && spec_is_missing(
                    m,
                    person,
                    room,
                    held[i],
                )
        }),
    decreases held.len(),
{
    if held.len() > 0 {
        let fewer = held.drop_last();
        let before = spec_missing(m, person, room, fewer);
        let places = spec_missing(m, person, room, held);
        lemma_missing(m, person, room, fewer);
        broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

        assert forall|a: int, b: int| 0 <= a < b < places.len() implies #[trigger] places[a]
            < #[trigger] places[b] by {
            assert(before.contains(before[a]));
        }
    }
}

/// HA-13. When keys of a room last went to a person is said by the entries of this room.
proof fn lemma_last_here(notes: Seq<Note>, rooms: Seq<RoomNote>, person: u64, room: u64)
    ensures
        spec_last(notes, rooms.filter(|of: RoomNote| of.room == room), person, room) == spec_last(
            notes,
            rooms,
            person,
            room,
        ),
    decreases rooms.len(),
{
    let keep = |of: RoomNote| of.room == room;
    reveal(Seq::filter);
    if rooms.len() > 0 {
        let fewer = rooms.drop_last();
        lemma_last_here(notes, fewer, person, room);
        if keep(rooms.last()) {
            assert(rooms.filter(keep).drop_last() =~= fewer.filter(keep));
        }
    }
}

/// HA-13. There is a time where anything went.
proof fn lemma_last(notes: Seq<Note>, rooms: Seq<RoomNote>, person: u64, room: u64)
    ensures
        spec_last(notes, rooms, person, room) is None <==> forall|j: int|
            0 <= j < rooms.len() && (#[trigger] rooms[j]).room == room && spec_note_of(
                notes,
                rooms[j].note,
                person,
            ) ==> !(rooms[j].stage is Sent),
    decreases rooms.len(),
{
    if rooms.len() > 0 {
        let fewer = rooms.drop_last();
        lemma_last(notes, fewer, person, room);
        if spec_last(notes, rooms, person, room) is None {
            assert forall|j: int|
                0 <= j < rooms.len() && (#[trigger] rooms[j]).room == room && spec_note_of(
                    notes,
                    rooms[j].note,
                    person,
                ) implies !(rooms[j].stage is Sent) by {
                if j < fewer.len() {
                    assert(fewer[j].room == room);
                }
            }
        }
    }
}

/// HA-13. The same of everybody.
proof fn lemma_last_for_all(notes: Seq<Note>, rooms: Seq<RoomNote>, room: u64)
    ensures
        forall|person: u64|
            (#[trigger] spec_last(notes, rooms, person, room)) is None <==> forall|j: int|
                0 <= j < rooms.len() && (#[trigger] rooms[j]).room == room && spec_note_of(
                    notes,
                    rooms[j].note,
                    person,
                ) ==> !(rooms[j].stage is Sent),
{
    assert forall|person: u64|
        (#[trigger] spec_last(notes, rooms, person, room)) is None <==> forall|j: int|
            0 <= j < rooms.len() && (#[trigger] rooms[j]).room == room && spec_note_of(
                notes,
                rooms[j].note,
                person,
            ) ==> !(rooms[j].stage is Sent) by {
        lemma_last(notes, rooms, person, room);
    }
}

/// The facts of a note are some of the list, of this note.
proof fn lemma_now(people: Seq<PersonNow>, note: u64)
    ensures
        spec_now(people, note) matches Some(now) ==> exists|p: int|
            0 <= p < people.len() && #[trigger] people[p] == now && now.note == note,
    decreases people.len(),
{
    if people.len() > 0 {
        let fewer = people.drop_last();
        lemma_now(fewer, note);
        if let Some(now) = spec_now(fewer, note) {
            let p = choose|p: int|
                0 <= p < fewer.len() && #[trigger] fewer[p] == now && now.note == note;
        } else if people.last().note == note {
        }
    }
}

/// HA-13. What the notice says of one person rests on this note of the first `n` and these
/// facts.
spec fn spec_named_for(
    m: NotesModel,
    now_ms: u64,
    now: RoomNow,
    people: Seq<PersonNow>,
    held: Seq<Held>,
    n: int,
    one: Lacking,
    i: int,
    p: int,
) -> bool {
    let of = m.notes[i];
    &&& 0 <= i < n
    &&& 0 <= p < people.len()
    &&& people[p].note == of.key
    &&& spec_lacks(m, now_ms, now, of, people[p], held)
    &&& one == Lacking {
        note: of.key,
        person: of.person,
        space: of.space,
        sessions: spec_missing(m, of.person, now.room, held).len() as usize,
        last_ms: spec_last(m.notes, m.rooms, of.person, now.room),
    }
}

/// HA-13. There are such a note and such facts for one that the notice names.
spec fn spec_rests(
    m: NotesModel,
    now_ms: u64,
    now: RoomNow,
    people: Seq<PersonNow>,
    held: Seq<Held>,
    n: int,
    one: Lacking,
) -> bool {
    exists|i: int, p: int| #[trigger] spec_named_for(m, now_ms, now, people, held, n, one, i, p)
}

/// HA-13. Everybody the notice names has such a note and such facts, and is named once.
proof fn lemma_shown(
    m: NotesModel,
    now_ms: u64,
    now: RoomNow,
    people: Seq<PersonNow>,
    held: Seq<Held>,
    n: int,
)
    requires
        n <= m.notes.len(),
    ensures
        ({
            let shown = spec_shown(m, now_ms, now, people, held, n);
            &&& shown.len() > 0 ==> spec_open_room(now)
            &&& forall|a: int|
                0 <= a < shown.len() ==> spec_rests(
                    m,
                    now_ms,
                    now,
                    people,
                    held,
                    n,
                    #[trigger] shown[a],
                )
            &&& forall|a: int, b: int|
                0 <= a < b < shown.len() ==> (#[trigger] shown[a]).person != (
                #[trigger] shown[b]).person
        }),
    decreases n,
{
    if n > 0 {
        let before = spec_shown(m, now_ms, now, people, held, n - 1);
        let shown = spec_shown(m, now_ms, now, people, held, n);
        let note = m.notes[n - 1];
        lemma_shown(m, now_ms, now, people, held, n - 1);
        lemma_now(people, note.key);
        assert forall|a: int| 0 <= a < shown.len() implies spec_rests(
            m,
            now_ms,
            now,
            people,
            held,
            n,
            #[trigger] shown[a],
        ) by {
            if a < before.len() {
                let (i, p) = choose|i: int, p: int| #[trigger]
                    spec_named_for(m, now_ms, now, people, held, n - 1, before[a], i, p);
                assert(spec_named_for(m, now_ms, now, people, held, n, shown[a], i, p));
            } else {
                let person = spec_now(people, note.key)->0;
                let p = choose|p: int|
                    0 <= p < people.len() && #[trigger] people[p] == person && person.note
                        == note.key;
                assert(spec_named_for(m, now_ms, now, people, held, n, shown[a], n - 1, p));
            }
        }
    }
}

/// HA-9. The rooms once an upload went.
spec fn spec_marked(
    rooms: Seq<RoomNote>,
    now_ms: u64,
    room: u64,
    to: Seq<u64>,
    upload: Option<u64>,
) -> Seq<RoomNote> {
    rooms.map_values(
        |of: RoomNote|
            if spec_goes_to(room, to, of) {
                RoomNote { stage: RoomStage::Sent { upload, at_ms: now_ms }, ..of }
            } else {
                of
            },
    )
}

/// HA-3, HA-8. The notes that are not a year old, with what did not go in its seven days as
/// missed, stand in order.
proof fn lemma_late(m: NotesModel, now_ms: u64)
    requires
        spec_sound(m),
    ensures
        ({
            let young = |note: Note| now_ms < note.invited_ms + NOTE_LASTS_MS;
            let late = NotesModel { rooms: spec_missed(m, now_ms), ..m };
            let t = NotesModel { notes: m.notes.filter(young), ..late };
            &&& spec_sound(late)
            &&& spec_ordered(t)
            &&& t.notes == m.notes ==> spec_whole(t)
        }),
{
    let young = |note: Note| now_ms < note.invited_ms + NOTE_LASTS_MS;
    let late = NotesModel { rooms: spec_missed(m, now_ms), ..m };
    lemma_restaged(m, late.rooms);
    lemma_fewer_ordered(late, young);
}

/// HA-6 to HA-8. What time leaves is sound, and no note of it is finished, so tidying it
/// again changes nothing.
proof fn lemma_aged_sound(m: NotesModel, now_ms: u64)
    requires
        spec_sound(m),
    ensures
        spec_sound(spec_aged(m, now_ms)),
        spec_tidied(spec_aged(m, now_ms)) == spec_aged(m, now_ms),
{
    let young = |note: Note| now_ms < note.invited_ms + NOTE_LASTS_MS;
    let aged = spec_aged(m, now_ms);
    lemma_late(m, now_ms);
    lemma_tidied_sound(
        NotesModel { notes: m.notes.filter(young), rooms: spec_missed(m, now_ms), ..m },
    );
    assert forall|i: int| 0 <= i < aged.notes.len() implies !spec_finished(
        aged,
        #[trigger] aged.notes[i],
    ) by {
        lemma_aged_finished(m, now_ms, aged.notes[i]);
    }
    lemma_nothing_to_tidy(aged);
}

/// HA-3, HA-8, HA-9, HA-12. What an input does to notes that time has left, before they
/// are tidied.
spec fn spec_after(aged: NotesModel, input: NotesInput) -> NotesModel {
    match input {
        NotesInput::Passed => aged,
        NotesInput::SpaceChanged { person, space, membership, ours } => spec_space_changed(
            aged,
            person,
            space,
            membership,
            ours,
        ),
        NotesInput::NotNow { person, room } | NotesInput::Shared { person, room } => spec_settle(
            aged,
            person,
            room,
            true,
        ),
        NotesInput::Stopped { note } => spec_stopped(aged, note),
        NotesInput::CannotGo { note, room } => spec_given_up(aged, note, room),
    }
}

/// HA-6. Notes that keep their keys, people and spaces leave sound lists sound.
proof fn lemma_renoted(m: NotesModel, notes: Seq<Note>)
    requires
        spec_sound(m),
        notes.len() == m.notes.len(),
        forall|i: int|
            0 <= i < notes.len() ==> (#[trigger] notes[i]).key == m.notes[i].key && notes[i].person
                == m.notes[i].person && notes[i].space == m.notes[i].space,
    ensures
        spec_sound(NotesModel { notes, ..m }),
{
    let t = NotesModel { notes, ..m };
    lemma_still_whole(m, t);
}

/// HA-12. What settling leaves stands in order, and is sound where every note is there.
proof fn lemma_settle_ordered(m: NotesModel, person: u64, room: u64, back: bool)
    requires
        spec_sound(m),
    ensures
        ({
            let t = spec_settle(m, person, room, back);
            &&& spec_ordered(t)
            &&& t.notes == m.notes ==> spec_whole(t)
        }),
{
    if spec_known(m.notes, person) {
        let rooms = if back {
            spec_taken_back(m, person, room)
        } else {
            m.rooms
        };
        let less = NotesModel { rooms, ..m };
        lemma_restaged(m, rooms);
        if !m.settled.contains(Settled { person, room }) && m.settled.len() >= MOST_SETTLED {
            lemma_fewer_ordered(less, |note: Note| note.person != person);
            if spec_settle(m, person, room, back).notes == m.notes {
                let i = choose|i: int|
                    0 <= i < m.notes.len() && (#[trigger] m.notes[i]).person == person;
            }
        }
    }
}

/// HA-6. What an input leaves stands in order, and is whole where every note is there.
proof fn lemma_after_ordered(m: NotesModel, input: NotesInput)
    requires
        spec_sound(m),
    ensures
        spec_ordered(spec_after(m, input)),
        spec_after(m, input).notes.len() == m.notes.len() ==> spec_whole(spec_after(m, input)),
{
    let t = spec_after(m, input);
    match input {
        NotesInput::Passed => {},
        NotesInput::SpaceChanged { person, space, membership, ours } => {
            let joined = |note: Note|
                !(note.person == person && note.space == space && note.joined);
            let any = |note: Note| !(note.person == person && note.space == space);
            if membership is Joined && ours {
                lemma_renoted(m, t.notes);
            } else if membership is Invited && ours {
                lemma_fewer_ordered(m, joined);
                lemma_filter_whole(m.notes, joined);
            } else {
                lemma_fewer_ordered(m, any);
                lemma_filter_whole(m.notes, any);
            }
        },
        NotesInput::NotNow { person, room } | NotesInput::Shared { person, room } => {
            lemma_settle_ordered(m, person, room, true);
            lemma_filter_whole(m.notes, |note: Note| note.person != person);
        },
        NotesInput::Stopped { note } => {
            lemma_restaged(m, t.rooms);
            lemma_renoted(NotesModel { rooms: t.rooms, ..m }, t.notes);
        },
        NotesInput::CannotGo { note, room } => {
            lemma_restaged(m, t.rooms);
        },
    }
}

/// Whether rooms are the same ones, and only what was ticked and had not gone may be
/// further.
spec fn spec_moved_on(before: Seq<RoomNote>, after: Seq<RoomNote>) -> bool {
    &&& after.len() == before.len()
    &&& forall|i: int|
        0 <= i < after.len() ==> (#[trigger] after[i]).note == before[i].note && after[i].room
            == before[i].room && (after[i] == before[i] || before[i].stage is ToSend
            || before[i].stage is Missed)
}

/// HA-3, HA-8. No room is lost while its note lasts.
proof fn lemma_rooms_last(m: NotesModel, now_ms: u64, rooms: Seq<RoomNote>, after: NotesModel)
    requires
        spec_moved_on(spec_aged(m, now_ms).rooms, rooms),
        forall|r: RoomNote| #[trigger]
            after.rooms.contains(r) <==> rooms.contains(r) && spec_noted(after.notes, r.note),
        forall|n: Note| #[trigger]
            after.notes.contains(n) ==> spec_noted(spec_aged(m, now_ms).notes, n.key),
    ensures
        spec_rooms_last(m, after),
{
    let aged = spec_aged(m, now_ms);
    let late = spec_missed(m, now_ms);
    assert forall|n: Note, r: RoomNote| #[trigger]
        after.notes.contains(n) && #[trigger] m.rooms.contains(r) && r.note
            == n.key implies after.rooms.contains(r) || (r.stage is ToSend || r.stage is Missed)
        && exists|stage: RoomStage| #[trigger] after.rooms.contains(RoomNote { stage, ..r }) by {
        let i = choose|i: int| 0 <= i < m.rooms.len() && m.rooms[i] == r;
        let q = late[i];
        assert(aged.rooms.contains(q));
        let j = choose|j: int| 0 <= j < aged.rooms.len() && aged.rooms[j] == q;
        let is = rooms[j];
        assert(after.rooms.contains(is));
    }
}

/// HA-8. [`lemma_has_all`] for a note whose person joined since.
proof fn lemma_has_all_of(m: NotesModel, now_ms: u64, was: Note, n: Note)
    requires
        spec_sound(m),
        m.notes.contains(was),
        was.key == n.key,
        was.invited_ms == n.invited_ms,
    ensures
        spec_has_all(m, now_ms, n) <==> spec_finished(
            NotesModel { rooms: spec_missed(m, now_ms), ..m },
            n,
        ),
{
    let late = NotesModel { rooms: spec_missed(m, now_ms), ..m };
    if spec_has_all(m, now_ms, n) {
        assert forall|i: int|
            0 <= i < late.rooms.len() && (#[trigger] late.rooms[i]).note == n.key implies !(
        late.rooms[i].stage is ToSend) && m.settled.contains(
            Settled { person: n.person, room: late.rooms[i].room },
        ) by {
            assert(m.rooms.contains(m.rooms[i]));
        }
    }
    if spec_finished(late, n) {
        assert forall|r: RoomNote| #[trigger]
            m.rooms.contains(r) && r.note == n.key implies m.settled.contains(
            Settled { person: n.person, room: r.room },
        ) && (r.stage == RoomStage::ToSend ==> now_ms >= n.invited_ms + 604_800_000) by {
            let i = choose|i: int| 0 <= i < m.rooms.len() && m.rooms[i] == r;
            assert(late.rooms[i].note == n.key);
        }
    }
}

/// HA-8. A note that is young and not finished before is there once time has passed.
proof fn lemma_aged_stays(m: NotesModel, now_ms: u64, n: Note)
    requires
        spec_sound(m),
    ensures
        spec_stays(m, now_ms, spec_aged(m, now_ms), n),
{
    lemma_aged(m, now_ms);
    if m.notes.contains(n) {
        lemma_has_all(m, now_ms, n);
    }
}

/// HA-8. It is there too after an input that leaves it and its rooms as they are.
proof fn lemma_after_stays(m: NotesModel, now_ms: u64, input: NotesInput, n: Note)
    requires
        spec_sound(m),
        ({
            let aged = spec_aged(m, now_ms);
            let t = spec_after(aged, input);
            &&& aged.notes.contains(n) ==> t.notes.contains(n)
            &&& t.settled == aged.settled
            &&& t.rooms.len() == aged.rooms.len()
            &&& forall|i: int|
                0 <= i < aged.rooms.len() && (#[trigger] aged.rooms[i]).note == n.key ==> t.rooms[i]
                    == aged.rooms[i]
        }),
    ensures
        spec_stays(m, now_ms, spec_step(m, now_ms, input), n),
{
    let aged = spec_aged(m, now_ms);
    let t = spec_after(aged, input);
    lemma_aged_stays(m, now_ms, n);
    if aged.notes.contains(n) {
        lemma_aged_finished(m, now_ms, n);
        if spec_finished(t, n) {
        }
    }
}

/// HA-3, HA-6, HA-8. What an input leaves of the rooms: each was there, and is as time
/// leaves it, or was ticked and had not gone and does not go any more.
proof fn lemma_step_rooms(m: NotesModel, now_ms: u64, input: NotesInput)
    requires
        spec_sound(m),
    ensures
        ({
            let aged = spec_aged(m, now_ms);
            let t = spec_after(aged, input);
            let after = spec_step(m, now_ms, input);
            &&& spec_moved_on(aged.rooms, t.rooms)
            &&& spec_rooms_last(m, after)
            &&& forall|r: RoomNote| #[trigger]
                after.rooms.contains(r) ==> exists|i: int|
                    0 <= i < t.rooms.len() && #[trigger] t.rooms[i] == r && spec_as_was(
                        m,
                        now_ms,
                        aged.rooms[i],
                    )
            &&& forall|r: RoomNote| #[trigger]
                after.rooms.contains(r) ==> spec_as_was(m, now_ms, r) || (r.stage is NotTicked
                    || r.stage is Missed) && spec_was_to_go(m, r)
        }),
{
    let aged = spec_aged(m, now_ms);
    let t = spec_after(aged, input);
    let after = spec_step(m, now_ms, input);
    lemma_aged(m, now_ms);
    lemma_tidied(t);
    assert forall|n: Note| #[trigger] after.notes.contains(n) implies spec_noted(
        aged.notes,
        n.key,
    ) by {
        lemma_after_notes(aged, input, n);
        let was = choose|was: Note| #[trigger] aged.notes.contains(was) && was.key == n.key;
    }
    lemma_rooms_last(m, now_ms, t.rooms, after);
    assert forall|r: RoomNote| #[trigger] after.rooms.contains(r) implies exists|i: int|
        0 <= i < t.rooms.len() && #[trigger] t.rooms[i] == r && spec_as_was(
            m,
            now_ms,
            aged.rooms[i],
        ) by {
        let i = choose|i: int| 0 <= i < t.rooms.len() && t.rooms[i] == r;
        assert(aged.rooms.contains(aged.rooms[i]));
    }
}

/// HA-8, HA-9. Which note it was before an input.
proof fn lemma_after_notes(aged: NotesModel, input: NotesInput, n: Note)
    requires
        spec_tidied(spec_after(aged, input)).notes.contains(n),
    ensures
        exists|was: Note| #[trigger]
            aged.notes.contains(was) && was.key == n.key && was.person == n.person && (was == n
                || input is SpaceChanged || input == (NotesInput::Stopped { note: n.key })
                && n.after_join is Ask && (was.after_join is WhenTheyJoin
                || was.after_join is WithMyNextMessage) && was == (Note {
                after_join: was.after_join,
                ..n
            })),
{
    let t = spec_after(aged, input);
    lemma_tidied(t);
    match input {
        NotesInput::Passed => {},
        NotesInput::SpaceChanged { person, space, membership, ours } => {
            lemma_space_changed(aged, person, space, membership, ours);
            if membership is Joined && ours {
                let i = choose|i: int| 0 <= i < t.notes.len() && t.notes[i] == n;
                assert(aged.notes.contains(aged.notes[i]));
            } else {
            }
        },
        NotesInput::NotNow { person, room } | NotesInput::Shared { person, room } => {
            lemma_settle(aged, person, room, true);
        },
        NotesInput::Stopped { note } => {
            let i = choose|i: int| 0 <= i < t.notes.len() && t.notes[i] == n;
            assert(aged.notes.contains(aged.notes[i]));
        },
        NotesInput::CannotGo { note, room } => {},
    }
}

/// HA-3, HA-8, HA-9, HA-12. What a step does, by who is in the lists before and after.
proof fn lemma_step_words(m: NotesModel, now_ms: u64, input: NotesInput)
    requires
        spec_sound(m),
    ensures
        spec_step_in_words(m, now_ms, input, spec_step(m, now_ms, input)),
        spec_rooms_last(m, spec_step(m, now_ms, input)),
{
    let after = spec_step(m, now_ms, input);
    let aged = spec_aged(m, now_ms);
    let t = spec_after(aged, input);
    lemma_aged(m, now_ms);
    lemma_tidied(t);
    lemma_step_rooms(m, now_ms, input);
    assert(spec_nothing_new(m, now_ms, after)) by {
        assert forall|n: Note| #[trigger] after.notes.contains(n) implies {
            &&& now_ms < n.invited_ms + 31_536_000_000
            &&& spec_note_as_was(m, n) || spec_was_automatic(m, n)
        } by {
            lemma_step_notes(m, now_ms, input, n);
        }
        if let NotesInput::NotNow { person, room }
        | NotesInput::Shared { person, room } = input {
        }
    }
    match input {
        NotesInput::Passed => {
            assert forall|n: Note| #[trigger] spec_stays(m, now_ms, after, n) by {
                lemma_after_stays(m, now_ms, input, n);
            }
        },
        NotesInput::SpaceChanged { .. } => {
            lemma_step_space_words(m, now_ms, input);
        },
        NotesInput::NotNow { person, room } | NotesInput::Shared { person, room } => {
            lemma_step_settle_words(m, now_ms, input, person, room);
        },
        NotesInput::Stopped { note } => {
            lemma_step_stop_words(m, now_ms, note);
        },
        NotesInput::CannotGo { note, room } => {},
    }
}

/// HA-8. The same of a change of the person's membership of the space.
proof fn lemma_step_space_words(m: NotesModel, now_ms: u64, input: NotesInput)
    requires
        spec_sound(m),
        input is SpaceChanged,
        spec_nothing_new(m, now_ms, spec_step(m, now_ms, input)),
    ensures
        spec_step_in_words(m, now_ms, input, spec_step(m, now_ms, input)),
{
    if let NotesInput::SpaceChanged { person, space, membership, ours } = input {
        let after = spec_step(m, now_ms, input);
        let aged = spec_aged(m, now_ms);
        let t = spec_after(aged, input);
        lemma_aged(m, now_ms);
        lemma_step_rooms(m, now_ms, input);
        assert forall|n: Note| #[trigger] after.notes.contains(n) implies {
            &&& spec_note_as_was(m, n)
            &&& n.person != person || n.space != space ==> m.notes.contains(n)
            &&& n.person == person && n.space == space ==> {
                &&& ours && (membership is Joined || membership is Invited)
                &&& n.joined <==> membership is Joined
            }
        } by {
            lemma_step_notes(m, now_ms, input, n);
        }
        assert forall|n: Note|
            n.person != person || n.space != space || (membership is Invited && ours
                && !n.joined) implies #[trigger] spec_stays(m, now_ms, after, n) by {
            if aged.notes.contains(n) {
                let i = choose|i: int| 0 <= i < aged.notes.len() && aged.notes[i] == n;
                if membership is Joined && ours {
                    assert(t.notes[i] == n);
                }
            }
            lemma_after_stays(m, now_ms, input, n);
        }
        assert forall|n: Note|
            {
                &&& membership == Membership::Joined && ours
                &&& n.person == person && n.space == space
                &&& #[trigger] m.notes.contains(n)
                &&& now_ms < n.invited_ms + 31_536_000_000
                &&& !spec_has_all(m, now_ms, Note { joined: true, ..n })
            } implies after.notes.contains(Note { joined: true, ..n }) by {
            let late = NotesModel { rooms: spec_missed(m, now_ms), ..m };
            let is = Note { joined: true, ..n };
            lemma_has_all_of(m, now_ms, n, is);
            assert(aged.notes.contains(n));
            let i = choose|i: int| 0 <= i < aged.notes.len() && aged.notes[i] == n;
            assert(t.notes[i] == is);
            lemma_missed(m, now_ms);
            assert forall|key: u64|
                spec_noted(t.notes, key) <==> #[trigger] spec_noted(aged.notes, key) by {
                if spec_noted(t.notes, key) {
                    let k = choose|k: int|
                        0 <= k < t.notes.len() && (#[trigger] t.notes[k]).key == key;
                }
                if spec_noted(aged.notes, key) {
                    let k = choose|k: int|
                        0 <= k < aged.notes.len() && (#[trigger] aged.notes[k]).key == key;
                    assert(t.notes[k].key == key);
                }
            }
            lemma_tidied_finished(late, t, is);
        }
    }
}

/// HA-12. The same of what settles a person and a room.
proof fn lemma_step_settle_words(
    m: NotesModel,
    now_ms: u64,
    input: NotesInput,
    person: u64,
    room: u64,
)
    requires
        spec_sound(m),
        input == (NotesInput::NotNow { person, room }) || input == (NotesInput::Shared {
            person,
            room,
        }),
        spec_nothing_new(m, now_ms, spec_step(m, now_ms, input)),
    ensures
        spec_step_in_words(m, now_ms, input, spec_step(m, now_ms, input)),
{
    let after = spec_step(m, now_ms, input);
    let aged = spec_aged(m, now_ms);
    let t = spec_after(aged, input);
    lemma_aged(m, now_ms);
    lemma_tidied(t);
    lemma_step_rooms(m, now_ms, input);
    lemma_settle(aged, person, room, true);
    assert forall|n: Note, r: RoomNote| #[trigger]
        after.notes.contains(n) && #[trigger] after.rooms.contains(r) && r.note == n.key && (
        n.person != person || r.room != room) implies spec_as_was(m, now_ms, r) by {
        let i = choose|i: int|
            0 <= i < t.rooms.len() && #[trigger] t.rooms[i] == r && spec_as_was(
                m,
                now_ms,
                aged.rooms[i],
            );
        if r != aged.rooms[i] {
            let k = choose|k: int|
                0 <= k < aged.notes.len() && (#[trigger] aged.notes[k]).key == r.note
                    && aged.notes[k].person == person;
            assert(aged.notes.contains(aged.notes[k]));
        }
    }
}

/// HA-9. The same of a stop.
proof fn lemma_step_stop_words(m: NotesModel, now_ms: u64, note: u64)
    requires
        spec_sound(m),
        spec_nothing_new(m, now_ms, spec_step(m, now_ms, NotesInput::Stopped { note })),
    ensures
        spec_step_in_words(
            m,
            now_ms,
            NotesInput::Stopped { note },
            spec_step(m, now_ms, NotesInput::Stopped { note }),
        ),
{
    let input = NotesInput::Stopped { note };
    let after = spec_step(m, now_ms, input);
    let aged = spec_aged(m, now_ms);
    let t = spec_after(aged, input);
    lemma_aged(m, now_ms);
    lemma_step_rooms(m, now_ms, input);
    lemma_stopped_notes(m, now_ms, note);
    assert forall|n: Note| #[trigger] after.notes.contains(n) implies if n.key == note {
        &&& n.after_join == AfterJoin::Ask || n.after_join == AfterJoin::Never
        &&& m.notes.contains(n) || spec_was_automatic(m, n)
    } else {
        m.notes.contains(n)
    } by {
        lemma_after_notes(aged, input, n);
        let was = choose|was: Note| #[trigger]
            aged.notes.contains(was) && was.key == n.key && was.person == n.person && (was == n
                || note == n.key && n.after_join is Ask && (was.after_join is WhenTheyJoin
                || was.after_join is WithMyNextMessage) && was == (Note {
                after_join: was.after_join,
                ..n
            }));
    }
    assert forall|n: Note| n.key != note implies #[trigger] spec_stays(m, now_ms, after, n) by {
        if aged.notes.contains(n) {
            let i = choose|i: int| 0 <= i < aged.notes.len() && aged.notes[i] == n;
            assert(t.notes[i] == n);
        }
        lemma_after_stays(m, now_ms, input, n);
    }
}

/// HA-11. What a joining does, by who and what is in the lists before and after.
proof fn lemma_joined_words(
    m: NotesModel,
    now_ms: u64,
    person: u64,
    room: u64,
    held: Option<Seq<Held>>,
)
    requires
        spec_sound(m),
    ensures
        ({
            let after = spec_joined_room(m, now_ms, person, room, held);
            let pair = Settled { person, room };
            &&& spec_ordered(spec_settle(spec_aged(m, now_ms), person, room, false))
            &&& spec_settle(spec_aged(m, now_ms), person, room, false).notes == spec_aged(
                m,
                now_ms,
            ).notes ==> spec_whole(spec_settle(spec_aged(m, now_ms), person, room, false))
            &&& spec_nothing_new(m, now_ms, after)
            &&& forall|n: Note| #[trigger] after.notes.contains(n) ==> m.notes.contains(n)
            &&& forall|n: Note| n.person != person ==> #[trigger] spec_stays(m, now_ms, after, n)
            &&& forall|r: RoomNote| #[trigger] after.rooms.contains(r) ==> spec_as_was(m, now_ms, r)
            &&& spec_rooms_last(m, after)
            &&& forall|n: Note| #[trigger]
                after.notes.contains(n) && n.person == person && !after.settled.contains(pair) ==> (
                held matches Some(held) ==> exists|i: int|
                    0 <= i < held.len() && spec_is_missing(after, person, room, #[trigger] held[i]))
            &&& forall|p: Settled| #[trigger]
                after.settled.contains(p) ==> m.settled.contains(p) || p == pair && (
                held matches Some(held) && forall|i: int|
                    0 <= i < held.len() ==> !spec_is_missing(m, person, room, #[trigger] held[i]))
        }),
{
    let after = spec_joined_room(m, now_ms, person, room, held);
    let aged = spec_aged(m, now_ms);
    let pair = Settled { person, room };
    let settled = spec_settle(aged, person, room, false);
    let settles = held matches Some(held) && spec_missing(aged, person, room, held).len() == 0;
    let t = if settles {
        settled
    } else {
        aged
    };
    lemma_aged(m, now_ms);
    lemma_aged_sound(m, now_ms);
    lemma_settle(aged, person, room, false);
    lemma_settle_ordered(aged, person, room, false);
    lemma_tidied(t);
    lemma_rooms_last(m, now_ms, t.rooms, after);
    assert forall|n: Note| n.person != person implies #[trigger] spec_stays(
        m,
        now_ms,
        after,
        n,
    ) by {
        lemma_aged_stays(m, now_ms, n);
        if aged.notes.contains(n) {
            if n.joined {
                let i = choose|i: int|
                    0 <= i < aged.rooms.len() && (#[trigger] aged.rooms[i]).note == n.key && !(!(
                    aged.rooms[i].stage is ToSend) && aged.settled.contains(
                        Settled { person: n.person, room: aged.rooms[i].room },
                    ));
            }
        }
    }
    if let Some(held) = held {
        lemma_missing(aged, person, room, held);
        let places = spec_missing(aged, person, room, held);
        if settles {
            assert forall|i: int| 0 <= i < held.len() implies !spec_is_missing(
                m,
                person,
                room,
                #[trigger] held[i],
            ) by {
                assert(!places.contains(i));
                if spec_is_missing(m, person, room, held[i]) {
                    lemma_aged_missing(m, now_ms, person, room, held[i]);
                }
            }
        } else {
            assert(places.contains(places[0]));
        }
    }
}

/// HA-9. What the end of an upload does, by what is in the lists before and after.
proof fn lemma_sent_words(m: NotesModel, now_ms: u64, room: u64, to: Seq<u64>, sessions: Seq<u64>)
    requires
        spec_sound(m),
    ensures
        ({
            let after = spec_sent_ahead(m, now_ms, room, to, sessions);
            &&& spec_sound(after)
            &&& spec_sent_in_words(m, now_ms, room, to, sessions, after)
            &&& spec_rooms_last(m, after)
        }),
{
    let after = spec_sent_ahead(m, now_ms, room, to, sessions);
    let aged = spec_aged(m, now_ms);
    let place = aged.went.len() + sessions.len() <= MOST_WENT && m.next < u64::MAX;
    let upload = if place {
        Some(m.next)
    } else {
        None
    };
    lemma_aged(m, now_ms);
    lemma_aged_sound(m, now_ms);
    assert forall|n: Note| #[trigger] spec_stays(m, now_ms, after, n) by {
        lemma_aged_stays(m, now_ms, n);
    }
    if exists|i: int|
        0 <= i < aged.rooms.len() && spec_goes_to(room, to, #[trigger] aged.rooms[i]) {
        lemma_sent_sound(aged, now_ms, room, to, sessions, after);
    }
    lemma_rooms_last(m, now_ms, after.rooms, after);
    assert forall|r: RoomNote| #[trigger] after.rooms.contains(r) implies {
        ||| spec_as_was(m, now_ms, r) && !((r.stage is ToSend || r.stage is Missed) && r.room
            == room && to.contains(r.note))
        ||| {
            &&& r.room == room
            &&& to.contains(r.note)
            &&& spec_was_to_go(m, r)
            &&& r.stage == (RoomStage::Sent { upload, at_ms: now_ms })
        }
    } by {
        let i = choose|i: int| 0 <= i < after.rooms.len() && after.rooms[i] == r;
        let q = aged.rooms[i];
        assert(aged.rooms.contains(q));
        if q != r {
        }
    }
    if place && exists|i: int|
        0 <= i < aged.rooms.len() && spec_goes_to(room, to, #[trigger] aged.rooms[i]) {
        let more = sessions.map_values(|session: u64| Went { upload: m.next, session });
        assert forall|session: u64|
            sessions.contains(session) <==> #[trigger] after.went.contains(
                Went { upload: m.next, session },
            ) by {
            let is = Went { upload: m.next, session };
            if sessions.contains(session) {
                let k = choose|k: int| 0 <= k < sessions.len() && sessions[k] == session;
                assert(after.went[aged.went.len() + k] == is);
            }
            if after.went.contains(is) {
                let k = choose|k: int| 0 <= k < after.went.len() && after.went[k] == is;
                if k < aged.went.len() {
                } else {
                }
            }
        }
    }
}

/// HA-6, HA-7. Noting an upload leaves sound lists sound.
proof fn lemma_sent_sound(
    aged: NotesModel,
    now_ms: u64,
    room: u64,
    to: Seq<u64>,
    sessions: Seq<u64>,
    after: NotesModel,
)
    requires
        spec_sound(aged),
        exists|i: int|
            0 <= i < aged.rooms.len() && spec_goes_to(room, to, #[trigger] aged.rooms[i]),
        ({
            let place = aged.went.len() + sessions.len() <= MOST_WENT && aged.next < u64::MAX;
            let upload = if place {
                Some(aged.next)
            } else {
                None
            };
            after == NotesModel {
                next: if place {
                    (aged.next + 1) as u64
                } else {
                    aged.next
                },
                rooms: spec_marked(aged.rooms, now_ms, room, to, upload),
                went: if place {
                    aged.went + sessions.map_values(
                        |session: u64| Went { upload: aged.next, session },
                    )
                } else {
                    aged.went
                },
                ..aged
            }
        }),
    ensures
        spec_sound(after),
{
    let first = choose|i: int|
        0 <= i < aged.rooms.len() && spec_goes_to(room, to, #[trigger] aged.rooms[i]);
    assert forall|i: int| 0 <= i < after.went.len() implies spec_used(
        after.rooms,
        (#[trigger] after.went[i]).upload,
    ) by {
        if i < aged.went.len() {
            let k = choose|k: int|
                0 <= k < aged.rooms.len() && ((
                #[trigger] aged.rooms[k]).stage matches RoomStage::Sent { upload: Some(is), .. }
                    && is == aged.went[i].upload);
            assert(after.rooms[k] == aged.rooms[k]);
        } else {
            assert(after.rooms[first].stage is Sent);
        }
    }
}

/// HA-7. The lists with one note less stand in order.
proof fn lemma_one_less(m: NotesModel, i: int)
    requires
        spec_ordered(m),
        0 <= i < m.notes.len(),
    ensures
        spec_ordered(NotesModel { notes: m.notes.remove(i), ..m }),
        forall|n: Note| #[trigger]
            m.notes.contains(n) ==> n == m.notes[i] || m.notes.remove(i).contains(n),
{
    let notes = m.notes.remove(i);
    assert forall|n: Note| #[trigger] m.notes.contains(n) implies n == m.notes[i] || notes.contains(
        n,
    ) by {
        let j = choose|j: int| 0 <= j < m.notes.len() && m.notes[j] == n;
        if j != i {
            assert(notes[if j < i {
                j
            } else {
                j - 1
            }] == n);
        }
    }
}

/// HA-7. What making a place leaves: sound lists, and who loses theirs had nothing left to
/// send.
proof fn lemma_place(m: NotesModel)
    requires
        spec_sound(m),
        forall|n: Note| #[trigger] m.notes.contains(n) ==> !spec_finished(m, n),
    ensures
        spec_with_place(m) matches Some(t) ==> {
            &&& spec_sound(t)
            &&& t.next == m.next
            &&& t.notes.len() < 1024
            &&& t.settled.len() <= m.settled.len()
            &&& forall|n: Note| #[trigger] t.notes.contains(n) ==> m.notes.contains(n)
            &&& forall|n: Note| #[trigger]
                m.notes.contains(n) ==> t.notes.contains(n) || m.notes.len() == 1024
                    && !spec_sending(m.rooms, n.key)
            &&& forall|r: RoomNote| #[trigger] t.rooms.contains(r) ==> m.rooms.contains(r)
            &&& forall|r: RoomNote| #[trigger]
                m.rooms.contains(r) && spec_noted(t.notes, r.note) ==> t.rooms.contains(r)
        },
{
    if m.notes.len() >= MOST_NOTES {
        lemma_gives_way(m, m.notes.len() as int);
        if let Some(i) = spec_gives_way(m, m.notes.len() as int) {
            let cut = NotesModel { notes: m.notes.remove(i), ..m };
            lemma_one_less(m, i);
            lemma_tidied(cut);
            lemma_tidied_sound(cut);
        }
    }
}

/// HA-6, HA-7. What an invitation does, by who and what is in the lists before and after.
proof fn lemma_invited_words(
    m: NotesModel,
    now_ms: u64,
    new: Invitation,
    rooms: Seq<ListedRoom>,
    already_in: Seq<u64>,
)
    requires
        spec_sound(m),
    ensures
        ({
            let (after, noted) = spec_invited(m, now_ms, new, rooms, already_in);
            &&& spec_sound(after)
            &&& spec_invited_in_words(m, now_ms, new, rooms, already_in, after, noted)
        }),
{
    let (after, noted) = spec_invited(m, now_ms, new, rooms, already_in);
    let aged = spec_aged(m, now_ms);
    let other = |note: Note| !(note.person == new.person && note.space == new.space);
    let less = NotesModel { notes: aged.notes.filter(other), ..aged };
    let before = spec_tidied(less);
    lemma_aged(m, now_ms);
    lemma_aged_sound(m, now_ms);
    lemma_aged_len(m, now_ms);
    lemma_filter(aged.notes, other);
    lemma_fewer_ordered(aged, other);
    lemma_tidied(less);
    lemma_tidied_sound(less);
    lemma_tidied_len(less);
    assert forall|n: Note| #[trigger] before.notes.contains(n) implies !spec_finished(
        before,
        n,
    ) by {
        lemma_tidied_finished(less, before, n);
    }
    lemma_place(before);
    assert forall|n: Note|
        n.person != new.person || n.space != new.space implies #[trigger] spec_stays(
        m,
        now_ms,
        after,
        n,
    ) || (m.notes.len() == 1024 && noted is Ok && !(spec_sending(m.rooms, n.key) && now_ms
        < n.invited_ms + 604_800_000)) by {
        lemma_aged_stays(m, now_ms, n);
        if aged.notes.contains(n) {
            lemma_aged_finished(m, now_ms, n);
            assert(less.notes.contains(n));
            assert(spec_finished(less, n) == spec_finished(aged, n));
            assert(before.notes.contains(n));
            if noted is Ok {
                let place = spec_with_place(before)->0;
                if place.notes.contains(n) {
                    let i = choose|i: int| 0 <= i < place.notes.len() && place.notes[i] == n;
                    assert(after.notes[i] == n);
                } else if spec_sending(m.rooms, n.key) && now_ms < n.invited_ms + 604_800_000 {
                    lemma_still_sending(m, now_ms, n);
                    let i = choose|i: int|
                        0 <= i < aged.rooms.len() && (#[trigger] aged.rooms[i]).note == n.key
                            && aged.rooms[i].stage is ToSend;
                    let r = aged.rooms[i];
                    assert(aged.rooms.contains(r));
                    lemma_has(before.notes, n);
                    assert(before.rooms.contains(r));
                    let k = choose|k: int| 0 <= k < before.rooms.len() && before.rooms[k] == r;
                    assert(before.rooms[k].note == n.key);
                    assert(spec_sending(before.rooms, n.key));
                }
            }
        }
    }
    if noted is Ok {
        let place = spec_with_place(before)->0;
        lemma_filter(already_in, |room: u64| !rooms.contains(ListedRoom { room, ticked: true }));
        lemma_with_settled(place.settled, new.person, spec_settled_at_once(rooms, already_in));
        lemma_noted_sound(place, new, now_ms, rooms, already_in, after);
        lemma_noted_rooms(place, rooms, after.rooms);
        lemma_with_place(before);
        broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

        assert forall|i: int|
            0 <= i < already_in.len() && !rooms.contains(
                ListedRoom { room: already_in[i], ticked: true },
            ) implies after.settled.contains(
            Settled { person: new.person, room: #[trigger] already_in[i] },
        ) by {
            assert(already_in.contains(already_in[i]));
            assert(spec_settled_at_once(rooms, already_in).contains(already_in[i]));
        }
        assert forall|r: RoomNote| #[trigger] after.rooms.contains(r) implies if r.note == m.next {
            rooms.contains(ListedRoom { room: r.room, ticked: r.stage is ToSend })
        } else {
            spec_as_was(m, now_ms, r)
        } by {
            if r.note != m.next {
                assert(place.rooms.contains(r));
                assert(before.rooms.contains(r));
                assert(aged.rooms.contains(r));
            }
        }
        assert forall|p: Settled| #[trigger] after.settled.contains(p) implies m.settled.contains(p)
            || p.person == new.person && already_in.contains(p.room) && !rooms.contains(
            ListedRoom { room: p.room, ticked: true },
        ) by {
            if place.settled.contains(p) {
                assert(before.settled.contains(p));
                assert(aged.settled.contains(p));
            }
        }
    }
}

/// HA-3. A room of a lasting note that is to go within its seven days still is.
proof fn lemma_still_sending(m: NotesModel, now_ms: u64, n: Note)
    requires
        spec_sound(m),
        spec_aged(m, now_ms).notes.contains(n),
        spec_sending(m.rooms, n.key),
        now_ms < n.invited_ms + 604_800_000,
    ensures
        spec_sending(spec_aged(m, now_ms).rooms, n.key),
{
    let aged = spec_aged(m, now_ms);
    let late = spec_missed(m, now_ms);
    lemma_aged(m, now_ms);
    let i = choose|i: int|
        0 <= i < m.rooms.len() && (#[trigger] m.rooms[i]).note == n.key
            && m.rooms[i].stage is ToSend;
    assert(aged.rooms.contains(late[i]));
    let k = choose|k: int| 0 <= k < aged.rooms.len() && aged.rooms[k] == late[i];
}

/// HA-6. Which rooms the lists have with those of an invitation.
proof fn lemma_noted_rooms(place: NotesModel, rooms: Seq<ListedRoom>, after: Seq<RoomNote>)
    requires
        spec_sound(place),
        after == place.rooms + rooms.map_values(
            |room: ListedRoom|
                RoomNote {
                    note: place.next,
                    room: room.room,
                    stage: if room.ticked {
                        RoomStage::ToSend
                    } else {
                        RoomStage::NotTicked
                    },
                },
        ),
    ensures
        forall|i: int|
            0 <= i < rooms.len() ==> after.contains(
                RoomNote {
                    note: place.next,
                    room: (#[trigger] rooms[i]).room,
                    stage: if rooms[i].ticked {
                        RoomStage::ToSend
                    } else {
                        RoomStage::NotTicked
                    },
                },
            ),
        forall|r: RoomNote| #[trigger]
            after.contains(r) ==> if r.note == place.next {
                rooms.contains(ListedRoom { room: r.room, ticked: r.stage is ToSend })
            } else {
                place.rooms.contains(r)
            },
{
    let n = place.rooms.len();
    assert forall|i: int| 0 <= i < rooms.len() implies after.contains(
        RoomNote {
            note: place.next,
            room: (#[trigger] rooms[i]).room,
            stage: if rooms[i].ticked {
                RoomStage::ToSend
            } else {
                RoomStage::NotTicked
            },
        },
    ) by {
        assert(after.contains(after[n + i]));
    }
}

/// HA-6, HA-7. A new note leaves sound lists sound.
proof fn lemma_noted_sound(
    place: NotesModel,
    new: Invitation,
    now_ms: u64,
    rooms: Seq<ListedRoom>,
    already_in: Seq<u64>,
    after: NotesModel,
)
    requires
        spec_sound(place),
        place.next < u64::MAX,
        place.notes.len() < 1024,
        rooms.len() <= 200,
        !spec_twice(rooms),
        place.settled.len() + already_in.len() <= 65_536,
        forall|n: Note| #[trigger]
            place.notes.contains(n) ==> !(n.person == new.person && n.space == new.space),
        after == (NotesModel {
            next: (place.next + 1) as u64,
            notes: place.notes.push(
                Note {
                    key: place.next,
                    person: new.person,
                    space: new.space,
                    identity: new.identity,
                    after_join: new.after_join,
                    invited_ms: now_ms,
                    joined: false,
                },
            ),
            rooms: place.rooms + rooms.map_values(
                |room: ListedRoom|
                    RoomNote {
                        note: place.next,
                        room: room.room,
                        stage: if room.ticked {
                            RoomStage::ToSend
                        } else {
                            RoomStage::NotTicked
                        },
                    },
            ),
            settled: spec_with_settled(
                place.settled,
                new.person,
                spec_settled_at_once(rooms, already_in),
            ),
            went: place.went,
        }),
    ensures
        spec_sound(after),
{
    let n = place.rooms.len();
    lemma_with_settled(place.settled, new.person, spec_settled_at_once(rooms, already_in));
    assert forall|i: int| 0 <= i < place.notes.len() implies #[trigger] after.notes[i]
        == place.notes[i] && !(place.notes[i].person == new.person && place.notes[i].space
        == new.space) by {
        assert(place.notes.contains(place.notes[i]));
    }
    assert forall|i: int| 0 <= i < after.rooms.len() implies spec_noted(
        after.notes,
        (#[trigger] after.rooms[i]).note,
    ) by {
        if i < n {
            let k = choose|k: int|
                0 <= k < place.notes.len() && (#[trigger] place.notes[k]).key
                    == place.rooms[i].note;
            assert(after.notes[k].key == after.rooms[i].note);
        } else {
        }
    }
    assert forall|i: int| 0 <= i < after.settled.len() implies spec_known(
        after.notes,
        (#[trigger] after.settled[i]).person,
    ) by {
        let p = after.settled[i];
        assert(after.settled.contains(p));
        if place.settled.contains(p) {
            let k = choose|k: int| 0 <= k < place.settled.len() && place.settled[k] == p;
            let j = choose|j: int|
                0 <= j < place.notes.len() && (#[trigger] place.notes[j]).person == p.person;
            assert(after.notes[j].person == p.person);
        } else {
            assert(after.notes[place.notes.len() as int].person == p.person);
        }
    }
    assert forall|i: int| 0 <= i < after.went.len() implies spec_used(
        after.rooms,
        (#[trigger] after.went[i]).upload,
    ) by {
        let k = choose|k: int|
            0 <= k < place.rooms.len() && ((
            #[trigger] place.rooms[k]).stage matches RoomStage::Sent { upload: Some(is), .. } && is
                == place.went[i].upload);
        assert(after.rooms[k] == place.rooms[k]);
    }
}

/// HA-10. Whether exactly these of the runs of a room went to a person, and no upload
/// whose sessions are not noted did.
spec fn spec_got(m: NotesModel, person: u64, room: u64, runs: Seq<Run>, which: Seq<bool>) -> bool {
    &&& !spec_had(m, person, room, None)
    &&& which.len() == runs.len()
    &&& forall|r: int|
        0 <= r < runs.len() ==> which[r] == spec_had(
            m,
            person,
            room,
            Some((#[trigger] runs[r]).upload),
        )
}

/// HA-13. Whether what is kept is the answer for everybody who got the same.
spec fn spec_counted(
    m: NotesModel,
    room: u64,
    held: Seq<Held>,
    runs: Seq<Run>,
    last: Option<Counted>,
) -> bool {
    last matches Some(counted) ==> forall|person: u64| #[trigger]
        spec_got(m, person, room, runs, counted.which@) ==> spec_missing(
            m,
            person,
            room,
            held,
        ).len() == counted.sessions
}

/// HA-10. For everybody who got the same, the same is missing.
proof fn lemma_got_the_same(
    m: NotesModel,
    room: u64,
    held: Seq<Held>,
    runs: Seq<Run>,
    here: Seq<RoomNote>,
    which: Seq<bool>,
)
    requires
        here == m.rooms.filter(|of: RoomNote| of.room == room),
        spec_runs(runs, m.went, |upload: u64| spec_used(here, upload)),
    ensures
        forall|one: u64, other: u64| #[trigger]
            spec_got(m, one, room, runs, which) && #[trigger] spec_got(m, other, room, runs, which)
                ==> spec_missing(m, one, room, held) == spec_missing(m, other, room, held),
{
    assert forall|one: u64, other: u64| #[trigger]
        spec_got(m, one, room, runs, which) && #[trigger] spec_got(
            m,
            other,
            room,
            runs,
            which,
        ) implies spec_missing(m, one, room, held) == spec_missing(m, other, room, held) by {
        lemma_got_as_much(m, one, other, room, held, runs, here, which);
        lemma_got_as_much(m, other, one, room, held, runs, here, which);
        lemma_same_missing(m, one, other, room, held);
    }
}

/// HA-10. What is missing for one is missing for another who got the same.
proof fn lemma_got_as_much(
    m: NotesModel,
    one: u64,
    other: u64,
    room: u64,
    held: Seq<Held>,
    runs: Seq<Run>,
    here: Seq<RoomNote>,
    which: Seq<bool>,
)
    requires
        here == m.rooms.filter(|of: RoomNote| of.room == room),
        spec_runs(runs, m.went, |upload: u64| spec_used(here, upload)),
        spec_got(m, one, room, runs, which),
        spec_got(m, other, room, runs, which),
    ensures
        forall|i: int|
            0 <= i < held.len() && spec_is_missing(m, one, room, #[trigger] held[i])
                ==> spec_is_missing(m, other, room, held[i]),
{
    lemma_filter(m.rooms, |of: RoomNote| of.room == room);
    assert forall|i: int|
        0 <= i < held.len() && spec_is_missing(
            m,
            one,
            room,
            #[trigger] held[i],
        ) implies spec_is_missing(m, other, room, held[i]) by {
        assert forall|k: int|
            0 <= k < m.went.len() && (#[trigger] m.went[k]).session
                == held[i].session implies !spec_had(m, other, room, Some(m.went[k].upload)) by {
            let upload = m.went[k].upload;
            if spec_had(m, other, room, Some(upload)) {
                let j = choose|j: int|
                    {
                        &&& 0 <= j < m.rooms.len()
                        &&& (#[trigger] m.rooms[j]).room == room
                        &&& m.rooms[j].stage matches RoomStage::Sent { upload: is, .. } && is
                            == Some(upload)
                        &&& spec_note_of(m.notes, m.rooms[j].note, other)
                    };
                assert(m.rooms.contains(m.rooms[j]));
                assert(here.contains(m.rooms[j]));
                let h = choose|h: int| 0 <= h < here.len() && here[h] == m.rooms[j];
                assert(here[h].stage is Sent);
                assert(spec_used(here, upload));
                assert(spec_in_a_run(runs, k));
                let r = choose|r: int|
                    0 <= r < runs.len() && (#[trigger] runs[r]).from <= k < runs[r].to;
                assert(spec_run_of(runs[r], m.went));
                assert(runs[r].upload == upload);
                assert(which[r]);
            }
        }
    }
}

/// HA-10. Where the same sessions are missing, their places are the same.
proof fn lemma_same_missing(m: NotesModel, one: u64, other: u64, room: u64, held: Seq<Held>)
    requires
        forall|i: int|
            0 <= i < held.len() ==> spec_is_missing(m, one, room, #[trigger] held[i])
                == spec_is_missing(m, other, room, held[i]),
    ensures
        spec_missing(m, one, room, held) == spec_missing(m, other, room, held),
    decreases held.len(),
{
    if held.len() > 0 {
        let fewer = held.drop_last();
        assert forall|i: int| 0 <= i < fewer.len() implies spec_is_missing(
            m,
            one,
            room,
            #[trigger] fewer[i],
        ) == spec_is_missing(m, other, room, fewer[i]) by {
            assert(fewer[i] == held[i]);
        }
        lemma_same_missing(m, one, other, room, fewer);
        assert(held.last() == held[held.len() - 1]);
    }
}

} // verus!
