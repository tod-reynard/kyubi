// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! That the user's yes goes to the comparison they saw (KV-26, D1414).
//!
//! matrix-sdk-crypto 0.20.0 let a second start put another comparison in the
//! place of the one on the screen (GHSA-45gv-27rj-p9hg). The panel hands back
//! the emoji it drew, and the actor confirms only the comparison that has
//! them.
use vstd::prelude::*;

verus! {

/// KV-26. Whether the emoji that were shown are those of a comparison. Nothing
/// shown is no comparison.
pub open spec fn spec_same_emoji(shown: Seq<u8>, there: Seq<u8>) -> bool {
    shown.len() > 0 && shown == there
}

/// Decides whether the user's yes to the emoji in `shown` confirms the
/// comparison whose emoji are `there`, each by its number in the
/// specification's table.
///
/// - KV-26: exactly when something was shown, and it is the same emoji in the
///   same order.
///
/// The function has no precondition and never panics.
#[must_use]
pub fn same_emoji(shown: &[u8], there: &[u8]) -> (same: bool)
    ensures
        same == spec_same_emoji(shown@, there@),
        // KV-26.
        same <==> shown@.len() > 0 && shown@.len() == there@.len() && forall|i: int|
            0 <= i < shown@.len() ==> shown@[i] == #[trigger] there@[i],
{
    if shown.is_empty() || shown.len() != there.len() {
        return false;
    }
    let mut at: usize = 0;
    while at < shown.len()
        invariant
            shown@.len() == there@.len(),
            at <= shown@.len(),
            forall|i: int| 0 <= i < at ==> shown@[i] == #[trigger] there@[i],
        decreases shown@.len() - at,
    {
        if shown[at] != there[at] {
            return false;
        }
        at += 1;
    }
    proof {
        assert(shown@ =~= there@);
    }
    true
}

/// KV-26 by example: the same seven, one of them another, two of them in
/// another order, and none.
proof fn lemma_kv26_by_example()
    ensures
        spec_same_emoji(seq![1u8, 2, 3, 4, 5, 6, 7], seq![1u8, 2, 3, 4, 5, 6, 7]),
        !spec_same_emoji(seq![1u8, 2, 3, 4, 5, 6, 7], seq![1u8, 2, 3, 4, 5, 6, 8]),
        !spec_same_emoji(seq![1u8, 2, 3, 4, 5, 6, 7], seq![2u8, 1, 3, 4, 5, 6, 7]),
        !spec_same_emoji(seq![1u8, 2, 3, 4, 5, 6, 7], seq![1u8, 2, 3, 4, 5, 6]),
        !spec_same_emoji(Seq::empty(), Seq::empty()),
{
    assert(seq![1u8, 2, 3, 4, 5, 6, 7][6] != seq![1u8, 2, 3, 4, 5, 6, 8][6]);
    assert(seq![1u8, 2, 3, 4, 5, 6, 7][0] != seq![2u8, 1, 3, 4, 5, 6, 7][0]);
    assert(seq![1u8, 2, 3, 4, 5, 6, 7].len() != seq![1u8, 2, 3, 4, 5, 6].len());
}

} // verus!
