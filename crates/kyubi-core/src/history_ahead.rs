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
use crate::history_share::{
    HeldSession, HistoryVisibility, KnownAs, Offer, OfferFacts, PersonIdentity, ShareFacts,
    SharePermit, ShareRefusal, TheirDevice,
};
#[cfg(verus_only)]
use crate::history_share::{
    OfferPhase, OwnSigning, SenderDevice, ShareYes, spec_rank, spec_stands,
};
use crate::key_verification::PartyKind;
use crate::membership::JoinRule;
use crate::person::SendTo;
use crate::room_list::Membership;
use vstd::prelude::*;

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
    let _ = (space, rooms);
    InviteList { rooms: Vec::new(), left_out: 0 }
}

// ---------------------------------------------------------------------------
// The notes.
// ---------------------------------------------------------------------------
/// What the user chose on the invitation for the messages that come between the
/// sharing and the day the person joins a ticked room
/// (`encryption.share_after_join`).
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
        let _ = (self.identity, self.occasion, notes, now_ms, key, identity, send_to, device);
        false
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
        let lists = saved;
        let _ = &lists;
        None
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
        let _ = (&self.lists, now_ms, new, rooms, already_in);
        Err(NotNoted::Full)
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
        let _ = (&self.lists, now_ms, room, to, sessions);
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
        let _ = (&self.lists, now_ms, person, room, held);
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
        let _ = (&self.lists, now_ms, input);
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
        let _ = (&self.lists, now_ms, note, occasion, facts, door, devices);
        AheadAnswer::Refused(AheadRefusal::NoNote)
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
        let _ = (&self.lists, person, room, held);
        Vec::new()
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
        let _ = (&self.lists, now_ms, now, people, held);
        Vec::new()
    }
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
    let _ = (offer, facts, door, accepted);
    Unasked::Ask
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

} // verus!
