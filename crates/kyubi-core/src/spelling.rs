// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Spell checking in the composer: which stretches of a draft are words to
//! check, which of them are marked, which one a key or a click means, which
//! dictionaries are used and in which order their suggestions are offered
//! (D1382 to D1386).
//!
//! Component 233 of [verification.md](../../../docs/verification.md),
//! properties WD-1 to WD-9. The shell says of each character only what kind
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
// Words (WD-1 to WD-4)
// ---------------------------------------------------------------------
/// WD-1. Whether place `i` lies in one of the `closed` stretches, which hold
/// no word: a mention, a link, code, markup.
pub open spec fn spec_closed(closed: Seq<Span>, i: int) -> bool {
    exists|c: int| 0 <= c < closed.len() && (#[trigger] closed[c]).from <= i < closed[c].to
}

/// WD-1. What character `i` counts as: what is closed, and what is no place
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

/// WD-2. Whether character `i` belongs to a word: a letter, or an apostrophe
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

/// WD-3. Whether character `i` makes what it is joined to no word.
pub open spec fn spec_ties(kinds: Seq<Kind>, closed: Seq<Span>, i: int) -> bool {
    ||| spec_kind(kinds, closed, i) is Tie
    ||| {
        &&& spec_kind(kinds, closed, i) is Stop
        &&& spec_named(kinds, closed, i - 1)
        &&& spec_named(kinds, closed, i + 1)
    }
}

/// WD-3. Whether no gap stands from `a` to before `b`.
pub open spec fn spec_joined(kinds: Seq<Kind>, closed: Seq<Span>, a: int, b: int) -> bool {
    forall|i: int| a <= i < b ==> !(#[trigger] spec_kind(kinds, closed, i) is Gap)
}

/// WD-3. Whether the run from `a` to before `b` is a part of something with a
/// character that [`spec_ties`], on either side, with no gap between the two.
pub open spec fn spec_tied(kinds: Seq<Kind>, closed: Seq<Span>, a: int, b: int) -> bool {
    exists|t: int| #[trigger]
        spec_ties(kinds, closed, t) && ((t < a && spec_joined(kinds, closed, t, a)) || (b <= t
            && spec_joined(kinds, closed, b, t)))
}

/// WD-2. Whether the characters from `a` to before `b` are a whole run of
/// those that belong to words.
pub open spec fn spec_run(kinds: Seq<Kind>, closed: Seq<Span>, a: int, b: int) -> bool {
    &&& 0 <= a < b <= kinds.len()
    &&& forall|i: int| a <= i < b ==> #[trigger] spec_inner(kinds, closed, i)
    &&& !spec_inner(kinds, closed, a - 1)
    &&& !spec_inner(kinds, closed, b)
}

/// WD-3. Whether the run from `a` to before `b` is written as a word is: no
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

/// WD-4. Whether the word that ends before `b` is still being typed: the
/// caret is at its end, or behind an apostrophe there, as in `didn'`.
pub open spec fn spec_typed(
    kinds: Seq<Kind>,
    closed: Seq<Span>,
    caret: Option<usize>,
    b: int,
) -> bool {
    caret is Some && (caret->0 == b || (caret->0 == b + 1 && spec_kind(kinds, closed, b) is Joint))
}

/// WD-1 to WD-4. Whether the characters from `a` to before `b` are a word to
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

/// WD-1 to WD-4. The words to check of a draft, in their order. `kinds` says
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
        // WD-2. In their order, with a character between any two.
        forall|j: int, k: int|
            0 <= j < k < r@.len() ==> (#[trigger] r@[j]).to < (#[trigger] r@[k]).from,
        // WD-1. In the text, and no word touches what is closed.
        forall|k: int| 0 <= k < r@.len() ==> (#[trigger] r@[k]).from < r@[k].to <= kinds@.len(),
        forall|k: int, c: int, i: int|
            #![trigger r@[k], closed@[c], kinds@[i]]
            0 <= k < r@.len() && 0 <= c < closed@.len() && r@[k].from <= i < r@[k].to ==> !(
            closed@[c].from <= i < closed@[c].to),
        // WD-2, WD-3. Only letters and apostrophes, whatever stands around.
        forall|k: int, i: int|
            0 <= k < r@.len() && (#[trigger] r@[k]).from <= i < r@[k].to ==> !((
            #[trigger] kinds@[i]) is Tie || kinds@[i] is Stop || kinds@[i] is Gap
                || kinds@[i] is Dash),
        // WD-3. Neither a digit nor a name's sign beside it, unless closed.
        forall|k: int|
            0 <= k < r@.len() && (#[trigger] r@[k]).to < kinds@.len()
                && kinds@[r@[k].to as int] is Tie ==> spec_closed(closed@, r@[k].to as int),
        forall|k: int|
            0 <= k < r@.len() && 0 < (#[trigger] r@[k]).from && kinds@[r@[k].from - 1] is Tie
                ==> spec_closed(closed@, r@[k].from - 1),
        // WD-4.
        caret is Some ==> forall|k: int| 0 <= k < r@.len() ==> (#[trigger] r@[k]).to != caret->0,
{
    Vec::new()
}

/// WD-2 to WD-4. Thirteen texts in values, with nothing closed: `don't` and
/// `O'Neil` are words, `'tis` is one from its second character, `me. So` and
/// `ab-cd` have two, and `didn'` has one unless the caret is at its end;
/// `GitHub`, `NASA`, `a1b`, `ab.cd`, `I`, `#ab-cd` and `ab-1` have none.
pub proof fn lemma_wd3_in_values(k: Seq<Seq<Kind>>)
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
}

/// WD-1. A closed stretch cuts in values: in `ab cd` with `cd` closed only
/// `ab` is a word, and in `ab_cd` with the `_` closed, as Markdown's markup
/// is, both are.
pub proof fn lemma_wd1_in_values(spaced: Seq<Kind>, tied: Seq<Kind>, end: Seq<Span>, mid: Seq<Span>)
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
}

// ---------------------------------------------------------------------
// What is marked (WD-5)
// ---------------------------------------------------------------------
/// WD-5. Whether a word is marked as misspelled: a dictionary that reads its
/// alphabet is there, none has it, and the user did not add it.
pub open spec fn spec_marked(heard: Seq<Heard>, own: bool, own_small: bool) -> bool {
    &&& !own
    &&& !own_small
    &&& exists|d: int| 0 <= d < heard.len() && (#[trigger] heard[d]).reads
    &&& forall|d: int| 0 <= d < heard.len() ==> !(#[trigger] heard[d]).knows
}

/// WD-5. Whether a word is marked, by what each dictionary says of it, `own`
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
    false
}

// ---------------------------------------------------------------------
// Which marked word is meant (WD-6, WD-7)
// ---------------------------------------------------------------------
/// WD-6. Whether the caret at `at` touches `word`: it stands in it or at
/// either end.
pub open spec fn spec_touches(word: Span, at: int) -> bool {
    word.from <= at <= word.to
}

/// WD-6. The place in `found` of the marked word that is meant where the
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
    None
}

/// WD-7. The place in `found` of the next marked word from a caret at `at`,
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
    None
}

// ---------------------------------------------------------------------
// Which dictionaries (WD-8)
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

/// WD-8. Whether two tags are one, but for case and `_`.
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

/// WD-8. Whether two tags name one language, whatever the country.
pub open spec fn spec_same_language(a: Seq<u8>, b: Seq<u8>) -> bool {
    spec_language(a, 0) > 0 && spec_same_tag(
        a.take(spec_language(a, 0)),
        b.take(spec_language(b, 0)),
    )
}

/// WD-8. The dictionary for the tag `want` among those `have` names: the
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

/// WD-8. The dictionary for one language tag, by its place in `have`.
pub fn dictionary(want: &[u8], have: &[Vec<u8>]) -> (r: Option<usize>)
    ensures
        spec_dictionary(want@, have@, r),
        r is Some ==> r->0 < have@.len(),
        have@.len() == 0 ==> r is None,
{
    None
}

/// WD-8. Tags in values: `en_gb` is `en-GB`; `de` and `de-CH` name one
/// language and are two tags; `de` and `den` share nothing, and an empty tag
/// names no language.
pub proof fn lemma_wd8_tags_in_values(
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
}

/// WD-8. Whether `tag` is one that is asked for: one of those `set`, or,
/// where none is set, the `system`'s.
pub open spec fn spec_wanted(set: Seq<Vec<u8>>, system: Seq<u8>, tag: Seq<u8>) -> bool {
    if set.len() == 0 {
        tag == system
    } else {
        exists|w: int| 0 <= w < set.len() && (#[trigger] set[w])@ == tag
    }
}

/// WD-8. The dictionaries that check a draft, each once and in the order of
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
    Vec::new()
}

// ---------------------------------------------------------------------
// Suggestions (WD-9)
// ---------------------------------------------------------------------
/// WD-9. `offered` with `word` behind it, unless it is there already or
/// `most` are.
pub open spec fn spec_add(offered: Seq<u64>, word: u64, most: int) -> Seq<u64> {
    if offered.len() < most && !offered.contains(word) {
        offered.push(word)
    } else {
        offered
    }
}

/// WD-9. `offered` with the suggestion at place `turn` of each of the first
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

/// WD-9. What is offered after the first `turns` turns.
pub open spec fn spec_turns(lists: Seq<Vec<u64>>, turns: int, most: int) -> Seq<u64>
    decreases turns,
{
    if turns <= 0 {
        Seq::empty()
    } else {
        spec_turn(spec_turns(lists, turns - 1, most), lists, turns - 1, lists.len() as int, most)
    }
}

/// WD-9. Whether no list has more than `turns` suggestions.
pub open spec fn spec_enough_turns(lists: Seq<Vec<u64>>, turns: int) -> bool {
    forall|l: int| 0 <= l < lists.len() ==> (#[trigger] lists[l])@.len() <= turns
}

/// WD-9. The suggestions that are offered, at most `most`, each by a number:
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
    Vec::new()
}

/// WD-9. Two lists in values: of `[1, 2, 4]` and `[3, 1]` the first of each
/// comes first, a repeated one once, and `most` cuts the end.
pub proof fn lemma_wd9_in_values(lists: Seq<Vec<u64>>)
    requires
        lists.len() == 2,
        lists[0]@ == seq![1u64, 2, 4],
        lists[1]@ == seq![3u64, 1],
    ensures
        spec_turns(lists, 3, 5) == seq![1u64, 3, 2, 4],
        spec_turns(lists, 3, 3) == seq![1u64, 3, 2],
        spec_turns(lists, 3, 0) == Seq::<u64>::empty(),
{
}

} // verus!
