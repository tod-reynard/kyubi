// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::key_verification`'s cross-verification of own
//! accounts (component 25 of verification.md, KV-9 to KV-12), kept here
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell))
//! and this crate's actor is to ask. The expected answers are written from
//! accounts-and-crypto.md's "Cross-verifying own accounts", apart from the
//! specification. The user IDs and keys are made up. Nothing cross-verifies
//! yet.

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::key_pool::AcctId;
use kyubi_core::key_verification::{
    CrossFacts, CrossPair, CrossQueryPermit, CrossRefusal, MASTER_KEY_LEN, cross_query_permit,
    cross_sign_permit,
};

const A: Acct = Acct(0x0a);
const B: Acct = Acct(0x0b);
const C: Acct = Acct(0x0c);

/// An account of the tests, by a made-up number.
#[derive(Clone, Copy)]
struct Acct(u128);

impl Acct {
    fn id(self) -> AcctId {
        AcctId::new(self.0)
    }
}

fn pair(a: Acct, b: Acct) -> CrossPair {
    CrossPair {
        a: a.id(),
        b: b.id(),
    }
}

const USER_A: &[u8] = b"@a:one.example";
const USER_B: &[u8] = b"@b:two.example";

const POLICIES: [NetworkPolicy; 4] = [
    NetworkPolicy::Tor,
    NetworkPolicy::TorExternal,
    NetworkPolicy::Proxy,
    NetworkPolicy::Direct,
];

fn over_tor(policy: NetworkPolicy) -> bool {
    matches!(policy, NetworkPolicy::Tor | NetworkPolicy::TorExternal)
}

/// A asks about B, both direct, with the list given.
fn facts(pairs: Option<&[CrossPair]>) -> CrossFacts<'_> {
    CrossFacts {
        signer: A.id(),
        signed: B.id(),
        signer_user: USER_A,
        signed_user: USER_B,
        pairs,
        signer_policy: NetworkPolicy::Direct,
        signed_policy: NetworkPolicy::Direct,
        linkage_confirmed: false,
    }
}

/// A query permit for A about B, from a list that holds the pair.
fn query() -> CrossQueryPermit {
    let pairs = [pair(A, B)];
    cross_query_permit(&facts(Some(&pairs))).expect("a listed pair may ask")
}

/// The two master keys of one comparison: the fetched one and the held one.
type Keys<'a> = (Option<&'a [u8]>, Option<&'a [u8]>);

/// A key of `len` bytes that counts up from `first`.
fn key(first: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|at| first.wrapping_add(u8::try_from(at % 251).expect("below 251")))
        .collect()
}

/// KV-9: the default, an empty list, permits nothing, and neither does a
/// setting that could not be read, whatever else holds.
#[test]
fn kv9_off_by_default() {
    let none: [CrossPair; 0] = [];
    for confirmed in [false, true] {
        let mut asked = facts(Some(&none));
        asked.linkage_confirmed = confirmed;
        assert_eq!(
            cross_query_permit(&asked).err(),
            Some(CrossRefusal::NotListed)
        );
        let mut unread = facts(None);
        unread.linkage_confirmed = confirmed;
        assert_eq!(
            cross_query_permit(&unread).err(),
            Some(CrossRefusal::Unread)
        );
    }
}

/// KV-9: a pair is listed in either order, at any place of the list, and a
/// list of other pairs lists it not.
#[test]
fn kv9_a_pair_is_listed_in_either_order() {
    let lists: [(&[CrossPair], bool); 6] = [
        (&[pair(A, B)], true),
        (&[pair(B, A)], true),
        (&[pair(A, C), pair(B, A)], true),
        (&[pair(A, C), pair(C, B)], false),
        (&[pair(A, A), pair(B, B)], false),
        (&[pair(C, C)], false),
    ];
    for (pairs, listed) in lists {
        let answer = cross_query_permit(&facts(Some(pairs)));
        match answer {
            Ok(permit) => {
                assert!(listed, "{pairs:?} listed the pair");
                assert_eq!(permit.signer(), A.id());
                assert_eq!(permit.signed(), B.id());
            }
            Err(refusal) => {
                assert!(!listed, "{pairs:?} did not list the pair");
                assert_eq!(refusal, CrossRefusal::NotListed);
            }
        }
    }
}

/// KV-9: a pair that includes an account routed through Tor needs the
/// second confirmation; every other pair does not.
#[test]
fn kv9_a_tor_pair_needs_the_second_confirmation() {
    let pairs = [pair(A, B)];
    for signer_policy in POLICIES {
        for signed_policy in POLICIES {
            for confirmed in [false, true] {
                let mut asked = facts(Some(&pairs));
                asked.signer_policy = signer_policy;
                asked.signed_policy = signed_policy;
                asked.linkage_confirmed = confirmed;
                let needs = over_tor(signer_policy) || over_tor(signed_policy);
                let answer = cross_query_permit(&asked);
                if needs && !confirmed {
                    assert_eq!(answer.err(), Some(CrossRefusal::Unconfirmed), "{asked:?}");
                } else {
                    assert_eq!(answer.err(), None, "{asked:?}");
                }
            }
        }
    }
}

/// KV-9, KV-12: an account does not cross-verify itself, nor the same user
/// logged in twice, also when the list names them; and the reasons come in
/// order.
#[test]
fn kv9_one_account_or_one_user_is_refused() {
    let pairs = [pair(A, A), pair(A, B)];
    let mut same_account = facts(Some(&pairs));
    same_account.signed = A.id();
    assert_eq!(
        cross_query_permit(&same_account).err(),
        Some(CrossRefusal::SameAccount)
    );
    let mut same_user = facts(Some(&pairs));
    same_user.signed_user = USER_A;
    assert_eq!(
        cross_query_permit(&same_user).err(),
        Some(CrossRefusal::SameUser)
    );
    // Unread comes before everything, one account before one user, and
    // both before the list.
    let mut all = facts(None);
    all.signed = A.id();
    all.signed_user = USER_A;
    assert_eq!(cross_query_permit(&all).err(), Some(CrossRefusal::Unread));
    let none: [CrossPair; 0] = [];
    all.pairs = Some(&none);
    assert_eq!(
        cross_query_permit(&all).err(),
        Some(CrossRefusal::SameAccount)
    );
    all.signed = B.id();
    assert_eq!(cross_query_permit(&all).err(), Some(CrossRefusal::SameUser));
    all.signed_user = USER_B;
    assert_eq!(
        cross_query_permit(&all).err(),
        Some(CrossRefusal::NotListed)
    );
}

/// KV-10, KV-11: two whole keys that are equal give the permit, which
/// names the accounts of the query in its direction and the key compared.
#[test]
fn kv10_equal_keys_give_the_permit() {
    let fetched = key(7, MASTER_KEY_LEN);
    let held = fetched.clone();
    let permit = cross_sign_permit(query(), Some(&fetched), Some(&held))
        .expect("equal keys allow the signature");
    assert_eq!(permit.signer(), A.id());
    assert_eq!(permit.signed(), B.id());
    assert_eq!(permit.key(), fetched.as_slice());
    assert_eq!(MASTER_KEY_LEN, 32);
}

/// KV-10: an absent key gives no permit, also beside another absent key;
/// neither does a key of another length, also when both are equal; and two
/// whole keys that differ in any one byte give `KeysDiffer`.
#[test]
fn kv10_only_two_whole_equal_keys_sign() {
    let whole = key(1, MASTER_KEY_LEN);
    let absent: [Keys<'_>; 3] = [(None, None), (Some(&whole), None), (None, Some(&whole))];
    for (fetched, held) in absent {
        assert_eq!(
            cross_sign_permit(query(), fetched, held).err(),
            Some(CrossRefusal::NoKey)
        );
    }
    for len in [0, 1, 31, 33, 64] {
        let short = key(1, len);
        for (fetched, held) in [
            (short.as_slice(), short.as_slice()),
            (short.as_slice(), whole.as_slice()),
            (whole.as_slice(), short.as_slice()),
        ] {
            assert_eq!(
                cross_sign_permit(query(), Some(fetched), Some(held)).err(),
                Some(CrossRefusal::NoKey),
                "a key of {len} bytes"
            );
        }
    }
    for at in 0..MASTER_KEY_LEN {
        let mut other = whole.clone();
        other[at] ^= 0x01;
        assert_eq!(
            cross_sign_permit(query(), Some(&whole), Some(&other)).err(),
            Some(CrossRefusal::KeysDiffer),
            "a difference at byte {at}"
        );
        assert_eq!(
            cross_sign_permit(query(), Some(&other), Some(&whole)).err(),
            Some(CrossRefusal::KeysDiffer)
        );
    }
}
