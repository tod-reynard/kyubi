// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Cross-verifying two of the user's own accounts: whether one account may
//! ask its homeserver for the other's identity, and whether it may then
//! sign the other's master key.
//!
//! Properties KV-9 to KV-12 of component 25 of
//! [verification.md](../../../../docs/verification.md). The rule is
//! accounts-and-crypto.md's, under *Cross-verifying own accounts*: it is
//! off unless the pair is listed in `security.encryption.cross_verify`, a pair that
//! includes a Tor account needs a second confirmation, and account A signs
//! account B's master key only when the key A's homeserver returned for B
//! equals the key B's own client holds for itself.
//!
//! The shell asks twice, for one direction at a time. Before A's key query
//! for B leaves, it asks [`cross_query_permit`] with the setting as it was
//! read then. With the permit it sends the query, reads both master keys
//! and hands the permit to [`cross_sign_permit`], which answers the
//! [`CrossSignPermit`] the signing call takes. No signing permit exists
//! without a query permit, so nothing is signed for a pair that is not
//! listed.
use crate::egress::NetworkPolicy;
use crate::key_pool::AcctId;
use crate::settings::bytes_eq;
use vstd::prelude::*;

verus! {

/// The number of bytes of an Ed25519 public key, which a master key is
/// (vodozemac 0.11.2, `Ed25519PublicKey::LENGTH`).
pub const MASTER_KEY_LEN: usize = 32;

/// KV-9. Whether `security.encryption.cross_verify` lists the pair of `x` and `y`, in
/// either order.
pub closed spec fn spec_listed(pairs: Seq<CrossPair>, x: AcctId, y: AcctId) -> bool {
    exists|i: int|
        0 <= i < pairs.len() && (((#[trigger] pairs[i]).a == x && pairs[i].b == y) || (pairs[i].a
            == y && pairs[i].b == x))
}

/// KV-9. Whether an account under `policy` is routed through Tor.
pub closed spec fn spec_over_tor(policy: NetworkPolicy) -> bool {
    policy is Tor || policy is TorExternal
}

/// KV-9, KV-12. Why the key query of a cross-verification may not leave,
/// the first that applies: the setting could not be read; the two accounts
/// are one; they are the same user; the pair is not listed; one of them is
/// routed through Tor and the linkage was not confirmed.
pub closed spec fn spec_query_refusal(facts: CrossFacts<'_>) -> Option<CrossRefusal> {
    match facts.pairs {
        None => Some(CrossRefusal::Unread),
        Some(pairs) => if facts.signer == facts.signed {
            Some(CrossRefusal::SameAccount)
        } else if facts.signer_user@ == facts.signed_user@ {
            Some(CrossRefusal::SameUser)
        } else if !spec_listed(pairs@, facts.signer, facts.signed) {
            Some(CrossRefusal::NotListed)
        } else if (spec_over_tor(facts.signer_policy) || spec_over_tor(facts.signed_policy))
            && !facts.linkage_confirmed {
            Some(CrossRefusal::Unconfirmed)
        } else {
            None
        },
    }
}

/// KV-10, KV-12. Why the two master keys do not allow a signature: one of
/// them is absent or is not 32 bytes long, or they differ.
pub closed spec fn spec_keys_refusal(fetched: Option<&[u8]>, held: Option<&[u8]>) -> Option<
    CrossRefusal,
> {
    match (fetched, held) {
        (Some(f), Some(h)) => if f@.len() != MASTER_KEY_LEN || h@.len() != MASTER_KEY_LEN {
            Some(CrossRefusal::NoKey)
        } else if f@ != h@ {
            Some(CrossRefusal::KeysDiffer)
        } else {
            None
        },
        _ => Some(CrossRefusal::NoKey),
    }
}

/// One entry of `security.encryption.cross_verify`: two accounts that may verify each
/// other. The order of the two means nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CrossPair {
    /// One account of the pair.
    pub a: AcctId,
    /// The other.
    pub b: AcctId,
}

/// What the shell knows before account `signer` asks its homeserver for
/// the identity of account `signed`.
#[derive(Clone, Copy)]
pub struct CrossFacts<'a> {
    /// The account that would sign.
    pub signer: AcctId,
    /// The account whose master key would be signed.
    pub signed: AcctId,
    /// The signer's user ID, as its UTF-8 bytes.
    pub signer_user: &'a [u8],
    /// The signed account's user ID, as its UTF-8 bytes.
    pub signed_user: &'a [u8],
    /// `security.encryption.cross_verify` as it was read, or `None` when the read
    /// failed.
    pub pairs: Option<&'a [CrossPair]>,
    /// The signer's network policy.
    pub signer_policy: NetworkPolicy,
    /// The signed account's network policy.
    pub signed_policy: NetworkPolicy,
    /// Whether the user gave the second confirmation, which names the
    /// linkage on both homeservers.
    pub linkage_confirmed: bool,
}

/// Why a cross-verification does not go on. Nothing is sent or signed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CrossRefusal {
    /// `security.encryption.cross_verify` could not be read.
    Unread,
    /// The signer and the signed account are one account.
    SameAccount,
    /// The two accounts are the same user, logged in twice.
    SameUser,
    /// The pair is not listed in `security.encryption.cross_verify`.
    NotListed,
    /// One of the two is routed through Tor, and the linkage was not
    /// confirmed.
    Unconfirmed,
    /// A master key is absent, or is not 32 bytes long.
    NoKey,
    /// The key the signer's homeserver returned is not the key the signed
    /// account holds for itself.
    KeysDiffer,
}

/// The permission for one account to ask its homeserver for the identity
/// of another of the user's accounts. Only [`cross_query_permit`] makes
/// one, it cannot be copied, and [`cross_sign_permit`] takes it.
pub struct CrossQueryPermit {
    signer: AcctId,
    signed: AcctId,
}

impl CrossQueryPermit {
    /// The account that asks, as a spec value.
    pub closed spec fn spec_signer(&self) -> AcctId {
        self.signer
    }

    /// The account asked about, as a spec value.
    pub closed spec fn spec_signed(&self) -> AcctId {
        self.signed
    }

    /// The account that asks, and would sign.
    pub fn signer(&self) -> (r: AcctId)
        ensures
            r == self.spec_signer(),
    {
        self.signer
    }

    /// The account asked about, whose master key would be signed.
    pub fn signed(&self) -> (r: AcctId)
        ensures
            r == self.spec_signed(),
    {
        self.signed
    }
}

/// The permission for one account to sign the master key of another of the
/// user's accounts. Only [`cross_sign_permit`] makes one, from a
/// [`CrossQueryPermit`] and two keys that are equal, and it cannot be
/// copied. It names the key that was compared.
pub struct CrossSignPermit {
    signer: AcctId,
    signed: AcctId,
    key: Vec<u8>,
}

impl CrossSignPermit {
    /// The key that was compared is a whole master key.
    #[verifier::type_invariant]
    spec fn inv(self) -> bool {
        self.key@.len() == MASTER_KEY_LEN
    }

    /// The account that signs, as a spec value.
    pub closed spec fn spec_signer(&self) -> AcctId {
        self.signer
    }

    /// The account whose master key is signed, as a spec value.
    pub closed spec fn spec_signed(&self) -> AcctId {
        self.signed
    }

    /// The master key that was compared, as a spec value.
    pub closed spec fn spec_key(&self) -> Seq<u8> {
        self.key@
    }

    /// The account that signs.
    pub fn signer(&self) -> (r: AcctId)
        ensures
            r == self.spec_signer(),
    {
        self.signer
    }

    /// The account whose master key is signed.
    pub fn signed(&self) -> (r: AcctId)
        ensures
            r == self.spec_signed(),
    {
        self.signed
    }

    /// The master key that was compared: the signing call signs an
    /// identity only while its master key is still this one.
    pub fn key(&self) -> (r: &[u8])
        ensures
            r@ == self.spec_key(),
            r@.len() == MASTER_KEY_LEN,
    {
        proof {
            use_type_invariant(self);
        }
        self.key.as_slice()
    }
}

/// Whether the list holds the pair of `x` and `y`, in either order.
fn listed(pairs: &[CrossPair], x: AcctId, y: AcctId) -> (r: bool)
    ensures
        r == spec_listed(pairs@, x, y),
{
    let mut at: usize = 0;
    while at < pairs.len()
        invariant
            at <= pairs.len(),
            forall|k: int|
                0 <= k < at ==> !(((#[trigger] pairs@[k]).a == x && pairs@[k].b == y) || (
                pairs@[k].a == y && pairs@[k].b == x)),
        decreases pairs.len() - at,
    {
        let pair = pairs[at];
        if (pair.a.same(x) && pair.b.same(y)) || (pair.a.same(y) && pair.b.same(x)) {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether an account under `policy` is routed through Tor.
fn over_tor(policy: NetworkPolicy) -> (r: bool)
    ensures
        r == spec_over_tor(policy),
{
    matches!(policy, NetworkPolicy::Tor | NetworkPolicy::TorExternal)
}

/// A copy of a key's bytes.
fn key_copy(key: &[u8]) -> (r: Vec<u8>)
    ensures
        r@ == key@,
{
    let mut copy: Vec<u8> = Vec::new();
    let mut at: usize = 0;
    while at < key.len()
        invariant
            at <= key.len(),
            copy@ == key@.subrange(0, at as int),
        decreases key.len() - at,
    {
        copy.push(key[at]);
        at += 1;
    }
    copy
}

/// Decides whether account `facts.signer` may ask its homeserver for the
/// identity of account `facts.signed`, the first request of a
/// cross-verification.
///
/// - KV-9: the permit is issued exactly when `security.encryption.cross_verify` was
///   read and lists the pair, in either order; the two are different
///   accounts and different users; and, when either is routed through Tor
///   (`tor` or `tor-external`), the user confirmed the linkage. So with the
///   setting at its default, an empty list, nothing is asked, and a setting
///   that could not be read permits nothing.
/// - KV-11: the permit names the two accounts, in this direction.
/// - KV-12: the function has no precondition and never panics.
///
/// # Errors
///
/// The first reason that applies, in the order of [`CrossRefusal`]'s first
/// five variants. Nothing may be sent.
pub fn cross_query_permit(facts: &CrossFacts<'_>) -> (r: Result<CrossQueryPermit, CrossRefusal>)
    ensures
        match r {
            Ok(permit) => {
                &&& spec_query_refusal(*facts) is None
                &&& permit.spec_signer() == facts.signer
                &&& permit.spec_signed()
                    == facts.signed
                // KV-9. Listed, two accounts, two users, and confirmed over Tor.
                &&& facts.pairs matches Some(pairs) && spec_listed(
                    pairs@,
                    facts.signer,
                    facts.signed,
                )
                &&& facts.signer != facts.signed
                &&& facts.signer_user@ != facts.signed_user@
                &&& spec_over_tor(facts.signer_policy) || spec_over_tor(facts.signed_policy)
                    ==> facts.linkage_confirmed
            },
            Err(e) => spec_query_refusal(*facts) == Some(e) && !(e is NoKey) && !(e is KeysDiffer),
        },
{
    let Some(pairs) = facts.pairs else {
        return Err(CrossRefusal::Unread);
    };
    if facts.signer.same(facts.signed) {
        return Err(CrossRefusal::SameAccount);
    }
    if bytes_eq(facts.signer_user, facts.signed_user) {
        return Err(CrossRefusal::SameUser);
    }
    if !listed(pairs, facts.signer, facts.signed) {
        return Err(CrossRefusal::NotListed);
    }
    if (over_tor(facts.signer_policy) || over_tor(facts.signed_policy))
        && !facts.linkage_confirmed {
        return Err(CrossRefusal::Unconfirmed);
    }
    Ok(CrossQueryPermit { signer: facts.signer, signed: facts.signed })
}

/// Decides whether the account of `query` may sign the other account's
/// master key, from the key its homeserver returned for that account
/// (`fetched`) and the key that account's own client holds for itself
/// (`held`). Each is `None` when the identity has no Ed25519 master key.
///
/// - KV-10: the permit is issued exactly when both keys are there, each is
///   32 bytes long, and they are equal byte for byte. Two absent keys are
///   not equal keys.
/// - KV-11: the permit names the accounts of the query permit it was made
///   from, in the same direction, and the key that was compared. It can
///   only be made from a query permit, so nothing is signed for a pair
///   KV-9 refuses.
/// - KV-12: the function has no precondition and never panics.
///
/// # Errors
///
/// `NoKey` when a key is absent or is not 32 bytes long, and `KeysDiffer`
/// when both are whole and differ. The query permit is spent either way.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the query permit is spent, so that one query allows one comparison"
)]
pub fn cross_sign_permit(
    query: CrossQueryPermit,
    fetched: Option<&[u8]>,
    held: Option<&[u8]>,
) -> (r: Result<CrossSignPermit, CrossRefusal>)
    ensures
        match r {
            Ok(permit) => {
                &&& spec_keys_refusal(fetched, held) is None
                &&& permit.spec_signer() == query.spec_signer()
                &&& permit.spec_signed()
                    == query.spec_signed()
                // KV-10. Both keys whole, and equal.
                &&& fetched matches Some(f) && held matches Some(h) && f@ == h@ && f@.len()
                    == MASTER_KEY_LEN && permit.spec_key() == f@
            },
            Err(e) => spec_keys_refusal(fetched, held) == Some(e) && (e is NoKey
                || e is KeysDiffer),
        },
{
    let Some(fetched_key) = fetched else {
        return Err(CrossRefusal::NoKey);
    };
    let Some(held_key) = held else {
        return Err(CrossRefusal::NoKey);
    };
    if fetched_key.len() != MASTER_KEY_LEN || held_key.len() != MASTER_KEY_LEN {
        return Err(CrossRefusal::NoKey);
    }
    if !bytes_eq(fetched_key, held_key) {
        return Err(CrossRefusal::KeysDiffer);
    }
    Ok(CrossSignPermit { signer: query.signer, signed: query.signed, key: key_copy(fetched_key) })
}

/// KV-9. A query needs the pair's entry: the key query may leave exactly
/// when the setting was read and lists the pair, the two are different
/// accounts and different users, and the linkage was confirmed when either
/// is routed through Tor. An empty list, the default, lists no pair, and a
/// pair is listed in either order.
pub proof fn lemma_kv9_a_query_needs_the_pairs_entry(facts: CrossFacts<'_>)
    ensures
        spec_query_refusal(facts) is None <==> (facts.pairs matches Some(pairs) && spec_listed(
            pairs@,
            facts.signer,
            facts.signed,
        ) && facts.signer != facts.signed && facts.signer_user@ != facts.signed_user@ && ((
        spec_over_tor(facts.signer_policy) || spec_over_tor(facts.signed_policy))
            ==> facts.linkage_confirmed)),
        facts.pairs is None ==> spec_query_refusal(facts) == Some(CrossRefusal::Unread),
        facts.pairs matches Some(pairs) && pairs@.len() == 0 ==> spec_query_refusal(facts) is Some,
        forall|pairs: Seq<CrossPair>, x: AcctId, y: AcctId| #[trigger]
            spec_listed(pairs, x, y) == spec_listed(pairs, y, x),
        forall|policy: NetworkPolicy| #[trigger]
            spec_over_tor(policy) <==> policy is Tor || policy is TorExternal,
{
}

/// KV-10. Only equal keys sign: the comparison allows a signature exactly
/// when both keys are there, each is 32 bytes long, and they are equal. An
/// absent key, also beside another absent one, and a key of another length
/// give `NoKey`; two whole keys that differ give `KeysDiffer`.
pub proof fn lemma_kv10_only_equal_keys_sign(fetched: Option<&[u8]>, held: Option<&[u8]>)
    ensures
        spec_keys_refusal(fetched, held) is None <==> (fetched matches Some(f) && held matches Some(
            h,
        ) && f@.len() == MASTER_KEY_LEN && h@.len() == MASTER_KEY_LEN && f@ == h@),
        fetched is None || held is None ==> spec_keys_refusal(fetched, held) == Some(
            CrossRefusal::NoKey,
        ),
        spec_keys_refusal(fetched, held) == Some(CrossRefusal::KeysDiffer) <==> (
        fetched matches Some(f) && held matches Some(h) && f@.len() == MASTER_KEY_LEN && h@.len()
            == MASTER_KEY_LEN && f@ != h@),
        spec_keys_refusal(fetched, held) is Some ==> spec_keys_refusal(fetched, held) == Some(
            CrossRefusal::NoKey,
        ) || spec_keys_refusal(fetched, held) == Some(CrossRefusal::KeysDiffer),
{
}

/// KV-12. The reasons come in order: the unread setting before everything,
/// then one account, one user, a pair that is not listed, and last the
/// confirmation, which is asked for only of a listed pair.
pub proof fn lemma_kv12_reasons_in_order(facts: CrossFacts<'_>)
    ensures
        spec_query_refusal(facts) == Some(CrossRefusal::SameAccount) <==> facts.pairs is Some
            && facts.signer == facts.signed,
        spec_query_refusal(facts) == Some(CrossRefusal::SameUser) <==> facts.pairs is Some
            && facts.signer != facts.signed && facts.signer_user@ == facts.signed_user@,
        spec_query_refusal(facts) == Some(CrossRefusal::Unconfirmed) ==> (facts.pairs matches Some(
            pairs,
        ) && spec_listed(pairs@, facts.signer, facts.signed) && !facts.linkage_confirmed),
        !(spec_query_refusal(facts) == Some(CrossRefusal::NoKey)),
        !(spec_query_refusal(facts) == Some(CrossRefusal::KeysDiffer)),
{
}

} // verus!
