// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which cross-signing master key is the account's own, by Kyubi's evidence
//! and not by matrix-sdk's word (D1414).
//!
//! Component 238 of [verification.md](../../../docs/verification.md),
//! properties OI-1 to OI-8.
//!
//! [`own_master`] decides whether the one master key of an identity is the
//! account's own, and gives the only [`OwnMaster`] there is for a yes.
//! [`came`] says how a private key came to this device, which decides whether
//! it is evidence. [`to_keep`] says what is written on Kyubi's record of the
//! key, and [`verdict`] what comes of two answers about one thing. What hangs
//! from the key by signatures is [`trust_chain`](crate::trust_chain)'s, and
//! that a user's yes goes to the emoji they saw is
//! [`same_emoji`](crate::key_verification::same_emoji)'s.
use crate::key_verification::same_emoji;
#[cfg(verus_only)]
use crate::key_verification::spec_same_emoji;
use crate::registry::same_text;
use vstd::prelude::*;

verus! {

/// A public key of 32 bytes, as four numbers of eight bytes each, the first
/// bytes first and big-endian. Ed25519 and Curve25519 keys are never compared
/// with each other.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Key {
    /// Bytes 0 to 7.
    pub a: u64,
    /// Bytes 8 to 15.
    pub b: u64,
    /// Bytes 16 to 23.
    pub c: u64,
    /// Bytes 24 to 31.
    pub d: u64,
}

/// An entry of the `keys` of a cross-signing key. In `ed25519:ABC: "ABC"` the
/// name and the key are the same; nothing but a check makes them so.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NamedKey {
    /// The key that the entry's name spells, none if it spells none.
    pub name: Option<Key>,
    /// The key itself.
    pub key: Key,
}

/// How the private master key came to this device.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Came {
    /// It was made here, with the identity.
    Made,
    /// The user's recovery key opened it.
    Recovered,
    /// It was here when Kyubi looked for the first time, before it had a
    /// record of its own.
    Found,
    /// Another device sent it.
    Sent,
}

/// The private master key on this device.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Held {
    /// The public key that Kyubi's own library derives from it.
    pub gives: Key,
    /// How it came.
    pub came: Came,
}

/// A comparison of emoji that has ended well, as far as matrix-sdk says.
#[derive(Clone, Copy)]
pub struct Comparison<'a> {
    /// Whose device it was with: the user ID.
    pub with: &'a str,
    /// The emoji the user saw and said yes to, by their numbers.
    pub shown: &'a [u8],
    /// Those of the comparison that was confirmed.
    pub confirmed: &'a [u8],
    /// The `keys` of the master key it covered, none where it covered none.
    pub covered: &'a [NamedKey],
}

/// An identity, and all that Kyubi knows for it being the account's.
#[derive(Clone, Copy)]
pub struct OwnFacts<'a> {
    /// The account's user ID.
    pub me: &'a str,
    /// The user ID the identity names.
    pub of: &'a str,
    /// The `keys` of its master key.
    pub keys: &'a [NamedKey],
    /// The key on Kyubi's record.
    pub kept: Option<Key>,
    /// The private master key on this device.
    pub held: Option<Held>,
    /// The comparison with another of the account's devices that just ended.
    pub compared: Option<Comparison<'a>>,
}

/// Why a master key does not count as the account's own.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OwnRefusal {
    /// The identity is somebody else's.
    OtherUser,
    /// It has no key, several, or one under another's name.
    NotOneKey,
    /// The comparison was with somebody else's device.
    OtherPerson,
    /// The user said yes to other emoji than those that were confirmed.
    OtherComparison,
    /// There is evidence, and it is for another key.
    OtherKey,
    /// Another device sent the private key, and nothing else speaks for it.
    OnlySent,
    /// Nothing speaks for it.
    NoEvidence,
}

/// OI-1. The one key of a cross-signing key: the only entry, under its own
/// name.
pub open spec fn spec_only_key(keys: Seq<NamedKey>) -> Option<Key> {
    if keys.len() == 1 && keys[0].name == Some(keys[0].key) {
        Some(keys[0].key)
    } else {
        None
    }
}

/// OI-1. A key under its own name.
pub open spec fn named(key: Key) -> NamedKey {
    NamedKey { name: Some(key), key }
}

/// OI-3. Whether a private key that came this way is evidence, beside this
/// record. What was found at the first look says nothing against a record.
pub open spec fn spec_vouches(came: Came, kept: Option<Key>) -> bool {
    match came {
        Came::Made | Came::Recovered => true,
        Came::Found => kept is None,
        Came::Sent => false,
    }
}

/// OI-4. Whether a comparison says anything: it was with the account's own
/// user, and the user said yes to its emoji.
pub open spec fn spec_counts(me: Seq<char>, compared: Comparison) -> bool {
    compared.with@ == me && spec_same_emoji(compared.shown@, compared.confirmed@)
}

/// OI-4. Whether a comparison covered this key and no other.
pub open spec fn spec_covers(compared: Comparison, key: Key) -> bool {
    spec_only_key(compared.covered@) == Some(key)
}

/// OI-2. Whether anything speaks for this very key.
pub open spec fn spec_evidence(facts: OwnFacts, key: Key) -> bool {
    ||| facts.kept == Some(key)
    ||| facts.held is Some && spec_vouches(facts.held->0.came, facts.kept) && facts.held->0.gives
        == key
    ||| facts.compared is Some && spec_counts(facts.me@, facts.compared->0) && spec_covers(
        facts.compared->0,
        key,
    )
}

/// OI-2 and OI-5. The own master key, or why it is not: the first that holds.
pub open spec fn spec_own_master(facts: OwnFacts) -> Result<Key, OwnRefusal> {
    if facts.of@ != facts.me@ {
        Err(OwnRefusal::OtherUser)
    } else if spec_only_key(facts.keys@) is None {
        Err(OwnRefusal::NotOneKey)
    } else if spec_evidence(facts, spec_only_key(facts.keys@)->0) {
        Ok(spec_only_key(facts.keys@)->0)
    } else if facts.compared is Some && facts.compared->0.with@ != facts.me@ {
        Err(OwnRefusal::OtherPerson)
    } else if facts.compared is Some && !spec_counts(facts.me@, facts.compared->0) {
        Err(OwnRefusal::OtherComparison)
    } else if facts.kept is Some || (facts.held is Some && spec_vouches(
        facts.held->0.came,
        facts.kept,
    )) || (facts.compared is Some && spec_only_key(facts.compared->0.covered@) is Some) {
        Err(OwnRefusal::OtherKey)
    } else if facts.held is Some && facts.held->0.gives == spec_only_key(facts.keys@)->0 {
        Err(OwnRefusal::OnlySent)
    } else {
        Err(OwnRefusal::NoEvidence)
    }
}

/// The account's own master key. Only [`own_master`] makes one.
pub struct OwnMaster {
    user: String,
    key: Key,
}

impl OwnMaster {
    /// Whose it is.
    pub closed spec fn user(self) -> Seq<char> {
        self.user@
    }

    /// The key.
    pub closed spec fn spec_key(self) -> Key {
        self.key
    }

    /// The key, for the account of this user alone.
    pub fn key_for(&self, me: &str) -> (key: Option<Key>)
        ensures
            key == (if self.user() == me@ {
                Some(self.spec_key())
            } else {
                None
            }),
    {
        if same_text(&self.user, me) {
            Some(self.key)
        } else {
            None
        }
    }
}

/// The own master key that a [`spec_own_master`] is asked with: that of this
/// user, and none if it is another's.
pub open spec fn spec_key_for(own: Option<OwnMaster>, me: Seq<char>) -> Option<Key> {
    if own is Some && own->0.user() == me {
        Some(own->0.spec_key())
    } else {
        None
    }
}

/// Whether two keys are the same, in all 32 bytes.
pub(crate) fn same_key(left: Key, right: Key) -> (same: bool)
    ensures
        same == (left == right),
{
    left.a == right.a && left.b == right.b && left.c == right.c && left.d == right.d
}

/// Whether there is a key, and it is this one.
pub(crate) fn is_key(there: Option<Key>, key: Key) -> (same: bool)
    ensures
        same == (there == Some(key)),
{
    match there {
        Some(there) => same_key(there, key),
        None => false,
    }
}

/// OI-3. Whether a private key that came this way is evidence, beside this
/// record.
fn vouches(came: Came, kept: Option<Key>) -> (yes: bool)
    ensures
        yes == spec_vouches(came, kept),
{
    match came {
        Came::Made | Came::Recovered => true,
        Came::Found => kept.is_none(),
        Came::Sent => false,
    }
}

/// Decides whether the master key of an identity is the account's own.
///
/// - OI-1: only an identity of the account's user with exactly one key,
///   under its own name, has an own master key, and it is that one.
/// - OI-2: it is the account's own exactly when something speaks for that
///   very key: Kyubi's record, a private key, or a comparison.
/// - OI-3: a private key speaks for the public key it gives if it was made
///   here or the recovery key opened it, and if it was found at the first
///   look, as long as there is no record. One that another device sent
///   speaks for nothing.
/// - OI-4: a comparison speaks for the one key it covered, under its own
///   name, if it was with the account's own user and the user said yes to
///   its emoji.
/// - OI-5: each refusal has its reason, the first that holds.
///
/// The function has no precondition and never panics.
///
/// # Errors
///
/// OI-5: the first [`OwnRefusal`] that holds.
pub fn own_master(facts: OwnFacts<'_>) -> (own: Result<OwnMaster, OwnRefusal>)
    ensures
        own is Ok <==> spec_own_master(facts) is Ok,
        own is Err ==> own->Err_0 == spec_own_master(facts)->Err_0,
        // OI-1.
        own is Ok ==> {
            let key = own->Ok_0.spec_key();
            &&& own->Ok_0.user() == facts.me@
            &&& facts.of@ == facts.me@
            &&& facts.keys@ =~= seq![
                NamedKey { name: Some(key), key },
            ]
            // OI-2 to OI-4, each piece of evidence written out.
            &&& {
                ||| facts.kept == Some(key)
                ||| facts.held == Some(Held { gives: key, came: Came::Made })
                ||| facts.held == Some(Held { gives: key, came: Came::Recovered })
                ||| facts.held == Some(Held { gives: key, came: Came::Found }) && facts.kept is None
                ||| {
                    &&& facts.compared is Some
                    &&& facts.compared->0.with@ == facts.me@
                    &&& facts.compared->0.shown@ == facts.compared->0.confirmed@
                    &&& facts.compared->0.covered@ =~= seq![NamedKey { name: Some(key), key }]
                }
            }
        },
        // OI-5.
        own is Err && own->Err_0 == OwnRefusal::OtherUser <==> facts.of@ != facts.me@,
        own is Err && own->Err_0 == OwnRefusal::NotOneKey <==> facts.of@ == facts.me@ && !(
        facts.keys@.len() == 1 && facts.keys@[0].name == Some(facts.keys@[0].key)),
        own is Err && own->Err_0 == OwnRefusal::NoEvidence ==> facts.kept is None && (
        facts.compared is Some ==> !(facts.compared->0.covered@.len() == 1
            && facts.compared->0.covered@[0].name == Some(facts.compared->0.covered@[0].key))),
        own is Err && own->Err_0 == OwnRefusal::OnlySent ==> facts.kept is None && facts.held
            == Some(Held { gives: facts.keys@[0].key, came: Came::Sent }),
        // OI-2, the other way round: each piece of evidence is enough.
        facts.of@ == facts.me@ && facts.keys@.len() == 1 && facts.keys@[0].name == Some(
            facts.keys@[0].key,
        ) && ({
            let key = facts.keys@[0].key;
            ||| facts.kept == Some(key)
            ||| facts.held == Some(Held { gives: key, came: Came::Made })
            ||| facts.held == Some(Held { gives: key, came: Came::Recovered })
            ||| facts.held == Some(Held { gives: key, came: Came::Found }) && facts.kept is None
            ||| {
                &&& facts.compared is Some
                &&& facts.compared->0.with@ == facts.me@
                &&& facts.compared->0.shown@.len() > 0
                &&& facts.compared->0.shown@ == facts.compared->0.confirmed@
                &&& facts.compared->0.covered@ == seq![NamedKey { name: Some(key), key }]
            }
        }) ==> own is Ok,
        // OI-5.
        own is Err && own->Err_0 == OwnRefusal::OtherPerson <==> own is Err && own->Err_0
            != OwnRefusal::OtherUser && own->Err_0 != OwnRefusal::NotOneKey
            && facts.compared is Some && facts.compared->0.with@ != facts.me@,
        own is Err && own->Err_0 == OwnRefusal::OtherComparison <==> own is Err && own->Err_0
            != OwnRefusal::OtherUser && own->Err_0 != OwnRefusal::NotOneKey
            && facts.compared is Some && facts.compared->0.with@ == facts.me@ && !(
        facts.compared->0.shown@.len() > 0 && facts.compared->0.shown@
            == facts.compared->0.confirmed@),
        own is Err && own->Err_0 == OwnRefusal::OtherKey ==> facts.kept is Some || (
        facts.held is Some && facts.held->0.came != Came::Sent) || (facts.compared is Some
            && facts.compared->0.covered@.len() == 1),
{
    if !same_text(facts.of, facts.me) {
        return Err(OwnRefusal::OtherUser);
    }
    let Some(key) = only_key(facts.keys) else {
        return Err(OwnRefusal::NotOneKey);
    };
    let held = match facts.held {
        Some(held) if vouches(held.came, facts.kept) => Some(held.gives),
        _ => None,
    };
    let with_me = match facts.compared {
        Some(compared) => same_text(compared.with, facts.me),
        None => false,
    };
    let counts = match facts.compared {
        Some(compared) => with_me && same_emoji(compared.shown, compared.confirmed),
        None => false,
    };
    let covered = match facts.compared {
        Some(compared) if counts => only_key(compared.covered),
        _ => None,
    };
    if is_key(facts.kept, key) || is_key(held, key) || is_key(covered, key) {
        Ok(OwnMaster { user: facts.me.to_owned(), key })
    } else if facts.compared.is_some() && !with_me {
        Err(OwnRefusal::OtherPerson)
    } else if facts.compared.is_some() && !counts {
        Err(OwnRefusal::OtherComparison)
    } else if facts.kept.is_some() || held.is_some() || covered.is_some() {
        Err(OwnRefusal::OtherKey)
    } else {
        match facts.held {
            Some(held) if same_key(held.gives, key) => Err(OwnRefusal::OnlySent),
            _ => Err(OwnRefusal::NoEvidence),
        }
    }
}

/// Decides which key a master key has, for any identity.
///
/// - OI-1: that of its only entry, exactly when it has one and that is under
///   its own name.
///
/// The function has no precondition and never panics.
#[must_use]
pub fn only_key(keys: &[NamedKey]) -> (key: Option<Key>)
    ensures
        key == spec_only_key(keys@),
        // OI-1.
        key is Some <==> exists|only: Key| keys@ =~= seq![#[trigger] named(only)],
        key is Some ==> keys@ =~= seq![named(key->0)],
{
    if keys.len() == 1 && is_key(keys[0].name, keys[0].key) {
        Some(keys[0].key)
    } else {
        None
    }
}

/// What is known of a private master key each time it is stored.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Arrival {
    /// The public key that Kyubi's own library derives from it.
    pub gives: Key,
    /// Likewise from the private master key that the user's recovery key
    /// opened just now, none if it opened none.
    pub opened: Option<Key>,
    /// What Kyubi noted of the private master key that was stored before.
    pub known: Option<Held>,
    /// Kyubi looks at this account's keys for the first time, and has no
    /// record of any kind.
    pub first_look: bool,
    /// The public identity was stored in the same step.
    pub with_identity: bool,
}

/// OI-6. How it came: the first that holds.
pub open spec fn spec_came(arrival: Arrival) -> Came {
    if arrival.opened == Some(arrival.gives) {
        Came::Recovered
    } else if arrival.known is Some && arrival.known->0.gives == arrival.gives {
        arrival.known->0.came
    } else if arrival.first_look {
        Came::Found
    } else if arrival.with_identity {
        Came::Made
    } else {
        Came::Sent
    }
}

/// Decides how a private master key came to this device.
///
/// - OI-6: *recovered* when the recovery key opened this very key; else as
///   it was noted before, when it is the key that was there already; else,
///   for a key that is new, *found* at the first look, *made* when the
///   identity came with it, and *sent* otherwise.
///
/// The function has no precondition and never panics.
#[must_use]
pub fn came(arrival: Arrival) -> (how: Came)
    ensures
        how == spec_came(arrival),
        // OI-6. A key that is there already changes only by being opened.
        arrival.known == Some(Held { gives: arrival.gives, came: Came::Sent }) ==> (how
            != Came::Sent <==> arrival.opened == Some(arrival.gives)),
        // A new one counts as sent unless something says otherwise.
        arrival.known is None ==> (how == Came::Sent <==> arrival.opened != Some(arrival.gives)
            && !arrival.first_look && !arrival.with_identity),
        // OI-6. What the recovery key opened is recovered, whatever was noted.
        arrival.opened == Some(arrival.gives) ==> how == Came::Recovered,
        // OI-6. Else a key that was there keeps what was noted of it.
        arrival.opened != Some(arrival.gives) && arrival.known is Some && arrival.known->0.gives
            == arrival.gives ==> how == arrival.known->0.came,
        // OI-6. What was noted of another key says nothing of this one.
        arrival.opened != Some(arrival.gives) && (arrival.known is None || arrival.known->0.gives
            != arrival.gives) ==> (how == Came::Found <==> arrival.first_look) && (how == Came::Made
            <==> !arrival.first_look && arrival.with_identity) && how != Came::Recovered,
{
    if is_key(arrival.opened, arrival.gives) {
        return Came::Recovered;
    }
    match arrival.known {
        Some(known) if same_key(known.gives, arrival.gives) => known.came,
        _ => if arrival.first_look {
            Came::Found
        } else if arrival.with_identity {
            Came::Made
        } else {
            Came::Sent
        },
    }
}

/// OI-7. What is to be written on the record of this user's account.
pub open spec fn spec_to_keep(own: OwnMaster, me: Seq<char>, kept: Option<Key>) -> Option<Key> {
    if own.user() == me && kept != Some(own.spec_key()) {
        Some(own.spec_key())
    } else {
        None
    }
}

/// Decides what is written on Kyubi's record of the own master key.
///
/// - OI-7: the own master key, exactly when it is that of this account and
///   the record has another or none.
///
/// The function has no precondition and never panics.
pub fn to_keep(own: &OwnMaster, me: &str, kept: Option<Key>) -> (write: Option<Key>)
    ensures
        write == spec_to_keep(*own, me@, kept),
        // OI-7. Once it is written, the record has the own master key, and
        // nothing is left to write.
        own.user() == me@ ==> (if write is Some {
            write
        } else {
            kept
        }) == Some(own.spec_key()),
        write is Some ==> write != kept && own.user() == me@,
{
    if same_text(&own.user, me) && !is_key(kept, own.key) {
        Some(own.key)
    } else {
        None
    }
}

/// What comes of matrix-sdk's answer and Kyubi's own about one thing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Both say yes.
    Trusted,
    /// matrix-sdk says no, which settles it.
    NotTrusted,
    /// matrix-sdk says yes and Kyubi no: it is not trusted, and that is told.
    Disagree,
}

/// OI-8. The two answers put together.
pub open spec fn spec_verdict(sdk: bool, ours: bool) -> Verdict {
    if !sdk {
        Verdict::NotTrusted
    } else if ours {
        Verdict::Trusted
    } else {
        Verdict::Disagree
    }
}

/// Puts the two answers together.
///
/// - OI-8: a thing is trusted exactly when both say yes, and the two disagree
///   exactly when matrix-sdk alone does.
///
/// The function has no precondition and never panics.
#[must_use]
pub fn verdict(sdk: bool, ours: bool) -> (answer: Verdict)
    ensures
        answer == spec_verdict(sdk, ours),
        // OI-8.
        answer == Verdict::Trusted <==> sdk && ours,
        answer == Verdict::Disagree <==> sdk && !ours,
        answer == Verdict::NotTrusted <==> !sdk,
{
    if !sdk {
        Verdict::NotTrusted
    } else if ours {
        Verdict::Trusted
    } else {
        Verdict::Disagree
    }
}

/// OI-3. Without a record and without a comparison, a private key that another
/// device sent makes no master key the account's own, whatever it gives.
proof fn lemma_oi3_a_key_that_was_sent_is_no_evidence(facts: OwnFacts)
    requires
        facts.kept is None,
        facts.compared is None,
        facts.held is Some,
        facts.held->0.came == Came::Sent,
    ensures
        spec_own_master(facts) is Err,
{
}

/// OI-3 and OI-6, over two stores of the same key. A private key that another
/// device sent stays without weight however often it is stored again: with the
/// identity, in a recovery that opened nothing or another key, or after any
/// other step. Only the recovery key changes that.
proof fn lemma_oi6_a_key_that_was_sent_stays_sent(facts: OwnFacts, first: Arrival, again: Arrival)
    requires
        spec_came(first) == Came::Sent,
        again.gives == first.gives,
        again.known == Some(Held { gives: first.gives, came: spec_came(first) }),
        again.opened != Some(again.gives),
        facts.kept is None,
        facts.compared is None,
        facts.held == Some(Held { gives: again.gives, came: spec_came(again) }),
    ensures
        spec_own_master(facts) is Err,
{
}

/// OI-3 and OI-6. A key that was made here or opened by the recovery key
/// keeps its weight when it is stored again by itself, as matrix-sdk does
/// once the homeserver has the identity.
proof fn lemma_oi6_a_key_that_was_made_stays_made(facts: OwnFacts, key: Key, again: Arrival)
    requires
        again.gives == key,
        again.known == Some(Held { gives: key, came: Came::Made }) || again.known == Some(
            Held { gives: key, came: Came::Recovered },
        ),
        facts.of@ == facts.me@,
        facts.keys@ == seq![named(key)],
        facts.held == Some(Held { gives: key, came: spec_came(again) }),
    ensures
        spec_own_master(facts) == Ok::<Key, OwnRefusal>(key),
{
}

/// OI-2. What speaks for one key never makes another the account's own: with
/// the same evidence, two identities that both pass have a key that the
/// evidence names each.
proof fn lemma_oi2_a_new_identity_needs_evidence_of_its_own(before: OwnFacts, after: OwnFacts)
    requires
        spec_own_master(before) is Ok,
        after.kept == Some(spec_own_master(before)->Ok_0),
        after.held is None,
        after.compared is None,
        spec_own_master(after) is Ok,
    ensures
        spec_own_master(after) == spec_own_master(before),
{
}

/// OI-2 and OI-5 by example. The flaws of matrix-sdk-crypto 0.20.0 that the
/// homeserver's own identity got through by, and ordinary use beside each.
/// `theirs` is the homeserver's key and `mine` the account's.
proof fn lemma_oi_by_example<'a>(
    mine: Key,
    theirs: Key,
    facts: OwnFacts<'a>,
    sent: Comparison<'a>,
    nothing: &'a [NamedKey],
    both: &'a [NamedKey],
)
    requires
        nothing@.len() == 0,
        both@ == seq![named(mine), named(theirs)],
        mine != theirs,
        facts.of@ == facts.me@,
        facts.keys@ == seq![NamedKey { name: Some(theirs), key: theirs }],
        facts.compared is None,
        sent.with@ == facts.me@,
        sent.covered@ == seq![NamedKey { name: Some(theirs), key: theirs }],
        sent.confirmed@ == seq![1u8, 2, 3, 4, 5, 6, 7],
    ensures
// Recovery that opened nothing (GHSA-f7mj-mq4w-h54w).

        spec_own_master(OwnFacts { kept: None, held: None, ..facts }) == Err::<Key, OwnRefusal>(
            OwnRefusal::NoEvidence,
        ),
        // And one that opened the account's real key.
        spec_own_master(
            OwnFacts {
                kept: None,
                held: Some(Held { gives: mine, came: Came::Recovered }),
                ..facts
            },
        ) == Err::<Key, OwnRefusal>(OwnRefusal::OtherKey),
        // The homeserver names another identity than the one on record.
        spec_own_master(OwnFacts { kept: Some(mine), held: None, ..facts }) == Err::<
            Key,
            OwnRefusal,
        >(OwnRefusal::OtherKey),
        // And its planted device sends the private key for it.
        spec_own_master(
            OwnFacts { kept: None, held: Some(Held { gives: theirs, came: Came::Sent }), ..facts },
        ) == Err::<Key, OwnRefusal>(OwnRefusal::OnlySent),
        // Another comparison than the one the user saw (GHSA-45gv-27rj-p9hg).
        sent.shown@ == seq![1u8, 2, 3, 4, 5, 6, 8] ==> spec_own_master(
            OwnFacts { kept: None, held: None, compared: Some(sent), ..facts },
        ) == Err::<Key, OwnRefusal>(OwnRefusal::OtherComparison),
        // The one they saw.
        sent.shown@ == sent.confirmed@ ==> spec_own_master(
            OwnFacts { kept: None, held: None, compared: Some(sent), ..facts },
        ) == Ok::<Key, OwnRefusal>(theirs),
        // A comparison that covered no key, as with an own device that is new.
        spec_own_master(
            OwnFacts {
                kept: None,
                held: None,
                compared: Some(Comparison { shown: sent.confirmed, covered: nothing, ..sent }),
                ..facts
            },
        ) == Err::<Key, OwnRefusal>(OwnRefusal::NoEvidence),
        // A second key among those covered.
        spec_own_master(
            OwnFacts {
                kept: None,
                held: None,
                compared: Some(Comparison { shown: sent.confirmed, covered: both, ..sent }),
                ..facts
            },
        ) is Err,
        // A reset made here replaces what is on record.
        spec_own_master(
            OwnFacts {
                kept: Some(mine),
                held: Some(Held { gives: theirs, came: Came::Made }),
                ..facts
            },
        ) == Ok::<Key, OwnRefusal>(theirs),
{
    assert(sent.covered@[0] == NamedKey { name: Some(theirs), key: theirs });
    assert(seq![1u8, 2, 3, 4, 5, 6, 8][6] != seq![1u8, 2, 3, 4, 5, 6, 7][6]);
}

/// OI-1. A second master key in the identity (GHSA-88h7-52fr-r3r8), whatever
/// speaks for either.
proof fn lemma_oi1_a_second_key(facts: OwnFacts, honest: NamedKey, theirs: NamedKey)
    requires
        facts.of@ == facts.me@,
        facts.keys@ == seq![theirs, honest],
    ensures
        spec_own_master(facts) == Err::<Key, OwnRefusal>(OwnRefusal::NotOneKey),
{
}

} // verus!
