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
/// one (TX-5).
pub struct Take {
    /// The place in the list of the theme that says it.
    pub by: usize,
    /// The chain of the theme it is taken from. Where that id names no
    /// theme, the chain has no places and its fault is
    /// [`ChainFault::Missing`].
    pub chain: ThemeChain,
}

/// What gives a part to one id: a theme with what it extends, and what
/// these take (TX-5).
pub struct Givers {
    /// The chain of the theme that the id names.
    pub chain: ThemeChain,
    /// The takes that were followed: first the one that `chain` says, then
    /// the one that the chain of the first take says, and so on.
    pub takes: Vec<Take>,
}

/// The themes that give one part its values (TX-4).
pub struct PartGivers {
    /// The themes' places in the list, the first that counts first.
    pub places: Vec<usize>,
    /// What gives the part to the theme that the user's setting names, if
    /// it names one.
    pub from: Option<Givers>,
    /// What gives the part to the chosen theme.
    pub chosen: Givers,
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

/// TX-2 and TX-3. The themes that give the part to an id, a theme as often
/// as it comes up, when `takes` more takes may be followed: its chain, and
/// directly after the theme that says an id, all that gives that one the
/// part.
pub closed spec fn spec_gives(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    takes: nat,
) -> Seq<usize>
    decreases takes,
{
    let chain = spec_chain(themes, id).0;
    match spec_taken(says, chain) {
        Some(other) if takes > 0 => {
            let after = spec_speaker(says, chain, 0) + 1;
            chain.take(after) + spec_gives(themes, says, other, (takes - 1) as nat) + chain.skip(
                after,
            )
        },
        _ => chain,
    }
}

/// TX-5. The takes that are followed for an id, when `takes` more may be:
/// the place of the theme that says each, and the chain taken from with its
/// fault.
pub closed spec fn spec_takes(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    takes: nat,
) -> Seq<(usize, (Seq<usize>, Option<ChainFault>))>
    decreases takes,
{
    let chain = spec_chain(themes, id).0;
    match spec_taken(says, chain) {
        Some(other) if takes > 0 => seq![
            (chain[spec_speaker(says, chain, 0)], spec_chain(themes, other)),
        ] + spec_takes(themes, says, other, (takes - 1) as nat),
        _ => Seq::empty(),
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
        Some(id) => spec_gives(themes, says, id, MAX_TAKES as nat),
        None => Seq::empty(),
    };
    spec_first_times(
        first + spec_gives(themes, says, chosen, MAX_TAKES as nat) + spec_kyubi(themes, kyubi),
    )
}

/// TX-5. Takes of the exec type as `spec_takes` has them.
pub closed spec fn spec_of_takes(takes: Seq<Take>) -> Seq<
    (usize, (Seq<usize>, Option<ChainFault>)),
> {
    takes.map_values(|take: Take| (take.by, spec_of_chain(take.chain)))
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
pub open spec fn spec_reached(givers: Givers, count: int) -> Seq<usize> {
    if count <= 0 {
        givers.chain.places@
    } else {
        givers.takes@[count - 1].chain.places@
    }
}

/// TX-5, a second time: whether a take is the one that a chain says: its
/// theme decides what the chain takes and says an id, and its chain is that
/// id's.
pub open spec fn spec_is_take(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    reached: Seq<usize>,
    take: Take,
) -> bool {
    exists|other: Seq<char>|
        other.len() > 0 && #[trigger] spec_decides(says, reached, take.by, other) && spec_is_chain(
            themes,
            other,
            take.chain.places@,
            take.chain.fault,
        )
}

/// TX-1, TX-3 and TX-5, a second time: whether `givers` has the chain of an
/// id and just the takes that are followed from it, said take by take.
pub open spec fn spec_is_givers(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    givers: Givers,
) -> bool {
    &&& spec_is_chain(themes, id, givers.chain.places@, givers.chain.fault)
    &&& givers.takes@.len()
        <= 8
    // Each take is what the chain reached before it says.
    &&& forall|k: int|
        0 <= k < givers.takes@.len() ==> spec_is_take(
            themes,
            says,
            spec_reached(givers, k),
            #[trigger] givers.takes@[k],
        )
    // Before the eighth they end only where the chain reached takes the part
    // from nobody: no theme of it says an id before another says something.
    &&& givers.takes@.len() < 8 ==> forall|by: usize, other: Seq<char>| #[trigger]
        spec_decides(says, spec_reached(givers, givers.takes@.len() as int), by, other)
            ==> other.len() == 0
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
pub open spec fn spec_way_in(givers: Givers, count: int) -> Seq<usize>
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
pub open spec fn spec_way_out(givers: Givers, count: int) -> Seq<usize>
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
pub open spec fn spec_laid_out(givers: Givers) -> Seq<usize> {
    let count = givers.takes@.len() as int;
    spec_way_in(givers, count) + spec_reached(givers, count) + spec_way_out(givers, count)
}

/// TX-7. Whether a theme is in the chain of the id or in one taken from.
pub open spec fn spec_gives_at_all(givers: Givers, place: usize) -> bool {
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
/// - TX-3: the theme taken from brings its own take along. After eight takes
///   the chain that is reached counts without one.
/// - TX-4: first all that gives the part to `from`, then all that gives it to
///   `chosen`, then Kyubi's own theme, each theme only where it comes first.
/// - TX-5: the answer has the chains of `from` and `chosen` and the takes that
///   were followed from each, with the faults of all chains.
/// - TX-6: where no theme says an id, the order is that of
///   [`crate::theme_lookup::part_order`].
/// - TX-7: themes that take from each other, or a theme that takes from
///   itself, do no harm, and no theme is lost by a take.
/// - TX-8: the function has no precondition and never panics.
pub fn part_givers(
    themes: &[ThemeEntry],
    says: &[Option<&str>],
    from: Option<&str>,
    chosen: &str,
    kyubi: &str,
) -> (r: PartGivers)
    ensures
// TX-5. The chains, as `theme_chain` answers them, and the takes.

        r.from is Some <==> from is Some,
        from matches Some(id) ==> {
            &&& spec_of_chain(r.from->Some_0.chain) == spec_chain(themes@, id@)
            &&& spec_of_takes(r.from->Some_0.takes@) == spec_takes(
                themes@,
                says@,
                id@,
                MAX_TAKES as nat,
            )
        },
        spec_of_chain(r.chosen.chain) == spec_chain(themes@, chosen@),
        spec_of_takes(r.chosen.takes@) == spec_takes(themes@, says@, chosen@, MAX_TAKES as nat),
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
            &&& r.chosen.takes@.len() == 0
            &&& r.from matches Some(givers) ==> givers.takes@.len() == 0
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
/// tenth, and the second the eight after it, which are all. Kyubi's own is
/// at 10.
pub proof fn lemma_tx3_eight_takes_and_no_more(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    ids: Seq<Seq<char>>,
    kyubi: Seq<char>,
)
    requires
        ids.len() == 10,
        forall|i: int|
            0 <= i < 10 ==> (#[trigger] ids[i]).len() > 0 && spec_chain(themes, ids[i]).0 == seq![
                i as usize,
            ],
        forall|i: int| 0 <= i < 9 ==> #[trigger] spec_says(says, i, ids[i + 1]),
        spec_silent(says, 9),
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
        spec_takes(themes, says, ids[0], 8).len() == 8,
        spec_takes(themes, says, ids[2], 8).len() == 7,
{
}

/// TX-7, in values: two themes that take from each other. `a` at 0 extends
/// the one at 1, `b` at 2 the one at 3, and Kyubi's own is at 4. Each theme
/// is there once; the one asked for is the first, the other one comes
/// directly after it, and then what the two extend, that of the one asked
/// for before that of the other.
pub proof fn lemma_tx7_two_that_take_from_each_other(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    a: Seq<char>,
    b: Seq<char>,
    kyubi: Seq<char>,
)
    requires
        a.len() > 0 && b.len() > 0,
        spec_chain(themes, a).0 == seq![0usize, 1usize],
        spec_chain(themes, b).0 == seq![2usize, 3usize],
        spec_kyubi(themes, kyubi) == seq![4usize],
        spec_says(says, 0, b) && spec_says(says, 2, a),
    ensures
        spec_part_order(themes, says, None, a, kyubi) == seq![
            0usize,
            2usize,
            1usize,
            3usize,
            4usize,
        ],
        spec_part_order(themes, says, None, b, kyubi) == seq![
            2usize,
            0usize,
            3usize,
            1usize,
            4usize,
        ],
{
}

/// TX-7. A theme that takes the part from itself changes nothing, whether it
/// says so or a theme that it extends does: what gives it the part is its
/// chain.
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
        spec_first_times(spec_gives(themes, says, id, MAX_TAKES as nat)) == spec_chain(
            themes,
            id,
        ).0,
{
}

} // verus!
