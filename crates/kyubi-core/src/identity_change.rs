// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What is said, and what is held back, when somebody's identity changed.
//!
//! Component 155 of [verification.md](../../../docs/verification.md),
//! properties CK-1 to CK-9 (D870, D871, D872). The shell
//!
//! - reads an [`IdentityFacts`] of each member from the account's store and
//!   asks [`standing`] where that person stands;
//! - shows over the message field what [`notice`] says of a room's members;
//! - asks [`held`] before anything goes out into a room;
//! - asks [`settle`] what the user's answer to a notice does, for each person
//!   the notice was about, and [`remembers`] when a person's identity is read
//!   anew;
//! - shows the alert about the account's own identity while [`own_alert`] says
//!   so.
//!
//! What matrix-sdk calls pinning is remembering here: the store keeps one
//! master key of each person apart from the present one.
use vstd::prelude::*;

use crate::notify::RoomEncryption;
use crate::person::SendTo;

verus! {

/// CK-1. Where a person stands, by what the account's store holds of them.
/// Nothing is said of somebody without an identity or of a verified one; else
/// a key that is not the one remembered is broken where they had been verified
/// and a reset where they never were; and with the remembered key a
/// verification that no longer counts has lapsed, once this device trusts the
/// account's own identity.
pub closed spec fn spec_standing(facts: IdentityFacts) -> Standing {
    if !facts.known || facts.verified {
        Standing::Fine
    } else if facts.new_key {
        if facts.was_verified {
            Standing::Broken
        } else {
            Standing::Reset
        }
    } else if facts.was_verified && facts.own_verified {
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
        | Outgoing::SendAgain => true,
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
/// `encryption.send_to`, else a lapsed one under `cross-signed-devices`.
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
            _ => Settlement::Nothing,
        }
    }
}

/// CK-7. Whether the key of a person who is verified now is to be remembered:
/// something was to say about them when they were last read, or they had
/// another key then.
pub closed spec fn spec_remembers(before: Option<Seen>, key: u64, now: IdentityFacts) -> bool {
    match before {
        Some(seen) => now.known && now.verified && !(seen.standing is Fine && seen.key == key),
        None => false,
    }
}

/// CK-6 and CK-7. The facts of a person after the store was made to remember
/// their present key: matrix-sdk-crypto 0.20.1's `pin_current_master_key`.
pub open spec fn spec_after_remember(facts: IdentityFacts) -> IdentityFacts {
    IdentityFacts { new_key: false, ..facts }
}

/// CK-6. The facts of a person after their verification was taken back:
/// matrix-sdk-crypto 0.20.1's `withdraw_verification`, which remembers the
/// present key as well.
pub open spec fn spec_after_withdraw(facts: IdentityFacts) -> IdentityFacts {
    IdentityFacts { new_key: false, was_verified: false, ..facts }
}

/// What the account's store holds of another person's identity.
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
    /// A reaction, or taking one back.
    Reaction,
    /// The deletion of a message that was sent.
    Deletion,
    /// Pinning or unpinning a message.
    Pin,
    /// An invitation, with or without the room's history.
    Invite,
    /// A step of a verification.
    Verification,
    /// Anything else, none of which is a message: a receipt, a typing notice,
    /// a change of the room, joining and leaving.
    Other,
}

/// Why something is held back.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// The verified identity of somebody in the room changed.
    Broken,
    /// The verification of somebody in the room has lapsed, and matrix-sdk
    /// refuses to encrypt then.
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

/// What the user answers to a notice. Verifying the person is no answer: it is
/// a verification like any other.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Dismiss: they have seen that the identity changed.
    Dismiss,
    /// Go on without the verification.
    GoOn,
}

/// What an answer does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Settlement {
    /// Nothing. What was shown is no longer so, or the answer is none to it.
    Nothing,
    /// The store remembers the person's present key (`UserIdentity::pin`).
    Remember,
    /// The account no longer counts as having verified the person, and the
    /// present key is remembered (`UserIdentity::withdraw_verification`).
    Withdraw,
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
///   account's own identity; `Reset`, `Broken` and `Lapsed` as they say.
/// - CK-9: the function has no precondition and never panics.
pub fn standing(facts: IdentityFacts) -> (stands: Standing)
    ensures
        stands == spec_standing(facts),
        // CK-1. The design's table, row by row.
        stands is Fine <==> {
            ||| !facts.known
            ||| facts.verified
            ||| !facts.was_verified && !facts.new_key
            ||| facts.was_verified && !facts.new_key && !facts.own_verified
        },
        stands is Reset <==> facts.known && !facts.verified && !facts.was_verified && facts.new_key,
        stands is Broken <==> facts.known && !facts.verified && facts.was_verified && facts.new_key,
        stands is Lapsed <==> facts.known && !facts.verified && facts.was_verified && !facts.new_key
            && facts.own_verified,
{
    // Stub of the frozen spec: nothing to say. The prover writes the body.
    let _ = facts;
    Standing::Fine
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
    // Stub of the frozen spec: no notice. The prover writes the body.
    let _ = (standings, encryption);
    Notice::Nothing
}

/// Says whether something that is about to go out into a room is held back.
///
/// - CK-4: a message, an edit, a file, a sticker, a poll, a vote and what is
///   sent again can be; a reaction, a deletion, a pin, an invitation, a step
///   of a verification and anything else never are, nor is anything in a room
///   known not to be encrypted.
/// - CK-5: a broken member holds it back under every value of
///   `encryption.send_to`; else a lapsed one under `cross-signed-devices`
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
                || what is Vote || what is SendAgain
            &&& encryption is Encrypted || encryption is Unknown
            &&& exists|i: int| 0 <= i < standings@.len() && #[trigger] standings@[i] is Broken
        },
        hold == Some(Hold::Lapsed) <==> {
            &&& what is Message || what is Edit || what is File || what is Sticker || what is Poll
                || what is Vote || what is SendAgain
            &&& encryption is Encrypted || encryption is Unknown
            &&& send_to is CrossSigned
            &&& forall|i: int| 0 <= i < standings@.len() ==> !(#[trigger] standings@[i] is Broken)
            &&& exists|i: int| 0 <= i < standings@.len() && #[trigger] standings@[i] is Lapsed
        },
{
    // Stub of the frozen spec: held back wherever anybody else is. The prover
    // writes the body.
    let _ = (what, send_to, encryption);
    match standings.len() {
        0 => None,
        _ => Some(Hold::Broken),
    }
}

/// Says what the user's answer does about one person: `shown` is what the
/// notice they answered was about, and `now` what the store holds.
///
/// - CK-6: a reset that is dismissed is remembered, and a broken or lapsed
///   verification that the user goes on without is taken back. Nothing is done
///   where the key or the standing is another one than was shown, or where the
///   answer is none to it.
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
{
    // Stub of the frozen spec: does nothing. The prover writes the body.
    let _ = (answer, shown, now);
    Settlement::Nothing
}

/// Says whether the store is to remember a person's key because they were
/// verified: `before` is what was last read of them, if anything was, and
/// `key` and `now` what is read now.
///
/// - CK-7: exactly where they are verified now, and when they were last read
///   there was something to say about them or they had another key.
/// - CK-9: the function has no precondition and never panics.
pub fn remembers(before: Option<Seen>, key: u64, now: IdentityFacts) -> (r: bool)
    ensures
        r == spec_remembers(before, key, now),
        // CK-7. When not.
        before is None ==> !r,
        !now.known || !now.verified ==> !r,
        // CK-7. By what was read before, of somebody who is verified now.
        before matches Some(seen) ==> (now.known && now.verified ==> {
            &&& seen.standing is Broken ==> r
            &&& seen.standing is Reset ==> r
            &&& seen.standing is Lapsed ==> r
            &&& seen.key != key ==> r
            &&& seen.standing is Fine && seen.key == key ==> !r
        }),
{
    // Stub of the frozen spec: never. The prover writes the body.
    let _ = (before, key, now);
    false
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
    // Stub of the frozen spec: no alert. The prover writes the body.
    let _ = (replaced, resetting);
    false
}

/// CK-1 and CK-5. Under `cross-signed-devices`, on a device that trusts the
/// account's own identity, a person is broken or lapsed exactly where
/// matrix-sdk refuses to encrypt for them: they had been verified and are not
/// (`has_identity_verification_violation`, matrix-sdk-crypto 0.20.1).
pub proof fn lemma_ck5_holds_where_the_sdk_refuses(facts: IdentityFacts)
    requires
        facts.known,
        facts.own_verified,
    ensures
        spec_standing(facts) is Broken || spec_standing(facts) is Lapsed <==> facts.was_verified
            && !facts.verified,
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
        }),
{
}

/// CK-6. An answer settles what it is an answer to: once the store has done
/// what [`settle`] says, there is nothing more to say about the person. Only
/// remembering the key of somebody who was verified would not do.
pub proof fn lemma_ck6_an_answer_settles_it(answer: Answer, key: u64, facts: IdentityFacts)
    ensures
        ({
            let seen = Seen { key, standing: spec_standing(facts) };
            let does = spec_settled(answer, seen, seen);
            &&& does is Remember ==> spec_standing(spec_after_remember(facts)) is Fine
            &&& does is Withdraw ==> spec_standing(spec_after_withdraw(facts)) is Fine
        }),
        spec_standing(facts) is Broken && facts.own_verified ==> spec_standing(
            spec_after_remember(facts),
        ) is Lapsed,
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

} // verus!
