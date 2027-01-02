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
use crate::registry::same_text;
#[cfg(verus_only)]
use crate::theme_lookup::ChainFault;
use crate::theme_lookup::{ThemeChain, ThemeEntry, add_kyubis, add_new, theme_chain};
#[cfg(verus_only)]
use crate::theme_lookup::{
    lemma_first_times_keep_all, lemma_first_times_push, lemma_kyubis, lemma_no_chain,
    lemma_of_chain, lemma_places_of_a_chain,
};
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

/// What the theme at a place says for the part (TX-1).
fn word<'a>(says: &[Option<&'a str>], place: usize) -> (r: Option<&'a str>)
    ensures
        r is Some <==> spec_word(says@, place) is Some,
        r matches Some(text) ==> spec_word(says@, place) == Some(text@),
{
    if place < says.len() {
        says[place]
    } else {
        None
    }
}

/// The id that a chain takes the part from, with the place in the chain of
/// the theme that says so (TX-1).
fn taken<'a>(says: &[Option<&'a str>], chain: &[usize]) -> (r: Option<(usize, &'a str)>)
    ensures
        r is Some <==> spec_taken(says@, chain@) is Some,
        r matches Some((at, id)) ==> {
            &&& at < chain@.len()
            &&& at == spec_speaker(says@, chain@, 0)
            &&& spec_taken(says@, chain@) == Some(id@)
        },
{
    let mut at = 0;
    while at < chain.len()
        invariant
            at <= chain@.len(),
            spec_speaker(says@, chain@, 0) == spec_speaker(says@, chain@, at as int),
        decreases chain@.len() - at,
    {
        if let Some(id) = word(says, chain[at]) {
            return if id.is_empty() {
                None
            } else {
                Some((at, id))
            };
        }
        at += 1;
    }
    None
}

/// Whether the part was asked of an id already (TX-3).
fn is_asked(asked: &[&str], id: &str) -> (r: bool)
    ensures
        r == spec_texts(asked@).contains(id@),
{
    let mut at = 0;
    while at < asked.len()
        invariant
            at <= asked@.len(),
            forall|i: int| 0 <= i < at ==> (#[trigger] asked@[i])@ != id@,
        decreases asked@.len() - at,
    {
        if same_text(asked[at], id) {
            assert(spec_texts(asked@)[at as int] == id@);
            return true;
        }
        at += 1;
    }
    false
}

/// The chain that is reached after `count` of the takes (TX-5).
fn reached<'b>(givers: &'b Givers<'_>, count: usize) -> (r: &'b [usize])
    requires
        count <= givers.takes@.len(),
    ensures
        r@ == spec_reached(*givers, count as int),
{
    if count == 0 {
        givers.chain.places.as_slice()
    } else {
        givers.takes[count - 1].chain.places.as_slice()
    }
}

/// Adds the themes of a chain from `at` on and before `end` to `order`.
fn add_piece(order: &mut Vec<usize>, chain: &[usize], at: usize, end: usize)
    requires
        at <= end <= chain@.len(),
    ensures
        final(order)@ == old(order)@ + chain@.subrange(at as int, end as int),
{
    let mut next = at;
    while next < end
        invariant
            at <= next <= end <= chain@.len(),
            order@ == old(order)@ + chain@.subrange(at as int, next as int),
        decreases end - next,
    {
        order.push(chain[next]);
        next += 1;
    }
}

/// Follows the takes from an id to their end (TX-3, TX-5). Beside the givers
/// it answers for each take how much of the chain that says it comes before
/// what is taken, and the order up to the last chain (TX-2).
fn follow<'a>(themes: &[ThemeEntry], says: &[Option<&'a str>], id: &str) -> (r: (
    Givers<'a>,
    Vec<usize>,
    Vec<usize>,
))
    ensures
        spec_followed(themes@, says@, id@, r.0),
        spec_cuts(r.0, r.1@),
        r.2@ == spec_way_in(r.0, r.0.takes@.len() as int),
{
    let mut givers = Givers { chain: theme_chain(themes, id), takes: Vec::new(), stop: None };
    let mut cuts: Vec<usize> = Vec::new();
    let mut order: Vec<usize> = Vec::new();
    let mut asked: Vec<&str> = Vec::new();
    asked.push(id);
    proof {
        assert(spec_texts(asked@) =~= seq![id@]);
        lemma_it_begins(themes@, says@, id@, givers);
    }
    loop
        invariant
            spec_so_far(themes@, says@, id@, givers, spec_texts(asked@)),
            givers.stop is None,
            asked@.len() == givers.takes@.len() + 1,
            spec_cuts(givers, cuts@),
            order@ == spec_way_in(givers, givers.takes@.len() as int),
        decreases MAX_TAKES - givers.takes@.len(),
    {
        let count = givers.takes.len();
        let chain = reached(&givers, count);
        let ghost before = givers;
        let ghost ids = spec_texts(asked@);
        let Some((at, other)) = taken(says, chain) else {
            proof {
                lemma_nobody_ends_it(themes@, says@, id@, givers, ids);
            }
            return (givers, cuts, order);
        };
        let by = chain[at];
        let fault = if is_asked(asked.as_slice(), other) {
            TakeFault::Circle
        } else {
            let next = theme_chain(themes, other);
            proof {
                lemma_of_chain(next);
                lemma_places_of_a_chain(themes@, other@, next.places@, next.fault);
            }
            if next.places.is_empty() {
                TakeFault::Missing
            } else if count >= MAX_TAKES {
                TakeFault::TooMany
            } else {
                add_piece(&mut order, chain, 0, at + 1);
                cuts.push(at + 1);
                asked.push(other);
                givers.takes.push(Take { by, chain: next });
                proof {
                    assert(spec_texts(asked@) =~= ids.push(other@));
                    assert(givers.takes@.drop_last() =~= before.takes@);
                    lemma_a_take_goes_on(themes@, says@, id@, before, givers, ids, other@);
                }
                continue;
            }
        };
        givers.stop = Some(TakeStop { fault, by, id: other });
        proof {
            lemma_a_stop_ends_it(themes@, says@, id@, before, givers, ids, other@);
        }
        return (givers, cuts, order);
    }
}

/// What gives the part to an id, and the order that this makes (TX-2).
fn givers_of<'a>(themes: &[ThemeEntry], says: &[Option<&'a str>], id: &str) -> (r: (
    Givers<'a>,
    Vec<usize>,
))
    ensures
        spec_followed(themes@, says@, id@, r.0),
        r.1@ == spec_laid_out(r.0),
{
    let (givers, cuts, mut order) = follow(themes, says, id);
    let mut count = givers.takes.len();
    let last = reached(&givers, count);
    add_piece(&mut order, last, 0, last.len());
    while count > 0
        invariant
            count <= givers.takes@.len(),
            spec_cuts(givers, cuts@),
            order@ + spec_way_out(givers, count as int) == spec_laid_out(givers),
        decreases count,
    {
        let ghost (sofar, left) = (order@, spec_way_out(givers, count as int));
        count -= 1;
        let chain = reached(&givers, count);
        add_piece(&mut order, chain, cuts[count], chain.len());
        assert(order@ + spec_way_out(givers, count as int) =~= sofar + left);
    }
    assert(order@ + spec_way_out(givers, 0) =~= order@);
    (givers, order)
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
    let mut places: Vec<usize> = Vec::new();
    let mut named: Option<Givers<'a>> = None;
    let ghost mut first = Seq::<usize>::empty();
    proof {
        lemma_nothing_stays_nothing();
    }
    if let Some(id) = from {
        let (givers, order) = givers_of(themes, says, id);
        add_new(&mut places, order.as_slice(), Ghost(first));
        proof {
            first = order@;
            lemma_what_is_laid_out(themes@, says@, id@, givers);
        }
        named = Some(givers);
    }
    let (givers, order) = givers_of(themes, says, chosen);
    add_new(&mut places, order.as_slice(), Ghost(first));
    add_kyubis(&mut places, themes, kyubi, Ghost(first + order@));
    proof {
        assert(themes.len() == themes@.len());
        lemma_what_is_laid_out(themes@, says@, chosen@, givers);
        lemma_the_whole_order(themes@, first, order@, kyubi@);
    }
    PartGivers { places, from: named, chosen: givers }
}

/// The texts of a list.
spec fn spec_texts(texts: Seq<&str>) -> Seq<Seq<char>> {
    texts.map_values(|text: &str| text@)
}

/// What holds of `givers` while the takes are followed (TX-3, TX-5), with
/// the ids that the part was asked of: each take is one, and what the
/// specification still has to follow starts from the last id.
#[verifier::opaque]
spec fn spec_so_far(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    givers: Givers<'_>,
    ids: Seq<Seq<char>>,
) -> bool {
    let count = givers.takes@.len() as int;
    &&& count <= 8 && givers.stop is None
    &&& ids.len() == count + 1 && ids[0] == id
    &&& spec_of_chain(givers.chain) == spec_chain(themes, id)
    &&& spec_is_chain(themes, id, givers.chain.places@, givers.chain.fault)
    &&& spec_chain(themes, ids.last()).0 == spec_reached(givers, count)
    &&& spec_reached(givers, count).no_duplicates()
    &&& forall|k: int| 0 <= k < count ==> #[trigger] spec_is_take(themes, says, id, givers, k)
    &&& forall|k: int|
        0 <= k < count ==> spec_says(says, (#[trigger] givers.takes@[k]).by as int, ids[k + 1])
    &&& spec_takes(themes, says, seq![id]) == spec_of_takes(givers.takes@) + spec_takes(
        themes,
        says,
        ids,
    )
    &&& spec_stop(themes, says, seq![id]) == spec_stop(themes, says, ids)
    &&& spec_gives(themes, says, seq![id]) == spec_way_in(givers, count) + spec_gives(
        themes,
        says,
        ids,
    ) + spec_way_out(givers, count)
}

/// What holds of `givers` when the takes are followed to their end.
spec fn spec_followed(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    givers: Givers<'_>,
) -> bool {
    &&& spec_of_chain(givers.chain) == spec_chain(themes, id)
    &&& spec_of_takes(givers.takes@) == spec_takes(themes, says, seq![id])
    &&& spec_of_stop(givers.stop) == spec_stop(themes, says, seq![id])
    &&& spec_is_givers(themes, says, id, givers)
    &&& spec_gives(themes, says, seq![id]) == spec_laid_out(givers)
}

/// TX-2. For each take, how much of the chain that says it comes before what
/// is taken.
spec fn spec_cuts(givers: Givers<'_>, cuts: Seq<usize>) -> bool {
    &&& cuts.len() == givers.takes@.len()
    &&& forall|k: int|
        0 <= k < cuts.len() ==> {
            let chain = spec_reached(givers, k);
            #[trigger] cuts[k] == chain.index_of(givers.takes@[k].by) + 1 && cuts[k] <= chain.len()
        }
}

/// TX-1. The first theme that says anything, said of the chain and not of a
/// search.
proof fn lemma_speaker(says: Seq<Option<&str>>, chain: Seq<usize>, at: int)
    requires
        0 <= at <= chain.len(),
    ensures
        at <= spec_speaker(says, chain, at) <= chain.len(),
        spec_speaker(says, chain, at) < chain.len() ==> spec_word(
            says,
            chain[spec_speaker(says, chain, at)],
        ) is Some,
        forall|before: int|
            at <= before < spec_speaker(says, chain, at) ==> spec_silent(
                says,
                (#[trigger] chain[before]) as int,
            ),
    decreases chain.len() - at,
{
    if at < chain.len() && spec_word(says, chain[at]) is None {
        lemma_speaker(says, chain, at + 1);
    }
}

/// TX-1. The theme that decides what a chain takes is the first that says
/// anything, and it decides it by what it says.
proof fn lemma_decides(says: Seq<Option<&str>>, chain: Seq<usize>)
    ensures
        forall|by: usize, text: Seq<char>| #[trigger]
            spec_decides(says, chain, by, text) <==> {
                let at = spec_speaker(says, chain, 0);
                0 <= at < chain.len() && chain[at] == by && spec_word(says, by) == Some(text)
            },
{
    let at = spec_speaker(says, chain, 0);
    lemma_speaker(says, chain, 0);
}

/// TX-1 to TX-5. One step of what the specification follows, where the theme
/// at `at` in the chain reached is the first that says anything, and says an
/// id.
proof fn lemma_says_an_id(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    asked: Seq<Seq<char>>,
    at: int,
    other: Seq<char>,
)
    requires
        0 <= at < spec_chain(themes, asked.last()).0.len(),
        spec_says(says, spec_chain(themes, asked.last()).0[at] as int, other),
        forall|before: int|
            0 <= before < at ==> spec_silent(
                says,
                (#[trigger] spec_chain(themes, asked.last()).0[before]) as int,
            ),
        other.len() > 0,
    ensures
        ({
            let chain = spec_chain(themes, asked.last()).0;
            let more = asked.push(other);
            match spec_take_fault(themes, asked, other) {
                Some(fault) => {
                    &&& spec_gives(themes, says, asked) == chain
                    &&& spec_takes(themes, says, asked).len() == 0
                    &&& spec_stop(themes, says, asked) == Some((fault, chain[at], other))
                },
                None => {
                    &&& spec_gives(themes, says, asked) == chain.take(at + 1) + spec_gives(
                        themes,
                        says,
                        more,
                    ) + chain.skip(at + 1)
                    &&& spec_takes(themes, says, asked).len() == 1 + spec_takes(
                        themes,
                        says,
                        more,
                    ).len()
                    &&& spec_stop(themes, says, asked) == spec_stop(themes, says, more)
                },
            }
        }),
{
    let chain = spec_chain(themes, asked.last()).0;
    lemma_speaker(says, chain, 0);
}

/// TX-1 to TX-5. The last step, where the first theme that says anything in
/// the chain reached says nobody, or none says anything.
proof fn lemma_says_nobody(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    asked: Seq<Seq<char>>,
    at: int,
)
    requires
        0 <= at <= spec_chain(themes, asked.last()).0.len(),
        at < spec_chain(themes, asked.last()).0.len() ==> spec_says(
            says,
            spec_chain(themes, asked.last()).0[at] as int,
            Seq::empty(),
        ),
        forall|before: int|
            0 <= before < at ==> spec_silent(
                says,
                (#[trigger] spec_chain(themes, asked.last()).0[before]) as int,
            ),
    ensures
        spec_gives(themes, says, asked) == spec_chain(themes, asked.last()).0,
        spec_takes(themes, says, asked).len() == 0,
        spec_stop(themes, says, asked) is None,
{
    lemma_speaker(says, spec_chain(themes, asked.last()).0, 0);
}

/// Nothing is followed yet.
proof fn lemma_it_begins(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    givers: Givers<'_>,
)
    requires
        spec_of_chain(givers.chain) == spec_chain(themes, id),
        spec_is_chain(themes, id, givers.chain.places@, givers.chain.fault),
        givers.takes@.len() == 0,
        givers.stop is None,
    ensures
        spec_so_far(themes, says, id, givers, seq![id]),
{
    reveal(spec_so_far);
    lemma_of_chain(givers.chain);
    lemma_places_of_a_chain(themes, id, givers.chain.places@, givers.chain.fault);
    let empty = Seq::<usize>::empty();
    assert(empty + spec_gives(themes, says, seq![id]) + empty =~= spec_gives(
        themes,
        says,
        seq![id],
    ));
    assert(seq![id].last() == id);
}

/// What is said of the first takes does not change with the later ones.
proof fn lemma_the_same_so_far(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    one: Givers<'_>,
    other: Givers<'_>,
    count: int,
)
    requires
        0 <= count <= one.takes@.len(),
        count <= other.takes@.len(),
        one.chain == other.chain,
        forall|k: int| 0 <= k < count ==> one.takes@[k] == other.takes@[k],
    ensures
        forall|k: int|
            0 <= k <= count ==> spec_reached(one, k) == #[trigger] spec_reached(other, k),
        forall|k: int|
            0 <= k < count && spec_is_take(themes, says, id, one, k) ==> #[trigger] spec_is_take(
                themes,
                says,
                id,
                other,
                k,
            ),
        spec_way_in(one, count) == spec_way_in(other, count),
        spec_way_out(one, count) == spec_way_out(other, count),
    decreases count,
{
    if count > 0 {
        lemma_the_same_so_far(themes, says, id, one, other, count - 1);
        let k = count - 1;
        if spec_is_take(themes, says, id, one, k) {
            let take = one.takes@[k];
            let said = choose|said: Seq<char>|
                said.len() > 0 && #[trigger] spec_decides(says, spec_reached(one, k), take.by, said)
                    && !spec_asked(says, id, one, k, said) && spec_is_chain(
                    themes,
                    said,
                    take.chain.places@,
                    take.chain.fault,
                );
            assert(spec_decides(says, spec_reached(other, k), other.takes@[k].by, said));
            assert(!spec_asked(says, id, other, k, said));
        }
    }
}

/// TX-3. The ids asked are the first one and what the takes' themes say.
proof fn lemma_asked(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    givers: Givers<'_>,
    ids: Seq<Seq<char>>,
    other: Seq<char>,
)
    requires
        spec_so_far(themes, says, id, givers, ids),
    ensures
        ids.contains(other) <==> spec_asked(says, id, givers, givers.takes@.len() as int, other),
{
    reveal(spec_so_far);
    if ids.contains(other) {
        let i = choose|i: int| 0 <= i < ids.len() && ids[i] == other;
        if i > 0 {
            assert(spec_says(says, givers.takes@[i - 1].by as int, ids[i - 1 + 1]));
        }
    }
    if other != id && spec_asked(says, id, givers, givers.takes@.len() as int, other) {
        let k = choose|k: int|
            0 <= k < givers.takes@.len() && spec_says(
                says,
                (#[trigger] givers.takes@[k]).by as int,
                other,
            );
    }
}

/// TX-2, TX-3 and TX-5. A take that is followed.
proof fn lemma_a_take_goes_on(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    before: Givers<'_>,
    after: Givers<'_>,
    ids: Seq<Seq<char>>,
    other: Seq<char>,
)
    requires
        spec_so_far(themes, says, id, before, ids),
        before.takes@.len() < 8,
        after.chain == before.chain,
        after.stop is None,
        after.takes@.len() == before.takes@.len() + 1,
        after.takes@.drop_last() == before.takes@,
        spec_taken(says, spec_reached(before, before.takes@.len() as int)) == Some(other),
        !ids.contains(other),
        ({
            let chain = spec_reached(before, before.takes@.len() as int);
            let take = after.takes@.last();
            &&& take.by == chain[spec_speaker(says, chain, 0)]
            &&& take.chain.places@.len() > 0
            &&& spec_of_chain(take.chain) == spec_chain(themes, other)
            &&& spec_is_chain(themes, other, take.chain.places@, take.chain.fault)
        }),
    ensures
        spec_so_far(themes, says, id, after, ids.push(other)),
        ({
            let count = before.takes@.len() as int;
            let chain = spec_reached(before, count);
            let at = spec_speaker(says, chain, 0);
            &&& 0 <= at < chain.len()
            &&& chain.index_of(chain[at]) == at
            &&& spec_way_in(after, count + 1) == spec_way_in(before, count) + chain.take(at + 1)
            &&& forall|k: int|
                0 <= k <= count ==> spec_reached(before, k) == #[trigger] spec_reached(after, k)
        }),
{
    let count = before.takes@.len() as int;
    lemma_the_same_so_far(themes, says, id, before, after, count);
    reveal(spec_so_far);
    let chain = spec_reached(before, count);
    let at = spec_speaker(says, chain, 0);
    let take = after.takes@.last();
    let more = ids.push(other);
    lemma_speaker(says, chain, 0);
    lemma_decides(says, chain);
    lemma_places_of_a_chain(themes, other, take.chain.places@, take.chain.fault);
    lemma_of_chain(take.chain);
    assert(chain.index_of(chain[at]) == at);
    // The take is one.
    assert(spec_asked(says, id, after, count, other) ==> spec_asked(says, id, before, count, other))
        by {
        assert forall|k: int| 0 <= k < count implies after.takes@[k] == before.takes@[k] by {}
    }
    assert(spec_decides(says, spec_reached(after, count), take.by, other));
    assert forall|k: int| 0 <= k < count + 1 implies spec_says(
        says,
        (#[trigger] after.takes@[k]).by as int,
        more[k + 1],
    ) by {
        if k < count {
            assert(after.takes@.drop_last()[k] == after.takes@[k]);
        }
    }
    // What is left to follow.
    assert(spec_take_fault(themes, ids, other) is None);
    let inner = spec_gives(themes, says, more);
    assert(spec_gives(themes, says, ids) == chain.take(at + 1) + inner + chain.skip(at + 1));
    assert(spec_way_in(before, count) + (chain.take(at + 1) + inner + chain.skip(at + 1))
        + spec_way_out(before, count) =~= spec_way_in(after, count + 1) + inner + spec_way_out(
        after,
        count + 1,
    ));
    assert(spec_of_takes(before.takes@) + spec_takes(themes, says, ids) =~= spec_of_takes(
        after.takes@,
    ) + spec_takes(themes, says, more));
}

/// TX-3 and TX-5. The end, where the chain reached takes from nobody.
proof fn lemma_nobody_ends_it(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    givers: Givers<'_>,
    ids: Seq<Seq<char>>,
)
    requires
        spec_so_far(themes, says, id, givers, ids),
        spec_taken(says, spec_reached(givers, givers.takes@.len() as int)) is None,
    ensures
        spec_followed(themes, says, id, givers),
{
    reveal(spec_so_far);
    let last = spec_reached(givers, givers.takes@.len() as int);
    lemma_decides(says, last);
}

/// TX-3. A theme has each id that was asked, where the chain reached has any
/// theme.
proof fn lemma_the_asked_are_there(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    givers: Givers<'_>,
    ids: Seq<Seq<char>>,
    other: Seq<char>,
)
    requires
        spec_so_far(themes, says, id, givers, ids),
        spec_reached(givers, givers.takes@.len() as int).len() > 0,
        ids.contains(other),
    ensures
        spec_has(themes, other, true) || spec_has(themes, other, false),
{
    reveal(spec_so_far);
    let i = choose|i: int| 0 <= i < ids.len() && ids[i] == other;
    if i == 0 {
        if givers.takes@.len() > 0 {
            assert(spec_is_take(themes, says, id, givers, 0));
        }
        lemma_places_of_a_chain(themes, id, givers.chain.places@, givers.chain.fault);
    } else {
        let take = givers.takes@[i - 1];
        assert(spec_is_take(themes, says, id, givers, i - 1));
        let said = choose|said: Seq<char>|
            said.len() > 0 && #[trigger] spec_decides(
                says,
                spec_reached(givers, i - 1),
                take.by,
                said,
            ) && !spec_asked(says, id, givers, i - 1, said) && spec_is_chain(
                themes,
                said,
                take.chain.places@,
                take.chain.fault,
            );
        assert(spec_says(says, take.by as int, ids[i - 1 + 1]));
        lemma_places_of_a_chain(themes, other, take.chain.places@, take.chain.fault);
    }
}

/// TX-3 and TX-5. The end, at a take that is not followed.
proof fn lemma_a_stop_ends_it(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    before: Givers<'_>,
    after: Givers<'_>,
    ids: Seq<Seq<char>>,
    other: Seq<char>,
)
    requires
        spec_so_far(themes, says, id, before, ids),
        after.chain == before.chain,
        after.takes@ == before.takes@,
        spec_taken(says, spec_reached(before, before.takes@.len() as int)) == Some(other),
        after.stop matches Some(stop) && {
            let chain = spec_reached(before, before.takes@.len() as int);
            &&& stop.by == chain[spec_speaker(says, chain, 0)]
            &&& stop.id@ == other
            &&& spec_take_fault(themes, ids, other) == Some(stop.fault)
        },
        !ids.contains(other) ==> (spec_chain(themes, other).0.len() == 0 <==> !spec_has(
            themes,
            other,
            true,
        ) && !spec_has(themes, other, false)),
    ensures
        spec_followed(themes, says, id, after),
        spec_way_in(after, after.takes@.len() as int) == spec_way_in(
            before,
            before.takes@.len() as int,
        ),
        forall|k: int|
            0 <= k <= after.takes@.len() ==> spec_reached(before, k) == #[trigger] spec_reached(
                after,
                k,
            ),
{
    let count = before.takes@.len() as int;
    let last = spec_reached(before, count);
    lemma_asked(themes, says, id, before, ids, other);
    lemma_the_same_so_far(themes, says, id, before, after, count);
    lemma_speaker(says, last, 0);
    lemma_decides(says, last);
    if ids.contains(other) {
        lemma_the_asked_are_there(themes, says, id, before, ids, other);
    }
    reveal(spec_so_far);
    assert(spec_asked(says, id, after, count, other) == spec_asked(says, id, before, count, other));
    assert(spec_decides(says, spec_reached(after, count), after.stop->Some_0.by, other));
}

/// TX-2. What is in two lists put together.
proof fn lemma_in_both(one: Seq<usize>, other: Seq<usize>)
    ensures
        forall|place: usize| #[trigger]
            (one + other).contains(place) <==> one.contains(place) || other.contains(place),
{
    assert forall|place: usize| one.contains(place) || other.contains(place) implies #[trigger] (one
        + other).contains(place) by {
        if one.contains(place) {
            assert((one + other)[one.index_of(place)] == place);
        } else {
            assert((one + other)[one.len() + other.index_of(place)] == place);
        }
    }
}

/// TX-7. Whether one of the first `count` chains has a theme.
spec fn spec_passed(givers: Givers<'_>, count: int, place: usize) -> bool {
    exists|k: int| 0 <= k < count && #[trigger] spec_reached(givers, k).contains(place)
}

/// TX-2 and TX-7. The way in and the way out together have just the themes of
/// the chains they pass, and the way in starts with the first one's first.
proof fn lemma_the_ways(givers: Givers<'_>, count: int)
    requires
        0 <= count <= givers.takes@.len(),
        forall|k: int|
            0 <= k < count ==> spec_reached(givers, k).contains((#[trigger] givers.takes@[k]).by),
    ensures
        forall|place: usize| #[trigger]
            spec_passed(givers, count, place) <==> spec_way_in(givers, count).contains(place)
                || spec_way_out(givers, count).contains(place),
        count > 0 ==> spec_way_in(givers, count).len() > 0 && spec_way_in(givers, count)[0]
            == spec_reached(givers, 0)[0],
    decreases count,
{
    if count > 0 {
        let k = count - 1;
        lemma_the_ways(givers, k);
        let chain = spec_reached(givers, k);
        let by = givers.takes@[k].by;
        lemma_in_both(spec_way_in(givers, k), spec_up_to(chain, by));
        lemma_in_both(spec_after(chain, by), spec_way_out(givers, k));
        assert(spec_up_to(chain, by) + spec_after(chain, by) =~= chain);
        assert forall|place: usize| #[trigger]
            spec_passed(givers, count, place) <==> spec_passed(givers, k, place) || chain.contains(
                place,
            ) by {
            if spec_passed(givers, k, place) {
                let j = choose|j: int|
                    0 <= j < k && #[trigger] spec_reached(givers, j).contains(place);
                assert(spec_reached(givers, j).contains(place));
            }
        }
    }
}

/// TX-2, TX-6 and TX-7. What the order that an answer makes starts with and
/// holds, and that it is the chain alone where no theme says an id.
proof fn lemma_what_is_laid_out(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    id: Seq<char>,
    givers: Givers<'_>,
)
    requires
        spec_is_givers(themes, says, id, givers),
    ensures
        ({
            let chain = givers.chain.places@;
            let laid_out = spec_laid_out(givers);
            &&& chain.len() > 0 ==> laid_out.len() > 0 && laid_out[0] == chain[0]
            &&& chain.len() == 0 ==> laid_out.len() == 0
            &&& forall|place: usize| #[trigger]
                laid_out.contains(place) <==> spec_gives_at_all(givers, place)
            &&& forall|k: int| 0 <= k < laid_out.len() ==> #[trigger] laid_out[k] < themes.len()
            &&& (forall|i: int|
                0 <= i < says.len() && i < themes.len() ==> (#[trigger] says[i] matches Some(text)
                    ==> text@.len() == 0)) ==> {
                &&& givers.takes@.len() == 0 && givers.stop is None
                &&& laid_out == chain
            }
        }),
{
    let count = givers.takes@.len() as int;
    let laid_out = spec_laid_out(givers);
    let last = spec_reached(givers, count);
    lemma_places_of_a_chain(themes, id, givers.chain.places@, givers.chain.fault);
    assert forall|k: int| 0 <= k < count implies {
        &&& spec_reached(givers, k).contains((#[trigger] givers.takes@[k]).by)
        &&& forall|i: int|
            0 <= i < givers.takes@[k].chain.places@.len()
                ==> #[trigger] givers.takes@[k].chain.places@[i] < themes.len()
    } by {
        assert(spec_is_take(themes, says, id, givers, k));
        let take = givers.takes@[k];
        let said = choose|said: Seq<char>|
            said.len() > 0 && #[trigger] spec_decides(says, spec_reached(givers, k), take.by, said)
                && !spec_asked(says, id, givers, k, said) && spec_is_chain(
                themes,
                said,
                take.chain.places@,
                take.chain.fault,
            );
        lemma_places_of_a_chain(themes, said, take.chain.places@, take.chain.fault);
    }
    lemma_the_ways(givers, count);
    lemma_in_both(spec_way_in(givers, count), last);
    lemma_in_both(spec_way_in(givers, count) + last, spec_way_out(givers, count));
    assert forall|place: usize| #[trigger]
        laid_out.contains(place) <==> spec_gives_at_all(givers, place) by {
        assert(laid_out.contains(place) <==> spec_passed(givers, count, place) || last.contains(
            place,
        ));
        if spec_passed(givers, count, place) {
            let k = choose|k: int|
                0 <= k < count && #[trigger] spec_reached(givers, k).contains(place);
            if k > 0 {
                assert(givers.takes@[k - 1].chain.places@.contains(place));
            }
        }
        if givers.chain.places@.contains(place) {
            assert(spec_reached(givers, 0).contains(place));
        }
        if exists|k: int|
            0 <= k < count && (#[trigger] givers.takes@[k]).chain.places@.contains(place) {
            let k = choose|k: int|
                0 <= k < count && (#[trigger] givers.takes@[k]).chain.places@.contains(place);
            assert(spec_reached(givers, k + 1).contains(place));
        }
    }
    assert forall|k: int| 0 <= k < laid_out.len() implies #[trigger] laid_out[k] < themes.len() by {
        assert(laid_out.contains(laid_out[k]));
    }
    if count > 0 {
        assert(spec_is_take(themes, says, id, givers, 0));
    } else {
        assert(laid_out =~= givers.chain.places@);
    }
}

/// TX-4. An empty list stays empty.
proof fn lemma_nothing_stays_nothing()
    ensures
        spec_first_times(Seq::empty()) == Seq::<usize>::empty(),
{
    let nothing = Seq::<usize>::empty();
    lemma_first_times_keep_all(nothing);
    if spec_first_times(nothing).len() > 0 {
        assert(spec_first_times(nothing).contains(spec_first_times(nothing)[0]));
    }
}

/// TX-4. The first place of a list stays the first.
proof fn lemma_the_first_stays(places: Seq<usize>)
    requires
        places.len() > 0,
    ensures
        spec_first_times(places).len() > 0,
        spec_first_times(places)[0] == places[0],
    decreases places.len(),
{
    let less = places.drop_last();
    lemma_first_times_push(less, places.last());
    assert(less.push(places.last()) =~= places);
    if less.len() > 0 {
        lemma_the_first_stays(less);
    } else {
        lemma_nothing_stays_nothing();
        assert(less =~= Seq::empty());
    }
}

/// TX-4 and TX-7. What the whole order starts with and holds.
proof fn lemma_the_whole_order(
    themes: Seq<ThemeEntry>,
    first: Seq<usize>,
    second: Seq<usize>,
    kyubi: Seq<char>,
)
    requires
        themes.len() <= usize::MAX,
        forall|k: int| 0 <= k < first.len() ==> #[trigger] first[k] < themes.len(),
        forall|k: int| 0 <= k < second.len() ==> #[trigger] second[k] < themes.len(),
    ensures
        ({
            let whole = spec_first_times(first + second + spec_kyubi(themes, kyubi));
            &&& first.len() > 0 ==> whole.len() > 0 && whole[0] == first[0]
            &&& first.len() == 0 && second.len() > 0 ==> whole.len() > 0 && whole[0] == second[0]
            &&& whole.no_duplicates()
            &&& forall|k: int| 0 <= k < whole.len() ==> #[trigger] whole[k] < themes.len()
            &&& forall|place: usize| #[trigger]
                whole.contains(place) <==> first.contains(place) || second.contains(place)
                    || spec_is_kyubis(themes, kyubi, place)
            &&& spec_has(themes, kyubi, false) ==> exists|k: int|
                0 <= k < whole.len() && spec_is_kyubis(themes, kyubi, #[trigger] whole[k])
        }),
{
    let own = spec_kyubi(themes, kyubi);
    let all = first + second + own;
    let whole = spec_first_times(all);
    lemma_kyubis(themes, kyubi);
    lemma_in_both(first, second);
    lemma_in_both(first + second, own);
    lemma_first_times_keep_all(all);
    if all.len() > 0 {
        lemma_the_first_stays(all);
    }
    assert forall|k: int| 0 <= k < whole.len() implies #[trigger] whole[k] < themes.len() by {
        assert(whole.contains(whole[k]));
    }
    if spec_has(themes, kyubi, false) {
        assert(whole.contains(own[0]));
    }
}

/// TX-4. A list in which no place comes twice stays as it is.
proof fn lemma_all_are_new(places: Seq<usize>)
    requires
        places.no_duplicates(),
    ensures
        spec_first_times(places) == places,
    decreases places.len(),
{
    if places.len() > 0 {
        let less = places.drop_last();
        lemma_all_are_new(less);
        lemma_first_times_push(less, places.last());
        assert(less.push(places.last()) =~= places);
    } else {
        lemma_nothing_stays_nothing();
        assert(places =~= Seq::empty());
    }
}

/// TX-4. The whole order without a setting, where no theme comes twice.
proof fn lemma_the_order_is(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    chosen: Seq<char>,
    kyubi: Seq<char>,
    whole: Seq<usize>,
)
    requires
        spec_gives(themes, says, seq![chosen]) + spec_kyubi(themes, kyubi) =~= whole,
        whole.no_duplicates(),
    ensures
        spec_part_order(themes, says, None, chosen, kyubi) == whole,
{
    lemma_all_are_new(whole);
}

/// TX-3. The ring of `lemma_tx7_a_ring_of_any_length`, after the part was
/// asked of its first `count` themes.
proof fn lemma_the_ring_from(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    ids: Seq<Seq<char>>,
    count: int,
)
    requires
        1 <= count <= ids.len() <= 9,
        forall|i: int|
            0 <= i < ids.len() ==> (#[trigger] ids[i]).len() > 0 && spec_chain(themes, ids[i]).0
                == seq![i as usize, (ids.len() + i) as usize],
        forall|i: int| 0 <= i < ids.len() - 1 ==> #[trigger] spec_says(says, i, ids[i + 1]),
        spec_says(says, ids.len() - 1, ids[0]),
    ensures
        spec_gives(themes, says, ids.take(count)) =~= Seq::new(
            (2 * (ids.len() - count + 1)) as nat,
            |k: int|
                if k <= ids.len() - count {
                    (count - 1 + k) as usize
                } else {
                    (3 * ids.len() - count - k) as usize
                },
        ),
        spec_takes(themes, says, ids.take(count)).len() == ids.len() - count,
        spec_stop(themes, says, ids.take(count)) == Some(
            (TakeFault::Circle, (ids.len() - 1) as usize, ids[0]),
        ),
    decreases ids.len() - count,
{
    let asked = ids.take(count);
    let last = count - 1;
    assert(asked.last() == ids[last]);
    assert(spec_chain(themes, ids[last]).0[0] == last);
    if count == ids.len() {
        assert(asked[0] == ids[0]);
        lemma_says_an_id(themes, says, asked, 0, ids[0]);
    } else {
        let other = ids[count];
        assert(spec_says(says, last, ids[last + 1]));
        assert(spec_chain(themes, other).0[0] == count);
        assert forall|i: int| 0 <= i < asked.len() implies asked[i] != other by {
            assert(asked[i] == ids[i]);
            assert(spec_chain(themes, ids[i]).0[0] == i);
        }
        lemma_says_an_id(themes, says, asked, 0, other);
        assert(asked.push(other) =~= ids.take(count + 1));
        lemma_the_ring_from(themes, says, ids, count + 1);
    }
}

/// TX-3. The ten of `lemma_tx3_eight_takes_and_no_more`, after the part was
/// asked of those from `from` on and before `next`.
proof fn lemma_ten_in_a_line(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    ids: Seq<Seq<char>>,
    m: Seq<char>,
    from: int,
    next: int,
)
    requires
        ids.len() == 10,
        0 <= from < next <= 10,
        next - from <= 9,
        forall|i: int|
            0 <= i < 10 ==> (#[trigger] ids[i]).len() > 0 && spec_chain(themes, ids[i]).0 == seq![
                i as usize,
            ],
        forall|i: int| 0 <= i < 9 ==> #[trigger] spec_says(says, i, ids[i + 1]),
        m.len() > 0 && spec_chain(themes, m).0.len() == 0,
        spec_silent(says, 9) || spec_says(says, 9, m),
    ensures
        ({
            let asked = ids.subrange(from, next);
            let end = if from == 0 {
                9
            } else {
                10int
            };
            &&& spec_gives(themes, says, asked) =~= Seq::new(
                (end - next + 1) as nat,
                |k: int| (next - 1 + k) as usize,
            )
            &&& spec_takes(themes, says, asked).len() == end - next
            &&& from == 0 ==> spec_stop(themes, says, asked) == Some(
                (TakeFault::TooMany, 8usize, ids[9]),
            )
            &&& from > 0 && spec_silent(says, 9) ==> spec_stop(themes, says, asked) is None
            &&& from > 0 && spec_says(says, 9, m) ==> spec_stop(themes, says, asked) == Some(
                (TakeFault::Missing, 9usize, m),
            )
        }),
    decreases 10 - next,
{
    let asked = ids.subrange(from, next);
    let last = next - 1;
    assert(asked.last() == ids[last]);
    assert(spec_chain(themes, ids[last]).0[0] == last);
    assert forall|i: int| 0 <= i < asked.len() implies spec_chain(themes, #[trigger] asked[i]).0
        == seq![(from + i) as usize] by {
        assert(asked[i] == ids[from + i]);
    }
    if next == 10 {
        if spec_says(says, 9, m) {
            lemma_says_an_id(themes, says, asked, 0, m);
        } else {
            lemma_says_nobody(themes, says, asked, 1);
        }
    } else {
        let other = ids[next];
        assert(spec_says(says, last, ids[last + 1]));
        assert(spec_chain(themes, other).0[0] == next);
        assert forall|i: int| 0 <= i < asked.len() implies asked[i] != other by {
            assert(spec_chain(themes, asked[i]).0[0] == from + i);
        }
        lemma_says_an_id(themes, says, asked, 0, other);
        if next - from < 9 {
            assert(asked.push(other) =~= ids.subrange(from, next + 1));
            lemma_ten_in_a_line(themes, says, ids, m, from, next + 1);
        }
    }
}

/// TX-3 and TX-7. A ring of two themes, each of which extends the one after
/// it in the list, once the first of them was asked.
proof fn lemma_a_ring_of_two(
    themes: Seq<ThemeEntry>,
    says: Seq<Option<&str>>,
    asked: Seq<Seq<char>>,
    one: Seq<char>,
    other: Seq<char>,
    at: usize,
    there: usize,
)
    requires
        1 <= asked.len() <= 2,
        asked.last() == one,
        !asked.contains(other),
        one.len() > 0 && other.len() > 0,
        at < 9 && there < 9,
        spec_chain(themes, one).0 == seq![at, (at + 1) as usize],
        spec_chain(themes, other).0 == seq![there, (there + 1) as usize],
        spec_says(says, at as int, other) && spec_says(says, there as int, one),
    ensures
        spec_gives(themes, says, asked) =~= seq![
            at,
            there,
            (there + 1) as usize,
            (at + 1) as usize,
        ],
        spec_stop(themes, says, asked) == Some((TakeFault::Circle, there, one)),
{
    let more = asked.push(other);
    assert(more[asked.len() - 1] == one);
    lemma_says_an_id(themes, says, asked, 0, other);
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
    let from_a = seq![a];
    if spec_silent(says, 0) {
        let more = from_a.push(t);
        lemma_says_an_id(themes, says, from_a, 1, t);
        lemma_says_nobody(themes, says, more, 2);
        lemma_the_order_is(
            themes,
            says,
            a,
            kyubi,
            seq![0usize, 1usize, 3usize, 4usize, 2usize, 9usize],
        );
    }
    if spec_says(says, 0, Seq::empty()) {
        lemma_the_order_is(themes, says, a, kyubi, seq![0usize, 1usize, 2usize, 9usize]);
    }
    if spec_says(says, 0, v) {
        let more = from_a.push(v);
        lemma_says_nobody(themes, says, more, 1);
        lemma_the_order_is(themes, says, a, kyubi, seq![0usize, 5usize, 1usize, 2usize, 9usize]);
    }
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
    let from_a = seq![a];
    let from_t = from_a.push(t);
    lemma_says_an_id(themes, says, from_a, 1, t);
    if spec_says(says, 3, v) {
        lemma_says_nobody(themes, says, from_t.push(v), 1);
        lemma_the_order_is(
            themes,
            says,
            a,
            kyubi,
            seq![0usize, 1usize, 3usize, 5usize, 4usize, 2usize, 9usize],
        );
    }
    if spec_silent(says, 3) {
        let from_f = seq![f];
        let whole = seq![6usize, 5usize, 7usize, 0usize, 1usize, 3usize, 4usize, 2usize, 9usize];
        lemma_says_nobody(themes, says, from_t, 2);
        lemma_says_nobody(themes, says, from_f.push(v), 1);
        assert(spec_gives(themes, says, from_f) + spec_gives(themes, says, from_a) + spec_kyubi(
            themes,
            kyubi,
        ) =~= whole);
        lemma_all_are_new(whole);
    }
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
    assert(ids.subrange(0, 1) =~= seq![ids[0]]);
    assert(ids.subrange(1, 2) =~= seq![ids[1]]);
    assert(ids.subrange(2, 3) =~= seq![ids[2]]);
    lemma_ten_in_a_line(themes, says, ids, m, 0, 1);
    lemma_ten_in_a_line(themes, says, ids, m, 1, 2);
    lemma_ten_in_a_line(themes, says, ids, m, 2, 3);
    lemma_the_order_is(
        themes,
        says,
        ids[0],
        kyubi,
        seq![0usize, 1usize, 2usize, 3usize, 4usize, 5usize, 6usize, 7usize, 8usize, 10usize],
    );
    lemma_the_order_is(
        themes,
        says,
        ids[1],
        kyubi,
        seq![1usize, 2usize, 3usize, 4usize, 5usize, 6usize, 7usize, 8usize, 9usize, 10usize],
    );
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
    lemma_no_chain(themes, m);
    lemma_says_an_id(themes, says, seq![a], 1, m);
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
    let from_t = seq![t];
    let from_n = from_t.push(n);
    let three = seq![0usize, 2usize, 1usize];
    lemma_all_are_new(three);
    lemma_first_times_push(three, 2);
    lemma_first_times_push(three.push(2), 9);
    if spec_silent(says, 2) {
        lemma_says_nobody(themes, says, from_n, 1);
        assert(Seq::<usize>::empty() + spec_gives(themes, says, from_t) + spec_kyubi(themes, kyubi)
            =~= three.push(2).push(9));
    }
    if spec_says(says, 2, p) && spec_says(says, 1, n) {
        let from_p = from_n.push(p);
        assert(from_p[1] == n);
        lemma_says_an_id(themes, says, from_n, 0, p);
        let five = three.push(2).push(1).push(2);
        lemma_first_times_push(three.push(2), 1);
        lemma_first_times_push(three.push(2).push(1), 2);
        lemma_first_times_push(five, 9);
        assert(Seq::<usize>::empty() + spec_gives(themes, says, from_t) + spec_kyubi(themes, kyubi)
            =~= five.push(9));
    }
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
    assert(a != b && a != x && b != x);
    lemma_a_ring_of_two(themes, says, seq![a], a, b, 0, 2);
    lemma_the_order_is(themes, says, a, kyubi, seq![0usize, 2usize, 3usize, 1usize, 4usize]);
    lemma_a_ring_of_two(themes, says, seq![b], b, a, 2, 0);
    lemma_the_order_is(themes, says, b, kyubi, seq![2usize, 0usize, 1usize, 3usize, 4usize]);
    lemma_a_ring_of_two(themes, says, seq![x].push(a), a, b, 0, 2);
    lemma_the_order_is(
        themes,
        says,
        x,
        kyubi,
        seq![5usize, 0usize, 2usize, 3usize, 1usize, 4usize],
    );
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
    assert(ids.take(1) =~= seq![ids[0]]);
    lemma_the_ring_from(themes, says, ids, 1);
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
    let chain = spec_chain(themes, id).0;
    let at = choose|at: int|
        0 <= at < chain.len() && #[trigger] chain[at] == by && spec_says(says, by as int, id)
            && forall|before: int|
            0 <= before < at ==> spec_silent(says, (#[trigger] chain[before]) as int);
    lemma_says_an_id(themes, says, seq![id], at, id);
}

} // verus!
