// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Parts a theme takes from others: which themes give a part of the
//! interface its values, in what order, where a theme can say itself which
//! other theme it takes that part from.
//!
//! Component 199 of [verification.md](../../../docs/verification.md),
//! properties TX-1 to TX-8, from D1210 on top of D880, D881 and D885. The
//! chain of a theme, what an id names, Kyubi's own theme and "only where it
//! comes first" are those of [`crate::theme_lookup`] (TV-1 to TV-4). The
//! shell asks [`part_givers`] once for each part of the interface, with what
//! each theme's `[from]` says for that part, builds one row of values for
//! each theme named and asks [`crate::theme_lookup::merge_layers`] for the
//! values.
use crate::theme_lookup::{ChainFault, ThemeChain, ThemeEntry};
#[cfg(verus_only)]
use crate::theme_lookup::{
    spec_chain, spec_first_times, spec_has, spec_is_chain, spec_is_kyubis, spec_kyubi,
    spec_of_chain,
};
use vstd::prelude::*;

verus! {

/// TX-3. The most takes that are followed one after another (D1210).
pub const MAX_TAKES: usize = 8;

/// A take that was followed: a theme said that the part comes from another
/// one, which is there (TX-5).
pub struct Take {
    /// The place in the list of the theme that says it.
    pub by: usize,
    /// The chain of the theme it is taken from, which has at least that
    /// theme.
    pub chain: ThemeChain,
}

/// TX-3. Why a take was not followed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TakeFault {
    /// No theme has the id that is said.
    Missing,
    /// The part was asked of that id already: it is the one that the givers
    /// start with, or an earlier take of theirs was from it.
    Circle,
    /// It would be the ninth take.
    TooMany,
}

/// The take at which the following of takes stopped (TX-5).
pub struct TakeStop<'a> {
    /// Why it was not followed.
    pub fault: TakeFault,
    /// The place in the list of the theme that says it.
    pub by: usize,
    /// The id that this theme says.
    pub id: &'a str,
}

/// What gives a part to one id: a theme with what it extends, and what
/// these take (TX-5).
pub struct Givers<'a> {
    /// The chain of the theme that the id names.
    pub chain: ThemeChain,
    /// The takes that were followed: first the one that `chain` says, then
    /// the one that the chain of the first take says, and so on.
    pub takes: Vec<Take>,
    /// The take that the last of these chains says, which was not followed,
    /// or `None` where that chain takes the part from nobody.
    pub stop: Option<TakeStop<'a>>,
}

/// The themes that give one part its values (TX-4).
pub struct PartGivers<'a> {
    /// The themes' places in the list, the first that counts first.
    pub places: Vec<usize>,
    /// What gives the part to the theme that the user's setting names, if
    /// it names one.
    pub from: Option<Givers<'a>>,
    /// What gives the part to the chosen theme.
    pub chosen: Givers<'a>,
}

/// TX-1. What the theme at a place says for the part: nothing (`None`),
/// that it is taken from nobody (an empty text), or the id of a theme. A
/// theme past the end of the list says nothing.
pub closed spec fn spec_word(says: Seq<Option<&str>>, place: usize) -> Option<Seq<char>> {
    if place < says.len() {
        match says[place as int] {
            Some(text) => Some(text@),
            None => None,
        }
    } else {
        None
    }
}

/// TX-1. Where in a chain, from `at` on, the first theme stands that says
/// anything for the part, and the length of the chain when none does.
pub closed spec fn spec_speaker(says: Seq<Option<&str>>, chain: Seq<usize>, at: int) -> int
    decreases chain.len() - at,
{
    if at < 0 || at >= chain.len() {
        chain.len() as int
    } else if spec_word(says, chain[at]) is Some {
        at
    } else {
        spec_speaker(says, chain, at + 1)
    }
}

/// TX-1. The id that a chain takes the part from, or `None` when it takes it
/// from nobody: the first theme that says anything says so, or none does.
pub closed spec fn spec_taken(says: Seq<Option<&str>>, chain: Seq<usize>) -> Option<Seq<char>> {
    let speaker = spec_speaker(says, chain, 0);
    if speaker >= chain.len() {
        None
    } else {
        match spec_word(says, chain[speaker]) {
            Some(id) => if id.len() > 0 {
                Some(id)
            } else {
                None
            },
            None => None,
        }
    }
}

/// TX-3. Why a take from `other` is not followed, or `None` when it is.
/// `asked` has the ids that the part was asked of up to there: the one that
/// the givers start with, and that of each take that was followed.
pub closed spec fn spec_take_fault(
    themes: Seq<ThemeEntry>,
    asked: Seq<Seq<char>>,
    other: Seq<char>,
) -> Option<TakeFault> {
    if asked.contains(other) {
        Some(TakeFault::Circle)
    } else if spec_chain(themes, other).0.len() == 0 {
        Some(TakeFault::Missing)
    } else if asked.len() > MAX_TAKES {
        Some(TakeFault::TooMany)
    } else {
        None
    }
}

/// TX-2 and TX-3. The themes that give the part to the last id of `asked`, a
/// theme as often as it comes up: its chain, and directly after the theme
/// that says an id, all that gives that one the part.
pub closed spec fn spec_gives(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    asked: Seq<Seq<char>>,
) -> Seq<usize>
    decreases MAX_TAKES + 1 - asked.len(),
{
    let chain = spec_chain(themes, asked.last()).0;
    match spec_taken(says, chain) {
        Some(other) if spec_take_fault(themes, asked, other) is None => {
            let after = spec_speaker(says, chain, 0) + 1;
            chain.take(after) + spec_gives(themes, says, asked.push(other)) + chain.skip(after)
        },
        _ => chain,
    }
}

/// TX-5. The takes that are followed from the last id of `asked`: the place
/// of the theme that says each, and the chain taken from with its fault.
pub closed spec fn spec_takes(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    asked: Seq<Seq<char>>,
) -> Seq<(usize, (Seq<usize>, Option<ChainFault>))>
    decreases MAX_TAKES + 1 - asked.len(),
{
    let chain = spec_chain(themes, asked.last()).0;
    match spec_taken(says, chain) {
        Some(other) if spec_take_fault(themes, asked, other) is None => seq![
            (chain[spec_speaker(says, chain, 0)], spec_chain(themes, other)),
        ] + spec_takes(themes, says, asked.push(other)),
        _ => Seq::empty(),
    }
}

/// TX-3 and TX-5. The take that is not followed in the end: why, the place
/// of the theme that says it, and the id it says. `None` where the chain
/// that is reached takes the part from nobody.
pub closed spec fn spec_stop(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    asked: Seq<Seq<char>>,
) -> Option<(TakeFault, usize, Seq<char>)>
    decreases MAX_TAKES + 1 - asked.len(),
{
    let chain = spec_chain(themes, asked.last()).0;
    match spec_taken(says, chain) {
        Some(other) => match spec_take_fault(themes, asked, other) {
            Some(fault) => Some((fault, chain[spec_speaker(says, chain, 0)], other)),
            None => spec_stop(themes, says, asked.push(other)),
        },
        None => None,
    }
}

/// TX-4. The whole order for a part: what gives it to the theme that the
/// user's setting names, then what gives it to the chosen theme, then
/// Kyubi's own theme, each theme only where it comes first.
pub closed spec fn spec_part_order(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    from: Option<Seq<char>>,
    chosen: Seq<char>,
    kyubi: Seq<char>,
) -> Seq<usize> {
    let first = match from {
        Some(id) => spec_gives(themes, says, seq![id]),
        None => Seq::empty(),
    };
    spec_first_times(first + spec_gives(themes, says, seq![chosen]) + spec_kyubi(themes, kyubi))
}

/// TX-5. Takes of the exec type as `spec_takes` has them.
pub closed spec fn spec_of_takes(takes: Seq<Take>) -> Seq<
    (usize, (Seq<usize>, Option<ChainFault>)),
> {
    takes.map_values(|take: Take| (take.by, spec_of_chain(take.chain)))
}

/// TX-5. A stop of the exec type as `spec_stop` has it.
pub closed spec fn spec_of_stop(stop: Option<TakeStop<'_>>) -> Option<
    (TakeFault, usize, Seq<char>),
> {
    match stop {
        Some(stop) => Some((stop.fault, stop.by, stop.id@)),
        None => None,
    }
}

/// TX-1, a second time: whether the theme at a place says nothing for the
/// part.
pub open spec fn spec_silent(says: Seq<Option<&str>>, place: int) -> bool {
    place >= says.len() || says[place] is None
}

/// TX-1, a second time: whether the theme at a place says just this text for
/// the part, which is empty for "nobody".
pub open spec fn spec_says(says: Seq<Option<&str>>, place: int, text: Seq<char>) -> bool {
    0 <= place < says.len() && (says[place] matches Some(said) && said@ == text)
}

/// TX-1, a second time: whether `by` is the theme of a chain that decides
/// what the chain takes, and `text` what it says: it says that, and no theme
/// before it in the chain says anything.
pub open spec fn spec_decides(
    says: Seq<Option<&str>>,
    chain: Seq<usize>,
    by: usize,
    text: Seq<char>,
) -> bool {
    exists|at: int|
        0 <= at < chain.len() && #[trigger] chain[at] == by && spec_says(says, by as int, text)
            && forall|before: int|
            0 <= before < at ==> spec_silent(says, (#[trigger] chain[before]) as int)
}

/// TX-5. The chain that is reached after `count` of the takes: that of the
/// id itself after none, and the last one taken from after all of them.
pub open spec fn spec_reached(givers: Givers<'_>, count: int) -> Seq<usize> {
    if count <= 0 {
        givers.chain.places@
    } else {
        givers.takes@[count - 1].chain.places@
    }
}

/// TX-3, a second time: whether the part was asked of an id before the take
/// after the first `count`: it is the id that the givers start with, or what
/// the theme of one of those takes says.
pub open spec fn spec_asked(
    says: Seq<Option<&str>>,
    id: Seq<char>,
    givers: Givers<'_>,
    count: int,
    other: Seq<char>,
) -> bool {
    ||| other == id
    ||| exists|k: int|
        0 <= k < count && spec_says(says, (#[trigger] givers.takes@[k]).by as int, other)
}

/// TX-3 and TX-5, a second time: whether the take at `k` is the one that the
/// chain reached before it says: its theme decides what the chain takes and
/// says an id that the part was not asked of before, and its chain is that
/// id's and has a theme.
pub open spec fn spec_is_take(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    givers: Givers<'_>,
    k: int,
) -> bool {
    let take = givers.takes@[k];
    &&& take.chain.places@.len() > 0
    &&& exists|other: Seq<char>|
        other.len() > 0 && #[trigger] spec_decides(says, spec_reached(givers, k), take.by, other)
            && !spec_asked(says, id, givers, k, other) && spec_is_chain(
            themes,
            other,
            take.chain.places@,
            take.chain.fault,
        )
}

/// TX-3 and TX-5, a second time: whether `givers` say rightly where and why
/// the takes end.
pub open spec fn spec_is_stop(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    givers: Givers<'_>,
) -> bool {
    let count = givers.takes@.len() as int;
    let last = spec_reached(givers, count);
    match givers.stop {
        // Nobody: no theme of the chain reached says an id before another
        // says something.
        None => forall|by: usize, other: Seq<char>| #[trigger]
            spec_decides(says, last, by, other) ==> other.len() == 0,
        Some(stop) => {
            // The theme that decides what the chain reached takes, and the
            // id it says.
            &&& stop.id@.len() > 0
            &&& spec_decides(
                says,
                last,
                stop.by,
                stop.id@,
            )
            // A circle exactly when the part was asked of that id already.
            &&& stop.fault == TakeFault::Circle <==> spec_asked(
                says,
                id,
                givers,
                count,
                stop.id@,
            )
            // Missing exactly when no theme has it.
            &&& stop.fault == TakeFault::Missing <==> !spec_has(themes, stop.id@, true)
                && !spec_has(
                themes,
                stop.id@,
                false,
            )
            // Too many only after the eighth.
            &&& stop.fault == TakeFault::TooMany ==> count == 8
        },
    }
}

/// TX-1, TX-3 and TX-5, a second time: whether `givers` has the chain of an
/// id, just the takes that are followed from it and the right end, said take
/// by take.
pub open spec fn spec_is_givers(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    givers: Givers<'_>,
) -> bool {
    &&& spec_is_chain(themes, id, givers.chain.places@, givers.chain.fault)
    &&& givers.takes@.len() <= 8
    &&& forall|k: int|
        0 <= k < givers.takes@.len() ==> #[trigger] spec_is_take(themes, says, id, givers, k)
    &&& spec_is_stop(themes, says, id, givers)
}

/// TX-2, a second time: a chain up to a theme of it, that one too.
pub open spec fn spec_up_to(chain: Seq<usize>, by: usize) -> Seq<usize> {
    chain.take(chain.index_of(by) + 1)
}

/// TX-2, a second time: what a chain has after a theme of it.
pub open spec fn spec_after(chain: Seq<usize>, by: usize) -> Seq<usize> {
    chain.skip(chain.index_of(by) + 1)
}

/// TX-2, a second time: of the first `count` chains, each up to the theme
/// that says the take, the outermost first.
pub open spec fn spec_way_in(givers: Givers<'_>, count: int) -> Seq<usize>
    decreases count,
{
    if count <= 0 {
        Seq::empty()
    } else {
        spec_way_in(givers, count - 1) + spec_up_to(
            spec_reached(givers, count - 1),
            givers.takes@[count - 1].by,
        )
    }
}

/// TX-2, a second time: of the first `count` chains, what each has after the
/// theme that says the take, the innermost first.
pub open spec fn spec_way_out(givers: Givers<'_>, count: int) -> Seq<usize>
    decreases count,
{
    if count <= 0 {
        Seq::empty()
    } else {
        spec_after(spec_reached(givers, count - 1), givers.takes@[count - 1].by) + spec_way_out(
            givers,
            count - 1,
        )
    }
}

/// TX-2, a second time: the order that the chains and takes of an answer
/// make. It goes in through every take, has the last chain whole, and comes
/// out again through what is left of the others.
pub open spec fn spec_laid_out(givers: Givers<'_>) -> Seq<usize> {
    let count = givers.takes@.len() as int;
    spec_way_in(givers, count) + spec_reached(givers, count) + spec_way_out(givers, count)
}

/// TX-7. Whether a theme is in the chain of the id or in one taken from.
pub open spec fn spec_gives_at_all(givers: Givers<'_>, place: usize) -> bool {
    ||| givers.chain.places@.contains(place)
    ||| exists|k: int|
        0 <= k < givers.takes@.len() && (#[trigger] givers.takes@[k]).chain.places@.contains(place)
}

/// Finds the themes that give one part of the interface its values, in the
/// order in which they count, where a theme can say that it takes the part
/// from another one. `says` has what each theme of `themes` says for the
/// part in its `[from]`, at the same place: `None` for nothing, an empty
/// text for nobody, or the id of a theme, which names what an id in the
/// user's settings names (TV-1). `from` is the id that the user's setting for
/// the part names, if it names one, `chosen` the id of the chosen theme, and
/// `kyubi` the id of Kyubi's own theme.
///
/// - TX-1: of a theme with what it extends, the first that says anything
///   counts. Where `says` is too short, it says nothing.
/// - TX-2: what gives the part to the theme that is named comes directly
///   after the theme that names it, before the rest of the chain.
/// - TX-3: the theme taken from brings its own take along. A take from a theme
///   that is not there, from one that the part was already asked of, or after
///   eight takes is not followed, and the chain that says it counts as it is.
/// - TX-4: first all that gives the part to `from`, then all that gives it to
///   `chosen`, then Kyubi's own theme, each theme only where it comes first.
/// - TX-5: the answer has the chains of `from` and `chosen` and the takes that
///   were followed from each, with the faults of all chains, and the take that
///   was not followed in the end: why, which theme says it, and which id.
/// - TX-6: where no theme says an id, the order is that of
///   [`crate::theme_lookup::part_order`].
/// - TX-7: themes that take from each other, or a theme that takes from
///   itself, do no harm, and no theme is lost by a take.
/// - TX-8: the function has no precondition and never panics.
pub fn part_givers<'a>(
    themes: &[ThemeEntry],
    says: &[Option<&'a str>],
    from: Option<&str>,
    chosen: &str,
    kyubi: &str,
) -> (r: PartGivers<'a>)
    ensures
// TX-5. The chains, as `theme_chain` answers them, the takes, and where
// they end.

        r.from is Some <==> from is Some,
        from matches Some(id) ==> {
            &&& spec_of_chain(r.from->Some_0.chain) == spec_chain(themes@, id@)
            &&& spec_of_takes(r.from->Some_0.takes@) == spec_takes(themes@, says@, seq![id@])
            &&& spec_of_stop(r.from->Some_0.stop) == spec_stop(themes@, says@, seq![id@])
        },
        spec_of_chain(r.chosen.chain) == spec_chain(themes@, chosen@),
        spec_of_takes(r.chosen.takes@) == spec_takes(themes@, says@, seq![chosen@]),
        spec_of_stop(r.chosen.stop) == spec_stop(themes@, says@, seq![chosen@]),
        // TX-4, by TX-1 to TX-3.
        r.places@ == spec_part_order(
            themes@,
            says@,
            match from {
                Some(id) => Some(id@),
                None => None,
            },
            chosen@,
            kyubi@,
        ),
        // TX-1, TX-3 and TX-5, a second time, take by take.
        from matches Some(id) ==> spec_is_givers(themes@, says@, id@, r.from->Some_0),
        spec_is_givers(themes@, says@, chosen@, r.chosen),
        // TX-2 and TX-4, a second time: the order that the answer's own
        // chains and takes make.
        r.places@ == spec_first_times(
            (match r.from {
                Some(givers) => spec_laid_out(givers),
                None => Seq::empty(),
            }) + spec_laid_out(r.chosen) + spec_kyubi(themes@, kyubi@),
        ),
        // TX-4, a second time: the theme that the user's setting names is
        // the first, and where there is none, the chosen one, whatever they
        // take.
        ({
            let named = match r.from {
                Some(givers) => givers.chain.places@,
                None => Seq::empty(),
            };
            let chosen_ones = r.chosen.chain.places@;
            &&& named.len() > 0 ==> r.places@.len() > 0 && r.places@[0] == named[0]
            &&& named.len() == 0 && chosen_ones.len() > 0 ==> r.places@.len() > 0 && r.places@[0]
                == chosen_ones[0]
        }),
        // TX-6. No theme says an id: the clause of `part_order` (TV-4).
        (forall|i: int|
            0 <= i < says@.len() && i < themes@.len() ==> (#[trigger] says@[i] matches Some(text)
                ==> text@.len() == 0)) ==> {
            &&& r.places@ == spec_first_times(
                (match r.from {
                    Some(givers) => givers.chain.places@,
                    None => Seq::empty(),
                }) + r.chosen.chain.places@ + spec_kyubi(themes@, kyubi@),
            )
            &&& r.chosen.takes@.len() == 0 && r.chosen.stop is None
            &&& r.from matches Some(givers) ==> givers.takes@.len() == 0 && givers.stop is None
        },
        // TX-7. Every place is one of the list, and none comes twice.
        forall|k: int| 0 <= k < r.places@.len() ==> #[trigger] r.places@[k] < themes@.len(),
        r.places@.no_duplicates(),
        // TX-7. The themes are just those of the chains, whole as they are,
        // and Kyubi's own.
        forall|place: usize| #[trigger]
            r.places@.contains(place) <==> {
                ||| r.from matches Some(givers) && spec_gives_at_all(givers, place)
                ||| spec_gives_at_all(r.chosen, place)
                ||| spec_is_kyubis(themes@, kyubi@, place)
            },
        // TX-4. So the order always has Kyubi's own theme, which has every
        // value, whenever a bundled theme has its id.
        spec_has(themes@, kyubi@, false) ==> exists|k: int|
            0 <= k < r.places@.len() && spec_is_kyubis(themes@, kyubi@, #[trigger] r.places@[k]),
{
    // A stub: the specification is frozen before the code is written (D71).
    let _ = (themes, says, from, chosen, kyubi);
    PartGivers {
        places: Vec::new(),
        from: None,
        chosen: Givers {
            chain: ThemeChain { places: Vec::new(), fault: Some(ChainFault::Missing) },
            takes: Vec::new(),
            stop: None,
        },
    }
}

/// TX-1 and TX-2, D1210's rules in values. The theme `a` at 0 extends the one
/// at 1, and that the one at 2; `t` at 3 extends the one at 4; `v` at 5
/// extends nothing; Kyubi's own is at 9. What the one at 1 takes from `t`
/// comes after it and before the one at 2. Where `a` says nobody, it undoes
/// that. Where `a` takes from `v`, that stands after `a` alone, and what the
/// one at 1 says does not count.
pub proof fn lemma_tx2_a_take_stands_after_the_theme_that_says_it(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    a: Seq<char>,
    t: Seq<char>,
    v: Seq<char>,
    kyubi: Seq<char>,
)
    requires
        t.len() > 0 && v.len() > 0,
        spec_chain(themes, a).0 == seq![0usize, 1usize, 2usize],
        spec_chain(themes, t).0 == seq![3usize, 4usize],
        spec_chain(themes, v).0 == seq![5usize],
        spec_kyubi(themes, kyubi) == seq![9usize],
        spec_says(says, 1, t),
        spec_silent(says, 3) && spec_silent(says, 4) && spec_silent(says, 5),
    ensures
        spec_silent(says, 0) ==> spec_part_order(themes, says, None, a, kyubi) == seq![
            0usize,
            1usize,
            3usize,
            4usize,
            2usize,
            9usize,
        ],
        spec_says(says, 0, Seq::empty()) ==> spec_part_order(themes, says, None, a, kyubi) == seq![
            0usize,
            1usize,
            2usize,
            9usize,
        ],
        spec_says(says, 0, v) ==> spec_part_order(themes, says, None, a, kyubi) == seq![
            0usize,
            5usize,
            1usize,
            2usize,
            9usize,
        ],
{
}

/// TX-3 and TX-4, D1210's rules in values, with the themes of the lemma
/// before and `f` at 6, which extends the one at 7. Where `t` takes from `v`
/// itself, `v` comes along, directly after `t`. And where the user's setting
/// names `f`, which takes from `v`, those come before the chosen theme with
/// what it takes.
pub proof fn lemma_tx3_a_theme_brings_its_own_take_along(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    a: Seq<char>,
    t: Seq<char>,
    v: Seq<char>,
    f: Seq<char>,
    kyubi: Seq<char>,
)
    requires
        t.len() > 0 && v.len() > 0,
        spec_chain(themes, a).0 == seq![0usize, 1usize, 2usize],
        spec_chain(themes, t).0 == seq![3usize, 4usize],
        spec_chain(themes, v).0 == seq![5usize],
        spec_chain(themes, f).0 == seq![6usize, 7usize],
        spec_kyubi(themes, kyubi) == seq![9usize],
        spec_silent(says, 0) && spec_says(says, 1, t),
        spec_silent(says, 4) && spec_silent(says, 5) && spec_says(says, 6, v),
    ensures
        spec_says(says, 3, v) ==> spec_part_order(themes, says, None, a, kyubi) == seq![
            0usize,
            1usize,
            3usize,
            5usize,
            4usize,
            2usize,
            9usize,
        ],
        spec_silent(says, 3) ==> spec_part_order(themes, says, Some(f), a, kyubi) == seq![
            6usize,
            5usize,
            7usize,
            0usize,
            1usize,
            3usize,
            4usize,
            2usize,
            9usize,
        ],
{
}

/// TX-3, in values: of ten themes in a line, each taking from the next and
/// none extending another, the first brings the eight after it and not the
/// tenth, which is told, and the second the eight after it, which are all.
/// Where the tenth takes from `m`, which is not there, that is told as
/// missing, though it would be a ninth take as well. Kyubi's own is at 10.
pub proof fn lemma_tx3_eight_takes_and_no_more(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    ids: Seq<Seq<char>>,
    m: Seq<char>,
    kyubi: Seq<char>,
)
    requires
        ids.len() == 10,
        forall|i: int|
            0 <= i < 10 ==> (#[trigger] ids[i]).len() > 0 && spec_chain(themes, ids[i]).0 == seq![
                i as usize,
            ],
        forall|i: int| 0 <= i < 9 ==> #[trigger] spec_says(says, i, ids[i + 1]),
        m.len() > 0 && spec_chain(themes, m).0.len() == 0,
        spec_silent(says, 9) || spec_says(says, 9, m),
        spec_kyubi(themes, kyubi) == seq![10usize],
    ensures
        spec_part_order(themes, says, None, ids[0], kyubi) == seq![
            0usize,
            1usize,
            2usize,
            3usize,
            4usize,
            5usize,
            6usize,
            7usize,
            8usize,
            10usize,
        ],
        spec_part_order(themes, says, None, ids[1], kyubi) == seq![
            1usize,
            2usize,
            3usize,
            4usize,
            5usize,
            6usize,
            7usize,
            8usize,
            9usize,
            10usize,
        ],
        spec_takes(themes, says, seq![ids[0]]).len() == 8,
        spec_stop(themes, says, seq![ids[0]]) == Some((TakeFault::TooMany, 8usize, ids[9])),
        spec_takes(themes, says, seq![ids[1]]).len() == 8,
        spec_silent(says, 9) ==> spec_stop(themes, says, seq![ids[1]]) is None,
        spec_says(says, 9, m) ==> spec_stop(themes, says, seq![ids[1]]) == Some(
            (TakeFault::Missing, 9usize, m),
        ),
        spec_takes(themes, says, seq![ids[2]]).len() == 7,
{
}

/// TX-3 and TX-5, in values: a take from a theme that is not there. The theme
/// `a` at 0 extends the one at 1, and that the one at 2. The one at 1 takes
/// from `m`, which no theme has for its id. The chain counts as it is, and
/// what the one at 2 says does not take that one's place.
pub proof fn lemma_tx5_a_take_from_a_theme_that_is_not_there(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    a: Seq<char>,
    m: Seq<char>,
)
    requires
        m.len() > 0,
        spec_chain(themes, a).0 == seq![0usize, 1usize, 2usize],
        !spec_has(themes, m, true) && !spec_has(themes, m, false),
        spec_silent(says, 0) && spec_says(says, 1, m),
    ensures
        spec_gives(themes, says, seq![a]) == seq![0usize, 1usize, 2usize],
        spec_takes(themes, says, seq![a]).len() == 0,
        spec_stop(themes, says, seq![a]) == Some((TakeFault::Missing, 1usize, m)),
{
}

/// TX-3, in values: a theme that only came up as what another one extends was
/// not asked for the part. The theme `t` at 0 extends `p` at 1, and that `n`
/// at 2. Where `t` takes from `n`, that comes before `p`, and no circle is
/// told. Where `n` then takes from `p`, that is followed too, and only where
/// `p` is asked what it takes, and says `n`, is there a circle.
pub proof fn lemma_tx3_a_parent_was_not_asked(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    t: Seq<char>,
    p: Seq<char>,
    n: Seq<char>,
    kyubi: Seq<char>,
)
    requires
        p.len() > 0 && n.len() > 0,
        spec_chain(themes, t).0 == seq![0usize, 1usize, 2usize],
        spec_chain(themes, p).0 == seq![1usize, 2usize],
        spec_chain(themes, n).0 == seq![2usize],
        spec_kyubi(themes, kyubi) == seq![9usize],
        spec_says(says, 0, n),
    ensures
        spec_silent(says, 2) ==> {
            &&& spec_part_order(themes, says, None, t, kyubi) == seq![
                0usize,
                2usize,
                1usize,
                9usize,
            ]
            &&& spec_takes(themes, says, seq![t]).len() == 1
            &&& spec_stop(themes, says, seq![t]) is None
        },
        spec_says(says, 2, p) && spec_says(says, 1, n) ==> {
            &&& spec_part_order(themes, says, None, t, kyubi) == seq![
                0usize,
                2usize,
                1usize,
                9usize,
            ]
            &&& spec_takes(themes, says, seq![t]).len() == 2
            &&& spec_stop(themes, says, seq![t]) == Some((TakeFault::Circle, 1usize, n))
        },
{
}

/// TX-3 and TX-7, in values: two themes that take from each other. `a` at 0
/// extends the one at 1, `b` at 2 the one at 3, and Kyubi's own is at 4. Each
/// theme is there once: the one asked for is the first, the other one comes
/// directly after it with what it extends, and then what the one asked for
/// extends. The theme `x` at 5 takes from `a` and is no part of the ring: the
/// circle closes at `a`, and not at `x`.
pub proof fn lemma_tx7_two_that_take_from_each_other(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    a: Seq<char>,
    b: Seq<char>,
    x: Seq<char>,
    kyubi: Seq<char>,
)
    requires
        a.len() > 0 && b.len() > 0,
        spec_chain(themes, a).0 == seq![0usize, 1usize],
        spec_chain(themes, b).0 == seq![2usize, 3usize],
        spec_chain(themes, x).0 == seq![5usize],
        spec_kyubi(themes, kyubi) == seq![4usize],
        spec_says(says, 0, b) && spec_says(says, 2, a) && spec_says(says, 5, a),
    ensures
        spec_part_order(themes, says, None, a, kyubi) == seq![
            0usize,
            2usize,
            3usize,
            1usize,
            4usize,
        ],
        spec_stop(themes, says, seq![a]) == Some((TakeFault::Circle, 2usize, a)),
        spec_part_order(themes, says, None, b, kyubi) == seq![
            2usize,
            0usize,
            1usize,
            3usize,
            4usize,
        ],
        spec_stop(themes, says, seq![b]) == Some((TakeFault::Circle, 0usize, b)),
        spec_part_order(themes, says, None, x, kyubi) == seq![
            5usize,
            0usize,
            2usize,
            3usize,
            1usize,
            4usize,
        ],
        spec_stop(themes, says, seq![x]) == Some((TakeFault::Circle, 2usize, a)),
{
}

/// TX-3 and TX-7, in values, for a ring of any length up to nine: each theme
/// takes from the next and the last from the first, and the one at `i`
/// extends the one at `n + i`. From the first, every other theme is asked
/// once, in the order of the ring, and then come those that they extend, the
/// last one's first, whatever the length. Nine themes make eight takes, and
/// their end is a circle and not a take too many.
pub proof fn lemma_tx7_a_ring_of_any_length(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    ids: Seq<Seq<char>>,
)
    requires
        1 <= ids.len() <= 9,
        forall|i: int|
            0 <= i < ids.len() ==> (#[trigger] ids[i]).len() > 0 && spec_chain(themes, ids[i]).0
                == seq![i as usize, (ids.len() + i) as usize],
        forall|i: int| 0 <= i < ids.len() - 1 ==> #[trigger] spec_says(says, i, ids[i + 1]),
        spec_says(says, ids.len() - 1, ids[0]),
    ensures
        spec_gives(themes, says, seq![ids[0]]) == Seq::new(
            2 * ids.len(),
            |k: int|
                if k < ids.len() {
                    k as usize
                } else {
                    (3 * ids.len() - 1 - k) as usize
                },
        ),
        spec_takes(themes, says, seq![ids[0]]).len() == ids.len() - 1,
        spec_stop(themes, says, seq![ids[0]]) == Some(
            (TakeFault::Circle, (ids.len() - 1) as usize, ids[0]),
        ),
{
}

/// TX-3 and TX-7. A theme that takes the part from itself changes nothing,
/// whether it says so or a theme that it extends does: what gives it the part
/// is its chain. It is the smallest circle, and told as one.
pub proof fn lemma_tx7_a_theme_that_takes_from_itself(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    by: usize,
)
    requires
        id.len() > 0,
        spec_decides(says, spec_chain(themes, id).0, by, id),
    ensures
        spec_gives(themes, says, seq![id]) == spec_chain(themes, id).0,
        spec_takes(themes, says, seq![id]).len() == 0,
        spec_stop(themes, says, seq![id]) == Some((TakeFault::Circle, by, id)),
{
}

} // verus!
