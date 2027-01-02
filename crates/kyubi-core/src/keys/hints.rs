// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Hint mode: which label each target on screen gets, and what a keystroke
//! does to the labels.
//!
//! Component 15 of [verification.md](../../../../docs/verification.md),
//! properties KT-4 to KT-8 and KT-19
//! ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#hint-mode)).
//! The shell collects the targets that are visible, with an identifier of
//! its own and the left, top and bottom edges of each one's bounds in whole
//! pixels, and the letters of `controls.keyboard.hint_alphabet` as code points.
//! [`hint_labels`] gives every target one label, in reading order: by rows
//! from the top, and from the left within a row (KT-19). Targets whose
//! vertical extents overlap are in one row. While the mode is on,
//! the shell hands every key to [`hint_narrow`] with the letters typed so
//! far, and carries out the answer: it shows the labels that are left, runs
//! the completed target's action, or leaves the mode.
//!
//! Labels are the numbers of the targets' places in reading order, written
//! with the alphabet's distinct letters as digits, all with as many digits
//! as the last place needs. So they are distinct, none starts another, and
//! they follow the alphabet's order as the targets follow reading order.
use vstd::prelude::*;

verus! {

/// KT-7. The alphabet's distinct letters, each at the place of its first
/// occurrence.
pub closed spec fn spec_distinct(alphabet: Seq<u32>) -> Seq<u32>
    decreases alphabet.len(),
{
    if alphabet.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_distinct(alphabet.drop_last());
        if before.contains(alphabet.last()) {
            before
        } else {
            before.push(alphabet.last())
        }
    }
}

/// `base` to the `exp`.
pub closed spec fn spec_pow(base: nat, exp: nat) -> nat
    decreases exp,
{
    if exp == 0 {
        1
    } else {
        base * spec_pow(base, (exp - 1) as nat)
    }
}

/// KT-4. Whether `len` is the length of the labels of `count` targets under
/// `base` letters: the least length of at least 1 with which `base` letters
/// write `count` different labels, which is `max(1, ceil(log_base count))`.
pub closed spec fn spec_label_len(count: nat, base: nat, len: nat) -> bool {
    &&& len >= 1
    &&& spec_pow(base, len) >= count
    &&& len == 1 || spec_pow(base, (len - 1) as nat) < count
}

/// The digit of `value` at `place`, counted from the least, in the base
/// `base`.
pub closed spec fn spec_digit(value: nat, base: nat, place: nat) -> nat
    decreases place,
{
    if place == 0 {
        value % base
    } else {
        spec_digit(value / base, base, (place - 1) as nat)
    }
}

/// KT-4, KT-5. The label of the target at `position` in reading order: the
/// number `position` written with `len` digits, the greatest place first,
/// where the digits are `letters`.
pub closed spec fn spec_label(position: nat, len: nat, letters: Seq<u32>) -> Seq<u32> {
    Seq::new(
        len,
        |u: int| letters[spec_digit(position, letters.len(), (len - 1 - u) as nat) as int],
    )
}

/// KT-19. Whether the horizontal line at `y` crosses no target: no target
/// has its top edge above the line and its bottom edge below it. A target's
/// vertical extent runs from its top edge, counted in, to its bottom edge,
/// not counted in, so a line along an edge of a target does not cross it.
pub closed spec fn spec_row_line(targets: Seq<HintTarget>, y: int) -> bool {
    forall|t: int|
        0 <= t < targets.len() ==> !((#[trigger] targets[t]).top < y && y < targets[t].bottom)
}

/// KT-19. Whether target `a`'s row is above target `b`'s: a line that
/// crosses no target lies below `a`'s top edge and not below `b`'s.
pub closed spec fn row_above(targets: Seq<HintTarget>, a: int, b: int) -> bool {
    exists|y: int| #[trigger] spec_row_line(targets, y) && targets[a].top < y <= targets[b].top
}

/// KT-19. Whether targets `a` and `b` are in one row: neither's row is
/// above the other's. Two targets whose vertical extents overlap are, and so
/// are two targets joined by a chain of targets each overlapping the next.
pub closed spec fn same_row(targets: Seq<HintTarget>, a: int, b: int) -> bool {
    !row_above(targets, a, b) && !row_above(targets, b, a)
}

/// KT-19. Whether target `a` comes before target `b` in reading order: the
/// one in the row above; in one row, the one whose left edge is further
/// left, then the one whose top edge is higher, then the one the shell
/// listed first.
pub closed spec fn reads_before(targets: Seq<HintTarget>, a: int, b: int) -> bool {
    let first = targets[a];
    let second = targets[b];
    row_above(targets, a, b) || (same_row(targets, a, b) && (first.left < second.left || (first.left
        == second.left && (first.top < second.top || (first.top == second.top && a < b)))))
}

/// KT-4. Whether a label names the target at place `j` of the shell's list.
pub closed spec fn labelled(labels: Seq<HintLabel>, j: int) -> bool {
    exists|i: int| 0 <= i < labels.len() && (#[trigger] labels[i]).source == j
}

/// KT-4, KT-5. Whether `labels` are the labels of `targets` under the
/// distinct letters `letters`: one label for each target, the targets in
/// reading order, and the label of each place the number of the place
/// written with the labels' common length.
pub closed spec fn labels_ok(
    labels: Seq<HintLabel>,
    targets: Seq<HintTarget>,
    letters: Seq<u32>,
) -> bool {
    &&& labels.len() == targets.len()
    &&& forall|i: int|
        0 <= i < labels.len() ==> 0 <= (#[trigger] labels[i]).source < targets.len()
            && labels[i].target == targets[labels[i].source as int].id
    &&& forall|j: int| 0 <= j < targets.len() ==> #[trigger] labelled(labels, j)
    &&& forall|i: int, k: int|
        0 <= i < k < labels.len() ==> reads_before(
            targets,
            (#[trigger] labels[i]).source as int,
            (#[trigger] labels[k]).source as int,
        )
    &&& exists|len: nat|
        #![trigger spec_label_len(targets.len(), letters.len(), len)]
        spec_label_len(targets.len(), letters.len(), len) && forall|i: int|
            0 <= i < labels.len() ==> (#[trigger] labels[i]).label@ == spec_label(
                i as nat,
                len,
                letters,
            )
}

/// KT-6. Whether a label starts with the typed letters.
pub closed spec fn starts_with(label: Seq<u32>, typed: Seq<u32>) -> bool {
    typed.len() <= label.len() && label.subrange(0, typed.len() as int) == typed
}

/// KT-6. The letters typed after a key: one more after a letter, one fewer
/// after `backspace`, and none fewer when there is none.
pub closed spec fn spec_typed_after(typed: Seq<u32>, key: HintKey) -> Seq<u32> {
    match key {
        HintKey::Letter(letter) => typed.push(letter),
        HintKey::Backspace => if typed.len() == 0 {
            typed
        } else {
            typed.drop_last()
        },
        HintKey::Escape => typed,
    }
}

/// KT-6. Whether label `i` is the first that is exactly the typed letters.
pub closed spec fn first_exact(labels: Seq<HintLabel>, typed: Seq<u32>, i: int) -> bool {
    &&& 0 <= i < labels.len()
    &&& labels[i].label@ == typed
    &&& forall|j: int| 0 <= j < i ==> (#[trigger] labels[j]).label@ != typed
}

/// KT-6. Whether `state` is what a key does, with `typed` the letters typed
/// before it. `escape` cancels. Otherwise the typed letters change as
/// [`spec_typed_after`] says; then the mode is cancelled when no label
/// starts with them, completed with the target of the first label that is
/// exactly them, and otherwise narrowed to exactly the labels that start
/// with them, in their order.
pub closed spec fn narrowed_ok(
    state: HintState,
    labels: Seq<HintLabel>,
    typed: Seq<u32>,
    key: HintKey,
) -> bool {
    let after = spec_typed_after(typed, key);
    match state {
        HintState::Cancelled => key is Escape || forall|i: int|
            0 <= i < labels.len() ==> !starts_with((#[trigger] labels[i]).label@, after),
        HintState::Completed { target } => !(key is Escape) && exists|i: int|
            first_exact(labels, after, i) && (#[trigger] labels[i]).target == target,
        HintState::Narrowed { typed: now, remaining } => {
            &&& !(key is Escape)
            &&& now@ == after
            &&& forall|i: int| 0 <= i < labels.len() ==> (#[trigger] labels[i]).label@ != after
            &&& remaining@.len() > 0
            &&& forall|r: int|
                0 <= r < remaining@.len() ==> (#[trigger] remaining@[r]) < labels.len()
                    && starts_with(labels[remaining@[r] as int].label@, after)
            &&& forall|r: int, s: int|
                0 <= r < s < remaining@.len() ==> (#[trigger] remaining@[r]) < (
                #[trigger] remaining@[s])
            &&& forall|i: usize|
                i < labels.len() && starts_with(labels[i as int].label@, after)
                    ==> #[trigger] remaining@.contains(i)
        },
    }
}

/// How many of the flags are set.
spec fn count_set(flags: Seq<bool>) -> nat
    decreases flags.len(),
{
    if flags.len() == 0 {
        0
    } else {
        count_set(flags.drop_last()) + if flags.last() {
            1nat
        } else {
            0nat
        }
    }
}

/// Something on screen that hint mode can label.
#[derive(Clone, Copy)]
pub struct HintTarget {
    /// The shell's identifier of the target. The core hands it back.
    pub id: u64,
    /// The left edge of the target's bounds, in whole pixels.
    pub left: i64,
    /// The top edge of the target's bounds, in whole pixels.
    pub top: i64,
    /// The bottom edge of the target's bounds, in whole pixels: the top edge
    /// plus the height. A target whose bottom edge is not below its top edge
    /// has no height (KT-19).
    pub bottom: i64,
}

/// A target and the label it shows.
pub struct HintLabel {
    /// The target's identifier, as the shell gave it.
    pub target: u64,
    /// The target's place in the list the shell gave.
    pub source: usize,
    /// The label, as letters of the alphabet.
    pub label: Vec<u32>,
}

/// Why hint mode does not start.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HintError {
    /// KT-7. The alphabet has fewer than two distinct letters.
    Alphabet,
}

/// A key pressed in hint mode.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HintKey {
    /// A letter, as a code point.
    Letter(u32),
    /// `backspace`.
    Backspace,
    /// `escape`.
    Escape,
}

/// What hint mode is in after a key.
pub enum HintState {
    /// More letters are needed.
    Narrowed {
        /// The letters typed so far.
        typed: Vec<u32>,
        /// The places, in the list of labels, of the labels that start with
        /// them, in the list's order.
        remaining: Vec<usize>,
    },
    /// A label was typed in full: the mode ends and the target's action
    /// runs.
    Completed {
        /// The target's identifier.
        target: u64,
    },
    /// The mode ends and nothing runs.
    Cancelled,
}

/// Whether `letters` holds `letter`.
fn holds(letters: &[u32], letter: u32) -> (r: bool)
    ensures
        r == letters@.contains(letter),
{
    let mut i: usize = 0;
    while i < letters.len()
        invariant
            i <= letters@.len(),
            forall|j: int| 0 <= j < i ==> letters@[j] != letter,
        decreases letters@.len() - i,
    {
        if letters[i] == letter {
            return true;
        }
        i += 1;
    }
    false
}

/// The alphabet's distinct letters, each at the place of its first
/// occurrence.
fn distinct_letters(alphabet: &[u32]) -> (letters: Vec<u32>)
    ensures
        letters@ == spec_distinct(alphabet@),
{
    let mut letters: Vec<u32> = Vec::new();
    let mut i: usize = 0;
    proof {
        assert(alphabet@.subrange(0, 0) =~= Seq::<u32>::empty());
    }
    while i < alphabet.len()
        invariant
            i <= alphabet@.len(),
            letters@ == spec_distinct(alphabet@.subrange(0, i as int)),
        decreases alphabet@.len() - i,
    {
        proof {
            let next = alphabet@.subrange(0, i + 1);
            assert(next.drop_last() =~= alphabet@.subrange(0, i as int));
            assert(next.last() == alphabet@[i as int]);
        }
        if !holds(letters.as_slice(), alphabet[i]) {
            letters.push(alphabet[i]);
        }
        i += 1;
    }
    proof {
        assert(alphabet@.subrange(0, alphabet@.len() as int) =~= alphabet@);
    }
    letters
}

/// The length of the labels of `count` targets under `base` letters.
fn label_len(count: usize, base: usize) -> (len: usize)
    requires
        base >= 2,
    ensures
        spec_label_len(count as nat, base as nat, len as nat),
{
    let mut len: usize = 1;
    let mut reach: u128 = base as u128;
    proof {
        reveal_with_fuel(spec_pow, 2);
    }
    while reach < count as u128
        invariant
            base >= 2,
            1 <= len < reach,
            reach == spec_pow(base as nat, len as nat),
            len == 1 || spec_pow(base as nat, (len - 1) as nat) < count,
        decreases
                (if reach < count {
                    count - reach
                } else {
                    0
                }),
    {
        let ghost before = reach as int;
        proof {
            assert(before * base < 0x1_0000_0000_0000_0000 * 0x1_0000_0000_0000_0000)
                by (nonlinear_arith)
                requires
                    0 <= before < 0x1_0000_0000_0000_0000,
                    0 <= base < 0x1_0000_0000_0000_0000,
            ;
            assert(before * base >= before + before) by (nonlinear_arith)
                requires
                    before >= 0,
                    base >= 2,
            ;
            assert(spec_pow(base as nat, (len + 1) as nat) == base * spec_pow(
                base as nat,
                len as nat,
            ));
            assert(base * before == before * base) by (nonlinear_arith);
        }
        reach *= base as u128;
        len += 1;
        assert(reach == before * base);
    }
    len
}

/// The label of the target at `position`: the number written with `len`
/// digits, the greatest place first.
fn label_at(position: usize, len: usize, letters: &[u32]) -> (label: Vec<u32>)
    requires
        letters@.len() >= 2,
    ensures
        label@ == spec_label(position as nat, len as nat, letters@),
{
    let base = letters.len();
    let mut places: Vec<usize> = Vec::new();
    let mut value = position;
    let mut p: usize = 0;
    while p < len
        invariant
            p <= len,
            places@.len() == p,
            base == letters@.len(),
            base >= 2,
            forall|q: int|
                0 <= q < p ==> (#[trigger] places@[q]) == spec_digit(
                    position as nat,
                    base as nat,
                    q as nat,
                ) && places@[q] < base,
            forall|q: nat| #[trigger]
                spec_digit(value as nat, base as nat, q) == spec_digit(
                    position as nat,
                    base as nat,
                    (p + q) as nat,
                ),
        decreases len - p,
    {
        let ghost before = value;
        assert(spec_digit(value as nat, base as nat, 0) == value % base);
        places.push(value % base);
        value /= base;
        proof {
            assert forall|q: nat| #[trigger]
                spec_digit(value as nat, base as nat, q) == spec_digit(
                    position as nat,
                    base as nat,
                    (p + 1 + q) as nat,
                ) by {
                assert(spec_digit(before as nat, base as nat, q + 1) == spec_digit(
                    (before / base) as nat,
                    base as nat,
                    q,
                ));
            }
        }
        p += 1;
    }
    let mut label: Vec<u32> = Vec::new();
    let mut u: usize = 0;
    while u < len
        invariant
            u <= len,
            places@.len() == len,
            base == letters@.len(),
            label@.len() == u,
            forall|q: int|
                0 <= q < len ==> (#[trigger] places@[q]) == spec_digit(
                    position as nat,
                    base as nat,
                    q as nat,
                ) && places@[q] < base,
            forall|t: int|
                0 <= t < u ==> label@[t] == #[trigger] spec_label(
                    position as nat,
                    len as nat,
                    letters@,
                )[t],
        decreases len - u,
    {
        let place = places.as_slice()[len - 1 - u];
        label.push(letters[place]);
        u += 1;
    }
    assert(label@ =~= spec_label(position as nat, len as nat, letters@));
    label
}

/// KT-19. A line that crosses no target, at or below `y`, has a top edge at
/// or above target `b`'s top edge on it: the line along the top edge of the
/// first target that begins at or below `y`.
proof fn lemma_kt19_clear_line_at_a_top_edge(targets: Seq<HintTarget>, y: int, b: int) -> (c: int)
    requires
        0 <= b < targets.len(),
        spec_row_line(targets, y),
        y <= targets[b].top,
    ensures
        0 <= c < targets.len(),
        y <= targets[c].top <= targets[b].top,
        spec_row_line(targets, targets[c].top as int),
    decreases targets[b].top - y,
{
    if spec_row_line(targets, targets[b].top as int) {
        b
    } else {
        let s = choose|s: int|
            0 <= s < targets.len() && (#[trigger] targets[s]).top < targets[b].top && targets[b].top
                < targets[s].bottom;
        assert(!(targets[s].top < y && y < targets[s].bottom));
        lemma_kt19_clear_line_at_a_top_edge(targets, y, s)
    }
}

/// Whether the horizontal line at `y` crosses no target.
fn line_clear(targets: &[HintTarget], y: i64) -> (r: bool)
    ensures
        r == spec_row_line(targets@, y as int),
{
    let mut t: usize = 0;
    while t < targets.len()
        invariant
            t <= targets@.len(),
            forall|s: int|
                0 <= s < t ==> !((#[trigger] targets@[s]).top < y && y < targets@[s].bottom),
        decreases targets@.len() - t,
    {
        if targets[t].top < y && y < targets[t].bottom {
            return false;
        }
        t += 1;
    }
    true
}

/// For each target, whether the line along its top edge crosses no target.
fn clear_lines(targets: &[HintTarget]) -> (clear: Vec<bool>)
    ensures
        clear@.len() == targets@.len(),
        forall|c: int|
            0 <= c < targets@.len() ==> #[trigger] clear@[c] == spec_row_line(
                targets@,
                targets@[c].top as int,
            ),
{
    let mut clear: Vec<bool> = Vec::new();
    let mut c: usize = 0;
    while c < targets.len()
        invariant
            c <= targets@.len(),
            clear@.len() == c,
            forall|d: int|
                0 <= d < c ==> #[trigger] clear@[d] == spec_row_line(
                    targets@,
                    targets@[d].top as int,
                ),
        decreases targets@.len() - c,
    {
        clear.push(line_clear(targets, targets[c].top));
        c += 1;
    }
    clear
}

/// Whether target `a`'s row is above target `b`'s, with `clear` as
/// [`clear_lines`] gives it.
fn row_is_above(targets: &[HintTarget], clear: &[bool], a: usize, b: usize) -> (r: bool)
    requires
        a < targets@.len(),
        b < targets@.len(),
        clear@.len() == targets@.len(),
        forall|c: int|
            0 <= c < targets@.len() ==> #[trigger] clear@[c] == spec_row_line(
                targets@,
                targets@[c].top as int,
            ),
    ensures
        r == row_above(targets@, a as int, b as int),
{
    let low = targets[a].top;
    let high = targets[b].top;
    let mut c: usize = 0;
    while c < targets.len()
        invariant
            c <= targets@.len(),
            a < targets@.len(),
            b < targets@.len(),
            clear@.len() == targets@.len(),
            forall|e: int|
                0 <= e < targets@.len() ==> #[trigger] clear@[e] == spec_row_line(
                    targets@,
                    targets@[e].top as int,
                ),
            low == targets@[a as int].top,
            high == targets@[b as int].top,
            forall|d: int|
                0 <= d < c ==> !(#[trigger] clear@[d] && low < targets@[d].top && targets@[d].top
                    <= high),
        decreases targets@.len() - c,
    {
        if clear[c] && low < targets[c].top && targets[c].top <= high {
            proof {
                assert(spec_row_line(targets@, targets@[c as int].top as int));
            }
            return true;
        }
        c += 1;
    }
    proof {
        if row_above(targets@, a as int, b as int) {
            let y = choose|y: int| #[trigger]
                spec_row_line(targets@, y) && targets@[a as int].top < y <= targets@[b as int].top;
            let d = lemma_kt19_clear_line_at_a_top_edge(targets@, y, b as int);
            assert(clear@[d]);
        }
    }
    false
}

/// Whether target `a` comes before target `b` in reading order, with `clear`
/// as [`clear_lines`] gives it.
fn comes_before(targets: &[HintTarget], clear: &[bool], a: usize, b: usize) -> (r: bool)
    requires
        a < targets@.len(),
        b < targets@.len(),
        clear@.len() == targets@.len(),
        forall|c: int|
            0 <= c < targets@.len() ==> #[trigger] clear@[c] == spec_row_line(
                targets@,
                targets@[c].top as int,
            ),
    ensures
        r == reads_before(targets@, a as int, b as int),
{
    let above = row_is_above(targets, clear, a, b);
    let below = row_is_above(targets, clear, b, a);
    let first = targets[a];
    let second = targets[b];
    above || (!above && !below && (first.left < second.left || (first.left == second.left && (
    first.top < second.top || (first.top == second.top && a < b)))))
}

/// The flags with the one at `at` set.
fn set_flag(flags: &[bool], at: usize) -> (next: Vec<bool>)
    requires
        at < flags@.len(),
    ensures
        next@ == flags@.update(at as int, true),
{
    let mut next: Vec<bool> = Vec::new();
    let mut i: usize = 0;
    while i < flags.len()
        invariant
            i <= flags@.len(),
            at < flags@.len(),
            next@.len() == i,
            forall|j: int| 0 <= j < i ==> next@[j] == (j == at || flags@[j]),
        decreases flags@.len() - i,
    {
        next.push(i == at || flags[i]);
        i += 1;
    }
    assert(next@ =~= flags@.update(at as int, true));
    next
}

/// The first target in reading order among those whose flag is not set, if
/// there is one.
fn first_unread(targets: &[HintTarget], clear: &[bool], done: &[bool]) -> (best: Option<usize>)
    requires
        done@.len() == targets@.len(),
        clear@.len() == targets@.len(),
        forall|c: int|
            0 <= c < targets@.len() ==> #[trigger] clear@[c] == spec_row_line(
                targets@,
                targets@[c].top as int,
            ),
    ensures
        match best {
            Some(best) => {
                &&& best < targets@.len()
                &&& !done@[best as int]
                &&& forall|t: int|
                    0 <= t < targets@.len() && !done@[t] && t != best ==> reads_before(
                        targets@,
                        best as int,
                        t,
                    )
            },
            None => forall|t: int| 0 <= t < targets@.len() ==> done@[t],
        },
{
    let mut best: Option<usize> = None;
    let mut j: usize = 0;
    while j < targets.len()
        invariant
            j <= targets@.len(),
            done@.len() == targets@.len(),
            clear@.len() == targets@.len(),
            forall|c: int|
                0 <= c < targets@.len() ==> #[trigger] clear@[c] == spec_row_line(
                    targets@,
                    targets@[c].top as int,
                ),
            match best {
                Some(best) => {
                    &&& best < j
                    &&& !done@[best as int]
                    &&& forall|t: int|
                        0 <= t < j && !done@[t] && t != best ==> reads_before(
                            targets@,
                            best as int,
                            t,
                        )
                },
                None => forall|t: int| 0 <= t < j ==> done@[t],
            },
        decreases targets@.len() - j,
    {
        if !done[j] {
            let better = match best {
                Some(held) => comes_before(targets, clear, j, held),
                None => true,
            };
            if better {
                best = Some(j);
            }
        }
        j += 1;
    }
    best
}

/// The targets' places in reading order.
fn reading_order(targets: &[HintTarget]) -> (order: Vec<usize>)
    ensures
        order@.len() == targets@.len(),
        forall|i: int| 0 <= i < order@.len() ==> (#[trigger] order@[i]) < targets@.len(),
        forall|i: int, k: int|
            0 <= i < k < order@.len() ==> reads_before(
                targets@,
                (#[trigger] order@[i]) as int,
                (#[trigger] order@[k]) as int,
            ),
        forall|j: usize| j < targets@.len() ==> #[trigger] order@.contains(j),
{
    let count = targets.len();
    let clear = clear_lines(targets);
    let mut done: Vec<bool> = Vec::new();
    let mut i: usize = 0;
    while i < count
        invariant
            i <= count,
            done@.len() == i,
            forall|j: int| 0 <= j < i ==> !done@[j],
            count_set(done@) == 0,
        decreases count - i,
    {
        proof {
            assert(done@.push(false).drop_last() =~= done@);
        }
        done.push(false);
        i += 1;
    }
    let mut order: Vec<usize> = Vec::new();
    while order.len() < count
        invariant
            count == targets@.len(),
            done@.len() == count,
            clear@.len() == targets@.len(),
            forall|c: int|
                0 <= c < targets@.len() ==> #[trigger] clear@[c] == spec_row_line(
                    targets@,
                    targets@[c].top as int,
                ),
            order@.len() <= count,
            count_set(done@) == order@.len(),
            forall|i: int|
                0 <= i < order@.len() ==> (#[trigger] order@[i]) < count && done@[order@[i] as int],
            forall|j: int| 0 <= j < count && done@[j] ==> order@.contains(j as usize),
            forall|i: int, k: int|
                0 <= i < k < order@.len() ==> reads_before(
                    targets@,
                    (#[trigger] order@[i]) as int,
                    (#[trigger] order@[k]) as int,
                ),
            forall|d: int, t: int|
                0 <= d < count && 0 <= t < count && done@[d] && !done@[t]
                    ==> #[trigger] reads_before(targets@, d, t),
        decreases count - order@.len(),
    {
        let ghost before = order@;
        let ghost flags = done@;
        let next = first_unread(targets, clear.as_slice(), done.as_slice());
        if let Some(best) = next {
            proof {
                lemma_count_set_one_more(flags, best as int);
                let after = before.push(best);
                let marked = flags.update(best as int, true);
                assert forall|i: int| 0 <= i < after.len() implies (#[trigger] after[i]) < count
                    && marked[after[i] as int] by {
                    if i < before.len() {
                        assert(before[i] == after[i]);
                    }
                }
                assert forall|j: int| 0 <= j < count && marked[j] implies after.contains(
                    j as usize,
                ) by {
                    if j == best {
                        assert(after[before.len() as int] == best);
                    } else {
                        assert(before.contains(j as usize));
                        let at = before.index_of(j as usize);
                        assert(after[at] == j as usize);
                    }
                }
                assert forall|i: int, k: int| 0 <= i < k < after.len() implies reads_before(
                    targets@,
                    (#[trigger] after[i]) as int,
                    (#[trigger] after[k]) as int,
                ) by {
                    if k == before.len() {
                        assert(flags[before[i] as int]);
                        assert(reads_before(targets@, before[i] as int, best as int));
                    }
                }
                assert forall|d: int, t: int|
                    0 <= d < count && 0 <= t < count && marked[d]
                        && !marked[t] implies #[trigger] reads_before(targets@, d, t) by {
                    if d != best {
                        assert(reads_before(targets@, d, t));
                    }
                }
            }
            done = set_flag(done.as_slice(), best);
            order.push(best);
        } else {
            proof {
                lemma_count_set_all(flags);
                assert forall|j: usize| j < targets@.len() implies #[trigger] order@.contains(
                    j,
                ) by {
                    assert(done@[j as int]);
                }
            }
            return order;
        }
    }
    proof {
        lemma_count_set_all(done@);
        assert forall|j: usize| j < targets@.len() implies #[trigger] order@.contains(j) by {
            assert(done@[j as int]);
        }
    }
    order
}

/// Whether `label` starts with `typed`.
fn label_starts_with(label: &[u32], typed: &[u32]) -> (r: bool)
    ensures
        r == starts_with(label@, typed@),
{
    if typed.len() > label.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < typed.len()
        invariant
            i <= typed@.len() <= label@.len(),
            forall|j: int| 0 <= j < i ==> label@[j] == typed@[j],
        decreases typed@.len() - i,
    {
        if label[i] != typed[i] {
            assert(label@.subrange(0, typed@.len() as int)[i as int] != typed@[i as int]);
            return false;
        }
        i += 1;
    }
    assert(label@.subrange(0, typed@.len() as int) =~= typed@);
    true
}

/// The letters typed after a key that is not `escape`.
fn typed_after(typed: &[u32], key: HintKey) -> (after: Vec<u32>)
    ensures
        after@ == spec_typed_after(typed@, key),
{
    let keep = match key {
        HintKey::Backspace => typed.len().saturating_sub(1),
        _ => typed.len(),
    };
    let mut after: Vec<u32> = Vec::new();
    let mut i: usize = 0;
    while i < keep
        invariant
            i <= keep <= typed@.len(),
            after@ == typed@.subrange(0, i as int),
        decreases keep - i,
    {
        after.push(typed[i]);
        proof {
            assert(typed@.subrange(0, i + 1) =~= typed@.subrange(0, i as int).push(
                typed@[i as int],
            ));
        }
        i += 1;
    }
    proof {
        assert(typed@.subrange(0, typed@.len() as int) =~= typed@);
        if typed@.len() > 0 {
            assert(typed@.subrange(0, typed@.len() - 1) =~= typed@.drop_last());
        }
    }
    if let HintKey::Letter(letter) = key {
        after.push(letter);
    }
    after
}

/// Gives every target a label for hint mode.
///
/// - KT-7: an alphabet with fewer than two distinct letters is refused, and
///   only such an alphabet.
/// - KT-4: every target gets exactly one label. The labels are distinct, all
///   of one length, `max(1, ceil(log_k n))` for `n` targets and `k` distinct
///   letters, and so none starts another. With no target the answer is
///   empty, and hint mode does not start.
/// - KT-5: the answer lists the targets in reading order, and the label of
///   each place is the number of the place written with the alphabet's
///   distinct letters as digits, so the labels follow the alphabet's order.
/// - KT-19: reading order is by rows. Targets whose vertical extents
///   overlap are in one row, as are targets joined by a chain of such
///   overlaps; rows go from the top down; and within a row targets go by
///   left edge, then by top edge, then as the shell listed them.
/// - KT-8: the function has no precondition and never panics, and the
///   length of a label cannot overflow.
///
/// # Errors
///
/// [`HintError::Alphabet`] when the alphabet has fewer than two distinct
/// letters.
pub fn hint_labels(targets: &[HintTarget], alphabet: &[u32]) -> (r: Result<
    Vec<HintLabel>,
    HintError,
>)
    ensures
        r is Err <==> spec_distinct(alphabet@).len() < 2,
        r matches Ok(labels) ==> labels_ok(labels@, targets@, spec_distinct(alphabet@)),
{
    let letters = distinct_letters(alphabet);
    let base = letters.len();
    if base < 2 {
        return Err(HintError::Alphabet);
    }
    let order = reading_order(targets);
    let len = label_len(targets.len(), base);
    let mut labels: Vec<HintLabel> = Vec::new();
    let mut i: usize = 0;
    while i < order.len()
        invariant
            i <= order@.len(),
            order@.len() == targets@.len(),
            letters@.len() >= 2,
            labels@.len() == i,
            forall|t: int| 0 <= t < order@.len() ==> (#[trigger] order@[t]) < targets@.len(),
            forall|t: int|
                0 <= t < i ==> (#[trigger] labels@[t]).source == order@[t] && labels@[t].target
                    == targets@[order@[t] as int].id && labels@[t].label@ == spec_label(
                    t as nat,
                    len as nat,
                    letters@,
                ),
        decreases order@.len() - i,
    {
        let source = order.as_slice()[i];
        let label = label_at(i, len, letters.as_slice());
        labels.push(HintLabel { target: targets[source].id, source, label });
        i += 1;
    }
    proof {
        assert forall|j: int| 0 <= j < targets@.len() implies #[trigger] labelled(labels@, j) by {
            assert(order@.contains(j as usize));
            let at = order@.index_of(j as usize);
            assert(labels@[at].source == j);
        }
        assert(spec_label_len(targets@.len(), letters@.len(), len as nat));
    }
    Ok(labels)
}

/// Decides what a key does in hint mode, with `typed` the letters typed
/// before it.
///
/// KT-6: `escape` cancels. A letter is added to the typed letters and
/// `backspace` removes the last one. Then, if no label starts with the typed
/// letters, the mode is cancelled; if a label is exactly the typed letters,
/// the mode is completed with that label's target; and otherwise the answer
/// holds the typed letters and exactly the labels that start with them.
/// KT-8: the function has no precondition and never panics.
pub fn hint_narrow(labels: &[HintLabel], typed: &[u32], key: HintKey) -> (state: HintState)
    ensures
        narrowed_ok(state, labels@, typed@, key),
{
    if matches!(key, HintKey::Escape) {
        return HintState::Cancelled;
    }
    let after = typed_after(typed, key);
    let mut remaining: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    while i < labels.len()
        invariant
            i <= labels@.len(),
            !(key is Escape),
            after@ == spec_typed_after(typed@, key),
            forall|j: int| 0 <= j < i ==> (#[trigger] labels@[j]).label@ != after@,
            forall|r: int|
                0 <= r < remaining@.len() ==> (#[trigger] remaining@[r]) < i && starts_with(
                    labels@[remaining@[r] as int].label@,
                    after@,
                ),
            forall|r: int, s: int|
                0 <= r < s < remaining@.len() ==> (#[trigger] remaining@[r]) < (
                #[trigger] remaining@[s]),
            forall|j: usize|
                j < i && starts_with(labels@[j as int].label@, after@)
                    ==> #[trigger] remaining@.contains(j),
        decreases labels@.len() - i,
    {
        let label = labels[i].label.as_slice();
        proof {
            // A label that is exactly the typed letters starts with them.
            if label@ == after@ {
                assert(after@.subrange(0, after@.len() as int) =~= after@);
            }
        }
        if label_starts_with(label, after.as_slice()) {
            if label.len() == after.len() {
                proof {
                    assert(label@.subrange(0, label@.len() as int) =~= label@);
                    assert(first_exact(labels@, after@, i as int));
                }
                return HintState::Completed { target: labels[i].target };
            }
            proof {
                let before = remaining@;
                let next = before.push(i);
                assert forall|j: usize|
                    j < i + 1 && starts_with(
                        labels@[j as int].label@,
                        after@,
                    ) implies #[trigger] next.contains(j) by {
                    if j == i {
                        assert(next[before.len() as int] == i);
                    } else {
                        assert(before.contains(j));
                        let at = choose|at: int| 0 <= at < before.len() && before[at] == j;
                        assert(next[at] == j);
                    }
                }
            }
            remaining.push(i);
        }
        i += 1;
    }
    let found = remaining.len();
    if found == 0 {
        proof {
            assert forall|j: int| 0 <= j < labels@.len() implies !starts_with(
                (#[trigger] labels@[j]).label@,
                after@,
            ) by {
                if starts_with(labels@[j].label@, after@) {
                    assert(remaining@.contains(j as usize));
                    let at = choose|at: int|
                        0 <= at < remaining@.len() && remaining@[at] == j as usize;
                }
            }
        }
        return HintState::Cancelled;
    }
    HintState::Narrowed { typed: after, remaining }
}

/// Setting a flag that was not set makes one more set flag.
proof fn lemma_count_set_one_more(flags: Seq<bool>, at: int)
    requires
        0 <= at < flags.len(),
        !flags[at],
    ensures
        count_set(flags.update(at, true)) == count_set(flags) + 1,
    decreases flags.len(),
{
    let next = flags.update(at, true);
    if at == flags.len() - 1 {
        assert(next.drop_last() =~= flags.drop_last());
    } else {
        lemma_count_set_one_more(flags.drop_last(), at);
        assert(next.drop_last() =~= flags.drop_last().update(at, true));
    }
}

/// No more flags are set than there are, and as many are set as there are
/// exactly when every one is.
proof fn lemma_count_set_all(flags: Seq<bool>)
    ensures
        count_set(flags) <= flags.len(),
        count_set(flags) == flags.len() <==> forall|j: int| 0 <= j < flags.len() ==> flags[j],
    decreases flags.len(),
{
    if flags.len() > 0 {
        let front = flags.drop_last();
        lemma_count_set_all(front);
        if count_set(flags) == flags.len() {
            assert forall|j: int| 0 <= j < flags.len() implies flags[j] by {
                if j < flags.len() - 1 {
                    assert(front[j] == flags[j]);
                }
            }
        }
        if forall|j: int| 0 <= j < flags.len() ==> flags[j] {
            assert forall|j: int| 0 <= j < front.len() implies front[j] by {
                assert(front[j] == flags[j]);
            }
            assert(flags.last() == flags[flags.len() - 1]);
        }
    }
}

/// KT-7. The alphabet's distinct letters hold no letter twice, and they are
/// the letters of the alphabet.
pub proof fn lemma_kt7_distinct_letters(alphabet: Seq<u32>)
    ensures
        forall|i: int, j: int|
            0 <= i < j < spec_distinct(alphabet).len() ==> spec_distinct(alphabet)[i]
                != spec_distinct(alphabet)[j],
        forall|letter: u32| spec_distinct(alphabet).contains(letter) <==> alphabet.contains(letter),
    decreases alphabet.len(),
{
    if alphabet.len() > 0 {
        let front = alphabet.drop_last();
        let last = alphabet.last();
        let before = spec_distinct(front);
        let now = spec_distinct(alphabet);
        lemma_kt7_distinct_letters(front);
        assert(now == if before.contains(last) {
            before
        } else {
            before.push(last)
        });
        assert forall|letter: u32| now.contains(letter) <==> alphabet.contains(letter) by {
            if alphabet.contains(letter) {
                let at = choose|at: int| 0 <= at < alphabet.len() && alphabet[at] == letter;
                if at < front.len() {
                    assert(front[at] == letter);
                    assert(front.contains(letter));
                    assert(before.contains(letter));
                    let held = choose|held: int| 0 <= held < before.len() && before[held] == letter;
                    assert(now[held] == letter);
                } else if !before.contains(last) {
                    assert(now[before.len() as int] == letter);
                } else {
                    let held = choose|held: int| 0 <= held < before.len() && before[held] == last;
                    assert(now[held] == letter);
                }
                assert(now.contains(letter));
            }
            if now.contains(letter) {
                let held = choose|held: int| 0 <= held < now.len() && now[held] == letter;
                if held < before.len() {
                    assert(before[held] == letter);
                    assert(before.contains(letter));
                    assert(front.contains(letter));
                    let at = choose|at: int| 0 <= at < front.len() && front[at] == letter;
                    assert(alphabet[at] == letter);
                } else {
                    assert(alphabet[alphabet.len() - 1] == letter);
                }
                assert(alphabet.contains(letter));
            }
        }
        assert forall|i: int, j: int| 0 <= i < j < now.len() implies now[i] != now[j] by {
            if j == before.len() {
                assert(before[i] == now[i]);
                assert(before.contains(now[i]));
            } else {
                assert(before[i] == now[i] && before[j] == now[j]);
            }
        }
    }
}

/// A digit is below the base.
proof fn lemma_digit_below_base(value: nat, base: nat, place: nat)
    requires
        base >= 1,
    ensures
        spec_digit(value, base, place) < base,
    decreases place,
{
    if place > 0 {
        lemma_digit_below_base(value / base, base, (place - 1) as nat);
    }
}

/// Two different numbers below `base` to the `len` differ in a digit below
/// place `len`.
proof fn lemma_digits_tell_numbers_apart(a: nat, b: nat, base: nat, len: nat) -> (place: nat)
    requires
        base >= 2,
        a != b,
        a < spec_pow(base, len),
        b < spec_pow(base, len),
    ensures
        place < len,
        spec_digit(a, base, place) != spec_digit(b, base, place),
    decreases len,
{
    if len == 0 {
        assert(spec_pow(base, 0) == 1);
        0
    } else if a % base != b % base {
        0
    } else {
        assert(spec_pow(base, len) == base * spec_pow(base, (len - 1) as nat));
        let rest = spec_pow(base, (len - 1) as nat);
        assert(a / base < rest && b / base < rest && a / base != b / base) by (nonlinear_arith)
            requires
                base >= 2,
                a < base * rest,
                b < base * rest,
                a != b,
                a % base == b % base,
        ;
        let below = lemma_digits_tell_numbers_apart(a / base, b / base, base, (len - 1) as nat);
        below + 1
    }
}

/// Of two numbers below `base` to the `len`, the lesser has the lesser digit
/// at the greatest place where their digits differ.
proof fn lemma_digits_follow_numbers(a: nat, b: nat, base: nat, len: nat) -> (place: nat)
    requires
        base >= 2,
        a < b,
        b < spec_pow(base, len),
    ensures
        place < len,
        spec_digit(a, base, place) < spec_digit(b, base, place),
        forall|above: nat|
            place < above < len ==> spec_digit(a, base, above) == spec_digit(b, base, above),
    decreases len,
{
    if len == 0 {
        assert(spec_pow(base, 0) == 1);
        0
    } else {
        assert(spec_pow(base, len) == base * spec_pow(base, (len - 1) as nat));
        let rest = spec_pow(base, (len - 1) as nat);
        assert(a / base <= b / base && b / base < rest) by (nonlinear_arith)
            requires
                base >= 2,
                a < b,
                b < base * rest,
        ;
        if a / base < b / base {
            let below = lemma_digits_follow_numbers(a / base, b / base, base, (len - 1) as nat);
            assert forall|above: nat| below + 1 < above < len implies spec_digit(a, base, above)
                == spec_digit(b, base, above) by {
                assert(spec_digit(a / base, base, (above - 1) as nat) == spec_digit(
                    b / base,
                    base,
                    (above - 1) as nat,
                ));
            }
            below + 1
        } else {
            assert(a % base < b % base) by (nonlinear_arith)
                requires
                    base >= 2,
                    a < b,
                    a / base == b / base,
            ;
            assert forall|above: nat| 0 < above < len implies spec_digit(a, base, above)
                == spec_digit(b, base, above) by {}
            0
        }
    }
}

/// KT-4. One label per target: the answer has one label for each target and
/// names each target once; its labels all have the one length that is
/// `max(1, ceil(log_k n))`; and no two of them are the same. Labels of one
/// length that differ do not start one another, so a label is complete the
/// moment its last letter is typed.
pub proof fn lemma_kt4_one_distinct_label_per_target(
    labels: Seq<HintLabel>,
    targets: Seq<HintTarget>,
    alphabet: Seq<u32>,
) -> (len: nat)
    requires
        labels_ok(labels, targets, spec_distinct(alphabet)),
        spec_distinct(alphabet).len() >= 2,
    ensures
        labels.len() == targets.len(),
        forall|j: int| 0 <= j < targets.len() ==> #[trigger] labelled(labels, j),
        forall|i: int, k: int|
            0 <= i < k < labels.len() ==> (#[trigger] labels[i]).source != (
            #[trigger] labels[k]).source,
        spec_label_len(targets.len(), spec_distinct(alphabet).len(), len),
        forall|i: int| 0 <= i < labels.len() ==> (#[trigger] labels[i]).label@.len() == len,
        forall|i: int, k: int|
            0 <= i < k < labels.len() ==> (#[trigger] labels[i]).label@ != (
            #[trigger] labels[k]).label@,
        forall|i: int, k: int|
            0 <= i < labels.len() && 0 <= k < labels.len() && i != k ==> !starts_with(
                (#[trigger] labels[i]).label@,
                (#[trigger] labels[k]).label@,
            ),
{
    let letters = spec_distinct(alphabet);
    let base = letters.len();
    let len = choose|len: nat|
        #![trigger spec_label_len(targets.len(), letters.len(), len)]
        spec_label_len(targets.len(), letters.len(), len) && forall|i: int|
            0 <= i < labels.len() ==> (#[trigger] labels[i]).label@ == spec_label(
                i as nat,
                len,
                letters,
            );
    lemma_kt7_distinct_letters(alphabet);
    assert forall|i: int, k: int| 0 <= i < k < labels.len() implies (#[trigger] labels[i]).source
        != (#[trigger] labels[k]).source by {
        assert(reads_before(targets, labels[i].source as int, labels[k].source as int));
    }
    assert forall|i: int, k: int| 0 <= i < labels.len() && 0 <= k < labels.len() && i != k implies (
    #[trigger] labels[i]).label@ != (#[trigger] labels[k]).label@ by {
        let place = lemma_digits_tell_numbers_apart(i as nat, k as nat, base, len);
        let at = len - 1 - place;
        lemma_digit_below_base(i as nat, base, place);
        lemma_digit_below_base(k as nat, base, place);
        assert(labels[i].label@[at] == letters[spec_digit(i as nat, base, place) as int]);
        assert(labels[k].label@[at] == letters[spec_digit(k as nat, base, place) as int]);
    }
    assert forall|i: int, k: int|
        0 <= i < labels.len() && 0 <= k < labels.len() && i != k implies !starts_with(
        (#[trigger] labels[i]).label@,
        (#[trigger] labels[k]).label@,
    ) by {
        let whole = labels[i].label@;
        assert(whole.subrange(0, whole.len() as int) =~= whole);
    }
    len
}

/// KT-5. Reading order: the answer lists the targets in reading order, and
/// its labels follow the alphabet's order as it does. Of two labels, the one
/// of the earlier target has, at the first place where they differ, the
/// letter that comes earlier among the alphabet's distinct letters.
pub proof fn lemma_kt5_labels_follow_reading_order(
    labels: Seq<HintLabel>,
    targets: Seq<HintTarget>,
    alphabet: Seq<u32>,
    i: int,
    k: int,
) -> (at: int)
    requires
        labels_ok(labels, targets, spec_distinct(alphabet)),
        spec_distinct(alphabet).len() >= 2,
        0 <= i < k < labels.len(),
    ensures
        reads_before(targets, labels[i].source as int, labels[k].source as int),
        0 <= at < labels[i].label@.len() == labels[k].label@.len(),
        forall|u: int| 0 <= u < at ==> labels[i].label@[u] == labels[k].label@[u],
        exists|d: int, e: int|
            0 <= d < e < spec_distinct(alphabet).len() && labels[i].label@[at] == spec_distinct(
                alphabet,
            )[d] && labels[k].label@[at] == spec_distinct(alphabet)[e],
{
    let letters = spec_distinct(alphabet);
    let base = letters.len();
    let len = choose|len: nat|
        #![trigger spec_label_len(targets.len(), letters.len(), len)]
        spec_label_len(targets.len(), letters.len(), len) && forall|i: int|
            0 <= i < labels.len() ==> (#[trigger] labels[i]).label@ == spec_label(
                i as nat,
                len,
                letters,
            );
    let place = lemma_digits_follow_numbers(i as nat, k as nat, base, len);
    let at = len - 1 - place;
    lemma_digit_below_base(i as nat, base, place);
    lemma_digit_below_base(k as nat, base, place);
    let d = spec_digit(i as nat, base, place) as int;
    let e = spec_digit(k as nat, base, place) as int;
    assert(labels[i].label@[at] == letters[d] && labels[k].label@[at] == letters[e]);
    assert forall|u: int| 0 <= u < at implies labels[i].label@[u] == labels[k].label@[u] by {
        let above = (len - 1 - u) as nat;
        assert(spec_digit(i as nat, base, above) == spec_digit(k as nat, base, above));
    }
    at
}

/// KT-19. Reading order is a strict total order of the targets: no target
/// reads before itself, of two targets exactly one reads before the other,
/// and the order is transitive. Being in one row is an equivalence, a row is
/// above or below another as a whole, and a target in a row above reads
/// first. So `labels_ok` holds of one order of the targets only.
pub proof fn lemma_kt19_reading_order_is_total(targets: Seq<HintTarget>, a: int, b: int, c: int)
    requires
        0 <= a < targets.len(),
        0 <= b < targets.len(),
        0 <= c < targets.len(),
    ensures
        !reads_before(targets, a, a),
        a != b ==> (reads_before(targets, a, b) <==> !reads_before(targets, b, a)),
        reads_before(targets, a, b) && reads_before(targets, b, c) ==> reads_before(targets, a, c),
        same_row(targets, a, a),
        same_row(targets, a, b) <==> same_row(targets, b, a),
        same_row(targets, a, b) && same_row(targets, b, c) ==> same_row(targets, a, c),
        !(row_above(targets, a, b) && row_above(targets, b, a)),
        row_above(targets, a, b) && same_row(targets, b, c) ==> row_above(targets, a, c),
        same_row(targets, a, b) && row_above(targets, b, c) ==> row_above(targets, a, c),
        row_above(targets, a, b) ==> reads_before(targets, a, b),
{
}

/// KT-19. Overlapping targets share a row: when each of two targets begins
/// above the other's bottom edge, they are in one row, and the one whose
/// left edge is further left reads first, then the one whose top edge is
/// higher, then the one the shell listed first. Stated over the edges, not
/// over the lines of [`spec_row_line`].
pub proof fn lemma_kt19_overlapping_targets_share_a_row(targets: Seq<HintTarget>, a: int, b: int)
    requires
        0 <= a < targets.len(),
        0 <= b < targets.len(),
        targets[a].top < targets[b].bottom,
        targets[b].top < targets[a].bottom,
    ensures
        same_row(targets, a, b),
        reads_before(targets, a, b) <==> targets[a].left < targets[b].left || (targets[a].left
            == targets[b].left && (targets[a].top < targets[b].top || (targets[a].top
            == targets[b].top && a < b))),
{
}

/// KT-19. A clear line parts two rows: when every target lies wholly above
/// the line at `y` or wholly below it, a target with a height that ends at
/// or above the line reads before every target that begins at or below it,
/// whatever their left edges.
pub proof fn lemma_kt19_a_clear_line_parts_two_rows(
    targets: Seq<HintTarget>,
    a: int,
    b: int,
    y: int,
)
    requires
        0 <= a < targets.len(),
        0 <= b < targets.len(),
        forall|t: int|
            0 <= t < targets.len() ==> (#[trigger] targets[t]).bottom <= y || y <= targets[t].top,
        targets[a].top < targets[a].bottom <= y <= targets[b].top,
    ensures
        row_above(targets, a, b),
        reads_before(targets, a, b),
        !reads_before(targets, b, a),
{
    lemma_kt19_row_above_at(targets, a, b, y);
    lemma_kt19_reading_order_is_total(targets, a, b, a);
}

/// A line that crosses no target, below target `a`'s top edge and not below
/// target `b`'s, puts `a`'s row above `b`'s.
proof fn lemma_kt19_row_above_at(targets: Seq<HintTarget>, a: int, b: int, y: int)
    requires
        0 <= a < targets.len(),
        0 <= b < targets.len(),
        forall|t: int|
            0 <= t < targets.len() ==> !((#[trigger] targets[t]).top < y && y < targets[t].bottom),
        targets[a].top < y <= targets[b].top,
    ensures
        row_above(targets, a, b),
{
    assert(spec_row_line(targets, y));
}

/// When every line below target `a`'s top edge and not below target `b`'s
/// crosses a target, `a`'s row is not above `b`'s.
proof fn lemma_kt19_no_row_above(targets: Seq<HintTarget>, a: int, b: int)
    requires
        0 <= a < targets.len(),
        0 <= b < targets.len(),
        forall|y: int|
            targets[a].top < y <= targets[b].top ==> !#[trigger] spec_row_line(targets, y),
    ensures
        !row_above(targets, a, b),
{
}

/// KT-19. Reading order in values. The two targets of Q145, on one line of
/// text with tops a pixel apart, read left to right. A staircase of three
/// targets, each overlapping the next and the first not the third, is one
/// row. Two targets whose edges touch are two rows. Two short targets
/// stacked beside a tall one are one row, read down the left column and then
/// the tall one. A target of no height is in the row its top edge lies in,
/// or in a row of its own.
pub proof fn lemma_kt19_reading_order_in_values()
    ensures
        ({
            let t = seq![
                HintTarget { id: 0, left: 300, top: 100, bottom: 120 },
                HintTarget { id: 1, left: 10, top: 101, bottom: 121 },
            ];
            reads_before(t, 1, 0) && !reads_before(t, 0, 1)
        }),
        ({
            let t = seq![
                HintTarget { id: 0, left: 30, top: 0, bottom: 10 },
                HintTarget { id: 1, left: 20, top: 8, bottom: 18 },
                HintTarget { id: 2, left: 10, top: 16, bottom: 26 },
            ];
            reads_before(t, 2, 1) && reads_before(t, 1, 0) && reads_before(t, 2, 0)
        }),
        ({
            let t = seq![
                HintTarget { id: 0, left: 50, top: 0, bottom: 10 },
                HintTarget { id: 1, left: 0, top: 10, bottom: 20 },
            ];
            reads_before(t, 0, 1) && !reads_before(t, 1, 0)
        }),
        ({
            let t = seq![
                HintTarget { id: 0, left: 0, top: 0, bottom: 10 },
                HintTarget { id: 1, left: 100, top: 0, bottom: 30 },
                HintTarget { id: 2, left: 0, top: 20, bottom: 30 },
            ];
            reads_before(t, 0, 2) && reads_before(t, 2, 1) && reads_before(t, 0, 1)
        }),
        ({
            let t = seq![
                HintTarget { id: 0, left: 5, top: 10, bottom: 10 },
                HintTarget { id: 1, left: 0, top: 0, bottom: 20 },
                HintTarget { id: 2, left: 9, top: 20, bottom: 20 },
            ];
            reads_before(t, 1, 0) && reads_before(t, 0, 2) && reads_before(t, 1, 2)
        }),
{
    // The two targets of Q145: every line between their tops crosses the
    // first.
    let t = seq![
        HintTarget { id: 0, left: 300, top: 100, bottom: 120 },
        HintTarget { id: 1, left: 10, top: 101, bottom: 121 },
    ];
    assert forall|y: int| t[0].top < y <= t[1].top implies !#[trigger] spec_row_line(t, y) by {
        assert(t[0].top < y && y < t[0].bottom);
    }
    lemma_kt19_no_row_above(t, 0, 1);
    lemma_kt19_no_row_above(t, 1, 0);
    // The staircase: the first target covers the lines down to the second's
    // top, the second those down to the third's.
    let t = seq![
        HintTarget { id: 0, left: 30, top: 0, bottom: 10 },
        HintTarget { id: 1, left: 20, top: 8, bottom: 18 },
        HintTarget { id: 2, left: 10, top: 16, bottom: 26 },
    ];
    assert forall|y: int| t[0].top < y <= t[2].top implies !#[trigger] spec_row_line(t, y) by {
        if y < 10 {
            assert(t[0].top < y && y < t[0].bottom);
        } else {
            assert(t[1].top < y && y < t[1].bottom);
        }
    }
    lemma_kt19_no_row_above(t, 0, 1);
    lemma_kt19_no_row_above(t, 1, 2);
    lemma_kt19_no_row_above(t, 0, 2);
    lemma_kt19_no_row_above(t, 1, 0);
    lemma_kt19_no_row_above(t, 2, 1);
    lemma_kt19_no_row_above(t, 2, 0);
    // Touching edges: the line along them crosses neither target.
    let t = seq![
        HintTarget { id: 0, left: 50, top: 0, bottom: 10 },
        HintTarget { id: 1, left: 0, top: 10, bottom: 20 },
    ];
    assert forall|k: int| 0 <= k < t.len() implies !((#[trigger] t[k]).top < 10 && 10
        < t[k].bottom) by {
        if k == 0 {
        } else {
        }
    }
    lemma_kt19_row_above_at(t, 0, 1, 10);
    lemma_kt19_no_row_above(t, 1, 0);
    // A tall target beside two stacked ones covers every line between them.
    let t = seq![
        HintTarget { id: 0, left: 0, top: 0, bottom: 10 },
        HintTarget { id: 1, left: 100, top: 0, bottom: 30 },
        HintTarget { id: 2, left: 0, top: 20, bottom: 30 },
    ];
    assert forall|y: int| t[0].top < y <= t[2].top implies !#[trigger] spec_row_line(t, y) by {
        assert(t[1].top < y && y < t[1].bottom);
    }
    lemma_kt19_no_row_above(t, 0, 2);
    lemma_kt19_no_row_above(t, 1, 2);
    lemma_kt19_no_row_above(t, 2, 0);
    lemma_kt19_no_row_above(t, 2, 1);
    lemma_kt19_no_row_above(t, 0, 1);
    lemma_kt19_no_row_above(t, 1, 0);
    // Targets of no height: the first lies in the tall one's row, and the
    // line along the third's top edge crosses no target.
    let t = seq![
        HintTarget { id: 0, left: 5, top: 10, bottom: 10 },
        HintTarget { id: 1, left: 0, top: 0, bottom: 20 },
        HintTarget { id: 2, left: 9, top: 20, bottom: 20 },
    ];
    assert forall|y: int| t[1].top < y <= t[0].top implies !#[trigger] spec_row_line(t, y) by {
        assert(t[1].top < y && y < t[1].bottom);
    }
    lemma_kt19_no_row_above(t, 1, 0);
    lemma_kt19_no_row_above(t, 0, 1);
    assert forall|k: int| 0 <= k < t.len() implies !((#[trigger] t[k]).top < 20 && 20
        < t[k].bottom) by {
        if k == 0 {
        } else if k == 1 {
        } else {
        }
    }
    lemma_kt19_row_above_at(t, 0, 2, 20);
    lemma_kt19_row_above_at(t, 1, 2, 20);
}

/// KT-6. Narrowing: `escape` always cancels; a key that leaves no label
/// cancels; a key that leaves labels narrows to exactly those, unless one of
/// them is typed in full, which completes it; and `backspace` removes the
/// last typed letter.
pub proof fn lemma_kt6_what_a_key_does(
    state: HintState,
    labels: Seq<HintLabel>,
    typed: Seq<u32>,
    key: HintKey,
)
    requires
        narrowed_ok(state, labels, typed, key),
    ensures
        key is Escape ==> state is Cancelled,
        key matches HintKey::Letter(letter) ==> spec_typed_after(typed, key) == typed.push(letter),
        key is Backspace && typed.len() > 0 ==> spec_typed_after(typed, key) == typed.drop_last(),
        state is Cancelled && !(key is Escape) ==> forall|i: int|
            0 <= i < labels.len() ==> !starts_with(
                (#[trigger] labels[i]).label@,
                spec_typed_after(typed, key),
            ),
        state matches HintState::Completed { target } ==> exists|i: int|
            0 <= i < labels.len() && (#[trigger] labels[i]).label@ == spec_typed_after(typed, key)
                && labels[i].target == target,
        state matches HintState::Narrowed { typed: now, remaining } ==> now@ == spec_typed_after(
            typed,
            key,
        ) && forall|i: usize|
            i < labels.len() ==> (#[trigger] remaining@.contains(i) <==> starts_with(
                labels[i as int].label@,
                spec_typed_after(typed, key),
            )),
{
    let after = spec_typed_after(typed, key);
    match state {
        HintState::Completed { target } => {
            let i = choose|i: int|
                first_exact(labels, after, i) && (#[trigger] labels[i]).target == target;
            assert(labels[i].label@ == after && labels[i].target == target);
        },
        HintState::Narrowed { typed: now, remaining } => {
            assert forall|i: usize| i < labels.len() implies (#[trigger] remaining@.contains(i)
                <==> starts_with(labels[i as int].label@, after)) by {
                if remaining@.contains(i) {
                    let r = choose|r: int| 0 <= r < remaining@.len() && remaining@[r] == i;
                    assert(starts_with(labels[remaining@[r] as int].label@, after));
                }
            }
        },
        HintState::Cancelled => {},
    }
}

} // verus!
