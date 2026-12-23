// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The merge sort behind the inbox (component 110 of
//! [verification.md](../../../../docs/verification.md)): it sorts the rooms
//! to find those that stand twice (IB-7), and the groups (IB-8). A list may
//! hold thousands of rooms, so no sort here compares every two.
use vstd::prelude::*;

verus! {

/// What an entry is sorted by: the lower `high` first, then the lower `low`,
/// then the lower `place`.
#[derive(Clone, Copy)]
pub(super) struct Key {
    /// Compared first.
    pub high: u64,
    /// Compared where `high` is the same.
    pub low: u64,
    /// The entry's place, compared last.
    pub place: usize,
}

/// Whether `a` stands before `b`.
pub(super) open spec fn spec_key_before(a: Key, b: Key) -> bool {
    ||| a.high < b.high
    ||| a.high == b.high && a.low < b.low
    ||| a.high == b.high && a.low == b.low && a.place < b.place
}

/// Whether the keys stand in the order of their places, each once.
pub(super) open spec fn spec_as_given(keys: Seq<Key>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < keys.len() ==> (#[trigger] keys[i]).place < (#[trigger] keys[j]).place
}

/// Whether each key stands before every later one.
pub(super) open spec fn spec_ascending(keys: Seq<Key>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < keys.len() ==> spec_key_before(#[trigger] keys[i], #[trigger] keys[j])
}

/// Whether `key` is one of those of `keys` from `from` up to `to`.
spec fn spec_among(keys: Seq<Key>, from: int, to: int, key: Key) -> bool {
    exists|i: int| from <= i < to && #[trigger] keys[i] == key
}

/// Whether `list` holds the keys from `from` up to `to`, no other, in order.
spec fn spec_part_sorted(keys: Seq<Key>, from: int, to: int, list: Seq<Key>) -> bool {
    &&& forall|k: int| 0 <= k < list.len() ==> spec_among(keys, from, to, #[trigger] list[k])
    &&& forall|i: int| from <= i < to ==> list.contains(#[trigger] keys[i])
    &&& spec_ascending(list)
}

/// Whether each key of `first` stands before every key of `list` from `from`
/// on.
spec fn spec_before_rest(first: Seq<Key>, list: Seq<Key>, from: int) -> bool {
    forall|j: int, k: int|
        0 <= j < first.len() && from <= k < list.len() ==> spec_key_before(
            #[trigger] first[j],
            #[trigger] list[k],
        )
}

/// Decides whether `a` stands before `b`.
fn key_before(a: Key, b: Key) -> (before: bool)
    ensures
        before == spec_key_before(a, b),
{
    if a.high != b.high {
        a.high < b.high
    } else if a.low != b.low {
        a.low < b.low
    } else {
        a.place < b.place
    }
}

/// Two sorted parts that stand side by side in `keys`, in one sorted list.
fn merged(
    left: &[Key],
    right: &[Key],
    Ghost(keys): Ghost<Seq<Key>>,
    Ghost(from): Ghost<int>,
    Ghost(middle): Ghost<int>,
    Ghost(to): Ghost<int>,
) -> (list: Vec<Key>)
    requires
        0 <= from <= middle <= to <= keys.len(),
        spec_as_given(keys),
        spec_part_sorted(keys, from, middle, left@),
        spec_part_sorted(keys, middle, to, right@),
    ensures
        spec_part_sorted(keys, from, to, list@),
{
    let mut list: Vec<Key> = Vec::new();
    let mut i: usize = 0;
    let mut j: usize = 0;
    while i < left.len() || j < right.len()
        invariant
            0 <= from <= middle <= to <= keys.len(),
            spec_as_given(keys),
            spec_part_sorted(keys, from, middle, left@),
            spec_part_sorted(keys, middle, to, right@),
            i <= left@.len(),
            j <= right@.len(),
            forall|k: int| 0 <= k < list@.len() ==> spec_among(keys, from, to, #[trigger] list@[k]),
            forall|k: int| 0 <= k < i ==> list@.contains(#[trigger] left@[k]),
            forall|k: int| 0 <= k < j ==> list@.contains(#[trigger] right@[k]),
            spec_ascending(list@),
            spec_before_rest(list@, left@, i as int),
            spec_before_rest(list@, right@, j as int),
        decreases left@.len() - i + right@.len() - j,
    {
        let from_left = if i == left.len() {
            false
        } else if j == right.len() {
            true
        } else {
            key_before(left[i], right[j])
        };
        let ghost before = list@;
        let key = if from_left {
            left[i]
        } else {
            right[j]
        };
        list.push(key);
        proof {
            assert(list@[before.len() as int] == key);
            assert forall|key: Key| #[trigger] before.contains(key) implies list@.contains(key) by {
                let k = choose|k: int| 0 <= k < before.len() && before[k] == key;
                assert(list@[k] == key);
            }
        }
        if from_left {
            i += 1;
        } else {
            j += 1;
        }
    }
    list
}

/// The keys from `from` up to `to`, sorted: each half, and the two merged.
fn part_sorted(keys: &[Key], from: usize, to: usize) -> (list: Vec<Key>)
    requires
        from <= to <= keys@.len(),
        spec_as_given(keys@),
    ensures
        spec_part_sorted(keys@, from as int, to as int, list@),
    decreases to - from,
{
    let count = to - from;
    if count < 2 {
        let mut list: Vec<Key> = Vec::new();
        if count == 1 {
            list.push(keys[from]);
            assert(list@[0] == keys@[from as int]);
        }
        return list;
    }
    let middle = from + count / 2;
    let left = part_sorted(keys, from, middle);
    let right = part_sorted(keys, middle, to);
    merged(
        left.as_slice(),
        right.as_slice(),
        Ghost(keys@),
        Ghost(from as int),
        Ghost(middle as int),
        Ghost(to as int),
    )
}

/// The keys in ascending order, in O(n log n).
pub(super) fn sorted(keys: &[Key]) -> (list: Vec<Key>)
    requires
        spec_as_given(keys@),
    ensures
        forall|k: int| 0 <= k < list@.len() ==> keys@.contains(#[trigger] list@[k]),
        forall|i: int| 0 <= i < keys@.len() ==> list@.contains(#[trigger] keys@[i]),
        spec_ascending(list@),
{
    let list = part_sorted(keys, 0, keys.len());
    proof {
        assert forall|k: int| 0 <= k < list@.len() implies keys@.contains(#[trigger] list@[k]) by {
            assert(spec_among(keys@, 0, keys@.len() as int, list@[k]));
        }
    }
    list
}

} // verus!
