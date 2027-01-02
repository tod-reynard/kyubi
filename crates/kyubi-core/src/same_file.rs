// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Forwarding an encrypted file without a new copy of it (D1372): whether a
//! message to another room may name the very file, address and key, that a
//! received message names.
//!
//! Component 231 of [verification.md](../../../docs/verification.md), "The
//! same file again", properties SF-1 to SF-4. A forwarded file is otherwise
//! fetched, looked through and uploaded anew with a key of its own (D252).
//! Naming it again ties the two rooms to each other, so it takes both rooms'
//! setting; the message carries the file's key, so it goes into an encrypted
//! room only; and nobody has looked at the bytes, so it goes nowhere that
//! refuses a file which was not found clean. One that came with another hash
//! than its event gives is not handed on at all (D841).
//!
//! The account's actor asks [`same_file_for_all`] before the review opens,
//! with the facts of every room the file is to go to, and
//! [`same_file_permit`] again for each room when it sends. The one function
//! that sends such a message takes the [`SameFilePermit`] by value.
use vstd::prelude::*;

use crate::key_pool::AcctId;

verus! {

/// What is known of a received file and of one room it is to be forwarded to.
#[derive(Clone, Copy)]
pub struct SameFileFacts {
    /// The account that received the file.
    pub from: AcctId,
    /// The account that is to send it.
    pub to: AcctId,
    /// The room it is to go to.
    pub room: u64,
    /// The handle the review and the send know the file by.
    pub item: u64,
    /// Whether the message gives the file as encrypted, with its key.
    pub encrypted: bool,
    /// Whether the homeserver has it: it is no upload of the account's own
    /// that is still on its way, and its address is a server's.
    pub uploaded: bool,
    /// Whether the last fetch of it gave bytes that do not have the hash the
    /// message gives: whoever serves it changed it.
    pub altered: bool,
    /// Whether the setting is on for the room the file was received in.
    pub allowed_from: bool,
    /// Whether the setting is on for the room it is to go to.
    pub allowed_to: bool,
    /// Whether the room it is to go to is known to be encrypted.
    pub room_encrypted: bool,
    /// Whether that room refuses a file that was not found clean
    /// (`privacy.attachments.unstrippable` is `refuse`).
    pub must_be_clean: bool,
}

/// SF-1. Whether the message may name the same file.
pub open spec fn spec_same_file(facts: SameFileFacts) -> bool {
    &&& facts.from == facts.to
    &&& facts.encrypted
    &&& facts.uploaded
    &&& !facts.altered
    &&& facts.allowed_from
    &&& facts.allowed_to
    &&& facts.room_encrypted
    &&& !facts.must_be_clean
}

/// The permission to name one received file again in one room. Its fields are
/// private and it cannot be copied: the only way to one is
/// [`same_file_permit`], and the function that sends takes it by value
/// (SF-2).
pub struct SameFilePermit {
    /// The account that sends.
    acct: AcctId,
    /// The room it goes to.
    room: u64,
    /// The file.
    item: u64,
    /// The facts the permit was issued under. It is ghost state, erased from
    /// the built code; the underscore tells rustc the field is unread there
    /// on purpose.
    _issued: Ghost<SameFileFacts>,
}

impl SameFilePermit {
    /// SF-2. The facts the permit was issued under.
    pub closed spec fn facts(self) -> SameFileFacts {
        self._issued@
    }

    /// SF-2. A permit exists only where the same file may go, and names the
    /// account, the room and the file it was issued for.
    #[verifier::type_invariant]
    spec fn issued_for_this(self) -> bool {
        &&& spec_same_file(self._issued@)
        &&& self.acct == self._issued@.to
        &&& self.room == self._issued@.room
        &&& self.item == self._issued@.item
    }

    /// Spends the permit: says whether it is for a send of `item` by `acct`
    /// to `room`. The function that sends asks this with what it is about to
    /// send, and sends nothing where the answer is no.
    ///
    /// - SF-2: it is exactly for the account, the room and the file it was
    ///   issued for, and that room is encrypted and that file this account's.
    /// - SF-4: no precondition, no panic.
    #[must_use]
    pub fn permits(self, acct: AcctId, room: u64, item: u64) -> (right: bool)
        ensures
            right <==> self.facts().to == acct && self.facts().room == room && self.facts().item
                == item,
            right ==> self.facts().from == acct,
            self.facts().room_encrypted,
            self.facts().allowed_from && self.facts().allowed_to,
    {
        proof {
            use_type_invariant(&self);
        }
        self.acct.same(acct) && self.room == room && self.item == item
    }
}

/// Decides whether a message to a room may name the file of a received
/// message, with its key, instead of a new copy.
///
/// - SF-1: it may exactly when the same account received it and sends it, the
///   file is encrypted, on a server and not known to be altered, the setting
///   is on for both rooms, the room it goes to is known to be encrypted, and
///   that room does not refuse what was not found clean.
/// - SF-2: the permit is for that account, that room and that file.
/// - SF-4: no precondition, no panic.
#[must_use]
pub fn same_file_permit(facts: SameFileFacts) -> (answer: Option<SameFilePermit>)
    ensures
        answer is Some <==> spec_same_file(facts),
        answer matches Some(permit) ==> permit.facts() == facts,
        // SF-1. Each thing that speaks against it does so alone.
        facts.from != facts.to ==> answer is None,
        !facts.encrypted ==> answer is None,
        !facts.uploaded ==> answer is None,
        facts.altered ==> answer is None,
        !facts.allowed_from ==> answer is None,
        !facts.allowed_to ==> answer is None,
        !facts.room_encrypted ==> answer is None,
        facts.must_be_clean ==> answer is None,
{
    let may = facts.from.same(facts.to) && facts.encrypted && facts.uploaded && !facts.altered
        && facts.allowed_from && facts.allowed_to && facts.room_encrypted && !facts.must_be_clean;
    if may {
        Some(
            SameFilePermit {
                acct: facts.to,
                room: facts.room,
                item: facts.item,
                _issued: Ghost(facts),
            },
        )
    } else {
        None
    }
}

/// Decides whether the review of a forwarded file opens on the file itself,
/// without fetching it.
///
/// - SF-3: it does exactly when there is a room to send to and the same file
///   may go to every one of them. Where one of several needs a copy the file
///   is fetched and looked through anyway, and then each room gets a copy of
///   its own.
/// - SF-4: no precondition, no panic.
#[must_use]
pub fn same_file_for_all(rooms: &[SameFileFacts]) -> (answer: bool)
    ensures
        answer <==> rooms@.len() > 0 && forall|i: int|
            0 <= i < rooms@.len() ==> spec_same_file(#[trigger] rooms@[i]),
        rooms@.len() == 0 ==> !answer,
        rooms@.len() == 1 ==> (answer <==> spec_same_file(rooms@[0])),
        forall|i: int| 0 <= i < rooms@.len() && !(#[trigger] rooms@[i]).room_encrypted ==> !answer,
{
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            at <= rooms@.len(),
            forall|i: int| 0 <= i < at ==> spec_same_file(#[trigger] rooms@[i]),
        decreases rooms@.len() - at,
    {
        if same_file_permit(rooms[at]).is_none() {
            return false;
        }
        at += 1;
    }
    at > 0
}

} // verus!
