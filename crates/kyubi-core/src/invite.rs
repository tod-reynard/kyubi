// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Pending invites: what an account does with an invite from the user's
//! command to its outcome, and with one that failed (Q70, D46).
//!
//! Component 24 of [verification.md](../../../docs/verification.md),
//! properties IV-1 to IV-10. An invite shares the room's history first
//! (MSC4268). When the share or the invite request fails, no invite was
//! sent, and kyubi does nothing until the user picks one of two actions:
//! retry, which shares again, or invite without history. Only that second
//! choice ever sends an invite without the share.
//!
//! The account actor in `kyubi-matrix` keeps one [`PendingInvites`]. It turns
//! each of the user's three commands and each finished send into an
//! [`InviteInput`], calls [`step`], keeps the state it gets back and carries
//! out the [`InviteAction`], if there is one. It decides nothing itself (D15,
//! D18). For each `Send` it feeds exactly one `Outcome` with that key, also
//! when it could not start the send.
//!
//! What each input gets, by where the invite it names stands:
//!
//! | Input | no such invite | in flight | failed |
//! |---|---|---|---|
//! | `UserInvite` | a new invite, in flight: `Send` with the next key, sharing; `OutOfKeys` when no key is left | | |
//! | `UserRetry` | nothing | nothing | in flight again: `Send`, sharing |
//! | `UserWithoutHistory` | nothing | nothing | in flight again: `Send`, not sharing |
//! | `Outcome`, sent | nothing | the invite is forgotten | nothing |
//! | `Outcome`, not sent | nothing | failed: `ReportFailed` | nothing |
//!
//! A room and a user are the shell's interned keys, never a Matrix
//! identifier. An invite's key is a counter's value, so no key names two
//! invites.
use vstd::prelude::*;

verus! {

/// IV-10. The state is well formed: every pending invite's key is below the
/// counter, so the next key names no invite.
pub closed spec fn invites_ok(s: InvitesModel) -> bool {
    forall|key: u64| #[trigger] s.pending.dom().contains(key) ==> key < s.next
}

/// The state of an account that has invited no one: nothing is pending and
/// the first key is 0.
pub closed spec fn spec_empty() -> InvitesModel {
    InvitesModel { next: 0, pending: IMap::empty() }
}

/// Whether `key` names an invite whose send has not reported its outcome.
pub closed spec fn spec_in_flight(s: InvitesModel, key: u64) -> bool {
    s.pending.dom().contains(key) && s.pending[key].phase is InFlight
}

/// Whether `key` names an invite that failed and waits for the user's choice.
pub closed spec fn spec_failed(s: InvitesModel, key: u64) -> bool {
    s.pending.dom().contains(key) && s.pending[key].phase is Failed
}

/// IV-1. A new invite: it takes the next key, is in flight, and is sent with
/// the room's history shared. When the counter has no key left, nothing is
/// sent and the answer says so.
pub closed spec fn spec_invite(s: InvitesModel, room: u64, user: u64) -> (
    InvitesModel,
    Option<InviteAction>,
) {
    if s.next < u64::MAX {
        (
            InvitesModel {
                next: (s.next + 1) as u64,
                pending: s.pending.insert(
                    s.next,
                    PendingInvite { room, user, phase: InvitePhase::InFlight },
                ),
            },
            Some(InviteAction::Send { key: s.next, room, user, share: true }),
        )
    } else {
        (s, Some(InviteAction::OutOfKeys))
    }
}

/// IV-3. The user's choice for a failed invite: it is in flight again and is
/// sent to the same room and user, with the share (`share`, a retry) or
/// without it. A key that names no failed invite gets nothing.
pub closed spec fn spec_again(s: InvitesModel, key: u64, share: bool) -> (
    InvitesModel,
    Option<InviteAction>,
) {
    if spec_failed(s, key) {
        let room = s.pending[key].room;
        let user = s.pending[key].user;
        (
            InvitesModel {
                next: s.next,
                pending: s.pending.insert(
                    key,
                    PendingInvite { room, user, phase: InvitePhase::InFlight },
                ),
            },
            Some(InviteAction::Send { key, room, user, share }),
        )
    } else {
        (s, None)
    }
}

/// IV-4 to IV-6. The outcome of a send: an invite that was sent is forgotten,
/// and one that was not is kept as failed, with its room and user, and
/// reported. A key that names no invite in flight gets nothing.
pub closed spec fn spec_outcome(s: InvitesModel, key: u64, ok: bool) -> (
    InvitesModel,
    Option<InviteAction>,
) {
    if spec_in_flight(s, key) {
        if ok {
            (InvitesModel { next: s.next, pending: s.pending.remove(key) }, None)
        } else {
            let room = s.pending[key].room;
            let user = s.pending[key].user;
            (
                InvitesModel {
                    next: s.next,
                    pending: s.pending.insert(
                        key,
                        PendingInvite { room, user, phase: InvitePhase::Failed },
                    ),
                },
                Some(InviteAction::ReportFailed { key, room, user }),
            )
        }
    } else {
        (s, None)
    }
}

/// IV-1 to IV-6. The whole rule: the next state and the action, if any, of
/// one input.
pub closed spec fn spec_step(s: InvitesModel, input: InviteInput) -> (
    InvitesModel,
    Option<InviteAction>,
) {
    match input {
        InviteInput::UserInvite { room, user } => spec_invite(s, room, user),
        InviteInput::UserRetry { key } => spec_again(s, key, true),
        InviteInput::UserWithoutHistory { key } => spec_again(s, key, false),
        InviteInput::Outcome { key, ok } => spec_outcome(s, key, ok),
    }
}

/// The state after a run of inputs from `s`, each answered by [`spec_step`].
pub closed spec fn spec_run(s: InvitesModel, inputs: Seq<InviteInput>) -> InvitesModel
    decreases inputs.len(),
{
    if inputs.len() == 0 {
        s
    } else {
        spec_step(spec_run(s, inputs.drop_last()), inputs.last()).0
    }
}

/// The action the `i`-th input of a run from `s` gets.
pub closed spec fn spec_action_at(s: InvitesModel, inputs: Seq<InviteInput>, i: int) -> Option<
    InviteAction,
> {
    spec_step(spec_run(s, inputs.take(i)), inputs[i]).1
}

/// The invite an action concerns: the key, the room and the user of a `Send`
/// or a `ReportFailed`. No action and `OutOfKeys` concern none.
pub closed spec fn spec_target(action: Option<InviteAction>) -> Option<(u64, u64, u64)> {
    match action {
        Some(InviteAction::Send { key, room, user, .. }) => Some((key, room, user)),
        Some(InviteAction::ReportFailed { key, room, user }) => Some((key, room, user)),
        _ => None,
    }
}

/// Whether an action concerns the invite `key`.
pub closed spec fn spec_concerns(action: Option<InviteAction>, key: u64) -> bool {
    spec_target(action) matches Some(target) && target.0 == key
}

/// IV-7. Whether input `i` of a run from `s` is a failed outcome of the
/// invite `key` that was reported: an `Outcome` for that key that says the
/// invite was not sent, answered with `ReportFailed` for it.
pub closed spec fn spec_reported_failed_at(
    s: InvitesModel,
    inputs: Seq<InviteInput>,
    key: u64,
    i: int,
) -> bool {
    &&& 0 <= i < inputs.len()
    &&& inputs[i] == (InviteInput::Outcome { key, ok: false })
    &&& spec_action_at(s, inputs, i) is Some
    &&& spec_action_at(s, inputs, i)->0 is ReportFailed
    &&& spec_concerns(spec_action_at(s, inputs, i), key)
}

/// Whether input `i` of a run from `s` is the failed outcome of the invite
/// `key`, reported as such, with no action that concerns that invite after
/// it.
spec fn failed_since(s: InvitesModel, inputs: Seq<InviteInput>, key: u64, i: int) -> bool {
    &&& spec_reported_failed_at(s, inputs, key, i)
    &&& forall|m: int|
        i < m < inputs.len() ==> !spec_concerns(#[trigger] spec_action_at(s, inputs, m), key)
}

/// Whether an entry of the state has the key `key`.
spec fn has_key(entries: Seq<Entry>, key: u64) -> bool {
    exists|i: int| 0 <= i < entries.len() && (#[trigger] entries[i]).key == key
}

/// An index of the entry with the key `key`, when there is one.
spec fn index_of(entries: Seq<Entry>, key: u64) -> int {
    choose|i: int| 0 <= i < entries.len() && (#[trigger] entries[i]).key == key
}

/// The pending invites a list of entries stands for, by key.
spec fn spec_map(entries: Seq<Entry>) -> IMap<u64, PendingInvite> {
    IMap::new(|key: u64| has_key(entries, key), |key: u64| entries[index_of(entries, key)].invite)
}

/// No two entries have the same key.
spec fn distinct(entries: Seq<Entry>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < entries.len() ==> (#[trigger] entries[i]).key != (#[trigger] entries[j]).key
}

/// The entries are well formed: their keys differ and lie below the counter.
spec fn entries_ok(entries: Seq<Entry>, next: u64) -> bool {
    &&& distinct(entries)
    &&& forall|i: int| 0 <= i < entries.len() ==> (#[trigger] entries[i]).key < next
}

/// The pending invites as the rule sees them.
pub ghost struct InvitesModel {
    /// The key the next new invite takes.
    pub next: u64,
    /// The invites that are in flight or failed, by key.
    pub pending: IMap<u64, PendingInvite>,
}

/// Where a pending invite stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InvitePhase {
    /// A send was ordered and has not reported its outcome.
    InFlight,
    /// The last send failed, so no invite went out. The invite waits for the
    /// user's choice: retry, or invite without history (Q70).
    Failed,
}

/// One invite that is in flight or failed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PendingInvite {
    /// The room, as the shell's interned key.
    pub room: u64,
    /// Whom the invite is for, as the shell's interned key.
    pub user: u64,
    /// Where the invite stands.
    pub phase: InvitePhase,
}

/// What happened: one of the user's three commands, or the end of a send.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InviteInput {
    /// The user invites `user` to `room`.
    UserInvite {
        /// The room, as the shell's interned key.
        room: u64,
        /// Whom to invite, as the shell's interned key.
        user: u64,
    },
    /// The user retries a failed invite, sharing history again.
    UserRetry {
        /// The failed invite.
        key: u64,
    },
    /// The user sends a failed invite without sharing history.
    UserWithoutHistory {
        /// The failed invite.
        key: u64,
    },
    /// A send the shell was told to make has ended.
    Outcome {
        /// The invite of the `Send`.
        key: u64,
        /// Whether the invite was sent. It is not when the history share, the
        /// invite request or anything before them failed.
        ok: bool,
    },
}

/// What the shell must do.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InviteAction {
    /// Send the invite, and feed its outcome under the same key.
    Send {
        /// The invite.
        key: u64,
        /// The room.
        room: u64,
        /// Whom to invite.
        user: u64,
        /// Whether to share the room's history first (MSC4268). Unset only
        /// for the user's choice to invite without history.
        share: bool,
    },
    /// Tell the user that the invite failed and was not sent, and offer the
    /// two actions: retry, and invite without history.
    ReportFailed {
        /// The invite, for `UserRetry` and `UserWithoutHistory`.
        key: u64,
        /// Its room.
        room: u64,
        /// Whom it was for.
        user: u64,
    },
    /// No key is left for a new invite. Nothing was sent and nothing is
    /// pending for it: answer the command with an error.
    OutOfKeys,
}

/// One pending invite with its key.
#[derive(Clone, Copy)]
struct Entry {
    key: u64,
    invite: PendingInvite,
}

/// An account's pending invites between two inputs. Only
/// [`PendingInvites::empty`] and [`step`] make one.
pub struct PendingInvites {
    /// The key the next new invite takes.
    next: u64,
    /// The invites in flight or failed, in the order of their keys.
    entries: Vec<Entry>,
}

impl View for PendingInvites {
    type V = InvitesModel;

    closed spec fn view(&self) -> InvitesModel {
        InvitesModel { next: self.next, pending: spec_map(self.entries@) }
    }
}

impl PendingInvites {
    /// IV-8, IV-10. The state is well formed: no two invites share a key, and
    /// every key is below the counter.
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        entries_ok(self.entries@, self.next)
    }

    /// The state of an account that has invited no one.
    pub fn empty() -> (s: PendingInvites)
        ensures
            s@ == spec_empty(),
            invites_ok(s@),
            s@.next == 0,
            s@.pending == IMap::<u64, PendingInvite>::empty(),
    {
        let s = PendingInvites { next: 0, entries: Vec::new() };
        proof {
            assert(s@.pending =~= IMap::<u64, PendingInvite>::empty());
        }
        s
    }

    /// The invite `key` names, if it is in flight or failed.
    #[expect(
        clippy::manual_map,
        reason = "a closure would need a contract of its own for the index's bound"
    )]
    pub fn get(&self, key: u64) -> (found: Option<PendingInvite>)
        ensures
            found == (if self@.pending.dom().contains(key) {
                Some(self@.pending[key])
            } else {
                None
            }),
            found is Some ==> key < self@.next,
    {
        proof {
            use_type_invariant(self);
        }
        let entries = self.entries.as_slice();
        match find(entries, key) {
            Some(at) => Some(entries[at].invite),
            None => None,
        }
    }

    /// IV-8. The key the next new invite takes. Every pending invite's key is
    /// below it.
    pub fn next_key(&self) -> (next: u64)
        ensures
            next == self@.next,
            invites_ok(self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.next
    }

    /// A copy of the state.
    fn copy(&self) -> (copy: PendingInvites)
        ensures
            copy@ == self@,
    {
        proof {
            use_type_invariant(self);
        }
        PendingInvites { next: self.next, entries: copied(self.entries.as_slice()) }
    }
}

/// The index of the entry with the key `key`, if there is one.
fn find(entries: &[Entry], key: u64) -> (found: Option<usize>)
    ensures
        match found {
            Some(at) => at < entries@.len() && entries@[at as int].key == key,
            None => forall|i: int| 0 <= i < entries@.len() ==> (#[trigger] entries@[i]).key != key,
        },
{
    let mut at: usize = 0;
    while at < entries.len()
        invariant
            at <= entries@.len(),
            forall|i: int| 0 <= i < at ==> (#[trigger] entries@[i]).key != key,
        decreases entries@.len() - at,
    {
        if entries[at].key == key {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// A copy of a list of entries.
fn copied(entries: &[Entry]) -> (copy: Vec<Entry>)
    ensures
        copy@ == entries@,
{
    let mut copy: Vec<Entry> = Vec::new();
    let mut at: usize = 0;
    while at < entries.len()
        invariant
            at <= entries@.len(),
            copy@ == entries@.subrange(0, at as int),
        decreases entries@.len() - at,
    {
        copy.push(entries[at]);
        at += 1;
    }
    copy
}

/// The entries without the one at `at`.
fn without(entries: &[Entry], at: usize) -> (rest: Vec<Entry>)
    requires
        at < entries@.len(),
    ensures
        rest@ == entries@.remove(at as int),
{
    let mut rest: Vec<Entry> = Vec::new();
    let mut i: usize = 0;
    while i < entries.len()
        invariant
            at < entries@.len(),
            i <= entries@.len(),
            rest@.len() == (if i <= at {
                i as int
            } else {
                i - 1
            }),
            forall|j: int|
                0 <= j < rest@.len() ==> #[trigger] rest@[j] == entries@[if j < at {
                    j
                } else {
                    j + 1
                }],
        decreases entries@.len() - i,
    {
        if i != at {
            rest.push(entries[i]);
        }
        i += 1;
    }
    rest
}

/// The entries with the one at `at` replaced by `entry`.
fn replaced(entries: &[Entry], at: usize, entry: Entry) -> (list: Vec<Entry>)
    requires
        at < entries@.len(),
    ensures
        list@ == entries@.update(at as int, entry),
{
    let mut list: Vec<Entry> = Vec::new();
    let mut i: usize = 0;
    while i < entries.len()
        invariant
            at < entries@.len(),
            i <= entries@.len(),
            list@.len() == i,
            forall|j: int|
                0 <= j < i ==> #[trigger] list@[j] == (if j == at {
                    entry
                } else {
                    entries@[j]
                }),
        decreases entries@.len() - i,
    {
        if i == at {
            list.push(entry);
        } else {
            list.push(entries[i]);
        }
        i += 1;
    }
    list
}

/// A new invite (IV-1).
fn invite(pending: &PendingInvites, room: u64, user: u64) -> (r: (
    PendingInvites,
    Option<InviteAction>,
))
    ensures
        r.0@ == spec_invite(pending@, room, user).0,
        r.1 == spec_invite(pending@, room, user).1,
{
    proof {
        use_type_invariant(pending);
    }
    if pending.next < u64::MAX {
        let key = pending.next;
        let entry = Entry {
            key,
            invite: PendingInvite { room, user, phase: InvitePhase::InFlight },
        };
        let mut entries = copied(pending.entries.as_slice());
        entries.push(entry);
        proof {
            lemma_map_push(pending.entries@, entry);
        }
        (
            PendingInvites { next: key + 1, entries },
            Some(InviteAction::Send { key, room, user, share: true }),
        )
    } else {
        (pending.copy(), Some(InviteAction::OutOfKeys))
    }
}

/// The user's choice for a failed invite (IV-3).
fn again(pending: &PendingInvites, key: u64, share: bool) -> (r: (
    PendingInvites,
    Option<InviteAction>,
))
    ensures
        r.0@ == spec_again(pending@, key, share).0,
        r.1 == spec_again(pending@, key, share).1,
{
    proof {
        use_type_invariant(pending);
    }
    let entries = pending.entries.as_slice();
    match find(entries, key) {
        Some(at) => {
            let found = entries[at].invite;
            if matches!(found.phase, InvitePhase::Failed) {
                let entry = Entry {
                    key,
                    invite: PendingInvite {
                        room: found.room,
                        user: found.user,
                        phase: InvitePhase::InFlight,
                    },
                };
                proof {
                    lemma_map_update(entries@, at as int, entry);
                }
                (
                    PendingInvites { next: pending.next, entries: replaced(entries, at, entry) },
                    Some(InviteAction::Send { key, room: found.room, user: found.user, share }),
                )
            } else {
                (pending.copy(), None)
            }
        },
        None => (pending.copy(), None),
    }
}

/// The outcome of a send (IV-4 to IV-6).
fn outcome(pending: &PendingInvites, key: u64, ok: bool) -> (r: (
    PendingInvites,
    Option<InviteAction>,
))
    ensures
        r.0@ == spec_outcome(pending@, key, ok).0,
        r.1 == spec_outcome(pending@, key, ok).1,
{
    proof {
        use_type_invariant(pending);
    }
    let entries = pending.entries.as_slice();
    match find(entries, key) {
        Some(at) => {
            let found = entries[at].invite;
            if matches!(found.phase, InvitePhase::InFlight) {
                if ok {
                    proof {
                        lemma_map_remove(entries@, at as int);
                    }
                    (PendingInvites { next: pending.next, entries: without(entries, at) }, None)
                } else {
                    let entry = Entry {
                        key,
                        invite: PendingInvite {
                            room: found.room,
                            user: found.user,
                            phase: InvitePhase::Failed,
                        },
                    };
                    proof {
                        lemma_map_update(entries@, at as int, entry);
                    }
                    (
                        PendingInvites {
                            next: pending.next,
                            entries: replaced(entries, at, entry),
                        },
                        Some(
                            InviteAction::ReportFailed { key, room: found.room, user: found.user },
                        ),
                    )
                }
            } else {
                (pending.copy(), None)
            }
        },
        None => (pending.copy(), None),
    }
}

/// Decides what the account does about one input: the state to keep and the
/// action to carry out, if there is one.
///
/// - IV-1: `UserInvite` takes the next key, puts the invite in flight and
///   gets `Send` with `share` set. With no key left it gets `OutOfKeys` and
///   changes nothing.
/// - IV-2: a `Send` answers only one of the user's three inputs, and names
///   that input's invite. An `Outcome` never gets one, so nothing is sent
///   again on its own.
/// - IV-3: `UserRetry` and `UserWithoutHistory` act on a failed invite only.
///   It is in flight again and gets `Send` for the room and user it had,
///   with `share` set for a retry and unset without history. On any other
///   key they change nothing and get no action.
/// - IV-4: a failed `Outcome` for an invite in flight keeps it, failed, with
///   its room and user, and gets `ReportFailed` for them.
/// - IV-5: a successful `Outcome` for an invite in flight removes that
///   invite and nothing else, and gets no action.
/// - IV-6: an `Outcome` for a key that names no invite in flight changes
///   nothing and gets no action.
/// - IV-7: a `Send` with `share` unset answers only `UserWithoutHistory` on
///   a failed invite.
/// - IV-8: the counter never goes back, and a new invite's key is the
///   counter's value, which no pending invite has.
/// - IV-10: the function has no precondition, never panics, its answer
///   depends only on its arguments, and the state it returns is well formed.
pub fn step(pending: &PendingInvites, input: InviteInput) -> (r: (
    PendingInvites,
    Option<InviteAction>,
))
    ensures
        r.0@ == spec_step(pending@, input).0,
        r.1 == spec_step(pending@, input).1,
        // IV-10. The state is well formed before and after.
        invites_ok(pending@),
        invites_ok(r.0@),
        // IV-8. The counter never goes back, and only a new invite moves it.
        r.0@.next >= pending@.next,
        !(input is UserInvite) ==> r.0@.next == pending@.next,
        // IV-1. A new invite takes the next key, which no pending invite has,
        // is in flight and is sent with the share. With no key left, nothing
        // changes and nothing is sent.
        input matches InviteInput::UserInvite { room, user } ==> (if pending@.next < u64::MAX {
            &&& r.1 == Some(InviteAction::Send { key: pending@.next, room, user, share: true })
            &&& r.0@.next == pending@.next + 1
            &&& !pending@.pending.dom().contains(pending@.next)
            &&& r.0@.pending == pending@.pending.insert(
                pending@.next,
                PendingInvite { room, user, phase: InvitePhase::InFlight },
            )
        } else {
            r.1 == Some(InviteAction::OutOfKeys) && r.0@ == pending@
        }),
        // IV-3. A retry acts on a failed invite only, and shares.
        input matches InviteInput::UserRetry { key } ==> (if spec_failed(pending@, key) {
            &&& r.1 == Some(
                InviteAction::Send {
                    key,
                    room: pending@.pending[key].room,
                    user: pending@.pending[key].user,
                    share: true,
                },
            )
            &&& r.0@.pending == pending@.pending.insert(
                key,
                PendingInvite {
                    room: pending@.pending[key].room,
                    user: pending@.pending[key].user,
                    phase: InvitePhase::InFlight,
                },
            )
        } else {
            r.1 is None && r.0@ == pending@
        }),
        // IV-3. So does an invite without history, and does not share.
        input matches InviteInput::UserWithoutHistory { key } ==> (if spec_failed(pending@, key) {
            &&& r.1 == Some(
                InviteAction::Send {
                    key,
                    room: pending@.pending[key].room,
                    user: pending@.pending[key].user,
                    share: false,
                },
            )
            &&& r.0@.pending == pending@.pending.insert(
                key,
                PendingInvite {
                    room: pending@.pending[key].room,
                    user: pending@.pending[key].user,
                    phase: InvitePhase::InFlight,
                },
            )
        } else {
            r.1 is None && r.0@ == pending@
        }),
        // IV-4 to IV-6. An outcome acts on an invite in flight only. A sent
        // invite is forgotten, and no other is. One that was not sent is
        // kept, failed, with its room and user, and reported.
        input matches InviteInput::Outcome { key, ok } ==> (if spec_in_flight(pending@, key) {
            if ok {
                r.1 is None && r.0@.pending == pending@.pending.remove(key)
            } else {
                &&& r.1 == Some(
                    InviteAction::ReportFailed {
                        key,
                        room: pending@.pending[key].room,
                        user: pending@.pending[key].user,
                    },
                )
                &&& r.0@.pending == pending@.pending.insert(
                    key,
                    PendingInvite {
                        room: pending@.pending[key].room,
                        user: pending@.pending[key].user,
                        phase: InvitePhase::Failed,
                    },
                )
            }
        } else {
            r.1 is None && r.0@ == pending@
        }),
        // IV-2. No send without the user's input in the same step.
        r.1 matches Some(InviteAction::Send { key, .. }) ==> {
            ||| input is UserInvite && key == pending@.next
            ||| input == InviteInput::UserRetry { key }
            ||| input == InviteInput::UserWithoutHistory { key }
        },
        // IV-7. An invite goes out without the share only by the user's
        // choice for an invite that failed.
        r.1 matches Some(InviteAction::Send { key, share, .. }) ==> (!share ==> input == (
        InviteInput::UserWithoutHistory { key }) && spec_failed(pending@, key)),
        // IV-2, IV-8. The invite that is sent is in flight afterwards, for
        // the room and the user of the send.
        r.1 matches Some(InviteAction::Send { key, room, user, .. })
            ==> r.0@.pending.dom().contains(key) && r.0@.pending[key] == (PendingInvite {
            room,
            user,
            phase: InvitePhase::InFlight,
        }),
{
    proof {
        use_type_invariant(pending);
    }
    match input {
        InviteInput::UserInvite { room, user } => invite(pending, room, user),
        InviteInput::UserRetry { key } => again(pending, key, true),
        InviteInput::UserWithoutHistory { key } => again(pending, key, false),
        InviteInput::Outcome { key, ok } => outcome(pending, key, ok),
    }
}

/// One more entry with a key no entry has is one more pending invite.
proof fn lemma_map_push(entries: Seq<Entry>, entry: Entry)
    requires
        distinct(entries),
        forall|i: int| 0 <= i < entries.len() ==> (#[trigger] entries[i]).key != entry.key,
    ensures
        distinct(entries.push(entry)),
        spec_map(entries.push(entry)) == spec_map(entries).insert(entry.key, entry.invite),
{
    let after = entries.push(entry);
    assert forall|key: u64| has_key(after, key) <==> has_key(entries, key) || key == entry.key by {
        if has_key(entries, key) {
            let i = index_of(entries, key);
            assert(after[i].key == key);
        }
        if key == entry.key {
            assert(after[entries.len() as int].key == key);
        }
    }
}

/// The entries without one stand for the pending invites without its key.
proof fn lemma_map_remove(entries: Seq<Entry>, at: int)
    requires
        distinct(entries),
        0 <= at < entries.len(),
    ensures
        distinct(entries.remove(at)),
        spec_map(entries.remove(at)) == spec_map(entries).remove(entries[at].key),
{
    let after = entries.remove(at);
    let gone = entries[at].key;
    assert forall|key: u64| has_key(after, key) <==> has_key(entries, key) && key != gone by {
        if has_key(entries, key) && key != gone {
            let i = index_of(entries, key);
            let j = if i < at {
                i
            } else {
                i - 1
            };
            assert(after[j].key == key);
        }
    }
}

/// The entries with one replaced, under its key, stand for the pending
/// invites with that key's invite replaced.
proof fn lemma_map_update(entries: Seq<Entry>, at: int, entry: Entry)
    requires
        distinct(entries),
        0 <= at < entries.len(),
        entry.key == entries[at].key,
    ensures
        distinct(entries.update(at, entry)),
        forall|next: u64| entries_ok(entries, next) ==> entries_ok(entries.update(at, entry), next),
        spec_map(entries.update(at, entry)) == spec_map(entries).insert(entry.key, entry.invite),
{
    let after = entries.update(at, entry);
    assert forall|key: u64| has_key(after, key) <==> has_key(entries, key) by {
        if has_key(entries, key) {
            let i = index_of(entries, key);
            assert(after[i].key == key);
        }
    }
}

/// IV-8. Whether a state agrees with what an action said of an invite: the
/// invite's key is below the counter, and while the invite is pending it has
/// the action's room and user.
spec fn target_stays(s: InvitesModel, target: (u64, u64, u64)) -> bool {
    &&& target.0 < s.next
    &&& s.pending.dom().contains(target.0) ==> s.pending[target.0].room == target.1
        && s.pending[target.0].user == target.2
}

/// IV-8. A step keeps a well-formed state in agreement with what an earlier
/// action said of an invite.
proof fn lemma_iv8_step_keeps_a_target(s: InvitesModel, input: InviteInput, target: (u64, u64, u64))
    requires
        invites_ok(s),
        target_stays(s, target),
    ensures
        target_stays(spec_step(s, input).0, target),
{
}

/// IV-8. The state after a step agrees with what the step's own action says
/// of its invite.
proof fn lemma_iv8_step_sets_its_target(s: InvitesModel, input: InviteInput)
    requires
        invites_ok(s),
    ensures
        spec_target(spec_step(s, input).1) matches Some(target) ==> target_stays(
            spec_step(s, input).0,
            target,
        ),
{
}

/// IV-8. After a run from a well-formed state, every invite an action of the
/// run concerned has a key below the counter, and while it is pending it has
/// the room and the user of that action.
///
/// The proof passes without its calls to the two one-step lemmas, at about
/// ten times the cost and with a cost that moves with the rest of the file,
/// so they stay (verification-ledger.md, 2026-12-02).
proof fn lemma_iv8_targets_stay(s: InvitesModel, inputs: Seq<InviteInput>, i: int)
    requires
        invites_ok(s),
        0 <= i < inputs.len(),
    ensures
        spec_target(spec_action_at(s, inputs, i)) matches Some(target) ==> target_stays(
            spec_run(s, inputs),
            target,
        ),
    decreases inputs.len(),
{
    let before = inputs.drop_last();
    lemma_iv10_run_keeps_the_state_well_formed(s, before);
    if i < inputs.len() - 1 {
        lemma_iv8_targets_stay(s, before, i);
        assert(before.take(i) =~= inputs.take(i));
        let target = spec_target(spec_action_at(s, inputs, i));
        if target is Some {
            lemma_iv8_step_keeps_a_target(spec_run(s, before), inputs.last(), target->0);
        }
    } else {
        lemma_iv8_step_sets_its_target(spec_run(s, before), inputs.last());
    }
}

/// IV-7. An invite that is failed after a run from a state where it was not
/// got there by a failed outcome, reported, with no action that concerns it
/// since.
proof fn lemma_iv7_failed_follows_a_failed_outcome(
    s: InvitesModel,
    inputs: Seq<InviteInput>,
    key: u64,
)
    requires
        !spec_failed(s, key),
    ensures
        spec_failed(spec_run(s, inputs), key) ==> exists|i: int| #[trigger]
            failed_since(s, inputs, key, i),
    decreases inputs.len(),
{
    if inputs.len() > 0 && spec_failed(spec_run(s, inputs), key) {
        let before = inputs.drop_last();
        let last = inputs.len() - 1;
        lemma_iv7_failed_follows_a_failed_outcome(s, before, key);
        if spec_failed(spec_run(s, before), key) {
            let i = choose|i: int| #[trigger] failed_since(s, before, key, i);
            assert(before.take(i) =~= inputs.take(i));
            assert forall|m: int| i < m < inputs.len() implies !spec_concerns(
                #[trigger] spec_action_at(s, inputs, m),
                key,
            ) by {
                if m < last {
                    assert(before.take(m) =~= inputs.take(m));
                    assert(spec_action_at(s, before, m) == spec_action_at(s, inputs, m));
                }
            }
            assert(failed_since(s, inputs, key, i));
        } else {
            assert(failed_since(s, inputs, key, last));
        }
    }
}

/// IV-1. A new invite shares: `UserInvite` takes the next key, puts the
/// invite in flight for its room and user, and gets `Send` with `share` set.
/// In a well-formed state no pending invite has that key. When the counter
/// has no key left, the state is unchanged and the answer is `OutOfKeys`.
pub proof fn lemma_iv1_new_invite_shares(s: InvitesModel, room: u64, user: u64)
    ensures
        ({
            let (next, action) = spec_step(s, InviteInput::UserInvite { room, user });
            if s.next < u64::MAX {
                &&& action == Some(InviteAction::Send { key: s.next, room, user, share: true })
                &&& next.next == s.next + 1
                &&& next.pending == s.pending.insert(
                    s.next,
                    PendingInvite { room, user, phase: InvitePhase::InFlight },
                )
                &&& spec_in_flight(next, s.next)
                &&& invites_ok(s) ==> !s.pending.dom().contains(s.next)
            } else {
                action == Some(InviteAction::OutOfKeys) && next == s
            }
        }),
{
}

/// IV-2. No send without the user: a `Send` answers only `UserInvite`,
/// `UserRetry` or `UserWithoutHistory`, and names the invite of that input:
/// the new one, or the failed one the input names. An `Outcome` never gets a
/// `Send`, whatever it reports, so no invite is sent again on its own. The
/// invite that is sent is in flight afterwards.
pub proof fn lemma_iv2_only_a_user_input_sends(s: InvitesModel, input: InviteInput)
    ensures
        input is Outcome ==> !(spec_step(s, input).1 is Some && spec_step(s, input).1->0 is Send),
        spec_step(s, input).1 matches Some(InviteAction::Send { key, room, user, share }) ==> {
            &&& match input {
                InviteInput::UserInvite { room: asked_room, user: asked_user } => key == s.next
                    && room == asked_room && user == asked_user && share,
                InviteInput::UserRetry { key: named } => key == named && share && spec_failed(
                    s,
                    key,
                ),
                InviteInput::UserWithoutHistory { key: named } => key == named && !share
                    && spec_failed(s, key),
                InviteInput::Outcome { .. } => false,
            }
            &&& !(input is UserInvite) ==> room == s.pending[key].room && user
                == s.pending[key].user
            &&& spec_in_flight(spec_step(s, input).0, key)
        },
{
}

/// IV-3. Retry and invite without history act on a failed invite only. The
/// invite is in flight again and gets `Send` for the room and the user it
/// had, with `share` set for a retry and unset without history; the counter
/// does not move. For a key that names no invite, or one in flight, the
/// state is unchanged and there is no action.
pub proof fn lemma_iv3_choices_need_a_failed_invite(s: InvitesModel, key: u64)
    ensures
        spec_failed(s, key) ==> ({
            let room = s.pending[key].room;
            let user = s.pending[key].user;
            let again = InvitesModel {
                next: s.next,
                pending: s.pending.insert(
                    key,
                    PendingInvite { room, user, phase: InvitePhase::InFlight },
                ),
            };
            &&& spec_step(s, InviteInput::UserRetry { key }) == (
                again,
                Some(InviteAction::Send { key, room, user, share: true }),
            )
            &&& spec_step(s, InviteInput::UserWithoutHistory { key }) == (
                again,
                Some(InviteAction::Send { key, room, user, share: false }),
            )
        }),
        !spec_failed(s, key) ==> spec_step(s, InviteInput::UserRetry { key }) == (
            s,
            None::<InviteAction>,
        ) && spec_step(s, InviteInput::UserWithoutHistory { key }) == (s, None::<InviteAction>),
        spec_failed(s, key) <==> s.pending.dom().contains(key) && !spec_in_flight(s, key),
{
}

/// IV-4. A failed outcome keeps the invite: for an invite in flight,
/// `Outcome { ok: false }` leaves exactly that key pending, failed, with its
/// room and user unchanged, and gets `ReportFailed` for them. The counter
/// and every other invite are as they were.
pub proof fn lemma_iv4_failed_outcome_keeps_the_invite(s: InvitesModel, key: u64)
    requires
        spec_in_flight(s, key),
    ensures
        ({
            let (next, action) = spec_step(s, InviteInput::Outcome { key, ok: false });
            let room = s.pending[key].room;
            let user = s.pending[key].user;
            &&& action == Some(InviteAction::ReportFailed { key, room, user })
            &&& next.next == s.next
            &&& next.pending == s.pending.insert(
                key,
                PendingInvite { room, user, phase: InvitePhase::Failed },
            )
            &&& spec_failed(next, key)
            &&& next.pending.dom() =~= s.pending.dom()
        }),
{
}

/// IV-5. A successful outcome removes only its key: for an invite in flight,
/// `Outcome { ok: true }` forgets that invite, keeps every other and the
/// counter, and gets no action.
pub proof fn lemma_iv5_successful_outcome_removes_only_its_key(s: InvitesModel, key: u64)
    requires
        spec_in_flight(s, key),
    ensures
        ({
            let (next, action) = spec_step(s, InviteInput::Outcome { key, ok: true });
            &&& action is None
            &&& next.next == s.next
            &&& next.pending == s.pending.remove(key)
            &&& !next.pending.dom().contains(key)
            &&& forall|other: u64|
                other != key ==> (#[trigger] next.pending.dom().contains(other)
                    <==> s.pending.dom().contains(other))
        }),
{
}

/// IV-6. An outcome for a key that names no invite in flight does nothing:
/// the state is unchanged and there is no action, whatever it reports. So an
/// outcome that comes twice is reported once and removes nothing more, and
/// one for a failed invite does not report it again.
pub proof fn lemma_iv6_stray_outcome_does_nothing(s: InvitesModel, key: u64, ok: bool)
    requires
        !spec_in_flight(s, key),
    ensures
        spec_step(s, InviteInput::Outcome { key, ok }) == (s, None::<InviteAction>),
{
}

/// IV-6. An outcome settles its send: after the outcome of an invite in
/// flight, that invite is in flight no more, so a second outcome for it does
/// nothing.
pub proof fn lemma_iv6_outcome_is_taken_once(s: InvitesModel, key: u64, ok: bool, again: bool)
    ensures
        ({
            let next = spec_step(s, InviteInput::Outcome { key, ok }).0;
            spec_step(next, InviteInput::Outcome { key, ok: again }) == (next, None::<InviteAction>)
        }),
{
}

/// IV-7. Without history only by the user's choice for a failed invite: in
/// one step, a `Send` with `share` unset answers `UserWithoutHistory` for
/// its key, and that invite was failed. Every other `Send` shares.
pub proof fn lemma_iv7_without_history_needs_the_choice(s: InvitesModel, input: InviteInput)
    ensures
        spec_step(s, input).1 matches Some(InviteAction::Send { key, share, .. }) ==> (!share
            <==> input == InviteInput::UserWithoutHistory { key }),
        spec_step(s, input).1 matches Some(InviteAction::Send { key, share, .. }) ==> (!share
            ==> spec_failed(s, key)),
{
}

/// IV-7. Without history only after a failure: in a run from any state, the
/// empty one included, when input `j` gets a `Send` with `share` unset for
/// an invite that was not failed at the start, input `j` is
/// `UserWithoutHistory` for that invite, and before it there is a failed
/// `Outcome` for the same invite, answered with `ReportFailed`, with no
/// action that concerns the invite in between. So the user was told of the
/// failure, and nothing was done with the invite from then until the user's
/// choice.
/// [`lemma_iv7_reported_failure_is_a_failed_outcome`] says what the earlier
/// input is.
pub proof fn lemma_iv7_without_history_follows_a_failed_outcome(
    s: InvitesModel,
    inputs: Seq<InviteInput>,
    j: int,
    key: u64,
)
    requires
        !spec_failed(s, key),
        0 <= j < inputs.len(),
        spec_action_at(s, inputs, j) is Some,
        spec_action_at(s, inputs, j)->0 is Send,
        spec_action_at(s, inputs, j)->0->Send_key == key,
        !spec_action_at(s, inputs, j)->0->share,
    ensures
        inputs[j] == (InviteInput::UserWithoutHistory { key }),
        exists|i: int|
            {
                &&& 0 <= i < j
                &&& #[trigger] spec_reported_failed_at(s, inputs, key, i)
                &&& forall|m: int|
                    i < m < j ==> !spec_concerns(#[trigger] spec_action_at(s, inputs, m), key)
            },
{
    let before = inputs.take(j);
    lemma_iv7_failed_follows_a_failed_outcome(s, before, key);
    let i = choose|i: int| #[trigger] failed_since(s, before, key, i);
    assert(before.take(i) =~= inputs.take(i));
    assert(spec_reported_failed_at(s, inputs, key, i));
    assert forall|m: int| i < m < j implies !spec_concerns(
        #[trigger] spec_action_at(s, inputs, m),
        key,
    ) by {
        assert(before.take(m) =~= inputs.take(m));
        assert(spec_action_at(s, before, m) == spec_action_at(s, inputs, m));
    }
}

/// IV-7. What a reported failure is: input `i` of the run is `Outcome` for
/// the invite with `ok` unset, the invite was in flight when it came, the
/// answer is `ReportFailed` for the invite with the room and the user it
/// had, and the invite is failed afterwards.
pub proof fn lemma_iv7_reported_failure_is_a_failed_outcome(
    s: InvitesModel,
    inputs: Seq<InviteInput>,
    key: u64,
    i: int,
)
    requires
        spec_reported_failed_at(s, inputs, key, i),
    ensures
        0 <= i < inputs.len(),
        inputs[i] == (InviteInput::Outcome { key, ok: false }),
        spec_in_flight(spec_run(s, inputs.take(i)), key),
        spec_action_at(s, inputs, i) == Some(
            InviteAction::ReportFailed {
                key,
                room: spec_run(s, inputs.take(i)).pending[key].room,
                user: spec_run(s, inputs.take(i)).pending[key].user,
            },
        ),
        spec_failed(spec_run(s, inputs.take(i + 1)), key),
{
    assert(inputs.take(i + 1).drop_last() =~= inputs.take(i));
}

/// IV-8. The counter never goes back: no step lowers it, only `UserInvite`
/// moves it, by one, and the key a new invite takes is the counter's value
/// before the step. In a well-formed state every pending key is below it.
pub proof fn lemma_iv8_counter_never_goes_back(s: InvitesModel, input: InviteInput)
    ensures
        spec_step(s, input).0.next >= s.next,
        spec_step(s, input).0.next != s.next ==> input is UserInvite && spec_step(s, input).0.next
            == s.next + 1 && spec_concerns(spec_step(s, input).1, s.next),
        invites_ok(s) ==> forall|key: u64| #[trigger]
            s.pending.dom().contains(key) ==> key < s.next,
{
}

/// IV-8. A key is never reused for another room and user: in a run from a
/// well-formed state, any two actions that concern the same key, each a
/// `Send` or a `ReportFailed`, name the same room and the same user.
pub proof fn lemma_iv8_key_is_never_reused(
    s: InvitesModel,
    inputs: Seq<InviteInput>,
    i: int,
    j: int,
)
    requires
        invites_ok(s),
        0 <= i < j < inputs.len(),
    ensures
        spec_target(spec_action_at(s, inputs, i)) matches Some(first) ==> (spec_target(
            spec_action_at(s, inputs, j),
        ) matches Some(second) ==> (first.0 == second.0 ==> first == second)),
{
    let before = inputs.take(j);
    lemma_iv8_targets_stay(s, before, i);
    assert(before.take(i) =~= inputs.take(i));
}

/// IV-9. Other invites are untouched: a step changes at most one invite, the
/// one its input names or the new one. Every other key is pending exactly
/// when it was, with the room, the user and the phase it had.
pub proof fn lemma_iv9_other_invites_are_untouched(s: InvitesModel, input: InviteInput, other: u64)
    requires
        other != (match input {
            InviteInput::UserInvite { .. } => s.next,
            InviteInput::UserRetry { key } => key,
            InviteInput::UserWithoutHistory { key } => key,
            InviteInput::Outcome { key, .. } => key,
        }),
    ensures
        spec_step(s, input).0.pending.dom().contains(other) <==> s.pending.dom().contains(other),
        s.pending.dom().contains(other) ==> spec_step(s, input).0.pending[other]
            == s.pending[other],
{
}

/// IV-9. A pending invite keeps its room and user: whatever a step does to
/// an invite that stays pending, it changes neither.
pub proof fn lemma_iv9_room_and_user_never_change(s: InvitesModel, input: InviteInput, key: u64)
    requires
        s.pending.dom().contains(key),
        spec_step(s, input).0.pending.dom().contains(key),
        invites_ok(s),
    ensures
        spec_step(s, input).0.pending[key].room == s.pending[key].room,
        spec_step(s, input).0.pending[key].user == s.pending[key].user,
{
}

/// IV-10. Determinism and totality: an input in a state has exactly one
/// answer, and it keeps the state well formed. The empty state is well
/// formed, with nothing pending.
pub proof fn lemma_iv10_step_keeps_the_state_well_formed(s: InvitesModel, input: InviteInput)
    ensures
        invites_ok(s) ==> invites_ok(spec_step(s, input).0),
        invites_ok(spec_empty()),
        spec_empty().next == 0,
        spec_empty().pending =~= IMap::<u64, PendingInvite>::empty(),
{
}

/// IV-10. After any run of inputs from a well-formed state, the empty one
/// included, the state is well formed.
pub proof fn lemma_iv10_run_keeps_the_state_well_formed(s: InvitesModel, inputs: Seq<InviteInput>)
    requires
        invites_ok(s),
    ensures
        invites_ok(spec_run(s, inputs)),
    decreases inputs.len(),
{
    if inputs.len() > 0 {
        lemma_iv10_run_keeps_the_state_well_formed(s, inputs.drop_last());
    }
}

} // verus!
