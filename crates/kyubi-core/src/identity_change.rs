// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What is said, and what is held back, when somebody's identity changed.
//!
//! Component 155 of [verification.md](../../../docs/verification.md),
//! properties CK-1 to CK-10 (D870 to D873). The shell
//!
//! - reads an [`IdentityFacts`] of each member from the account's stores and
//!   asks [`standing`] where that person stands;
//! - shows over the message field what [`notice`] says of a room's members;
//! - asks [`held`] before anything goes out into a room, and of a state of
//!   the room once more where it is about to leave encrypted;
//! - asks [`settle`] what the user's answer to a notice does, for each person
//!   the notice was about;
//! - asks [`remembers`] and [`still_owed`] whenever it has read a person's
//!   identity;
//! - shows the alert about the account's own identity while [`own_alert`] says
//!   so.
//!
//! What matrix-sdk calls pinning is remembering here: the store keeps one
//! master key of each person apart from the present one. What kyubi writes
//! beside it, that a verification is owed, is [`Owed`].
use vstd::prelude::*;

use crate::notify::RoomEncryption;
use crate::person::SendTo;

verus! {

/// CK-1. Where a person stands, by what the account's stores hold of them.
/// Nothing is said of somebody without an identity or of a verified one; else
/// a key that is not the one remembered is broken where they had been verified
/// and a reset where they never were; and with the remembered key a
/// verification that no longer counts has lapsed, once this device trusts the
/// account's own identity. Where a verification is owed they had been
/// verified, and where it is owed by a broken person the key is a new one,
/// whatever matrix-sdk says.
pub closed spec fn spec_standing(facts: IdentityFacts) -> Standing {
    let was_verified = facts.was_verified || facts.owed is Some;
    let new_key = facts.new_key || facts.owed == Some(Owed::Broken);
    if !facts.known || facts.verified {
        Standing::Fine
    } else if new_key {
        if was_verified {
            Standing::Broken
        } else {
            Standing::Reset
        }
    } else if was_verified && facts.own_verified {
        Standing::Lapsed
    } else {
        Standing::Fine
    }
}

/// CK-2 and CK-3. The places of a list at which a person of one standing is,
/// in rising order.
pub closed spec fn spec_places(standings: Seq<Standing>, which: Standing) -> Seq<int>
    decreases standings.len(),
{
    if standings.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_places(standings.drop_last(), which);
        if standings.last() == which {
            before.push(standings.len() - 1)
        } else {
            before
        }
    }
}

/// CK-2 and CK-3. What a room says: the standing its notice is about, and the
/// places of the people it names. The gravest standing there comes first, and
/// of the broken ones the first alone; `Fine` and nobody is no notice.
pub closed spec fn spec_says(standings: Seq<Standing>, encryption: RoomEncryption) -> (
    Standing,
    Seq<int>,
) {
    let broken = spec_places(standings, Standing::Broken);
    let lapsed = spec_places(standings, Standing::Lapsed);
    let reset = spec_places(standings, Standing::Reset);
    if encryption is NotEncrypted {
        (Standing::Fine, Seq::empty())
    } else if broken.len() > 0 {
        (Standing::Broken, seq![broken[0]])
    } else if lapsed.len() > 0 {
        (Standing::Lapsed, lapsed)
    } else if reset.len() > 0 {
        (Standing::Reset, reset)
    } else {
        (Standing::Fine, Seq::empty())
    }
}

/// CK-3, in literal terms: `who` holds every place at which somebody stands
/// `which`, no other place, and rises.
pub open spec fn spec_names_all(
    who: Seq<usize>,
    standings: Seq<Standing>,
    which: Standing,
) -> bool {
    &&& forall|k: int|
        0 <= k < who.len() ==> #[trigger] who[k] < standings.len() && standings[who[k] as int]
            == which
    &&& forall|i: int|
        0 <= i < standings.len() && #[trigger] standings[i] == which ==> who.contains(i as usize)
    &&& forall|j: int, k: int| 0 <= j < k < who.len() ==> #[trigger] who[j] < #[trigger] who[k]
}

/// CK-4. Whether what goes out is sent encrypted in an encrypted room, and so
/// can be held back.
pub closed spec fn spec_goes_encrypted(what: Outgoing) -> bool {
    match what {
        Outgoing::Message
        | Outgoing::Edit
        | Outgoing::File
        | Outgoing::Sticker
        | Outgoing::Poll
        | Outgoing::Vote
        | Outgoing::SendAgain
        | Outgoing::SealedState => true,
        Outgoing::Reaction
        | Outgoing::Deletion
        | Outgoing::Pin
        | Outgoing::Invite
        | Outgoing::Verification
        | Outgoing::Other => false,
    }
}

/// CK-4 and CK-5. Whether something that goes out into a room is held back,
/// and for whose sake: a broken member under every value of
/// `security.encryption.send_to`, else a lapsed one under `cross-signed-devices`.
pub closed spec fn spec_held(
    what: Outgoing,
    standings: Seq<Standing>,
    send_to: SendTo,
    encryption: RoomEncryption,
) -> Option<Hold> {
    if encryption is NotEncrypted || !spec_goes_encrypted(what) {
        None
    } else if standings.contains(Standing::Broken) {
        Some(Hold::Broken)
    } else if send_to is CrossSigned && standings.contains(Standing::Lapsed) {
        Some(Hold::Lapsed)
    } else {
        None
    }
}

/// CK-6. What an answer does, by what was shown and what is there now.
pub closed spec fn spec_settled(answer: Answer, shown: Seen, now: Seen) -> Settlement {
    if shown != now {
        Settlement::Nothing
    } else {
        match (answer, now.standing) {
            (Answer::Dismiss, Standing::Reset) => Settlement::Remember,
            (Answer::GoOn, Standing::Broken) | (Answer::GoOn, Standing::Lapsed) => {
                Settlement::Withdraw
            },
            (Answer::VerifyAgain, Standing::Broken) => Settlement::Owe(Owed::Broken),
            (Answer::VerifyAgain, Standing::Lapsed) => Settlement::Owe(Owed::Lapsed),
            _ => Settlement::Nothing,
        }
    }
}

/// CK-7. Whether the key of a person who is verified now is to be remembered:
/// they were not read before in this run, or something was to say about them
/// when they were last read, or they had another key then.
pub closed spec fn spec_remembers(before: Option<Seen>, key: u64, now: IdentityFacts) -> bool {
    now.known && now.verified && match before {
        Some(seen) => !(seen.standing is Fine && seen.key == key),
        None => true,
    }
}

/// CK-10. Whether the record that a person's verification is owed is kept: as
/// long as they are not verified.
pub closed spec fn spec_still_owed(facts: IdentityFacts) -> bool {
    facts.owed is Some && !(facts.known && facts.verified)
}

/// CK-5. matrix-sdk-crypto 0.20.1's `has_identity_verification_violation`:
/// under `cross-signed-devices` it refuses to encrypt for these people. It
/// knows nothing of what kyubi wrote down.
pub open spec fn spec_sdk_refuses(facts: IdentityFacts) -> bool {
    facts.known && facts.was_verified && !facts.verified
}

/// CK-6 and CK-7. The facts of a person after the store was made to remember
/// their present key: matrix-sdk-crypto 0.20.1's `pin_current_master_key`.
pub open spec fn spec_after_remember(facts: IdentityFacts) -> IdentityFacts {
    IdentityFacts { new_key: false, ..facts }
}

/// CK-6. The facts of a person after their verification was taken back in
/// matrix-sdk alone: matrix-sdk-crypto 0.20.1's `withdraw_verification`, which
/// remembers the present key as well.
pub open spec fn spec_after_sdk_withdraw(facts: IdentityFacts) -> IdentityFacts {
    IdentityFacts { new_key: false, was_verified: false, ..facts }
}

/// CK-6 and CK-10. The facts of a person after kyubi wrote down that their
/// verification is owed, or that none is.
pub open spec fn spec_after_writing(facts: IdentityFacts, owed: Option<Owed>) -> IdentityFacts {
    IdentityFacts { owed, ..facts }
}

/// That a person's verification is owed: the user asked for a new one, and
/// kyubi took the old one back in matrix-sdk so that its steps can be sent. It
/// is kept in the account's own encrypted store, and says how the person stood
/// then.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Owed {
    /// Their verified identity had changed.
    Broken,
    /// Their verification had lapsed.
    Lapsed,
}

/// What the account's stores hold of another person's identity. All but the
/// last field are matrix-sdk's.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct IdentityFacts {
    /// The store has an identity of theirs. Where it has none, the others say
    /// nothing.
    pub known: bool,
    /// matrix-sdk's `is_verified`: this device trusts the account's own
    /// identity, and that identity has signed this very key.
    pub verified: bool,
    /// `was_previously_verified`: the account had verified them at some time,
    /// and has not taken it back.
    pub was_verified: bool,
    /// `identity_needs_user_approval`: they are not verified, and their key is
    /// not the one remembered.
    pub new_key: bool,
    /// The own identity's `is_verified`: this device trusts the account's own
    /// identity.
    pub own_verified: bool,
    /// What kyubi wrote down of a verification that is owed, if one is.
    pub owed: Option<Owed>,
}

/// Where a person stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// There is nothing to say.
    Fine,
    /// The identity of somebody the user never compared keys with changed.
    Reset,
    /// The identity of somebody the user had verified changed.
    Broken,
    /// Their identity is the same, and the verification no longer counts,
    /// since the account's own identity was reset.
    Lapsed,
}

/// What a room says over its message field. A place is one of the list that
/// was asked about.
pub enum Notice {
    /// Nothing.
    Nothing,
    /// The verified identity of this one person changed.
    Broken(usize),
    /// The verifications of all of these have lapsed.
    Lapsed(Vec<usize>),
    /// The identities of all of these changed.
    Reset(Vec<usize>),
}

/// What is about to go out into a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Outgoing {
    /// A text: a message, a reply, one in a thread, one sent to several rooms
    /// or a forwarded one.
    Message,
    /// A change of a message that was sent.
    Edit,
    /// A file, with or without a caption.
    File,
    /// A sticker.
    Sticker,
    /// The start or the end of a poll.
    Poll,
    /// A vote in a poll.
    Vote,
    /// Anything that failed and is sent again.
    SendAgain,
    /// A state of the room that leaves encrypted: a name, a topic, a list of
    /// pinned messages or any other, changed or sent again as it is (D1092,
    /// D1094).
    SealedState,
    /// A reaction, or taking one back.
    Reaction,
    /// The deletion of a message that was sent.
    Deletion,
    /// Pinning or unpinning a message. Where the room's state is encrypted,
    /// the list that this changes leaves as a [`Self::SealedState`].
    Pin,
    /// An invitation, with or without the room's history.
    Invite,
    /// A step of a verification.
    Verification,
    /// Anything else, none of which is encrypted: a receipt, a typing notice,
    /// a change of the room that leaves in the clear, joining and leaving.
    Other,
}

/// Why something is held back.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// The verified identity of somebody in the room changed.
    Broken,
    /// The verification of somebody in the room has lapsed. matrix-sdk refuses
    /// to encrypt then; where a new verification is owed it would not, and
    /// kyubi alone holds back.
    Lapsed,
}

/// A person's identity as it was read at one time.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    /// The shell's number for the person and their master key: one number for
    /// one pair, and no number for two. Any number where the store has no
    /// identity of theirs.
    pub key: u64,
    /// Where the person stood.
    pub standing: Standing,
}

/// What the user answers to a notice.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Dismiss: they have seen that the identity changed.
    Dismiss,
    /// Go on without the verification.
    GoOn,
    /// Verify the person again. A verification that such a person asks for is
    /// accepted by the same answer, given to what is there now.
    VerifyAgain,
}

/// What an answer does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Settlement {
    /// Nothing. What was shown is no longer so, or the answer is none to it.
    Nothing,
    /// The store remembers the person's present key (`UserIdentity::pin`).
    Remember,
    /// The account no longer counts as having verified the person, and the
    /// present key is remembered (`UserIdentity::withdraw_verification`). What
    /// was written of a verification that is owed is dropped.
    Withdraw,
    /// It is written down that the person's verification is owed, over what was
    /// written before, and only then taken back in matrix-sdk
    /// (`UserIdentity::withdraw_verification`). The new verification starts
    /// after both.
    Owe(Owed),
}

impl Notice {
    /// CK-2 and CK-3. The standing the notice is about, and the places of the
    /// people it names.
    pub closed spec fn spec_about(&self) -> (Standing, Seq<int>) {
        match self {
            Notice::Nothing => (Standing::Fine, Seq::empty()),
            Notice::Broken(at) => (Standing::Broken, seq![*at as int]),
            Notice::Lapsed(who) => (Standing::Lapsed, who@.map_values(|at: usize| at as int)),
            Notice::Reset(who) => (Standing::Reset, who@.map_values(|at: usize| at as int)),
        }
    }
}

/// Says where a person stands.
///
/// - CK-1: `Fine` where no identity is known, where they are verified, where
///   they never were and the key is the one remembered, and where they were,
///   the key is the one remembered and this device does not trust the
///   account's own identity; `Reset`, `Broken` and `Lapsed` as they say. A
///   person whose verification is owed stands as one who was verified, and
///   as `Broken` where they stood so when it was written down.
/// - CK-9: the function has no precondition and never panics.
pub fn standing(facts: IdentityFacts) -> (stands: Standing)
    ensures
        stands == spec_standing(facts),
        // CK-1. The design's table, row by row, with what is owed.
        stands is Fine <==> {
            ||| !facts.known
            ||| facts.verified
            ||| facts.owed is None && !facts.was_verified && !facts.new_key
            ||| facts.owed is None && facts.was_verified && !facts.new_key && !facts.own_verified
            ||| facts.owed == Some(Owed::Lapsed) && !facts.new_key && !facts.own_verified
        },
        stands is Reset <==> facts.known && !facts.verified && facts.owed is None
            && !facts.was_verified && facts.new_key,
        stands is Broken <==> facts.known && !facts.verified && {
            ||| facts.owed is None && facts.was_verified && facts.new_key
            ||| facts.owed == Some(Owed::Lapsed) && facts.new_key
            ||| facts.owed == Some(Owed::Broken)
        },
        stands is Lapsed <==> facts.known && !facts.verified && !facts.new_key && facts.own_verified
            && {
            ||| facts.owed is None && facts.was_verified
            ||| facts.owed == Some(Owed::Lapsed)
        },
{
    let (owed, owed_broken) = match facts.owed {
        None => (false, false),
        Some(Owed::Lapsed) => (true, false),
        Some(Owed::Broken) => (true, true),
    };
    let was_verified = facts.was_verified || owed;
    if !facts.known || facts.verified {
        Standing::Fine
    } else if facts.new_key || owed_broken {
        if was_verified {
            Standing::Broken
        } else {
            Standing::Reset
        }
    } else if was_verified && facts.own_verified {
        Standing::Lapsed
    } else {
        Standing::Fine
    }
}

/// Whether two standings are the same one. The derived `==` has no
/// specification.
fn same_standing(a: Standing, b: Standing) -> (r: bool)
    ensures
        r == (a == b),
{
    match a {
        Standing::Fine => matches!(b, Standing::Fine),
        Standing::Reset => matches!(b, Standing::Reset),
        Standing::Broken => matches!(b, Standing::Broken),
        Standing::Lapsed => matches!(b, Standing::Lapsed),
    }
}

/// The first place at which somebody stands `which`, if anybody does.
fn first_place(standings: &[Standing], which: Standing) -> (first: Option<usize>)
    ensures
        first is Some <==> standings@.contains(which),
        first matches Some(at) ==> at < standings@.len() && standings@[at as int] == which
            && forall|i: int| 0 <= i < at ==> #[trigger] standings@[i] != which,
{
    let mut at = 0;
    while at < standings.len()
        invariant
            at <= standings@.len(),
            forall|i: int| 0 <= i < at ==> #[trigger] standings@[i] != which,
        decreases standings@.len() - at,
    {
        if same_standing(standings[at], which) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// Every place at which somebody stands `which`, in rising order.
fn places(standings: &[Standing], which: Standing) -> (who: Vec<usize>)
    ensures
        who@.map_values(|at: usize| at as int) =~= spec_places(standings@, which),
        spec_names_all(who@, standings@, which),
        who@.len() > 0 <==> standings@.contains(which),
{
    let mut who: Vec<usize> = Vec::new();
    let mut at = 0;
    while at < standings.len()
        invariant
            at <= standings@.len(),
            who@.map_values(|at: usize| at as int) =~= spec_places(
                standings@.subrange(0, at as int),
                which,
            ),
        decreases standings@.len() - at,
    {
        proof {
            let next = standings@.subrange(0, at + 1);
            assert(next.drop_last() =~= standings@.subrange(0, at as int));
        }
        if same_standing(standings[at], which) {
            who.push(at);
        }
        at += 1;
    }
    proof {
        assert(standings@.subrange(0, at as int) =~= standings@);
        let found = spec_places(standings@, which);
        lemma_places(standings@, which);
        assert forall|k: int| 0 <= k < who@.len() implies #[trigger] who@[k] == found[k] by {}
        assert forall|i: int|
            0 <= i < standings@.len() && #[trigger] standings@[i] == which implies who@.contains(
            i as usize,
        ) by {
            let k = choose|k: int| 0 <= k < found.len() && found[k] == i;
            assert(who@[k] == i as usize);
        }
    }
    who
}

/// Says what a room tells the user about its members, whose standings are
/// given in the order they are to be told in.
///
/// - CK-2: nothing in a room known not to be encrypted or where everybody is
///   fine; else it is about the gravest standing there: broken, else lapsed,
///   else reset.
/// - CK-3: of the broken ones it names the first alone; of the others every
///   one, in the order given.
/// - CK-9: the function has no precondition and never panics.
pub fn notice(standings: &[Standing], encryption: RoomEncryption) -> (says: Notice)
    ensures
        says.spec_about().0 == spec_says(standings@, encryption).0,
        says.spec_about().1 =~= spec_says(standings@, encryption).1,
        // CK-2. When there is none.
        says is Nothing <==> encryption is NotEncrypted || forall|i: int|
            0 <= i < standings@.len() ==> #[trigger] standings@[i] is Fine,
        // CK-2. Which standing it is about.
        says is Broken <==> !(encryption is NotEncrypted) && exists|i: int|
            0 <= i < standings@.len() && #[trigger] standings@[i] is Broken,
        says is Lapsed <==> {
            &&& !(encryption is NotEncrypted)
            &&& forall|i: int| 0 <= i < standings@.len() ==> !(#[trigger] standings@[i] is Broken)
            &&& exists|i: int| 0 <= i < standings@.len() && #[trigger] standings@[i] is Lapsed
        },
        // CK-3. Whom it names.
        says matches Notice::Broken(at) ==> at < standings@.len() && standings@[at as int] is Broken
            && forall|i: int| 0 <= i < at ==> !(#[trigger] standings@[i] is Broken),
        says matches Notice::Lapsed(who) ==> spec_names_all(who@, standings@, Standing::Lapsed),
        says matches Notice::Reset(who) ==> spec_names_all(who@, standings@, Standing::Reset),
{
    proof {
        lemma_places(standings@, Standing::Broken);
    }
    if matches!(encryption, RoomEncryption::NotEncrypted) {
        return Notice::Nothing;
    }
    if let Some(at) = first_place(standings, Standing::Broken) {
        return Notice::Broken(at);
    }
    let lapsed = places(standings, Standing::Lapsed);
    if !lapsed.is_empty() {
        return Notice::Lapsed(lapsed);
    }
    let reset = places(standings, Standing::Reset);
    if !reset.is_empty() {
        return Notice::Reset(reset);
    }
    Notice::Nothing
}

/// Says whether something that is about to go out into a room is held back.
///
/// - CK-4: a message, an edit, a file, a sticker, a poll, a vote, what is sent
///   again and a state that leaves encrypted can be; a reaction, a deletion, a
///   pin, an invitation, a step of a verification and anything else never are,
///   nor is anything in a room known not to be encrypted.
/// - CK-5: a broken member holds it back under every value of
///   `security.encryption.send_to`; else a lapsed one under `cross-signed-devices`
///   alone; one whose identity was reset never does.
/// - CK-9: the function has no precondition and never panics.
pub fn held(
    what: Outgoing,
    standings: &[Standing],
    send_to: SendTo,
    encryption: RoomEncryption,
) -> (hold: Option<Hold>)
    ensures
        hold == spec_held(what, standings@, send_to, encryption),
        // CK-4. What is never held back, and where nothing is.
        what is Reaction || what is Deletion || what is Pin || what is Invite
            || what is Verification || what is Other ==> hold is None,
        encryption is NotEncrypted ==> hold is None,
        // CK-4 and CK-5. What is held back, exactly, and why.
        hold == Some(Hold::Broken) <==> {
            &&& what is Message || what is Edit || what is File || what is Sticker || what is Poll
                || what is Vote || what is SendAgain || what is SealedState
            &&& encryption is Encrypted || encryption is Unknown
            &&& exists|i: int| 0 <= i < standings@.len() && #[trigger] standings@[i] is Broken
        },
        hold == Some(Hold::Lapsed) <==> {
            &&& what is Message || what is Edit || what is File || what is Sticker || what is Poll
                || what is Vote || what is SendAgain || what is SealedState
            &&& encryption is Encrypted || encryption is Unknown
            &&& send_to is CrossSigned
            &&& forall|i: int| 0 <= i < standings@.len() ==> !(#[trigger] standings@[i] is Broken)
            &&& exists|i: int| 0 <= i < standings@.len() && #[trigger] standings@[i] is Lapsed
        },
{
    let goes_encrypted = match what {
        Outgoing::Message
        | Outgoing::Edit
        | Outgoing::File
        | Outgoing::Sticker
        | Outgoing::Poll
        | Outgoing::Vote
        | Outgoing::SendAgain
        | Outgoing::SealedState => true,
        Outgoing::Reaction
        | Outgoing::Deletion
        | Outgoing::Pin
        | Outgoing::Invite
        | Outgoing::Verification
        | Outgoing::Other => false,
    };
    if !goes_encrypted || matches!(encryption, RoomEncryption::NotEncrypted) {
        None
    } else if first_place(standings, Standing::Broken).is_some() {
        Some(Hold::Broken)
    } else if matches!(send_to, SendTo::CrossSigned) && first_place(
        standings,
        Standing::Lapsed,
    ).is_some() {
        Some(Hold::Lapsed)
    } else {
        None
    }
}

/// Says what the user's answer does about one person: `shown` is what the
/// notice they answered was about, and `now` what the store holds.
///
/// - CK-6: a reset that is dismissed is remembered, and a broken or lapsed
///   verification that the user goes on without is taken back. One that the
///   user asks for again is owed, as the kind it is, before it is taken back.
///   Nothing is done where the key or the standing is another one than was
///   shown, or where the answer is none to it.
/// - CK-9: the function has no precondition and never panics.
pub fn settle(answer: Answer, shown: Seen, now: Seen) -> (does: Settlement)
    ensures
        does == spec_settled(answer, shown, now),
        // CK-6. What was shown is no longer so.
        shown.key != now.key || shown.standing != now.standing ==> does is Nothing,
        // CK-6. When something is done, exactly.
        does is Remember <==> answer is Dismiss && shown.key == now.key && shown.standing is Reset
            && now.standing is Reset,
        does is Withdraw <==> answer is GoOn && shown.key == now.key && (shown.standing is Broken
            && now.standing is Broken || shown.standing is Lapsed && now.standing is Lapsed),
        does == Settlement::Owe(Owed::Broken) <==> answer is VerifyAgain && shown.key == now.key
            && shown.standing is Broken && now.standing is Broken,
        does == Settlement::Owe(Owed::Lapsed) <==> answer is VerifyAgain && shown.key == now.key
            && shown.standing is Lapsed && now.standing is Lapsed,
{
    if shown.key != now.key || !same_standing(shown.standing, now.standing) {
        return Settlement::Nothing;
    }
    match (answer, now.standing) {
        (Answer::Dismiss, Standing::Reset) => Settlement::Remember,
        (Answer::GoOn, Standing::Broken | Standing::Lapsed) => Settlement::Withdraw,
        (Answer::VerifyAgain, Standing::Broken) => Settlement::Owe(Owed::Broken),
        (Answer::VerifyAgain, Standing::Lapsed) => Settlement::Owe(Owed::Lapsed),
        _ => Settlement::Nothing,
    }
}

/// Says whether the store is to remember a person's key because they were
/// verified: `before` is what was last read of them, if anything was, and
/// `key` and `now` what is read now.
///
/// - CK-7: exactly where they are verified now, but for when they were read
///   before with the same key and there was nothing to say about them.
/// - CK-9: the function has no precondition and never panics.
pub fn remembers(before: Option<Seen>, key: u64, now: IdentityFacts) -> (r: bool)
    ensures
        r == spec_remembers(before, key, now),
        // CK-7. When not.
        !now.known || !now.verified ==> !r,
        // CK-7. The first reading of a run.
        before is None && now.known && now.verified ==> r,
        // CK-7. By what was read before, of somebody who is verified now.
        before matches Some(seen) ==> (now.known && now.verified ==> {
            &&& seen.standing is Broken ==> r
            &&& seen.standing is Reset ==> r
            &&& seen.standing is Lapsed ==> r
            &&& seen.key != key ==> r
            &&& seen.standing is Fine && seen.key == key ==> !r
        }),
{
    if !now.known || !now.verified {
        return false;
    }
    match before {
        None => true,
        Some(seen) => seen.key != key || !matches!(seen.standing, Standing::Fine),
    }
}

/// Says whether what was written down of a verification that is owed is kept.
/// Where it is not, the shell drops it.
///
/// - CK-10: exactly where one is owed and the person is not verified. An
///   identity that the store does not have ends nothing.
/// - CK-9: the function has no precondition and never panics.
pub fn still_owed(facts: IdentityFacts) -> (r: bool)
    ensures
        r == spec_still_owed(facts),
        // CK-10. Each case.
        facts.owed is None ==> !r,
        facts.known && facts.verified ==> !r,
        facts.owed is Some && !facts.verified ==> r,
        facts.owed is Some && !facts.known ==> r,
{
    facts.owed.is_some() && !(facts.known && facts.verified)
}

/// Says whether the alert about the account's own identity is shown.
/// `replaced` is the own identity's `has_verification_violation`: this device
/// had trusted it, and another one took its place. `resetting` says that a
/// reset of the account's identity runs in this kyubi.
///
/// - CK-8: exactly where the identity was replaced and no reset runs here.
/// - CK-9: the function has no precondition and never panics.
pub fn own_alert(replaced: bool, resetting: bool) -> (r: bool)
    ensures
// CK-8. Each case.

        replaced && !resetting ==> r,
        replaced && resetting ==> !r,
        !replaced ==> !r,
{
    replaced && !resetting
}

/// `spec_places` holds exactly the places of a standing, and rises.
proof fn lemma_places(standings: Seq<Standing>, which: Standing)
    ensures
        forall|k: int|
            0 <= k < spec_places(standings, which).len() ==> 0 <= #[trigger] spec_places(
                standings,
                which,
            )[k] < standings.len() && standings[spec_places(standings, which)[k]] == which,
        forall|i: int|
            0 <= i < standings.len() && #[trigger] standings[i] == which ==> spec_places(
                standings,
                which,
            ).contains(i),
        forall|j: int, k: int|
            0 <= j < k < spec_places(standings, which).len() ==> #[trigger] spec_places(
                standings,
                which,
            )[j] < #[trigger] spec_places(standings, which)[k],
        spec_places(standings, which).len() > 0 <==> standings.contains(which),
    decreases standings.len(),
{
    if standings.len() > 0 {
        let rest = standings.drop_last();
        let before = spec_places(rest, which);
        let all = spec_places(standings, which);
        lemma_places(rest, which);
        assert forall|i: int|
            0 <= i < standings.len() && #[trigger] standings[i] == which implies all.contains(
            i,
        ) by {
            if i < rest.len() {
                assert(rest[i] == which);
                let k = choose|k: int| 0 <= k < before.len() && before[k] == i;
                assert(all[k] == i);
            } else {
                assert(all[before.len() as int] == i);
            }
        }
    }
}

/// The places of each standing in a list of six, one member after the other.
proof fn lemma_places_of_six(standings: Seq<Standing>)
    requires
        standings.len() == 6,
    ensures
        forall|which: Standing| #[trigger]
            spec_places(standings, which) =~= {
                let at = |i: int|
                    if standings[i] == which {
                        seq![i]
                    } else {
                        Seq::empty()
                    };
                at(0) + at(1) + at(2) + at(3) + at(4) + at(5)
            },
{
    reveal_with_fuel(spec_places, 7);
}

/// CK-1 and CK-5. Under `cross-signed-devices`, on a device that trusts the
/// account's own identity, whoever matrix-sdk refuses to encrypt for is broken
/// or lapsed, and nobody else is but a person whose verification is owed. Of
/// them it refuses nothing, since the verification was taken back so that its
/// steps can be sent: kyubi alone holds back for them.
pub proof fn lemma_ck5_holds_where_the_sdk_refuses(facts: IdentityFacts, owed: Owed)
    requires
        facts.known,
        facts.own_verified,
    ensures
        spec_sdk_refuses(facts) ==> spec_standing(facts) is Broken || spec_standing(
            facts,
        ) is Lapsed,
        facts.owed is None ==> (spec_standing(facts) is Broken || spec_standing(facts) is Lapsed
            <==> spec_sdk_refuses(facts)),
        ({
            let asked = spec_after_sdk_withdraw(spec_after_writing(facts, Some(owed)));
            &&& !spec_sdk_refuses(asked)
            &&& !facts.verified ==> spec_standing(asked) is Broken || spec_standing(asked) is Lapsed
        }),
{
}

/// CK-2 to CK-5. Whatever is held back, the room says why: its notice is about
/// a standing for whose sake it is held.
pub proof fn lemma_ck5_what_is_held_is_told(
    what: Outgoing,
    standings: Seq<Standing>,
    send_to: SendTo,
    encryption: RoomEncryption,
)
    ensures
        spec_held(what, standings, send_to, encryption) == Some(Hold::Broken) ==> spec_says(
            standings,
            encryption,
        ).0 is Broken,
        spec_held(what, standings, send_to, encryption) == Some(Hold::Lapsed) ==> spec_says(
            standings,
            encryption,
        ).0 is Lapsed,
{
    lemma_places(standings, Standing::Broken);
    lemma_places(standings, Standing::Lapsed);
}

/// CK-2, CK-3 and CK-5, in values: a room of six, of whom two are broken, one
/// has lapsed and two were reset; the same room once the broken ones are
/// settled one after the other, and once the lapsed one is.
pub proof fn lemma_ck3_a_room_in_values()
    ensures
        ({
            let fine = Standing::Fine;
            let reset = Standing::Reset;
            let broken = Standing::Broken;
            let lapsed = Standing::Lapsed;
            let first = seq![reset, broken, lapsed, fine, reset, broken];
            let second = seq![reset, fine, lapsed, fine, reset, broken];
            let third = seq![reset, fine, lapsed, fine, reset, fine];
            let fourth = seq![reset, fine, fine, fine, reset, fine];
            let yes = RoomEncryption::Encrypted;
            &&& spec_says(first, yes) == (broken, seq![1int])
            &&& spec_says(second, yes) == (broken, seq![5int])
            &&& spec_says(third, yes) == (lapsed, seq![2int])
            &&& spec_says(fourth, yes) == (reset, seq![0int, 4int])
            &&& spec_says(first, RoomEncryption::Unknown) == (broken, seq![1int])
            &&& spec_says(first, RoomEncryption::NotEncrypted) == (fine, Seq::<int>::empty())
            &&& spec_held(Outgoing::Message, first, SendTo::All, yes) == Some(Hold::Broken)
            &&& spec_held(Outgoing::Message, third, SendTo::CrossSigned, yes) == Some(Hold::Lapsed)
            &&& spec_held(Outgoing::Message, third, SendTo::All, yes) is None
            &&& spec_held(Outgoing::Message, third, SendTo::Verified, yes) is None
            &&& spec_held(Outgoing::Message, fourth, SendTo::CrossSigned, yes) is None
            &&& spec_held(Outgoing::Reaction, first, SendTo::CrossSigned, yes) is None
            &&& spec_held(Outgoing::SealedState, first, SendTo::All, yes) == Some(Hold::Broken)
            &&& spec_held(Outgoing::SealedState, third, SendTo::CrossSigned, yes) == Some(
                Hold::Lapsed,
            )
            &&& spec_held(Outgoing::SealedState, third, SendTo::All, yes) is None
            &&& spec_held(Outgoing::Pin, first, SendTo::All, yes) is None
        }),
{
    let reset = Standing::Reset;
    let fine = Standing::Fine;
    let broken = Standing::Broken;
    let lapsed = Standing::Lapsed;
    let first = seq![reset, broken, lapsed, fine, reset, broken];
    let second = seq![reset, fine, lapsed, fine, reset, broken];
    let third = seq![reset, fine, lapsed, fine, reset, fine];
    let fourth = seq![reset, fine, fine, fine, reset, fine];
    lemma_places_of_six(first);
    lemma_places_of_six(second);
    lemma_places_of_six(third);
    lemma_places_of_six(fourth);
}

/// CK-6 and CK-10. What an answer leads to, by what the stores hold once the
/// shell has done what [`settle`] says. After dismissing and after going on
/// without there is nothing more to say about the person. After asking for a
/// new verification they stand as they did: once it is written down, and once
/// it is taken back in matrix-sdk too, so that a crash between the two opens
/// nothing. Only remembering the key of somebody who was verified would not
/// settle it.
pub proof fn lemma_ck6_what_an_answer_leads_to(answer: Answer, key: u64, facts: IdentityFacts)
    ensures
        ({
            let stands = spec_standing(facts);
            let seen = Seen { key, standing: stands };
            let does = spec_settled(answer, seen, seen);
            &&& does is Remember ==> spec_standing(spec_after_remember(facts)) is Fine
            &&& does is Withdraw ==> spec_standing(
                spec_after_sdk_withdraw(spec_after_writing(facts, None)),
            ) is Fine
            &&& does matches Settlement::Owe(owed) ==> {
                let written = spec_after_writing(facts, Some(owed));
                &&& spec_standing(written) == stands
                &&& spec_standing(spec_after_sdk_withdraw(written)) == stands
            }
        }),
        spec_standing(facts) is Broken && facts.own_verified ==> !(spec_standing(
            spec_after_remember(facts),
        ) is Fine),
{
}

/// CK-7, in values: somebody whose verified identity changed is verified
/// again, and later the account's own identity is reset and this device trusts
/// the new one. Their verification has then lapsed if the key was remembered,
/// and else they would be told of as broken though nothing changed on their
/// side.
pub proof fn lemma_ck7_a_reverified_person_in_values()
    ensures
        ({
            let broken = IdentityFacts {
                known: true,
                verified: false,
                was_verified: true,
                new_key: true,
                own_verified: true,
                owed: None,
            };
            let again = IdentityFacts { verified: true, new_key: false, ..broken };
            // What the store holds after the account's own reset, by whether
            // the key was remembered.
            let kept = IdentityFacts { verified: false, new_key: false, ..again };
            let not_kept = IdentityFacts { verified: false, new_key: true, ..again };
            &&& spec_standing(broken) is Broken
            &&& spec_remembers(Some(Seen { key: 2, standing: spec_standing(broken) }), 2, again)
            &&& spec_standing(again) is Fine
            &&& !spec_remembers(Some(Seen { key: 2, standing: spec_standing(again) }), 2, again)
            &&& spec_standing(kept) is Lapsed
            &&& spec_standing(
                not_kept,
            ) is Broken
            // Verified, reset and verified again between two reads.
            &&& spec_remembers(Some(Seen { key: 1, standing: spec_standing(again) }), 2, again)
        }),
{
}

/// CK-7, in values: somebody's verified identity changed from key 1 to key 2
/// and the user verified them on another device, all while this kyubi was
/// closed, so that key 1 is still the one remembered. The first reading has
/// key 2 remembered. Later the account's own identity is reset, and then
/// somebody brings key 1 back: that is a change on their side if key 2 was
/// remembered, and else would be told as none.
pub proof fn lemma_ck7_the_first_reading_in_values()
    ensures
        ({
            let first = IdentityFacts {
                known: true,
                verified: true,
                was_verified: true,
                new_key: false,
                own_verified: true,
                owed: None,
            };
            // Key 1 is back, by which key was remembered.
            let kept = IdentityFacts { verified: false, new_key: true, ..first };
            let not_kept = IdentityFacts { verified: false, new_key: false, ..first };
            &&& spec_remembers(None, 2, first)
            &&& !spec_remembers(Some(Seen { key: 2, standing: spec_standing(first) }), 2, first)
            &&& spec_standing(kept) is Broken
            &&& spec_standing(not_kept) is Lapsed
        }),
{
}

/// CK-10, in values: a broken person whom the user asks to verify again. They
/// are broken and hold the room back until they are verified, and what was
/// written down is kept until then and no longer. Were it kept, they would be
/// told as broken after a later reset of the account's own identity, though
/// nothing changed on their side; dropped at once, nothing would be said while
/// the verification is still to come.
pub proof fn lemma_ck10_an_owed_verification_in_values()
    ensures
        ({
            let yes = RoomEncryption::Encrypted;
            let broken = IdentityFacts {
                known: true,
                verified: false,
                was_verified: true,
                new_key: true,
                own_verified: true,
                owed: None,
            };
            let asked = IdentityFacts {
                was_verified: false,
                new_key: false,
                owed: Some(Owed::Broken),
                ..broken
            };
            let dropped_at_once = IdentityFacts { owed: None, ..asked };
            // matrix-sdk's own mark comes back with the verification.
            let verified = IdentityFacts { verified: true, was_verified: true, ..asked };
            // The account's own identity is reset, and trusted again.
            let reset_kept = IdentityFacts { verified: false, ..verified };
            let reset_dropped = IdentityFacts { owed: None, ..reset_kept };
            &&& spec_standing(broken) is Broken
            &&& !spec_still_owed(broken)
            &&& spec_standing(asked) is Broken
            &&& spec_still_owed(asked)
            &&& spec_held(Outgoing::Message, seq![spec_standing(asked)], SendTo::All, yes) == Some(
                Hold::Broken,
            )
            &&& spec_standing(dropped_at_once) is Fine
            &&& spec_standing(verified) is Fine
            &&& !spec_still_owed(verified)
            &&& spec_standing(reset_kept) is Broken
            &&& spec_standing(reset_dropped) is Lapsed
        }),
{
    let one = seq![Standing::Broken];
    assert(one[0] is Broken);
}

/// CK-10, in values: a lapsed person whom the user asks to verify again. They
/// stay lapsed; a key that changes meanwhile makes them broken, and never a
/// mere reset.
pub proof fn lemma_ck10_an_owed_lapsed_person_in_values()
    ensures
        ({
            let yes = RoomEncryption::Encrypted;
            let asked = IdentityFacts {
                known: true,
                verified: false,
                was_verified: false,
                new_key: false,
                own_verified: true,
                owed: Some(Owed::Lapsed),
            };
            let changed = IdentityFacts { new_key: true, ..asked };
            let one = seq![spec_standing(asked)];
            &&& spec_standing(asked) is Lapsed
            &&& spec_held(Outgoing::Message, one, SendTo::CrossSigned, yes) == Some(Hold::Lapsed)
            &&& spec_held(Outgoing::Message, one, SendTo::All, yes) is None
            &&& spec_standing(changed) is Broken
            &&& spec_still_owed(
                changed,
            )
            // This device no longer trusts the account's own identity.
            &&& spec_standing(IdentityFacts { own_verified: false, ..asked }) is Fine
            &&& spec_still_owed(IdentityFacts { own_verified: false, ..asked })
        }),
{
    let one = seq![Standing::Lapsed];
    assert(one[0] is Lapsed);
}

} // verus!
