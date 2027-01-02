// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Spell checking in the composer: which stretches of a draft are words to
//! check, which of them are marked, which one a key or a click means, which
//! dictionaries are used and in which order their suggestions are offered
//! (D1382 to D1386).
//!
//! Component 233 of [verification.md](../../../docs/verification.md),
//! properties SP-1 to SP-9. The shell says of each character only what kind
//! it is, asks the dictionaries, and never gives a word here as text.
use vstd::prelude::*;

verus! {

/// What a character of a draft is to the rule.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// A letter that is no capital, or a mark that belongs to the letter
    /// before it.
    Small,
    /// A capital letter.
    Large,
    /// An apostrophe, which belongs to a word between two letters.
    Joint,
    /// A hyphen. It ends a word, and what is joined by it is one name or
    /// none (`rust-lang-users`).
    Dash,
    /// A digit, or a sign of names, paths and code such as `_`, `/`, `@` and
    /// `#`. What it is joined to without a gap is no word.
    Tie,
    /// A full stop or a colon: a [`Kind::Tie`] between two characters of
    /// names (`example.org`), and else the end of a sentence.
    Stop,
    /// Anything else, such as a space.
    Gap,
}

/// A stretch of characters, by their places: from `from` to before `to`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Span {
    /// The place of its first character.
    pub from: usize,
    /// The place behind its last character.
    pub to: usize,
}

/// What one dictionary says of a word.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Heard {
    /// Whether the word is in an alphabet the dictionary has words in.
    pub reads: bool,
    /// Whether the dictionary has the word.
    pub knows: bool,
}

// ---------------------------------------------------------------------
// Words (SP-1 to SP-4)
// ---------------------------------------------------------------------
/// SP-1. Whether place `i` lies in one of the `closed` stretches, which hold
/// no word: a mention, a link, code, markup.
pub open spec fn spec_closed(closed: Seq<Span>, i: int) -> bool {
    exists|c: int| 0 <= c < closed.len() && (#[trigger] closed[c]).from <= i < closed[c].to
}

/// SP-1. What character `i` counts as: what is closed, and what is no place
/// of the text, is a gap.
pub open spec fn spec_kind(kinds: Seq<Kind>, closed: Seq<Span>, i: int) -> Kind {
    if 0 <= i < kinds.len() && !spec_closed(closed, i) {
        kinds[i]
    } else {
        Kind::Gap
    }
}

/// Whether character `i` is a letter.
pub open spec fn spec_letter(kinds: Seq<Kind>, closed: Seq<Span>, i: int) -> bool {
    spec_kind(kinds, closed, i) is Small || spec_kind(kinds, closed, i) is Large
}

/// SP-2. Whether character `i` belongs to a word: a letter, or an apostrophe
/// between two letters.
pub open spec fn spec_inner(kinds: Seq<Kind>, closed: Seq<Span>, i: int) -> bool {
    ||| spec_letter(kinds, closed, i)
    ||| {
        &&& spec_kind(kinds, closed, i) is Joint
        &&& spec_letter(kinds, closed, i - 1)
        &&& spec_letter(kinds, closed, i + 1)
    }
}

/// Whether character `i` may be one of a name such as `example.org`.
pub open spec fn spec_named(kinds: Seq<Kind>, closed: Seq<Span>, i: int) -> bool {
    spec_letter(kinds, closed, i) || spec_kind(kinds, closed, i) is Tie
}

/// SP-3. Whether character `i` makes what it is joined to no word.
pub open spec fn spec_ties(kinds: Seq<Kind>, closed: Seq<Span>, i: int) -> bool {
    ||| spec_kind(kinds, closed, i) is Tie
    ||| {
        &&& spec_kind(kinds, closed, i) is Stop
        &&& spec_named(kinds, closed, i - 1)
        &&& spec_named(kinds, closed, i + 1)
    }
}

/// SP-3. Whether no gap stands from `a` to before `b`.
pub open spec fn spec_joined(kinds: Seq<Kind>, closed: Seq<Span>, a: int, b: int) -> bool {
    forall|i: int| a <= i < b ==> !(#[trigger] spec_kind(kinds, closed, i) is Gap)
}

/// SP-3. Whether the run from `a` to before `b` is a part of something with a
/// character that [`spec_ties`], on either side, with no gap between the two.
pub open spec fn spec_tied(kinds: Seq<Kind>, closed: Seq<Span>, a: int, b: int) -> bool {
    exists|t: int| #[trigger]
        spec_ties(kinds, closed, t) && ((t < a && spec_joined(kinds, closed, t, a)) || (b <= t
            && spec_joined(kinds, closed, b, t)))
}

/// SP-2. Whether the characters from `a` to before `b` are a whole run of
/// those that belong to words.
pub open spec fn spec_run(kinds: Seq<Kind>, closed: Seq<Span>, a: int, b: int) -> bool {
    &&& 0 <= a < b <= kinds.len()
    &&& forall|i: int| a <= i < b ==> #[trigger] spec_inner(kinds, closed, i)
    &&& !spec_inner(kinds, closed, a - 1)
    &&& !spec_inner(kinds, closed, b)
}

/// SP-3. Whether the run from `a` to before `b` is written as a word is: no
/// part of a name or a path, two characters or more, a small letter in it,
/// and a capital only at its start or behind an apostrophe.
pub open spec fn spec_plain(kinds: Seq<Kind>, closed: Seq<Span>, a: int, b: int) -> bool {
    &&& !spec_tied(kinds, closed, a, b)
    &&& b - a >= 2
    &&& exists|i: int| a <= i < b && #[trigger] spec_kind(kinds, closed, i) is Small
    &&& forall|i: int|
        a < i < b && #[trigger] spec_kind(kinds, closed, i) is Large ==> spec_kind(
            kinds,
            closed,
            i - 1,
        ) is Joint
}

/// SP-4. Whether the word that ends before `b` is still being typed: the
/// caret is at its end, or behind an apostrophe there, as in `didn'`.
pub open spec fn spec_typed(
    kinds: Seq<Kind>,
    closed: Seq<Span>,
    caret: Option<usize>,
    b: int,
) -> bool {
    caret is Some && (caret->0 == b || (caret->0 == b + 1 && spec_kind(kinds, closed, b) is Joint))
}

/// SP-1 to SP-4. Whether the characters from `a` to before `b` are a word to
/// check, while the caret stands at `caret`, if it does.
pub open spec fn spec_word(
    kinds: Seq<Kind>,
    closed: Seq<Span>,
    caret: Option<usize>,
    a: int,
    b: int,
) -> bool {
    &&& spec_run(kinds, closed, a, b)
    &&& spec_plain(kinds, closed, a, b)
    &&& !spec_typed(kinds, closed, caret, b)
}

/// Whether `seen` holds what each character counts as.
spec fn spec_seen(seen: Seq<Kind>, kinds: Seq<Kind>, closed: Seq<Span>) -> bool {
    &&& seen.len() == kinds.len()
    &&& forall|i: int| 0 <= i < seen.len() ==> #[trigger] seen[i] == spec_kind(kinds, closed, i)
}

/// Whether `r` holds the words that start before `at`, in their order, and
/// none that ends behind it.
spec fn spec_upto(
    kinds: Seq<Kind>,
    closed: Seq<Span>,
    caret: Option<usize>,
    r: Seq<Span>,
    at: int,
) -> bool {
    &&& forall|k: int|
        0 <= k < r.len() ==> spec_word(
            kinds,
            closed,
            caret,
            (#[trigger] r[k]).from as int,
            r[k].to as int,
        ) && r[k].to <= at
    &&& forall|a: int, b: int| #[trigger]
        spec_word(kinds, closed, caret, a, b) && a < at ==> r.contains(
            Span { from: a as usize, to: b as usize },
        )
    &&& forall|j: int, k: int|
        0 <= j < k < r.len() ==> (#[trigger] r[j]).to < (#[trigger] r[k]).from
}

/// Whether `lo` to before `end` is all that stands between two gaps.
spec fn spec_stretch(kinds: Seq<Kind>, closed: Seq<Span>, lo: int, end: int) -> bool {
    &&& 0 <= lo <= end <= kinds.len()
    &&& spec_joined(kinds, closed, lo, end)
    &&& spec_kind(kinds, closed, lo - 1) is Gap
    &&& spec_kind(kinds, closed, end) is Gap
}

/// What `words` says of the characters in and beside one word.
spec fn spec_beside(kinds: Seq<Kind>, closed: Seq<Span>, caret: Option<usize>, w: Span) -> bool {
    &&& w.from < w.to <= kinds.len()
    &&& forall|i: int|
        #![trigger kinds[i]]
        #![trigger spec_closed(closed, i)]
        w.from <= i < w.to ==> !spec_closed(closed, i) && (kinds[i] is Small || kinds[i] is Large
            || kinds[i] is Joint)
    &&& w.to < kinds.len() && kinds[w.to as int] is Tie ==> spec_closed(closed, w.to as int)
    &&& 0 < w.from && kinds[w.from - 1] is Tie ==> spec_closed(closed, w.from - 1)
    &&& caret is Some ==> w.to != caret->0
}

/// SP-3. Whether character `i` is no capital, or one behind an apostrophe.
spec fn spec_cased(kinds: Seq<Kind>, closed: Seq<Span>, i: int) -> bool {
    spec_kind(kinds, closed, i) is Large ==> spec_kind(kinds, closed, i - 1) is Joint
}

/// SP-3. What [`spec_plain`] asks of a run but that it is not tied.
spec fn spec_shape(kinds: Seq<Kind>, closed: Seq<Span>, a: int, b: int) -> bool {
    &&& b - a >= 2
    &&& exists|i: int| a <= i < b && #[trigger] spec_kind(kinds, closed, i) is Small
    &&& forall|i: int| a < i < b ==> #[trigger] spec_cased(kinds, closed, i)
}

/// What a word is, part by part. The other proofs hide [`spec_plain`],
/// whose last clause speaks of `i - 1` and so calls for itself again.
proof fn lemma_word_parts(kinds: Seq<Kind>, closed: Seq<Span>, caret: Option<usize>, a: int, b: int)
    ensures
        spec_word(kinds, closed, caret, a, b) <==> spec_run(kinds, closed, a, b) && !spec_tied(
            kinds,
            closed,
            a,
            b,
        ) && spec_shape(kinds, closed, a, b) && !spec_typed(kinds, closed, caret, b),
{
    hide(spec_plain);
    hide(spec_shape);
    if spec_plain(kinds, closed, a, b) {
        lemma_plain_is_shaped(kinds, closed, a, b);
    }
    if !spec_tied(kinds, closed, a, b) && spec_shape(kinds, closed, a, b) {
        lemma_shaped_is_plain(kinds, closed, a, b);
    }
}

/// What [`spec_plain`] says, its last clause for one character alone.
proof fn lemma_plain_is_cased(kinds: Seq<Kind>, closed: Seq<Span>, a: int, b: int, i: int)
    requires
        spec_plain(kinds, closed, a, b),
    ensures
        !spec_tied(kinds, closed, a, b),
        b - a >= 2,
        exists|s: int| a <= s < b && #[trigger] spec_kind(kinds, closed, s) is Small,
        a < i < b ==> spec_cased(kinds, closed, i),
{
    hide(spec_kind);
}

/// A run that is plain is of a word's shape and not tied.
proof fn lemma_plain_is_shaped(kinds: Seq<Kind>, closed: Seq<Span>, a: int, b: int)
    requires
        spec_plain(kinds, closed, a, b),
    ensures
        !spec_tied(kinds, closed, a, b),
        spec_shape(kinds, closed, a, b),
{
    hide(spec_plain);
    lemma_plain_is_cased(kinds, closed, a, b, a);
    assert forall|i: int| a < i < b implies #[trigger] spec_cased(kinds, closed, i) by {
        lemma_plain_is_cased(kinds, closed, a, b, i);
    }
}

/// The same the other way.
proof fn lemma_shaped_is_plain(kinds: Seq<Kind>, closed: Seq<Span>, a: int, b: int)
    requires
        !spec_tied(kinds, closed, a, b),
        spec_shape(kinds, closed, a, b),
    ensures
        spec_plain(kinds, closed, a, b),
{
    hide(spec_kind);
    assert(forall|i: int|
        a < i < b && #[trigger] spec_kind(kinds, closed, i) is Large ==> spec_cased(
            kinds,
            closed,
            i,
        ));
}

/// A gap belongs to no word.
proof fn lemma_gap_is_outside(kinds: Seq<Kind>, closed: Seq<Span>, i: int)
    requires
        spec_kind(kinds, closed, i) is Gap,
    ensures
        !spec_inner(kinds, closed, i),
{
}

/// What a word has in it and beside it, by the characters themselves.
proof fn lemma_beside(kinds: Seq<Kind>, closed: Seq<Span>, caret: Option<usize>, w: Span)
    requires
        spec_word(kinds, closed, caret, w.from as int, w.to as int),
    ensures
        spec_beside(kinds, closed, caret, w),
{
    hide(spec_plain);
    lemma_word_parts(kinds, closed, caret, w.from as int, w.to as int);
    let a = w.from as int;
    let b = w.to as int;
    assert forall|i: int| #![trigger kinds[i]] a <= i < b implies !spec_closed(closed, i) && (
    kinds[i] is Small || kinds[i] is Large || kinds[i] is Joint) by {
        assert(spec_inner(kinds, closed, i));
    }
    if b < kinds.len() && kinds[b] is Tie && !spec_closed(closed, b) {
        assert(spec_ties(kinds, closed, b));
        assert(spec_joined(kinds, closed, b, b));
    }
    if 0 < a && kinds[a - 1] is Tie && !spec_closed(closed, a - 1) {
        assert(spec_ties(kinds, closed, a - 1));
    }
}

/// A run that starts in a stretch ends in it.
proof fn lemma_run_in_stretch(
    kinds: Seq<Kind>,
    closed: Seq<Span>,
    lo: int,
    end: int,
    a: int,
    b: int,
)
    requires
        spec_stretch(kinds, closed, lo, end),
        spec_run(kinds, closed, a, b),
        lo <= a < end,
    ensures
        b <= end,
{
    if b > end {
        assert(spec_inner(kinds, closed, end));
    }
}

/// A run is tied exactly if its stretch has a character that ties.
proof fn lemma_tied_in_stretch(
    kinds: Seq<Kind>,
    closed: Seq<Span>,
    lo: int,
    end: int,
    a: int,
    b: int,
)
    requires
        spec_stretch(kinds, closed, lo, end),
        spec_run(kinds, closed, a, b),
        lo <= a < b <= end,
    ensures
        spec_tied(kinds, closed, a, b) <==> exists|t: int|
            lo <= t < end && #[trigger] spec_ties(kinds, closed, t),
{
    if spec_tied(kinds, closed, a, b) {
        let t = choose|t: int| #[trigger]
            spec_ties(kinds, closed, t) && ((t < a && spec_joined(kinds, closed, t, a)) || (b <= t
                && spec_joined(kinds, closed, b, t)));
        assert(lo <= t < end);
    }
    if exists|t: int| lo <= t < end && #[trigger] spec_ties(kinds, closed, t) {
        let t = choose|t: int| lo <= t < end && #[trigger] spec_ties(kinds, closed, t);
        if a <= t < b {
            assert(spec_inner(kinds, closed, t));
        }
        if b <= t {
            assert(spec_joined(kinds, closed, b, t));
        }
    }
}

/// SP-1. What each character counts as: `kinds` with a gap for each one that
/// is closed.
fn effective(kinds: &[Kind], closed: &[Span]) -> (r: Vec<Kind>)
    ensures
        spec_seen(r@, kinds@, closed@),
{
    let n = kinds.len();
    let mut seen: Vec<Kind> = Vec::with_capacity(n);
    let mut i: usize = 0;
    while i < n
        invariant
            n == kinds@.len(),
            i <= n,
            seen@.len() == i,
            forall|j: int| 0 <= j < i ==> #[trigger] seen@[j] == kinds@[j],
        decreases n - i,
    {
        seen.push(kinds[i]);
        i += 1;
    }
    let mut c: usize = 0;
    while c < closed.len()
        invariant
            n == kinds@.len(),
            c <= closed@.len(),
            seen@.len() == n,
            forall|j: int|
                0 <= j < n ==> #[trigger] seen@[j] == spec_kind(kinds@, closed@.take(c as int), j),
        decreases closed@.len() - c,
    {
        let span = closed[c];
        let end = if span.to < n {
            span.to
        } else {
            n
        };
        let mut j: usize = span.from;
        while j < end
            invariant
                n == kinds@.len(),
                c < closed@.len(),
                span == closed@[c as int],
                end <= n,
                end <= span.to,
                span.from <= j,
                j == span.from || j <= end,
                seen@.len() == n,
                forall|m: int|
                    0 <= m < n ==> #[trigger] seen@[m] == if span.from <= m < j {
                        Kind::Gap
                    } else {
                        spec_kind(kinds@, closed@.take(c as int), m)
                    },
            decreases end - j,
        {
            seen.set(j, Kind::Gap);
            j += 1;
        }
        proof {
            let old = closed@.take(c as int);
            let new = closed@.take(c + 1);
            assert forall|m: int| 0 <= m < n implies #[trigger] seen@[m] == spec_kind(
                kinds@,
                new,
                m,
            ) by {
                if spec_closed(old, m) {
                    let w = choose|w: int|
                        0 <= w < old.len() && (#[trigger] old[w]).from <= m < old[w].to;
                }
                if span.from <= m < span.to {
                    assert(new[c as int] == span);
                }
                if spec_closed(new, m) {
                    let w = choose|w: int|
                        0 <= w < new.len() && (#[trigger] new[w]).from <= m < new[w].to;
                }
            }
        }
        c += 1;
    }
    proof {
        assert(closed@.take(c as int) == closed@);
    }
    seen
}

/// Whether character `i` is a letter.
fn letter(
    seen: &[Kind],
    i: usize,
    Ghost(kinds): Ghost<Seq<Kind>>,
    Ghost(closed): Ghost<Seq<Span>>,
) -> (r: bool)
    requires
        spec_seen(seen@, kinds, closed),
    ensures
        r == spec_letter(kinds, closed, i as int),
{
    i < seen.len() && matches!(seen[i], Kind::Small | Kind::Large)
}

/// SP-2. Whether character `i` belongs to a word.
fn inner(
    seen: &[Kind],
    i: usize,
    Ghost(kinds): Ghost<Seq<Kind>>,
    Ghost(closed): Ghost<Seq<Span>>,
) -> (r: bool)
    requires
        spec_seen(seen@, kinds, closed),
        i < seen@.len(),
    ensures
        r == spec_inner(kinds, closed, i as int),
{
    match seen[i] {
        Kind::Small | Kind::Large => true,
        Kind::Joint => i > 0 && letter(seen, i - 1, Ghost(kinds), Ghost(closed)) && letter(
            seen,
            i + 1,
            Ghost(kinds),
            Ghost(closed),
        ),
        _ => false,
    }
}

/// Whether character `i` may be one of a name.
fn named(
    seen: &[Kind],
    i: usize,
    Ghost(kinds): Ghost<Seq<Kind>>,
    Ghost(closed): Ghost<Seq<Span>>,
) -> (r: bool)
    requires
        spec_seen(seen@, kinds, closed),
    ensures
        r == spec_named(kinds, closed, i as int),
{
    i < seen.len() && matches!(seen[i], Kind::Small | Kind::Large | Kind::Tie)
}

/// SP-3. Whether character `i` makes what it is joined to no word.
fn ties(
    seen: &[Kind],
    i: usize,
    Ghost(kinds): Ghost<Seq<Kind>>,
    Ghost(closed): Ghost<Seq<Span>>,
) -> (r: bool)
    requires
        spec_seen(seen@, kinds, closed),
        i < seen@.len(),
    ensures
        r == spec_ties(kinds, closed, i as int),
{
    match seen[i] {
        Kind::Tie => true,
        Kind::Stop => i > 0 && named(seen, i - 1, Ghost(kinds), Ghost(closed)) && named(
            seen,
            i + 1,
            Ghost(kinds),
            Ghost(closed),
        ),
        _ => false,
    }
}

/// The place of the first gap from `at`, and whether a character that ties
/// stands before it.
fn stretch(
    seen: &[Kind],
    at: usize,
    Ghost(kinds): Ghost<Seq<Kind>>,
    Ghost(closed): Ghost<Seq<Span>>,
) -> (r: (usize, bool))
    requires
        spec_seen(seen@, kinds, closed),
        at <= seen@.len(),
    ensures
        at <= r.0 <= kinds.len(),
        spec_joined(kinds, closed, at as int, r.0 as int),
        spec_kind(kinds, closed, r.0 as int) is Gap,
        r.1 == exists|t: int| at <= t < r.0 && #[trigger] spec_ties(kinds, closed, t),
{
    let mut i = at;
    let mut tied = false;
    while i < seen.len() && !matches!(seen[i], Kind::Gap)
        invariant
            spec_seen(seen@, kinds, closed),
            at <= i <= seen@.len(),
            spec_joined(kinds, closed, at as int, i as int),
            tied == exists|t: int| at <= t < i && #[trigger] spec_ties(kinds, closed, t),
        decreases seen@.len() - i,
    {
        if ties(seen, i, Ghost(kinds), Ghost(closed)) {
            tied = true;
        }
        i += 1;
    }
    (i, tied)
}

/// SP-4. Whether the word that ends before `b` is still being typed.
fn typed(
    seen: &[Kind],
    caret: Option<usize>,
    b: usize,
    Ghost(kinds): Ghost<Seq<Kind>>,
    Ghost(closed): Ghost<Seq<Span>>,
) -> (r: bool)
    requires
        spec_seen(seen@, kinds, closed),
    ensures
        r == spec_typed(kinds, closed, caret, b as int),
{
    match caret {
        Some(c) => c == b || (b < seen.len() && c == b + 1 && matches!(seen[b], Kind::Joint)),
        None => false,
    }
}

/// SP-2, SP-3. Where the run that starts at `a` ends, and whether it is
/// written as a word is.
fn run(
    seen: &[Kind],
    a: usize,
    end: usize,
    Ghost(kinds): Ghost<Seq<Kind>>,
    Ghost(closed): Ghost<Seq<Span>>,
) -> (r: (usize, bool))
    requires
        spec_seen(seen@, kinds, closed),
        a < end <= seen@.len(),
        spec_kind(kinds, closed, end as int) is Gap,
        spec_inner(kinds, closed, a as int),
        !spec_inner(kinds, closed, a - 1),
    ensures
        a < r.0 <= end,
        spec_run(kinds, closed, a as int, r.0 as int),
        r.1 == spec_shape(kinds, closed, a as int, r.0 as int),
{
    let mut b = a;
    let mut small = false;
    let mut cased = true;
    while b < end && inner(seen, b, Ghost(kinds), Ghost(closed))
        invariant
            spec_seen(seen@, kinds, closed),
            end <= seen@.len(),
            a <= b <= end,
            forall|i: int| a <= i < b ==> #[trigger] spec_inner(kinds, closed, i),
            small == exists|i: int| a <= i < b && #[trigger] spec_kind(kinds, closed, i) is Small,
            cased == forall|i: int| a < i < b ==> #[trigger] spec_cased(kinds, closed, i),
        ensures
            b == end || !spec_inner(kinds, closed, b as int),
        decreases end - b,
    {
        if matches!(seen[b], Kind::Small) {
            small = true;
        }
        let fits = b == a || !matches!(seen[b], Kind::Large) || matches!(seen[b - 1], Kind::Joint);
        if !fits {
            cased = false;
        }
        proof {
            assert(seen@[b as int] == spec_kind(kinds, closed, b as int));
            if b > a {
                assert(fits == spec_cased(kinds, closed, b as int));
            }
        }
        b += 1;
    }
    (b, b - a >= 2 && small && cased)
}

/// SP-2 to SP-4. Adds the words between `lo` and `end` to `r`, where no
/// character of that stretch ties.
fn runs(
    seen: &[Kind],
    caret: Option<usize>,
    lo: usize,
    end: usize,
    r: &mut Vec<Span>,
    Ghost(kinds): Ghost<Seq<Kind>>,
    Ghost(closed): Ghost<Seq<Span>>,
)
    requires
        spec_seen(seen@, kinds, closed),
        spec_stretch(kinds, closed, lo as int, end as int),
        !(exists|t: int| lo <= t < end && #[trigger] spec_ties(kinds, closed, t)),
        spec_upto(kinds, closed, caret, old(r)@, lo as int),
    ensures
        spec_upto(kinds, closed, caret, final(r)@, end as int),
{
    hide(spec_plain);
    hide(spec_inner);
    proof {
        lemma_gap_is_outside(kinds, closed, lo - 1);
    }
    let mut at = lo;
    while at < end
        invariant
            spec_seen(seen@, kinds, closed),
            spec_stretch(kinds, closed, lo as int, end as int),
            !(exists|t: int| lo <= t < end && #[trigger] spec_ties(kinds, closed, t)),
            lo <= at <= end,
            !spec_inner(kinds, closed, at - 1) || !spec_inner(kinds, closed, at as int),
            spec_upto(kinds, closed, caret, r@, at as int),
        decreases end - at,
    {
        if inner(seen, at, Ghost(kinds), Ghost(closed)) {
            let (b, shaped) = run(seen, at, end, Ghost(kinds), Ghost(closed));
            let hidden = typed(seen, caret, b, Ghost(kinds), Ghost(closed));
            proof {
                lemma_word_parts(kinds, closed, caret, at as int, b as int);
            }
            let whole = shaped && !hidden;
            let ghost before = r@;
            if whole {
                r.push(Span { from: at, to: b });
            }
            proof {
                lemma_next_run(kinds, closed, caret, before, at as int, b as int);
            }
            at = b;
        } else {
            proof {
                assert forall|a: int, b: int| #[trigger]
                    spec_word(kinds, closed, caret, a, b) && a < at + 1 implies r@.contains(
                    Span { from: a as usize, to: b as usize },
                ) by {}
            }
            at += 1;
        }
    }
}

/// The words up to behind a run are those up to it, and it if it is one.
proof fn lemma_next_run(
    kinds: Seq<Kind>,
    closed: Seq<Span>,
    caret: Option<usize>,
    before: Seq<Span>,
    a: int,
    b: int,
)
    requires
        b <= usize::MAX,
        spec_upto(kinds, closed, caret, before, a),
        spec_run(kinds, closed, a, b),
    ensures
        spec_word(kinds, closed, caret, a, b) ==> spec_upto(
            kinds,
            closed,
            caret,
            before.push(Span { from: a as usize, to: b as usize }),
            b,
        ),
        !spec_word(kinds, closed, caret, a, b) ==> spec_upto(kinds, closed, caret, before, b),
{
    hide(spec_plain);
    hide(spec_inner);
    let it = Span { from: a as usize, to: b as usize };
    let after = if spec_word(kinds, closed, caret, a, b) {
        before.push(it)
    } else {
        before
    };
    assert forall|x: int, y: int| #[trigger]
        spec_word(kinds, closed, caret, x, y) && x < b implies after.contains(
        Span { from: x as usize, to: y as usize },
    ) by {
        let w = Span { from: x as usize, to: y as usize };
        if x < a {
            let k = choose|k: int| 0 <= k < before.len() && before[k] == w;
            assert(after[k] == w);
        } else {
            if x > a {
                assert(spec_inner(kinds, closed, x - 1));
            }
            if y < b {
                assert(spec_inner(kinds, closed, y));
            }
            if y > b {
                assert(spec_inner(kinds, closed, b));
            }
            assert(after[before.len() as int] == w);
        }
    }
    assert forall|k: int| 0 <= k < before.len() implies (#[trigger] before[k]).to < a by {
        assert(spec_inner(kinds, closed, a));
    }
}

/// SP-1 to SP-4. The words to check of a draft, in their order. `kinds` says
/// what each of its characters is, `closed` which stretches hold no word, in
/// any order and overlapping or past the end as they may, and `caret` where
/// the caret stands while nothing is selected.
pub fn words(kinds: &[Kind], closed: &[Span], caret: Option<usize>) -> (r: Vec<Span>)
    ensures
// The rule, both ways.

        forall|k: int|
            0 <= k < r@.len() ==> spec_word(
                kinds@,
                closed@,
                caret,
                (#[trigger] r@[k]).from as int,
                r@[k].to as int,
            ),
        forall|a: int, b: int| #[trigger]
            spec_word(kinds@, closed@, caret, a, b) ==> r@.contains(
                Span { from: a as usize, to: b as usize },
            ),
        // SP-2. In their order, with a character between any two.
        forall|j: int, k: int|
            0 <= j < k < r@.len() ==> (#[trigger] r@[j]).to < (#[trigger] r@[k]).from,
        // SP-1. In the text, and no word touches what is closed.
        forall|k: int| 0 <= k < r@.len() ==> (#[trigger] r@[k]).from < r@[k].to <= kinds@.len(),
        forall|k: int, c: int, i: int|
            #![trigger r@[k], closed@[c], kinds@[i]]
            0 <= k < r@.len() && 0 <= c < closed@.len() && r@[k].from <= i < r@[k].to ==> !(
            closed@[c].from <= i < closed@[c].to),
        // SP-2, SP-3. Only letters and apostrophes, whatever stands around.
        forall|k: int, i: int|
            0 <= k < r@.len() && (#[trigger] r@[k]).from <= i < r@[k].to ==> !((
            #[trigger] kinds@[i]) is Tie || kinds@[i] is Stop || kinds@[i] is Gap
                || kinds@[i] is Dash),
        // SP-3. Neither a digit nor a name's sign beside it, unless closed.
        forall|k: int|
            0 <= k < r@.len() && (#[trigger] r@[k]).to < kinds@.len()
                && kinds@[r@[k].to as int] is Tie ==> spec_closed(closed@, r@[k].to as int),
        forall|k: int|
            0 <= k < r@.len() && 0 < (#[trigger] r@[k]).from && kinds@[r@[k].from - 1] is Tie
                ==> spec_closed(closed@, r@[k].from - 1),
        // SP-4.
        caret is Some ==> forall|k: int| 0 <= k < r@.len() ==> (#[trigger] r@[k]).to != caret->0,
{
    hide(spec_plain);
    let seen = effective(kinds, closed);
    let n = seen.len();
    let mut r: Vec<Span> = Vec::new();
    let mut at: usize = 0;
    while at < n
        invariant
            n == seen@.len(),
            at <= n,
            spec_seen(seen@, kinds@, closed@),
            spec_kind(kinds@, closed@, at - 1) is Gap || spec_kind(
                kinds@,
                closed@,
                at as int,
            ) is Gap,
            spec_upto(kinds@, closed@, caret, r@, at as int),
        decreases n - at,
    {
        let (end, tied) = stretch(&seen, at, Ghost(kinds@), Ghost(closed@));
        if end == at {
            proof {
                assert(!spec_inner(kinds@, closed@, at as int));
                assert forall|a: int, b: int| #[trigger]
                    spec_word(kinds@, closed@, caret, a, b) && a < at + 1 implies r@.contains(
                    Span { from: a as usize, to: b as usize },
                ) by {
                    assert(spec_inner(kinds@, closed@, a));
                }
            }
            at += 1;
        } else {
            if !tied {
                runs(&seen, caret, at, end, &mut r, Ghost(kinds@), Ghost(closed@));
            }
            proof {
                if tied {
                    assert forall|a: int, b: int| #[trigger]
                        spec_word(kinds@, closed@, caret, a, b) && a < end implies r@.contains(
                        Span { from: a as usize, to: b as usize },
                    ) by {
                        if a >= at {
                            lemma_run_in_stretch(kinds@, closed@, at as int, end as int, a, b);
                            lemma_tied_in_stretch(kinds@, closed@, at as int, end as int, a, b);
                            lemma_word_parts(kinds@, closed@, caret, a, b);
                        }
                    }
                }
            }
            at = end;
        }
    }
    proof {
        assert forall|a: int, b: int| #[trigger]
            spec_word(kinds@, closed@, caret, a, b) implies r@.contains(
            Span { from: a as usize, to: b as usize },
        ) by {}
        assert forall|k: int| 0 <= k < r@.len() implies spec_beside(
            kinds@,
            closed@,
            caret,
            #[trigger] r@[k],
        ) by {
            lemma_beside(kinds@, closed@, caret, r@[k]);
        }
        // A word and a closed stretch have no place in common.
        assert forall|k: int, c: int| 0 <= k < r@.len() && 0 <= c < closed@.len() implies {
            ||| r@[k].to <= closed@[c].from
            ||| closed@[c].to <= r@[k].from
            ||| closed@[c].to <= closed@[c].from
        } by {
            let i = if r@[k].from < closed@[c].from {
                closed@[c].from as int
            } else {
                r@[k].from as int
            };
            assert(spec_beside(kinds@, closed@, caret, r@[k]));
            if r@[k].from <= i < r@[k].to {
                assert(!spec_closed(closed@, i));
            }
        }
    }
    r
}

/// A run in which nothing is amiss is a word.
proof fn lemma_is_word(
    kinds: Seq<Kind>,
    closed: Seq<Span>,
    caret: Option<usize>,
    a: int,
    b: int,
    small: int,
)
    requires
        spec_run(kinds, closed, a, b),
        forall|i: int| !(#[trigger] spec_ties(kinds, closed, i)),
        b - a >= 2,
        a <= small < b,
        spec_kind(kinds, closed, small) is Small,
        forall|i: int| a < i < b ==> #[trigger] spec_cased(kinds, closed, i),
    ensures
        spec_word(kinds, closed, caret, a, b) <==> !spec_typed(kinds, closed, caret, b),
{
    hide(spec_plain);
    lemma_word_parts(kinds, closed, caret, a, b);
}

/// SP-2 to SP-4. The six texts of [`lemma_sp3_in_values`] with words.
proof fn lemma_words_in_values(
    dont: Seq<Kind>,
    oneil: Seq<Kind>,
    tis: Seq<Kind>,
    me_so: Seq<Kind>,
    ab_cd: Seq<Kind>,
    didn: Seq<Kind>,
)
    requires
        dont == seq![Kind::Small, Kind::Small, Kind::Small, Kind::Joint, Kind::Small],
        oneil == seq![Kind::Large, Kind::Joint, Kind::Large, Kind::Small, Kind::Small, Kind::Small],
        tis == seq![Kind::Joint, Kind::Small, Kind::Small, Kind::Small],
        me_so == seq![Kind::Small, Kind::Small, Kind::Stop, Kind::Gap, Kind::Large, Kind::Small],
        ab_cd == seq![Kind::Small, Kind::Small, Kind::Dash, Kind::Small, Kind::Small],
        didn == seq![Kind::Small, Kind::Small, Kind::Small, Kind::Small, Kind::Joint],
    ensures
        spec_word(dont, Seq::empty(), None, 0, 5),
        !spec_word(dont, Seq::empty(), Some(5usize), 0, 5),
        spec_word(dont, Seq::empty(), Some(4usize), 0, 5),
        spec_word(oneil, Seq::empty(), None, 0, 6),
        spec_word(tis, Seq::empty(), None, 1, 4),
        !spec_word(tis, Seq::empty(), None, 0, 4),
        spec_word(me_so, Seq::empty(), None, 0, 2),
        spec_word(me_so, Seq::empty(), None, 4, 6),
        spec_word(ab_cd, Seq::empty(), None, 0, 2),
        spec_word(ab_cd, Seq::empty(), None, 3, 5),
        spec_word(didn, Seq::empty(), None, 0, 4),
        spec_word(didn, Seq::empty(), Some(3usize), 0, 4),
        !spec_word(didn, Seq::empty(), Some(4usize), 0, 4),
        !spec_word(didn, Seq::empty(), Some(5usize), 0, 4),
{
    hide(spec_plain);
    let e = Seq::<Span>::empty();
    lemma_is_word(dont, e, Some(5), 0, 5, 0);
    lemma_is_word(dont, e, Some(4), 0, 5, 0);
    lemma_is_word(oneil, e, None, 0, 6, 3);
    lemma_is_word(tis, e, None, 1, 4, 1);
    assert(!spec_inner(tis, e, 0));
    lemma_is_word(me_so, e, None, 0, 2, 0);
    lemma_is_word(me_so, e, None, 4, 6, 5);
    lemma_is_word(ab_cd, e, None, 0, 2, 0);
    lemma_is_word(ab_cd, e, None, 3, 5, 3);
    lemma_is_word(didn, e, None, 0, 4, 0);
}

/// A text of capitals has no word.
proof fn lemma_none_in_capitals(kinds: Seq<Kind>, a: int, b: int)
    requires
        forall|i: int| 0 <= i < kinds.len() ==> #[trigger] kinds[i] is Large,
    ensures
        !spec_word(kinds, Seq::empty(), None, a, b),
{
    hide(spec_plain);
    lemma_word_parts(kinds, Seq::empty(), None, a, b);
}

/// SP-3. `GitHub` has no word.
proof fn lemma_none_within_small(kinds: Seq<Kind>, a: int, b: int)
    requires
        kinds == seq![Kind::Large, Kind::Small, Kind::Small, Kind::Large, Kind::Small, Kind::Small],
    ensures
        !spec_word(kinds, Seq::empty(), None, a, b),
{
    hide(spec_plain);
    let e = Seq::<Span>::empty();
    lemma_word_parts(kinds, e, None, a, b);
    if spec_word(kinds, e, None, a, b) {
        assert(!spec_cased(kinds, e, 3));
    }
}

/// A text without a gap in which a character ties has no word.
proof fn lemma_none_beside_a_tie(kinds: Seq<Kind>, t: int, a: int, b: int)
    requires
        0 <= t < kinds.len(),
        spec_ties(kinds, Seq::empty(), t),
        forall|i: int| 0 <= i < kinds.len() ==> !(#[trigger] kinds[i] is Gap),
    ensures
        !spec_word(kinds, Seq::empty(), None, a, b),
{
    hide(spec_plain);
    let e = Seq::<Span>::empty();
    if spec_word(kinds, e, None, a, b) {
        lemma_word_parts(kinds, e, None, a, b);
        lemma_tied_in_stretch(kinds, e, 0, kinds.len() as int, a, b);
    }
}

/// SP-2 to SP-4. Thirteen texts in values, with nothing closed: `don't` and
/// `O'Neil` are words, `'tis` is one from its second character, `me. So` and
/// `ab-cd` have two, and `didn'` has one unless the caret is at its end;
/// `GitHub`, `NASA`, `a1b`, `ab.cd`, `I`, `#ab-cd` and `ab-1` have none.
pub proof fn lemma_sp3_in_values(k: Seq<Seq<Kind>>)
    requires
        k.len() == 13,
        k[0] == seq![Kind::Small, Kind::Small, Kind::Small, Kind::Joint, Kind::Small],
        k[1] == seq![Kind::Large, Kind::Joint, Kind::Large, Kind::Small, Kind::Small, Kind::Small],
        k[2] == seq![Kind::Joint, Kind::Small, Kind::Small, Kind::Small],
        k[3] == seq![Kind::Small, Kind::Small, Kind::Stop, Kind::Gap, Kind::Large, Kind::Small],
        k[4] == seq![Kind::Small, Kind::Small, Kind::Dash, Kind::Small, Kind::Small],
        k[5] == seq![Kind::Small, Kind::Small, Kind::Small, Kind::Small, Kind::Joint],
        k[6] == seq![Kind::Large, Kind::Small, Kind::Small, Kind::Large, Kind::Small, Kind::Small],
        k[7] == seq![Kind::Large, Kind::Large, Kind::Large, Kind::Large],
        k[8] == seq![Kind::Small, Kind::Tie, Kind::Small],
        k[9] == seq![Kind::Small, Kind::Small, Kind::Stop, Kind::Small, Kind::Small],
        k[10] == seq![Kind::Large],
        k[11] == seq![Kind::Tie, Kind::Small, Kind::Small, Kind::Dash, Kind::Small, Kind::Small],
        k[12] == seq![Kind::Small, Kind::Small, Kind::Dash, Kind::Tie],
    ensures
        spec_word(k[0], Seq::empty(), None, 0, 5),
        !spec_word(k[0], Seq::empty(), Some(5usize), 0, 5),
        spec_word(k[0], Seq::empty(), Some(4usize), 0, 5),
        spec_word(k[1], Seq::empty(), None, 0, 6),
        spec_word(k[2], Seq::empty(), None, 1, 4),
        !spec_word(k[2], Seq::empty(), None, 0, 4),
        spec_word(k[3], Seq::empty(), None, 0, 2),
        spec_word(k[3], Seq::empty(), None, 4, 6),
        spec_word(k[4], Seq::empty(), None, 0, 2),
        spec_word(k[4], Seq::empty(), None, 3, 5),
        spec_word(k[5], Seq::empty(), None, 0, 4),
        spec_word(k[5], Seq::empty(), Some(3usize), 0, 4),
        !spec_word(k[5], Seq::empty(), Some(4usize), 0, 4),
        !spec_word(k[5], Seq::empty(), Some(5usize), 0, 4),
        forall|t: int, a: int, b: int|
            6 <= t < 13 ==> !(#[trigger] spec_word(k[t], Seq::empty(), None, a, b)),
{
    hide(spec_word);
    lemma_words_in_values(k[0], k[1], k[2], k[3], k[4], k[5]);
    assert forall|t: int, a: int, b: int| 6 <= t < 13 implies !(#[trigger] spec_word(
        k[t],
        Seq::empty(),
        None,
        a,
        b,
    )) by {
        if t == 6 {
            lemma_none_within_small(k[6], a, b);
        } else if t == 7 {
            lemma_none_in_capitals(k[7], a, b);
        } else if t == 8 {
            lemma_none_beside_a_tie(k[8], 1, a, b);
        } else if t == 9 {
            lemma_none_beside_a_tie(k[9], 2, a, b);
        } else if t == 10 {
            lemma_none_in_capitals(k[10], a, b);
        } else if t == 11 {
            lemma_none_beside_a_tie(k[11], 0, a, b);
        } else {
            lemma_none_beside_a_tie(k[12], 3, a, b);
        }
    }
}

/// SP-1. A closed stretch cuts in values: in `ab cd` with `cd` closed only
/// `ab` is a word, and in `ab_cd` with the `_` closed, as Markdown's markup
/// is, both are.
pub proof fn lemma_sp1_in_values(spaced: Seq<Kind>, tied: Seq<Kind>, end: Seq<Span>, mid: Seq<Span>)
    requires
        spaced == seq![Kind::Small, Kind::Small, Kind::Gap, Kind::Small, Kind::Small],
        tied == seq![Kind::Small, Kind::Small, Kind::Tie, Kind::Small, Kind::Small],
        end == seq![Span { from: 3, to: 5 }],
        mid == seq![Span { from: 2, to: 3 }],
    ensures
        spec_word(spaced, end, None, 0, 2),
        !spec_word(spaced, end, None, 3, 5),
        spec_word(spaced, Seq::empty(), None, 3, 5),
        spec_word(tied, mid, None, 0, 2),
        spec_word(tied, mid, None, 3, 5),
        !spec_word(tied, Seq::empty(), None, 0, 2),
        !spec_word(tied, Seq::empty(), None, 3, 5),
{
    hide(spec_plain);
    let e = Seq::<Span>::empty();
    assert(end[0] == Span { from: 3, to: 5 });
    assert(mid[0] == Span { from: 2, to: 3 });
    lemma_is_word(spaced, end, None, 0, 2, 0);
    assert(!spec_inner(spaced, end, 3));
    lemma_is_word(spaced, e, None, 3, 5, 3);
    lemma_is_word(tied, mid, None, 0, 2, 0);
    lemma_is_word(tied, mid, None, 3, 5, 3);
    lemma_none_beside_a_tie(tied, 2, 0, 2);
    lemma_none_beside_a_tie(tied, 2, 3, 5);
}

// ---------------------------------------------------------------------
// What is marked (SP-5)
// ---------------------------------------------------------------------
/// SP-5. Whether a word is marked as misspelled: a dictionary that reads its
/// alphabet is there, none has it, and the user did not add it.
pub open spec fn spec_marked(heard: Seq<Heard>, own: bool, own_small: bool) -> bool {
    &&& !own
    &&& !own_small
    &&& exists|d: int| 0 <= d < heard.len() && (#[trigger] heard[d]).reads
    &&& forall|d: int| 0 <= d < heard.len() ==> !(#[trigger] heard[d]).knows
}

/// SP-5. Whether a word is marked, by what each dictionary says of it, `own`
/// whether the user's own words have it as it is typed, and `own_small`
/// whether they have it with a small first letter.
pub fn marked(heard: &[Heard], own: bool, own_small: bool) -> (r: bool)
    ensures
        r == spec_marked(heard@, own, own_small),
        own || own_small ==> !r,
        heard@.len() == 0 ==> !r,
        heard@.len() == 1 ==> r == (heard@[0].reads && !heard@[0].knows && !own && !own_small),
        heard@.len() == 2 && heard@[1].knows ==> !r,
        heard@.len() == 2 && !heard@[0].reads && !heard@[0].knows ==> r == (heard@[1].reads
            && !heard@[1].knows && !own && !own_small),
{
    let mut reads = false;
    let mut knows = false;
    let mut d: usize = 0;
    while d < heard.len()
        invariant
            d <= heard@.len(),
            reads == exists|k: int| 0 <= k < d && (#[trigger] heard@[k]).reads,
            knows == exists|k: int| 0 <= k < d && (#[trigger] heard@[k]).knows,
        decreases heard@.len() - d,
    {
        if heard[d].reads {
            reads = true;
        }
        if heard[d].knows {
            knows = true;
        }
        d += 1;
    }
    !own && !own_small && reads && !knows
}

// ---------------------------------------------------------------------
// Which marked word is meant (SP-6, SP-7)
// ---------------------------------------------------------------------
/// SP-6. Whether the caret at `at` touches `word`: it stands in it or at
/// either end.
pub open spec fn spec_touches(word: Span, at: int) -> bool {
    word.from <= at <= word.to
}

/// SP-6. The place in `found` of the marked word that is meant where the
/// caret or the pointer is at `at`: the first that it touches. With `near`,
/// as for a key, it is else the last one that ends before it, and else, with
/// every one behind it, the first; without, as for a click, it is none.
pub fn meant(found: &[Span], at: usize, near: bool) -> (r: Option<usize>)
    ensures
        r is Some ==> r->0 < found@.len(),
        near ==> (r is None <==> found@.len() == 0),
        !near ==> (r is None <==> forall|k: int|
            0 <= k < found@.len() ==> !spec_touches(#[trigger] found@[k], at as int)),
        // One that it touches goes first.
        (exists|k: int| 0 <= k < found@.len() && spec_touches(#[trigger] found@[k], at as int))
            ==> r is Some && spec_touches(found@[r->0 as int], at as int) && forall|k: int|
            0 <= k < r->0 ==> !spec_touches(#[trigger] found@[k], at as int),
        // Else the last one before it.
        near && (forall|k: int|
            0 <= k < found@.len() ==> !spec_touches(#[trigger] found@[k], at as int)) && (exists|
            k: int,
        |
            0 <= k < found@.len() && (#[trigger] found@[k]).to < at) ==> r is Some
            && found@[r->0 as int].to < at && forall|k: int|
            r->0 < k < found@.len() ==> !((#[trigger] found@[k]).to < at),
        // Else the first.
        near && found@.len() > 0 && (forall|k: int|
            0 <= k < found@.len() ==> at < (#[trigger] found@[k]).from && at <= found@[k].to) ==> r
            == Some(0usize),
{
    let mut before: Option<usize> = None;
    let mut k: usize = 0;
    while k < found.len()
        invariant
            k <= found@.len(),
            forall|j: int| 0 <= j < k ==> !spec_touches(#[trigger] found@[j], at as int),
            before is None ==> forall|j: int| 0 <= j < k ==> (#[trigger] found@[j]).to >= at,
            before is Some ==> before->0 < k && found@[before->0 as int].to < at && forall|j: int|
                before->0 < j < k ==> (#[trigger] found@[j]).to >= at,
        decreases found@.len() - k,
    {
        let word = found[k];
        if word.from <= at && at <= word.to {
            return Some(k);
        }
        if word.to < at {
            before = Some(k);
        }
        k += 1;
    }
    if !near || found.is_empty() {
        None
    } else if before.is_some() {
        before
    } else {
        Some(0)
    }
}

/// SP-7. The place in `found` of the next marked word from a caret at `at`,
/// `ahead` or back. Ahead it is the first that starts behind the caret, and
/// with none there the first of all; back it is the last that starts before
/// the caret, and with none there the last of all.
pub fn next(found: &[Span], at: usize, ahead: bool) -> (r: Option<usize>)
    ensures
        r is None <==> found@.len() == 0,
        r is Some ==> r->0 < found@.len(),
        ahead && (exists|k: int| 0 <= k < found@.len() && (#[trigger] found@[k]).from > at)
            ==> r is Some && found@[r->0 as int].from > at && forall|k: int|
            0 <= k < r->0 ==> (#[trigger] found@[k]).from <= at,
        ahead && found@.len() > 0 && (forall|k: int|
            0 <= k < found@.len() ==> (#[trigger] found@[k]).from <= at) ==> r == Some(0usize),
        !ahead && (exists|k: int| 0 <= k < found@.len() && (#[trigger] found@[k]).from < at)
            ==> r is Some && found@[r->0 as int].from < at && forall|k: int|
            r->0 < k < found@.len() ==> (#[trigger] found@[k]).from >= at,
        !ahead && found@.len() > 0 && (forall|k: int|
            0 <= k < found@.len() ==> (#[trigger] found@[k]).from >= at) ==> r == Some(
            (found@.len() - 1) as usize,
        ),
{
    let n = found.len();
    if n == 0 {
        return None;
    }
    if ahead {
        let mut k: usize = 0;
        while k < n
            invariant
                ahead,
                n == found@.len(),
                k <= n,
                forall|j: int| 0 <= j < k ==> (#[trigger] found@[j]).from <= at,
            decreases n - k,
        {
            if found[k].from > at {
                return Some(k);
            }
            k += 1;
        }
        Some(0)
    } else {
        let mut k: usize = n;
        while k > 0
            invariant
                !ahead,
                n == found@.len(),
                k <= n,
                forall|j: int| k <= j < n ==> (#[trigger] found@[j]).from >= at,
            decreases k,
        {
            k -= 1;
            if found[k].from < at {
                return Some(k);
            }
        }
        Some(n - 1)
    }
}

// ---------------------------------------------------------------------
// Which dictionaries (SP-8)
// ---------------------------------------------------------------------
/// A byte of a language tag for comparing: small, and `-` for `_`, which
/// systems write in its place.
pub open spec fn spec_tag_byte(b: u8) -> u8 {
    if 65 <= b <= 90 {
        (b + 32) as u8
    } else if b == 95 {
        45u8
    } else {
        b
    }
}

/// SP-8. Whether two tags are one, but for case and `_`.
pub open spec fn spec_same_tag(a: Seq<u8>, b: Seq<u8>) -> bool {
    a.len() == b.len() && forall|i: int|
        0 <= i < a.len() ==> spec_tag_byte(#[trigger] a[i]) == spec_tag_byte(b[i])
}

/// How long the language at the start of `tag` is: what stands before its
/// first `-` or `_`, or all of it.
pub open spec fn spec_language(tag: Seq<u8>, from: int) -> int
    decreases tag.len() - from,
{
    if from < 0 || from >= tag.len() || tag[from] == 45 || tag[from] == 95 {
        from
    } else {
        spec_language(tag, from + 1)
    }
}

/// SP-8. Whether two tags name one language, whatever the country.
pub open spec fn spec_same_language(a: Seq<u8>, b: Seq<u8>) -> bool {
    spec_language(a, 0) > 0 && spec_same_tag(
        a.take(spec_language(a, 0)),
        b.take(spec_language(b, 0)),
    )
}

/// SP-8. The dictionary for the tag `want` among those `have` names: the
/// first of that very tag, else the first of its language.
pub open spec fn spec_dictionary(want: Seq<u8>, have: Seq<Vec<u8>>, r: Option<usize>) -> bool {
    if exists|k: int| 0 <= k < have.len() && spec_same_tag(want, (#[trigger] have[k])@) {
        &&& r is Some
        &&& r->0 < have.len()
        &&& spec_same_tag(want, have[r->0 as int]@)
        &&& forall|k: int| 0 <= k < r->0 ==> !spec_same_tag(want, (#[trigger] have[k])@)
    } else if exists|k: int|
        0 <= k < have.len() && spec_same_language(want, (#[trigger] have[k])@) {
        &&& r is Some
        &&& r->0 < have.len()
        &&& spec_same_language(want, have[r->0 as int]@)
        &&& forall|k: int| 0 <= k < r->0 ==> !spec_same_language(want, (#[trigger] have[k])@)
    } else {
        r is None
    }
}

/// A byte of a language tag for comparing.
fn tag_byte(b: u8) -> (r: u8)
    ensures
        r == spec_tag_byte(b),
{
    match b {
        65..=90 => b + 32,
        95 => 45,
        _ => b,
    }
}

/// Whether the first `n` bytes of two tags are one, but for case and `_`.
fn same_start(a: &[u8], b: &[u8], n: usize) -> (r: bool)
    requires
        n <= a@.len(),
        n <= b@.len(),
    ensures
        r == spec_same_tag(a@.take(n as int), b@.take(n as int)),
{
    let mut i: usize = 0;
    while i < n
        invariant
            i <= n,
            n <= a@.len(),
            n <= b@.len(),
            forall|j: int| 0 <= j < i ==> spec_tag_byte(#[trigger] a@[j]) == spec_tag_byte(b@[j]),
        decreases n - i,
    {
        if tag_byte(a[i]) != tag_byte(b[i]) {
            proof {
                assert(a@.take(n as int)[i as int] == a@[i as int]);
            }
            return false;
        }
        i += 1;
    }
    true
}

/// How long the language at the start of `tag` is.
fn language(tag: &[u8]) -> (r: usize)
    ensures
        r == spec_language(tag@, 0),
        r <= tag@.len(),
{
    let mut i: usize = 0;
    while i < tag.len() && tag[i] != 45 && tag[i] != 95
        invariant
            i <= tag@.len(),
            spec_language(tag@, 0) == spec_language(tag@, i as int),
        decreases tag@.len() - i,
    {
        i += 1;
    }
    i
}

/// SP-8. The dictionary for one language tag, by its place in `have`.
pub fn dictionary(want: &[u8], have: &[Vec<u8>]) -> (r: Option<usize>)
    ensures
        spec_dictionary(want@, have@, r),
        r is Some ==> r->0 < have@.len(),
        have@.len() == 0 ==> r is None,
{
    let mut k: usize = 0;
    while k < have.len()
        invariant
            k <= have@.len(),
            forall|j: int| 0 <= j < k ==> !spec_same_tag(want@, (#[trigger] have@[j])@),
        decreases have@.len() - k,
    {
        let tag = have[k].as_slice();
        if want.len() == tag.len() && same_start(want, tag, want.len()) {
            proof {
                assert(want@.take(want@.len() as int) == want@);
            }
            return Some(k);
        }
        k += 1;
    }
    let long = language(want);
    if long == 0 {
        return None;
    }
    k = 0;
    while k < have.len()
        invariant
            k <= have@.len(),
            long == spec_language(want@, 0),
            0 < long <= want@.len(),
            forall|j: int| 0 <= j < have@.len() ==> !spec_same_tag(want@, (#[trigger] have@[j])@),
            forall|j: int| 0 <= j < k ==> !spec_same_language(want@, (#[trigger] have@[j])@),
        decreases have@.len() - k,
    {
        let tag = have[k].as_slice();
        let its = language(tag);
        if its == long && same_start(want, tag, long) {
            return Some(k);
        }
        k += 1;
    }
    None
}

/// SP-8. Tags in values: `en_gb` is `en-GB`; `de` and `de-CH` name one
/// language and are two tags; `de` and `den` share nothing, and an empty tag
/// names no language.
pub proof fn lemma_sp8_tags_in_values(
    en: Seq<u8>,
    gb: Seq<u8>,
    de: Seq<u8>,
    ch: Seq<u8>,
    den: Seq<u8>,
)
    requires
        en == seq![101u8, 110, 95, 103, 98],
        gb == seq![101u8, 110, 45, 71, 66],
        de == seq![100u8, 101],
        ch == seq![100u8, 101, 45, 67, 72],
        den == seq![100u8, 101, 110],
    ensures
        spec_same_tag(en, gb),
        !spec_same_tag(de, ch),
        spec_same_language(de, ch),
        spec_same_language(ch, de),
        !spec_same_language(de, den),
        !spec_same_language(en, de),
        !spec_same_language(Seq::empty(), Seq::empty()),
{
    reveal_with_fuel(spec_language, 4);
    assert(spec_language(de, 0) == 2);
    assert(spec_language(ch, 0) == 2);
    assert(spec_tag_byte(en.take(2)[0]) != spec_tag_byte(de.take(2)[0]));
}

/// SP-8. Whether `tag` is one that is asked for: one of those `set`, or,
/// where none is set, the `system`'s.
pub open spec fn spec_wanted(set: Seq<Vec<u8>>, system: Seq<u8>, tag: Seq<u8>) -> bool {
    if set.len() == 0 {
        tag == system
    } else {
        exists|w: int| 0 <= w < set.len() && (#[trigger] set[w])@ == tag
    }
}

/// SP-8. For each dictionary of `have`, whether a tag that is asked for has
/// it.
fn asked(set: &[Vec<u8>], system: &[u8], have: &[Vec<u8>]) -> (used: Vec<bool>)
    ensures
        used@.len() == have@.len(),
        forall|d: int|
            0 <= d < used@.len() && #[trigger] used@[d] ==> exists|tag: Seq<u8>| #[trigger]
                spec_wanted(set@, system@, tag) && spec_dictionary(tag, have@, Some(d as usize)),
        forall|tag: Seq<u8>, d: usize| #[trigger]
            spec_wanted(set@, system@, tag) && #[trigger] spec_dictionary(tag, have@, Some(d)) ==> d
                < used@.len() && used@[d as int],
{
    let n = have.len();
    let mut used: Vec<bool> = Vec::with_capacity(n);
    while used.len() < n
        invariant
            used@.len() <= n,
            forall|d: int| 0 <= d < used@.len() ==> !#[trigger] used@[d],
        decreases n - used@.len(),
    {
        used.push(false);
    }
    if set.is_empty() {
        let found = dictionary(system, have);
        if let Some(d) = found {
            used.set(d, true);
        }
        proof {
            assert(spec_wanted(set@, system@, system@));
            assert forall|tag: Seq<u8>, d: usize| #[trigger]
                spec_wanted(set@, system@, tag) && #[trigger] spec_dictionary(
                    tag,
                    have@,
                    Some(d),
                ) implies d < n && used@[d as int] by {}
        }
        return used;
    }
    let mut w: usize = 0;
    while w < set.len()
        invariant
            n == have@.len(),
            w <= set@.len(),
            used@.len() == n,
            forall|d: int|
                0 <= d < n && #[trigger] used@[d] ==> exists|v: int|
                    0 <= v < w && spec_dictionary((#[trigger] set@[v])@, have@, Some(d as usize)),
            forall|v: int, d: usize|
                0 <= v < w && #[trigger] spec_dictionary(set@[v]@, have@, Some(d)) ==> d < n
                    && used@[d as int],
        decreases set@.len() - w,
    {
        let ghost before = used@;
        let found = dictionary(set[w].as_slice(), have);
        if let Some(d) = found {
            used.set(d, true);
        }
        proof {
            assert forall|d: int| 0 <= d < n && #[trigger] used@[d] implies exists|v: int|
                0 <= v < w + 1 && spec_dictionary(
                    (#[trigger] set@[v])@,
                    have@,
                    Some(d as usize),
                ) by {
                if before[d] {
                    let v = choose|v: int|
                        0 <= v < w && spec_dictionary(
                            (#[trigger] set@[v])@,
                            have@,
                            Some(d as usize),
                        );
                }
            }
            assert forall|v: int, d: usize|
                0 <= v < w + 1 && #[trigger] spec_dictionary(set@[v]@, have@, Some(d)) implies d < n
                && used@[d as int] by {}
        }
        w += 1;
    }
    proof {
        assert forall|d: int| 0 <= d < n && #[trigger] used@[d] implies exists|tag: Seq<u8>|
         #[trigger]
            spec_wanted(set@, system@, tag) && spec_dictionary(tag, have@, Some(d as usize)) by {
            let v = choose|v: int|
                0 <= v < w && spec_dictionary((#[trigger] set@[v])@, have@, Some(d as usize));
            assert(spec_wanted(set@, system@, set@[v]@));
        }
    }
    used
}

/// SP-8. The dictionaries that check a draft, each once and in the order of
/// `have`, by their places there: none while checking is off; else that of each language `set`, or,
/// where none is set, that of the `system`'s language.
pub fn chosen(on: bool, set: &[Vec<u8>], system: &[u8], have: &[Vec<u8>]) -> (r: Vec<usize>)
    ensures
        !on ==> r@.len() == 0,
        forall|k: int| 0 <= k < r@.len() ==> (#[trigger] r@[k]) < have@.len(),
        forall|j: int, k: int| 0 <= j < k < r@.len() ==> #[trigger] r@[j] < #[trigger] r@[k],
        // Each is that of a tag asked for.
        forall|k: int|
            0 <= k < r@.len() ==> exists|tag: Seq<u8>| #[trigger]
                spec_wanted(set@, system@, tag) && spec_dictionary(
                    tag,
                    have@,
                    Some(#[trigger] r@[k]),
                ),
        // And each tag asked for has its own there.
        on ==> forall|tag: Seq<u8>, d: usize| #[trigger]
            spec_wanted(set@, system@, tag) && #[trigger] spec_dictionary(tag, have@, Some(d))
                ==> r@.contains(d),
        // One language set, and the system's has no say.
        on && set@.len() == 1 ==> r@.len() <= 1,
{
    let n = have.len();
    let mut r: Vec<usize> = Vec::new();
    if !on {
        return r;
    }
    let used = asked(set, system, have);
    let mut d: usize = 0;
    while d < n
        invariant
            n == used@.len(),
            d <= n,
            forall|k: int| 0 <= k < r@.len() ==> (#[trigger] r@[k]) < d && used@[r@[k] as int],
            forall|j: int, k: int| 0 <= j < k < r@.len() ==> #[trigger] r@[j] < #[trigger] r@[k],
            forall|e: int| 0 <= e < d && #[trigger] used@[e] ==> r@.contains(e as usize),
        decreases n - d,
    {
        let ghost before = r@;
        if used[d] {
            r.push(d);
        }
        proof {
            assert forall|e: int| 0 <= e < d + 1 && #[trigger] used@[e] implies r@.contains(
                e as usize,
            ) by {
                if e < d {
                    let k = choose|k: int| 0 <= k < before.len() && before[k] == e as usize;
                    assert(r@[k] == e as usize);
                } else {
                    assert(r@[before.len() as int] == d);
                }
            }
        }
        d += 1;
    }
    proof {
        if set@.len() == 1 && r@.len() > 1 {
            let t = set@[0]@;
            assert(forall|tag: Seq<u8>| #[trigger] spec_wanted(set@, system@, tag) ==> tag == t);
            assert(r@[0] < r@[1]);
        }
    }
    r
}

// ---------------------------------------------------------------------
// Suggestions (SP-9)
// ---------------------------------------------------------------------
/// SP-9. `offered` with `word` behind it, unless it is there already or
/// `most` are.
pub open spec fn spec_add(offered: Seq<u64>, word: u64, most: int) -> Seq<u64> {
    if offered.len() < most && !offered.contains(word) {
        offered.push(word)
    } else {
        offered
    }
}

/// SP-9. `offered` with the suggestion at place `turn` of each of the first
/// `upto` lists added, where the list has one.
pub open spec fn spec_turn(
    offered: Seq<u64>,
    lists: Seq<Vec<u64>>,
    turn: int,
    upto: int,
    most: int,
) -> Seq<u64>
    decreases upto,
{
    if upto <= 0 || upto > lists.len() {
        offered
    } else {
        let before = spec_turn(offered, lists, turn, upto - 1, most);
        if 0 <= turn < lists[upto - 1]@.len() {
            spec_add(before, lists[upto - 1]@[turn], most)
        } else {
            before
        }
    }
}

/// SP-9. What is offered after the first `turns` turns.
pub open spec fn spec_turns(lists: Seq<Vec<u64>>, turns: int, most: int) -> Seq<u64>
    decreases turns,
{
    if turns <= 0 {
        Seq::empty()
    } else {
        spec_turn(spec_turns(lists, turns - 1, most), lists, turns - 1, lists.len() as int, most)
    }
}

/// SP-9. Whether no list has more than `turns` suggestions.
pub open spec fn spec_enough_turns(lists: Seq<Vec<u64>>, turns: int) -> bool {
    forall|l: int| 0 <= l < lists.len() ==> (#[trigger] lists[l])@.len() <= turns
}

/// SP-9. What holds of `r` after `turn` turns and the first `upto` lists of
/// the next: no more than `most`, nothing twice, nothing made up, nothing
/// left out while there is room, and the first list's best first.
spec fn spec_offered(r: Seq<u64>, lists: Seq<Vec<u64>>, turn: int, upto: int, most: int) -> bool {
    &&& r.len() <= most
    &&& forall|j: int, k: int| 0 <= j < k < r.len() ==> #[trigger] r[j] != #[trigger] r[k]
    &&& forall|k: int|
        0 <= k < r.len() ==> exists|l: int|
            0 <= l < lists.len() && (#[trigger] lists[l])@.contains(#[trigger] r[k])
    &&& r.len() < most ==> forall|l: int, p: int|
        0 <= l < lists.len() && 0 <= p < lists[l]@.len() && (p < turn || (p == turn && l < upto))
            ==> r.contains(#[trigger] lists[l]@[p])
    &&& most > 0 && lists.len() > 0 && lists[0]@.len() > 0 && (turn > 0 || upto > 0) ==> r.len() > 0
        && r[0] == lists[0]@[0]
    &&& turn == 0 && upto == 0 ==> r.len() == 0
}

/// One list's suggestion in its turn keeps what [`spec_offered`] says.
proof fn lemma_one_more(r: Seq<u64>, lists: Seq<Vec<u64>>, turn: int, l: int, most: int)
    requires
        spec_offered(r, lists, turn, l, most),
        0 <= turn < lists[l]@.len(),
        0 <= l < lists.len(),
    ensures
        spec_offered(spec_add(r, lists[l]@[turn], most), lists, turn, l + 1, most),
{
    let word = lists[l]@[turn];
    let after = spec_add(r, word, most);
    assert forall|k: int| 0 <= k < after.len() implies exists|m: int|
        0 <= m < lists.len() && (#[trigger] lists[m])@.contains(#[trigger] after[k]) by {}
    assert forall|m: int, p: int|
        after.len() < most && 0 <= m < lists.len() && 0 <= p < lists[m]@.len() && (p < turn || (p
            == turn && m < l + 1)) implies after.contains(#[trigger] lists[m]@[p]) by {
        let it = lists[m]@[p];
        if p < turn || m < l {
            let k = choose|k: int| 0 <= k < r.len() && r[k] == it;
            assert(after[k] == it);
        } else if after.len() > r.len() {
            assert(after[r.len() as int] == it);
        }
    }
}

/// A turn through all lists is a whole one.
proof fn lemma_turn_done(r: Seq<u64>, lists: Seq<Vec<u64>>, turn: int, most: int)
    requires
        spec_offered(r, lists, turn, lists.len() as int, most),
        0 <= turn,
    ensures
        spec_offered(r, lists, turn + 1, 0, most),
{
}

/// A turn that no list reaches adds nothing.
proof fn lemma_empty_turn(offered: Seq<u64>, lists: Seq<Vec<u64>>, turn: int, upto: int, most: int)
    requires
        spec_enough_turns(lists, turn),
    ensures
        spec_turn(offered, lists, turn, upto, most) == offered,
    decreases upto,
{
    if 0 < upto <= lists.len() {
        lemma_empty_turn(offered, lists, turn, upto - 1, most);
    }
}

/// Turns after the last suggestion add nothing, so any two numbers of turns
/// that are enough give the same.
proof fn lemma_enough_turns(lists: Seq<Vec<u64>>, a: int, b: int, most: int)
    requires
        0 <= a,
        0 <= b,
        spec_enough_turns(lists, a),
        spec_enough_turns(lists, b),
    ensures
        spec_turns(lists, a, most) == spec_turns(lists, b, most),
    decreases a + b, a,
{
    if a < b {
        lemma_enough_turns(lists, a, b - 1, most);
        lemma_empty_turn(spec_turns(lists, b - 1, most), lists, b - 1, lists.len() as int, most);
    } else if b < a {
        lemma_enough_turns(lists, b, a, most);
    }
}

/// How many suggestions the longest list has.
fn longest(lists: &[Vec<u64>]) -> (r: usize)
    ensures
        spec_enough_turns(lists@, r as int),
{
    let mut most: usize = 0;
    let mut l: usize = 0;
    while l < lists.len()
        invariant
            l <= lists@.len(),
            forall|m: int| 0 <= m < l ==> (#[trigger] lists@[m])@.len() <= most,
        decreases lists@.len() - l,
    {
        if lists[l].len() > most {
            most = lists[l].len();
        }
        l += 1;
    }
    most
}

/// Whether `word` is in `list`.
fn holds(list: &[u64], word: u64) -> (r: bool)
    ensures
        r == list@.contains(word),
{
    let mut k: usize = 0;
    while k < list.len()
        invariant
            k <= list@.len(),
            forall|j: int| 0 <= j < k ==> list@[j] != word,
        decreases list@.len() - k,
    {
        if list[k] == word {
            return true;
        }
        k += 1;
    }
    false
}

/// SP-9. The suggestions that are offered, at most `most`, each by a number:
/// the best of each dictionary in turn, then the second of each, and so on,
/// none twice.
pub fn offered(lists: &[Vec<u64>], most: usize) -> (r: Vec<u64>)
    ensures
        forall|turns: int| #[trigger]
            spec_enough_turns(lists@, turns) && turns >= 0 ==> r@ == spec_turns(
                lists@,
                turns,
                most as int,
            ),
        r@.len() <= most,
        forall|j: int, k: int| 0 <= j < k < r@.len() ==> #[trigger] r@[j] != #[trigger] r@[k],
        // Nothing is made up, and nothing is left out while there is room.
        forall|k: int|
            0 <= k < r@.len() ==> exists|l: int|
                0 <= l < lists@.len() && (#[trigger] lists@[l])@.contains(#[trigger] r@[k]),
        r@.len() < most ==> forall|l: int, p: int|
            0 <= l < lists@.len() && 0 <= p < lists@[l]@.len() ==> r@.contains(
                #[trigger] lists@[l]@[p],
            ),
        // The first dictionary's best goes first.
        most > 0 && lists@.len() > 0 && lists@[0]@.len() > 0 ==> r@.len() > 0 && r@[0]
            == lists@[0]@[0],
{
    let turns = longest(lists);
    let mut r: Vec<u64> = Vec::new();
    let mut turn: usize = 0;
    while turn < turns
        invariant
            turn <= turns,
            spec_enough_turns(lists@, turns as int),
            r@ == spec_turns(lists@, turn as int, most as int),
            spec_offered(r@, lists@, turn as int, 0, most as int),
        decreases turns - turn,
    {
        let mut l: usize = 0;
        while l < lists.len()
            invariant
                turn < turns,
                l <= lists@.len(),
                r@ == spec_turn(
                    spec_turns(lists@, turn as int, most as int),
                    lists@,
                    turn as int,
                    l as int,
                    most as int,
                ),
                spec_offered(r@, lists@, turn as int, l as int, most as int),
            decreases lists@.len() - l,
        {
            let list = lists[l].as_slice();
            let ghost before = r@;
            if turn < list.len() && r.len() < most && !holds(&r, list[turn]) {
                r.push(list[turn]);
            }
            proof {
                if turn < list@.len() {
                    lemma_one_more(before, lists@, turn as int, l as int, most as int);
                }
            }
            l += 1;
        }
        proof {
            lemma_turn_done(r@, lists@, turn as int, most as int);
        }
        turn += 1;
    }
    proof {
        assert forall|t: int| #[trigger] spec_enough_turns(lists@, t) && t >= 0 implies r@
            == spec_turns(lists@, t, most as int) by {
            lemma_enough_turns(lists@, turns as int, t, most as int);
        }
        assert forall|l: int, p: int|
            r@.len() < most && 0 <= l < lists@.len() && 0 <= p
                < lists@[l]@.len() implies r@.contains(#[trigger] lists@[l]@[p]) by {}
    }
    r
}

/// SP-9. The values of [`lemma_sp9_in_values`], turn by turn.
proof fn lemma_sp9_by_turns(lists: Seq<Vec<u64>>, most: int)
    requires
        lists.len() == 2,
        lists[0]@ == seq![1u64, 2, 4],
        lists[1]@ == seq![3u64, 1],
        most == 5 || most == 3 || most == 0,
    ensures
        most >= 3 ==> spec_turns(lists, 2, most) == seq![1u64, 3, 2],
        most == 5 ==> spec_turns(lists, 3, most) == seq![1u64, 3, 2, 4],
        most == 3 ==> spec_turns(lists, 3, most) == seq![1u64, 3, 2],
        most == 0 ==> spec_turns(lists, 3, most) == Seq::<u64>::empty(),
{
    reveal_with_fuel(spec_turns, 4);
    reveal_with_fuel(spec_turn, 3);
    let one = seq![1u64, 3];
    let two = seq![1u64, 3, 2];
    if most > 0 {
        assert(spec_turns(lists, 1, most) =~= one);
        assert(one.push(2) =~= two);
    }
}

/// SP-9. Two lists in values: of `[1, 2, 4]` and `[3, 1]` the first of each
/// comes first, a repeated one once, and `most` cuts the end.
pub proof fn lemma_sp9_in_values(lists: Seq<Vec<u64>>)
    requires
        lists.len() == 2,
        lists[0]@ == seq![1u64, 2, 4],
        lists[1]@ == seq![3u64, 1],
    ensures
        spec_turns(lists, 3, 5) == seq![1u64, 3, 2, 4],
        spec_turns(lists, 3, 3) == seq![1u64, 3, 2],
        spec_turns(lists, 3, 0) == Seq::<u64>::empty(),
{
    lemma_sp9_by_turns(lists, 5);
    lemma_sp9_by_turns(lists, 3);
    lemma_sp9_by_turns(lists, 0);
}

} // verus!
