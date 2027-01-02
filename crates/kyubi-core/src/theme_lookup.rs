// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Theme lookup: which themes give a part of the interface its values, in
//! what order, which value wins, and the nearest colour that can be read.
//!
//! Component 156 of [verification.md](../../../docs/verification.md),
//! properties TV-1 to TV-10, from D881, D883 and D885 and the plan
//! ([runtime-theming.md](../../../docs/plans/runtime-theming.md)).
//! The shell reads the theme files and hands their ids over as
//! [`ThemeEntry`]s. It asks [`part_order`] once for each part of a theme
//! (colours, shape, text, icons, window), builds one row of values for each
//! theme named, and asks [`merge_layers`] for the values. [`readable`]
//! answers for a colour that Kyubi has to change so that it can be read, and
//! [`mark_colour`] for the colour of a security mark, which always has one.
//!
//! The luminance of a colour is the rich-text sanitizer's (HS-7), from its
//! integer table, so nothing here is floating point.
use crate::registry::same_text;
use crate::rich_text::{Rgb, luminance};
#[cfg(verus_only)]
use crate::rich_text::{
    lemma_hs7_linear_at_the_marks_greys, lemma_hs7_linear_at_wcags_greys,
    lemma_hs7_linear_in_values, lemma_hs7_linear_rises,
    lemma_hs7_luminance_lies_between_black_and_white, lemma_hs7_the_luminance_of_a_grey,
};
#[cfg(verus_only)]
use crate::rich_text::{spec_linear, spec_luminance};
#[cfg(verus_only)]
use crate::theme::{Need, lemma_bc1_what_a_contrast_is, spec_meets};
use vstd::prelude::*;

verus! {

/// TV-2. The most themes a chain has (D881).
pub const MAX_CHAIN: usize = 8;

/// A theme the shell has read: what the chains need to know of it.
pub struct ThemeEntry {
    /// The theme's id, the name of its directory.
    pub id: String,
    /// Whether it is the user's own. One that is not is bundled.
    pub own: bool,
    /// The id that its `extends` names, if it has one.
    pub extends: Option<String>,
}

/// TV-3. Why a chain stopped before it was whole. What was found up to
/// there is used. The theme at fault is the chain's last one, whose
/// `extends` could not be followed, or the id asked for when the chain has
/// no theme.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChainFault {
    /// No theme has the id that is named next.
    Missing,
    /// The theme named next is in the chain already.
    Circle,
    /// The theme named next would be the ninth.
    TooLong,
}

/// A theme with what it extends (TV-2).
pub struct ThemeChain {
    /// The themes' places in the list, the theme asked for first, each
    /// before the one it extends.
    pub places: Vec<usize>,
    /// Why the chain stopped early, or `None` when it is whole.
    pub fault: Option<ChainFault>,
}

/// The themes that give one part its values (TV-4).
pub struct PartOrder {
    /// The themes' places in the list, the first that counts first.
    pub places: Vec<usize>,
    /// The chain of the theme the part is taken from, if it is taken from
    /// one.
    pub from: Option<ThemeChain>,
    /// The chain of the chosen theme.
    pub chosen: ThemeChain,
}

/// TV-7. The contrast that [`readable`] is asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Contrast {
    /// 3:1, for what is not text (WCAG 2.2 SC 1.4.11), as `Need::NonText`.
    Three,
    /// 4.5:1, for text (SC 1.4.3), as `Need::Text`.
    FourAndAHalf,
    /// 7:1, for text in high contrast (SC 1.4.6).
    Seven,
}

/// TV-6. What is mixed into a colour.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pole {
    /// White, 255 in every channel.
    White,
    /// Black, 0 in every channel.
    Black,
}

/// The id a theme extends, as text.
pub closed spec fn spec_extends(theme: ThemeEntry) -> Option<Seq<char>> {
    match theme.extends {
        Some(id) => Some(id@),
        None => None,
    }
}

/// TV-1. The first place, from `at` on, of a theme with this id that is the
/// user's own (`own`) or bundled.
pub closed spec fn spec_first_of(
    themes: Seq<ThemeEntry>,
    id: Seq<char>,
    own: bool,
    at: int,
) -> Option<usize>
    decreases themes.len() - at,
{
    if at < 0 || at >= themes.len() {
        None
    } else if themes[at].own == own && themes[at].id@ == id {
        Some(at as usize)
    } else {
        spec_first_of(themes, id, own, at + 1)
    }
}

/// TV-1. The theme an id names: the user's own before the bundled one. `by`
/// is the theme whose `extends` holds the id, or `None` for an id that the
/// user's settings name. Only where `by` is the user's own theme with that
/// very id, the id names the bundled one.
pub closed spec fn spec_named(themes: Seq<ThemeEntry>, by: Option<usize>, id: Seq<char>) -> Option<
    usize,
> {
    let itself = by matches Some(place) && themes[place as int].own && themes[place as int].id@
        == id;
    let own = spec_first_of(themes, id, true, 0);
    if own is Some && !itself {
        own
    } else {
        spec_first_of(themes, id, false, 0)
    }
}

/// TV-2 and TV-3. The chain that goes on from the themes `sofar`, the next
/// one named by `next`.
pub closed spec fn spec_chain_on(
    themes: Seq<ThemeEntry>,
    sofar: Seq<usize>,
    next: Option<Seq<char>>,
) -> (Seq<usize>, Option<ChainFault>)
    decreases MAX_CHAIN - sofar.len(),
{
    match next {
        None => (sofar, None),
        Some(id) => {
            let by = if sofar.len() == 0 {
                None
            } else {
                Some(sofar.last())
            };
            match spec_named(themes, by, id) {
                None => (sofar, Some(ChainFault::Missing)),
                Some(place) => if sofar.contains(place) {
                    (sofar, Some(ChainFault::Circle))
                } else if sofar.len() >= MAX_CHAIN {
                    (sofar, Some(ChainFault::TooLong))
                } else {
                    spec_chain_on(themes, sofar.push(place), spec_extends(themes[place as int]))
                },
            }
        },
    }
}

/// TV-2 and TV-3. The chain of the theme an id names in the user's
/// settings, and why it stopped early.
pub closed spec fn spec_chain(themes: Seq<ThemeEntry>, id: Seq<char>) -> (
    Seq<usize>,
    Option<ChainFault>,
) {
    spec_chain_on(themes, Seq::empty(), Some(id))
}

/// TV-1, a second time: whether some theme of this kind has this id.
pub closed spec fn spec_has(themes: Seq<ThemeEntry>, id: Seq<char>, own: bool) -> bool {
    exists|i: int| 0 <= i < themes.len() && (#[trigger] themes[i]).own == own && themes[i].id@ == id
}

/// TV-1, a second time: whether the theme at `place` is the one an id
/// names, said of the themes and not of a search. It has the id, it comes
/// before every other such theme of its kind, and it is the user's own
/// exactly when the user has one and it is not that one that names the id.
pub closed spec fn spec_is_named(
    themes: Seq<ThemeEntry>,
    by: Option<usize>,
    id: Seq<char>,
    place: usize,
) -> bool {
    &&& place < themes.len()
    &&& themes[place as int].id@ == id
    &&& forall|i: int|
        0 <= i < place ==> (#[trigger] themes[i]).id@ != id || themes[i].own
            != themes[place as int].own
    &&& themes[place as int].own <==> spec_has(themes, id, true) && (by matches Some(b)
        ==> !themes[b as int].own || themes[b as int].id@ != id)
}

/// TV-2 and TV-3, a second time: whether `chain` and `fault` are the chain
/// of an id, said link by link.
pub closed spec fn spec_is_chain(
    themes: Seq<ThemeEntry>,
    id: Seq<char>,
    chain: Seq<usize>,
    fault: Option<ChainFault>,
) -> bool {
    // At most eight themes, none twice.
    &&& chain.len() <= 8
    &&& chain.no_duplicates()
    &&& forall|k: int|
        0 <= k < chain.len() ==> #[trigger] chain[k]
            < themes.len()
    // No theme exactly when none has the id.
    &&& chain.len() == 0 <==> !spec_has(themes, id, true) && !spec_has(
        themes,
        id,
        false,
    )
    // The first is the one asked for.
    &&& chain.len() > 0 ==> spec_is_named(
        themes,
        None,
        id,
        chain[0],
    )
    // Each other is the one that the theme before it extends.
    &&& forall|k: int|
        1 <= k < chain.len() ==> (spec_extends(themes[chain[k - 1] as int]) matches Some(named)
            && spec_is_named(
            themes,
            Some(chain[k - 1]),
            named,
            #[trigger] chain[k],
        ))
        // Whole exactly when the last one extends nothing.
    &&& fault is None <==> chain.len() > 0 && spec_extends(
        themes[chain.last() as int],
    ) is None
    // Missing exactly when nothing has the id named next.
    &&& fault == Some(ChainFault::Missing) <==> (chain.len() == 0 || (spec_extends(
        themes[chain.last() as int],
    ) matches Some(named) && !exists|place: usize|
        spec_is_named(
            themes,
            Some(chain.last()),
            named,
            place,
        )))
    // A circle exactly when the theme named next is one of the chain.
    &&& fault == Some(ChainFault::Circle) <==> (chain.len() > 0 && (spec_extends(
        themes[chain.last() as int],
    ) matches Some(named) && exists|k: int|
        0 <= k < chain.len() && spec_is_named(
            themes,
            Some(chain.last()),
            named,
            #[trigger] chain[k],
        )))
    // Too long only after the eighth.
    &&& fault == Some(ChainFault::TooLong) ==> chain.len() == 8
}

/// TV-2. The themes a chain names, and why it stopped, of the exec type.
pub closed spec fn spec_of_chain(chain: ThemeChain) -> (Seq<usize>, Option<ChainFault>) {
    (chain.places@, chain.fault)
}

/// TV-4. A list with only the first of each place that comes up in it more
/// than once.
pub closed spec fn spec_first_times(places: Seq<usize>) -> Seq<usize>
    decreases places.len(),
{
    if places.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_first_times(places.drop_last());
        if before.contains(places.last()) {
            before
        } else {
            before.push(places.last())
        }
    }
}

/// TV-4. The place of Kyubi's own theme as a list: the first bundled theme
/// with its id, and empty when no bundled theme has it. A theme of the
/// user's own with that id is never the one.
pub closed spec fn spec_kyubi(themes: Seq<ThemeEntry>, kyubi: Seq<char>) -> Seq<usize> {
    match spec_first_of(themes, kyubi, false, 0) {
        Some(place) => seq![place],
        None => Seq::empty(),
    }
}

/// TV-4, a second time: whether the theme at `place` is Kyubi's own, said of
/// the themes and not of a search: it is bundled, it has the id, and no
/// bundled theme before it has.
pub closed spec fn spec_is_kyubis(themes: Seq<ThemeEntry>, kyubi: Seq<char>, place: usize) -> bool {
    &&& place < themes.len()
    &&& !themes[place as int].own
    &&& themes[place as int].id@ == kyubi
    &&& forall|i: int| 0 <= i < place ==> (#[trigger] themes[i]).own || themes[i].id@ != kyubi
}

/// TV-4, a second time: `places` without those that `taken` holds.
pub closed spec fn spec_without(places: Seq<usize>, taken: Seq<usize>) -> Seq<usize> {
    places.filter(|place: usize| !taken.contains(place))
}

/// TV-5. Whether the first of the layers from `at` on that sets a key, and
/// what it sets.
pub closed spec fn spec_first_set<T>(layers: Seq<&[Option<T>]>, key: int, at: int) -> Option<T>
    decreases layers.len() - at,
{
    if at < 0 || at >= layers.len() {
        None
    } else if 0 <= key < layers[at]@.len() && layers[at]@[key] is Some {
        layers[at]@[key]
    } else {
        spec_first_set(layers, key, at + 1)
    }
}

/// TV-5, a second time: whether a layer sets a key. A key past the end of
/// its row is one that it does not set.
pub open spec fn spec_sets<T>(row: Seq<Option<T>>, key: int) -> bool {
    0 <= key < row.len() && row[key] is Some
}

/// TV-5. Whether a layer sets each of the first `keys` keys.
pub open spec fn spec_sets_every<T>(row: Seq<Option<T>>, keys: int) -> bool {
    forall|key: int| 0 <= key < keys ==> #[trigger] spec_sets(row, key)
}

/// TV-6. A channel of a colour mixed with white or black, `steps` parts in
/// 255 of it: `(255 - steps) * channel + steps * pole`, over 255, rounded
/// to the nearest whole number. No tie comes up, since 255 is odd.
pub closed spec fn spec_mix_channel(channel: int, pole: Pole, steps: int) -> int {
    let target: int = if pole is White {
        255
    } else {
        0
    };
    ((255 - steps) * channel + steps * target + 127) / 255
}

/// TV-6. A colour mixed with white or black: no step is the colour itself,
/// and 255 steps are white or black.
pub closed spec fn spec_mix(colour: Rgb, pole: Pole, steps: int) -> Rgb {
    Rgb {
        red: spec_mix_channel(colour.red as int, pole, steps) as u8,
        green: spec_mix_channel(colour.green as int, pole, steps) as u8,
        blue: spec_mix_channel(colour.blue as int, pole, steps) as u8,
    }
}

/// TV-7. Ten times the ratio that is asked for.
pub closed spec fn spec_tenfold(need: Contrast) -> int {
    match need {
        Contrast::Three => 30,
        Contrast::FourAndAHalf => 45,
        Contrast::Seven => 70,
    }
}

/// TV-7. Whether two colours have at least the contrast asked for: WCAG's
/// (L1 + 0.05) / (L2 + 0.05), with L1 the luminance of the lighter colour,
/// in integers over HS-7's luminance in hundred-millionths.
pub closed spec fn spec_contrasts(fore: Rgb, back: Rgb, need: Contrast) -> bool {
    let one = spec_luminance(fore) + 5_000_000;
    let other = spec_luminance(back) + 5_000_000;
    if one >= other {
        10 * one >= spec_tenfold(need) * other
    } else {
        10 * other >= spec_tenfold(need) * one
    }
}

/// TV-8. Whether a colour has the contrast asked for on every background.
pub closed spec fn spec_reads_on(fore: Rgb, backs: Seq<Rgb>, need: Contrast) -> bool {
    forall|i: int| 0 <= i < backs.len() ==> spec_contrasts(fore, #[trigger] backs[i], need)
}

/// TV-8. The first mix of at least `steps` steps that has the contrast on
/// every background, white before black.
pub closed spec fn spec_readable_from(
    colour: Rgb,
    backs: Seq<Rgb>,
    need: Contrast,
    steps: int,
) -> Option<Rgb>
    decreases 256 - steps,
{
    if steps < 0 || steps > 255 {
        None
    } else if spec_reads_on(spec_mix(colour, Pole::White, steps), backs, need) {
        Some(spec_mix(colour, Pole::White, steps))
    } else if spec_reads_on(spec_mix(colour, Pole::Black, steps), backs, need) {
        Some(spec_mix(colour, Pole::Black, steps))
    } else {
        spec_readable_from(colour, backs, need, steps + 1)
    }
}

/// TV-8. The colour changed as little as it takes to be read, or `None`.
pub closed spec fn spec_readable(colour: Rgb, backs: Seq<Rgb>, need: Contrast) -> Option<Rgb> {
    spec_readable_from(colour, backs, need, 0)
}

/// TV-10. The colour of a security mark on the surface it is drawn on: in
/// high contrast the readable colour for 7:1 where there is one, and
/// otherwise the readable colour for 4.5:1.
pub closed spec fn spec_mark_colour(colour: Rgb, back: Rgb, high_contrast: bool) -> Rgb {
    let strict = spec_readable(colour, seq![back], Contrast::Seven);
    if high_contrast && strict is Some {
        strict->Some_0
    } else {
        spec_readable(colour, seq![back], Contrast::FourAndAHalf)->Some_0
    }
}

/// TV-10, a second time: what a mark is made to have on a surface. It is
/// 7:1 in high contrast where white or black has that on the surface, and
/// 4.5:1 otherwise. The mark's own colour has no say in it.
pub closed spec fn spec_mark_need(back: Rgb, high_contrast: bool) -> Contrast {
    let white = Rgb { red: 255, green: 255, blue: 255 };
    let black = Rgb { red: 0, green: 0, blue: 0 };
    if high_contrast && (spec_contrasts(white, back, Contrast::Seven) || spec_contrasts(
        black,
        back,
        Contrast::Seven,
    )) {
        Contrast::Seven
    } else {
        Contrast::FourAndAHalf
    }
}

/// TV-2 and TV-3. What holds of a chain while it is walked: the clauses of
/// `spec_is_chain` that say nothing of its end.
#[verifier::opaque]
spec fn spec_links(themes: Seq<ThemeEntry>, id: Seq<char>, chain: Seq<usize>) -> bool {
    &&& chain.len() <= 8
    &&& chain.no_duplicates()
    &&& forall|k: int| 0 <= k < chain.len() ==> #[trigger] chain[k] < themes.len()
    &&& chain.len() > 0 ==> spec_is_named(themes, None, id, chain[0])
    &&& forall|k: int|
        1 <= k < chain.len() ==> (spec_extends(themes[chain[k - 1] as int]) matches Some(named)
            && spec_is_named(themes, Some(chain[k - 1]), named, #[trigger] chain[k]))
}

/// TV-2 and TV-3. The other clauses of `spec_is_chain`, on where the chain
/// ends and why.
spec fn spec_ends(
    themes: Seq<ThemeEntry>,
    id: Seq<char>,
    chain: Seq<usize>,
    fault: Option<ChainFault>,
) -> bool {
    &&& chain.len() == 0 <==> !spec_has(themes, id, true) && !spec_has(themes, id, false)
    &&& fault is None <==> chain.len() > 0 && spec_extends(themes[chain.last() as int]) is None
    &&& fault == Some(ChainFault::Missing) <==> (chain.len() == 0 || (spec_extends(
        themes[chain.last() as int],
    ) matches Some(named) && !exists|place: usize|
        spec_is_named(themes, Some(chain.last()), named, place)))
    &&& fault == Some(ChainFault::Circle) <==> (chain.len() > 0 && (spec_extends(
        themes[chain.last() as int],
    ) matches Some(named) && exists|k: int|
        0 <= k < chain.len() && spec_is_named(
            themes,
            Some(chain.last()),
            named,
            #[trigger] chain[k],
        )))
    &&& fault == Some(ChainFault::TooLong) ==> chain.len() == 8
}

/// The theme that names the next one of a chain (TV-1): its last one, and
/// none before the first.
spec fn spec_by(chain: Seq<usize>) -> Option<usize> {
    if chain.len() == 0 {
        None
    } else {
        Some(chain.last())
    }
}

/// The first theme of its kind with an id (TV-1).
fn first_of(themes: &[ThemeEntry], id: &str, own: bool) -> (r: Option<usize>)
    ensures
        r == spec_first_of(themes@, id@, own, 0),
{
    let mut at = 0;
    while at < themes.len()
        invariant
            at <= themes@.len(),
            spec_first_of(themes@, id@, own, 0) == spec_first_of(themes@, id@, own, at as int),
        decreases themes@.len() - at,
    {
        if themes[at].own == own && same_text(themes[at].id.as_str(), id) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// The theme an id names (TV-1).
fn place_named(themes: &[ThemeEntry], by: Option<usize>, id: &str) -> (r: Option<usize>)
    requires
        by matches Some(place) ==> place < themes@.len(),
    ensures
        r == spec_named(themes@, by, id@),
{
    let itself = match by {
        Some(place) => themes[place].own && same_text(themes[place].id.as_str(), id),
        None => false,
    };
    if !itself {
        let own = first_of(themes, id, true);
        if own.is_some() {
            return own;
        }
    }
    first_of(themes, id, false)
}

/// Whether a place is one of `places`.
fn holds(places: &[usize], place: usize) -> (r: bool)
    ensures
        r == places@.contains(place),
{
    let mut at = 0;
    while at < places.len()
        invariant
            at <= places@.len(),
            forall|i: int| 0 <= i < at ==> places@[i] != place,
        decreases places@.len() - at,
    {
        if places[at] == place {
            return true;
        }
        at += 1;
    }
    false
}

/// Adds a place to `places` where it is new (TV-4).
fn add_one(places: &mut Vec<usize>, place: usize)
    ensures
        final(places)@ == if old(places)@.contains(place) {
            old(places)@
        } else {
            old(places)@.push(place)
        },
{
    if !holds(places, place) {
        places.push(place);
    }
}

/// Adds what is new of `more` to `places` (TV-4). `before` is what
/// `places` was made from.
pub(crate) fn add_new(places: &mut Vec<usize>, more: &[usize], Ghost(before): Ghost<Seq<usize>>)
    requires
        old(places)@ == spec_first_times(before),
    ensures
        final(places)@ == spec_first_times(before + more@),
{
    let mut at = 0;
    while at < more.len()
        invariant
            at <= more@.len(),
            places@ == spec_first_times(before + more@.take(at as int)),
        decreases more@.len() - at,
    {
        proof {
            let so_far = before + more@.take(at as int);
            lemma_first_times_push(so_far, more@[at as int]);
            assert(before + more@.take(at + 1) =~= so_far.push(more@[at as int]));
        }
        add_one(places, more[at]);
        at += 1;
    }
    assert(more@.take(at as int) =~= more@);
}

/// Adds Kyubi's own theme to `places` where it is new (TV-4, TX-4). `before`
/// is what `places` was made from.
pub(crate) fn add_kyubis(
    places: &mut Vec<usize>,
    themes: &[ThemeEntry],
    kyubi: &str,
    Ghost(before): Ghost<Seq<usize>>,
)
    requires
        old(places)@ == spec_first_times(before),
    ensures
        final(places)@ == spec_first_times(before + spec_kyubi(themes@, kyubi@)),
{
    let last = first_of(themes, kyubi, false);
    if let Some(place) = last {
        proof {
            lemma_first_times_push(before, place);
            assert(before + spec_kyubi(themes@, kyubi@) =~= before.push(place));
        }
        add_one(places, place);
    } else {
        assert(before + spec_kyubi(themes@, kyubi@) =~= before);
    }
}

/// A channel mixed with a pole (TV-6).
#[expect(
    clippy::cast_possible_truncation,
    reason = "a mix of two values up to 255 is at most 255 (TV-6)"
)]
fn mix_channel(channel: u8, pole: Pole, steps: u32) -> (r: u8)
    requires
        steps <= 255,
    ensures
        r == spec_mix_channel(channel as int, pole, steps as int),
{
    let target: u32 = match pole {
        Pole::White => 255,
        Pole::Black => 0,
    };
    let channel = u32::from(channel);
    proof {
        lemma_tk6_a_mix_is_the_nearest(channel as int, steps as int);
    }
    (((255 - steps) * channel + steps * target + 127) / 255) as u8
}

/// A colour mixed with a pole (TV-6). See-through surfaces mix with it too
/// (TW-7).
pub(crate) fn mix(colour: Rgb, pole: Pole, steps: u32) -> (r: Rgb)
    requires
        steps <= 255,
    ensures
        r == spec_mix(colour, pole, steps as int),
{
    Rgb {
        red: mix_channel(colour.red, pole, steps),
        green: mix_channel(colour.green, pole, steps),
        blue: mix_channel(colour.blue, pole, steps),
    }
}

/// Whether two colours have the contrast asked for (TV-7). See-through
/// surfaces ask it too (TW-4).
pub(crate) fn contrasts(fore: Rgb, back: Rgb, need: Contrast) -> (r: bool)
    ensures
        r == spec_contrasts(fore, back, need),
{
    let one = luminance(fore) + 5_000_000;
    let other = luminance(back) + 5_000_000;
    let tenfold: u64 = match need {
        Contrast::Three => 30,
        Contrast::FourAndAHalf => 45,
        Contrast::Seven => 70,
    };
    if one >= other {
        10 * one >= tenfold * other
    } else {
        10 * other >= tenfold * one
    }
}

/// Whether a colour has the contrast on every background (TV-8).
fn reads_on(fore: Rgb, backs: &[Rgb], need: Contrast) -> (r: bool)
    ensures
        r == spec_reads_on(fore, backs@, need),
{
    let mut at = 0;
    while at < backs.len()
        invariant
            at <= backs@.len(),
            forall|i: int| 0 <= i < at ==> spec_contrasts(fore, #[trigger] backs@[i], need),
        decreases backs@.len() - at,
    {
        if !contrasts(fore, backs[at], need) {
            return false;
        }
        at += 1;
    }
    true
}

/// Finds the chain of a theme: the theme that `id` names, the one that it
/// extends, and so on.
///
/// - TV-1: an id names the user's own theme before the bundled one, except
///   that inside the user's own theme with that id it names the bundled
///   one.
/// - TV-2: the chain has the places of its themes in `themes`, the one
///   asked for first, and at most eight.
/// - TV-3: it stops early where the theme named next is missing, is in the
///   chain already, or would be the ninth, looked at in that order, and the
///   answer says which. What was found up to there is in the answer.
/// - TV-9: the function has no precondition and never panics.
pub fn theme_chain(themes: &[ThemeEntry], id: &str) -> (r: ThemeChain)
    ensures
        spec_of_chain(r) == spec_chain(themes@, id@),
        // TV-1 to TV-3, a second time, link by link.
        spec_is_chain(themes@, id@, r.places@, r.fault),
{
    let mut places: Vec<usize> = Vec::new();
    let mut named = place_named(themes, None, id);
    let ghost mut next = id@;
    proof {
        reveal(spec_links);
        assert(themes.len() == themes@.len());
    }
    loop
        invariant
            themes@.len() <= usize::MAX,
            spec_links(themes@, id@, places@),
            places@.len() == 0 ==> next == id@,
            places@.len() > 0 ==> spec_extends(themes@[places@.last() as int]) == Some(next),
            named == spec_named(themes@, spec_by(places@), next),
            spec_chain(themes@, id@) == spec_chain_on(themes@, places@, Some(next)),
        decreases MAX_CHAIN - places@.len(),
    {
        proof {
            lemma_chain_stops(themes@, id@, places@, next);
        }
        let Some(place) = named else {
            return ThemeChain { places, fault: Some(ChainFault::Missing) };
        };
        if holds(&places, place) {
            return ThemeChain { places, fault: Some(ChainFault::Circle) };
        }
        if places.len() >= MAX_CHAIN {
            return ThemeChain { places, fault: Some(ChainFault::TooLong) };
        }
        proof {
            lemma_link_added(themes@, id@, places@, next, place);
        }
        places.push(place);
        let Some(extended) = &themes[place].extends else {
            assert(spec_chain_on(themes@, places@, None) == (places@, None::<ChainFault>));
            proof {
                lemma_chain_whole(themes@, id@, places@);
            }
            return ThemeChain { places, fault: None };
        };
        proof {
            next = extended@;
        }
        named = place_named(themes, Some(place), extended.as_str());
    }
}

/// Finds the themes that give one part of the interface its values, in the
/// order in which they count. `from` is the id of the theme that the part is
/// taken from, if it is taken from one, `chosen` the id of the chosen theme,
/// and `kyubi` the id of Kyubi's own theme.
///
/// - TV-4: first the chain of `from`, then the chain of `chosen`, then
///   Kyubi's own theme, each theme only where it comes first. Kyubi's own is
///   the first bundled entry with the id `kyubi`; a theme of the user's own
///   with that id is never taken for it. Where it is in one of the chains, it
///   stands there and not at the end. When no bundled entry has the id,
///   nothing is added: the order is the two chains and may be empty. The
///   answer holds both chains, so that their faults can be told.
/// - TV-9: the function has no precondition and never panics.
pub fn part_order(themes: &[ThemeEntry], from: Option<&str>, chosen: &str, kyubi: &str) -> (r:
    PartOrder)
    ensures
// The two chains, as `theme_chain` answers them.

        r.from is Some <==> from is Some,
        from matches Some(id) ==> spec_of_chain(r.from->Some_0) == spec_chain(themes@, id@),
        spec_of_chain(r.chosen) == spec_chain(themes@, chosen@),
        // TV-4, a part that is not taken from another theme.
        from is None ==> r.places@ == spec_first_times(
            r.chosen.places@ + spec_kyubi(themes@, kyubi@),
        ),
        // TV-4, a part that is.
        from is Some ==> r.places@ == spec_first_times(
            r.from->Some_0.places@ + r.chosen.places@ + spec_kyubi(themes@, kyubi@),
        ),
        // TV-4, a second time: the first chain whole, then what is new of
        // the second, then Kyubi's own theme unless one of them had it, and
        // nothing more when no bundled theme has its id.
        ({
            let first = if from is Some {
                r.from->Some_0.places@
            } else {
                Seq::empty()
            };
            let both = first + spec_without(r.chosen.places@, first);
            &&& !spec_has(themes@, kyubi@, false) ==> r.places@ == both
            &&& forall|place: usize| #[trigger]
                spec_is_kyubis(themes@, kyubi@, place) ==> r.places@ == if both.contains(place) {
                    both
                } else {
                    both.push(place)
                }
        }),
        // TV-4. Every place is one of the list, and none comes twice.
        forall|k: int| 0 <= k < r.places@.len() ==> #[trigger] r.places@[k] < themes@.len(),
        r.places@.no_duplicates(),
        // TV-4. Kyubi's own theme is among them whenever a bundled theme has
        // its id, so the order is then never empty.
        spec_has(themes@, kyubi@, false) ==> exists|k: int|
            0 <= k < r.places@.len() && spec_is_kyubis(themes@, kyubi@, #[trigger] r.places@[k]),
        // TV-4. A theme of the user's own, whatever its id, is among them
        // only because one of the two chains has it.
        forall|k: int|
            0 <= k < r.places@.len() && themes@[(#[trigger] r.places@[k]) as int].own
                ==> r.chosen.places@.contains(r.places@[k]) || (r.from matches Some(chain)
                && chain.places@.contains(r.places@[k])),
{
    let mut places: Vec<usize> = Vec::new();
    let mut taken: Option<ThemeChain> = None;
    let ghost mut first = Seq::<usize>::empty();
    if let Some(id) = from {
        let chain = theme_chain(themes, id);
        add_new(&mut places, chain.places.as_slice(), Ghost(first));
        proof {
            first = chain.places@;
        }
        taken = Some(chain);
    }
    let chosen = theme_chain(themes, chosen);
    add_new(&mut places, chosen.places.as_slice(), Ghost(first));
    let last = first_of(themes, kyubi, false);
    proof {
        assert(themes.len() == themes@.len());
        lemma_order(themes@, first, chosen.places@, kyubi@);
    }
    if let Some(place) = last {
        add_one(&mut places, place);
    }
    PartOrder { places, from: taken, chosen }
}

/// Merges layers of values, the first layer that sets a key winning. Each
/// layer is a row with a place for each key; the answer has `keys` places.
///
/// - TV-5: the value of a key is that of the first layer that sets it, and
///   `None` exactly when no layer does. A row that is too short does not set
///   the keys past its end, and what a row has past `keys` is not read. When
///   any one layer sets every key, every key has a value.
/// - TV-9: the function has no precondition and never panics.
pub fn merge_layers<T: Copy>(layers: &[&[Option<T>]], keys: usize) -> (r: Vec<Option<T>>)
    ensures
        r@.len() == keys,
        forall|key: int| 0 <= key < keys ==> #[trigger] r@[key] == spec_first_set(layers@, key, 0),
        // TV-5, a second time: a value is a layer's, and no layer before
        // that one sets the key.
        forall|key: int|
            0 <= key < keys && #[trigger] r@[key] is Some ==> exists|i: int|
                0 <= i < layers@.len() && spec_sets((#[trigger] layers@[i])@, key) && r@[key]
                    == layers@[i]@[key] && forall|j: int|
                    0 <= j < i ==> !spec_sets((#[trigger] layers@[j])@, key),
        forall|key: int|
            0 <= key < keys && #[trigger] r@[key] is None ==> forall|i: int|
                0 <= i < layers@.len() ==> !spec_sets((#[trigger] layers@[i])@, key),
        // TV-5. One layer that sets every key is enough, wherever it stands.
        (exists|i: int|
            0 <= i < layers@.len() && spec_sets_every((#[trigger] layers@[i])@, keys as int)) ==> (
        forall|key: int| 0 <= key < keys ==> #[trigger] r@[key] is Some),
{
    let mut out: Vec<Option<T>> = Vec::new();
    let mut key = 0;
    while key < keys
        invariant
            key <= keys,
            out@.len() == key,
            forall|k: int| 0 <= k < key ==> #[trigger] out@[k] == spec_first_set(layers@, k, 0),
        decreases keys - key,
    {
        let mut found: Option<T> = None;
        let mut at = 0;
        while at < layers.len() && found.is_none()
            invariant
                at <= layers@.len(),
                spec_first_set(layers@, key as int, 0) == if found is Some {
                    found
                } else {
                    spec_first_set(layers@, key as int, at as int)
                },
            decreases layers@.len() - at,
        {
            let row = layers[at];
            if key < row.len() {
                found = row[key];
            }
            at += 1;
        }
        out.push(found);
        key += 1;
    }
    proof {
        assert forall|k: int| 0 <= k < keys implies spec_first_is(
            layers@,
            k,
            0,
            #[trigger] out@[k],
        ) by {
            lemma_first_set(layers@, k, 0);
        }
    }
    out
}

/// Makes a colour readable: the colour itself where it has the contrast
/// asked for on every background, and otherwise the mix with white or with
/// black that has it after the fewest steps of 1/255.
///
/// - TV-6: a mix is made channel by channel in sRGB, rounded to the nearest.
/// - TV-7: the contrast is WCAG's, over HS-7's luminance.
/// - TV-8: a colour that has the contrast is not changed; with as many steps
///   either way it is white that is mixed in; and the answer is `None`
///   exactly when no mix, white and black themselves included, has the
///   contrast on every background. That does not happen for one background
///   at 3:1 or 4.5:1. Without a background the colour is not changed.
/// - TV-9: the function has no precondition and never panics.
pub fn readable(colour: Rgb, backs: &[Rgb], need: Contrast) -> (r: Option<Rgb>)
    ensures
        r == spec_readable(colour, backs@, need),
        // TV-8, a second time: what is answered can be read, and no mix with
        // fewer steps can, nor the mix with white of as many when it is
        // black that was mixed in.
        r matches Some(found) ==> spec_reads_on(found, backs@, need) && exists|steps: int|
            {
                &&& 0 <= steps <= 255
                &&& found == #[trigger] spec_mix(colour, Pole::White, steps) || (found == spec_mix(
                    colour,
                    Pole::Black,
                    steps,
                ) && !spec_reads_on(spec_mix(colour, Pole::White, steps), backs@, need))
                &&& forall|fewer: int, pole: Pole|
                    0 <= fewer < steps ==> !spec_reads_on(
                        #[trigger] spec_mix(colour, pole, fewer),
                        backs@,
                        need,
                    )
            },
        // TV-8. Nothing exactly when no mix can be read.
        r is None <==> forall|steps: int, pole: Pole|
            0 <= steps <= 255 ==> !spec_reads_on(
                #[trigger] spec_mix(colour, pole, steps),
                backs@,
                need,
            ),
        // TV-8. A colour that has the contrast is not changed.
        spec_reads_on(colour, backs@, need) ==> r == Some(colour),
        // TV-8. One background can always be answered below 7:1.
        backs@.len() <= 1 && !(need is Seven) ==> r is Some,
{
    let mut steps: u32 = 0;
    proof {
        lemma_no_step_is_the_colour(colour);
    }
    while steps <= 255
        invariant
            steps <= 256,
            spec_readable(colour, backs@, need) == spec_readable_from(
                colour,
                backs@,
                need,
                steps as int,
            ),
            forall|fewer: int, pole: Pole|
                0 <= fewer < steps ==> !spec_reads_on(
                    #[trigger] spec_mix(colour, pole, fewer),
                    backs@,
                    need,
                ),
        decreases 256 - steps,
    {
        let light = mix(colour, Pole::White, steps);
        if reads_on(light, backs, need) {
            return Some(light);
        }
        let dark = mix(colour, Pole::Black, steps);
        if reads_on(dark, backs, need) {
            return Some(dark);
        }
        steps += 1;
    }
    proof {
        if backs@.len() <= 1 && !(need is Seven) {
            lemma_the_last_step_reaches(colour, backs@, need);
        }
    }
    None
}

/// Finds the colour in which a security mark is drawn on a surface. `colour`
/// is the mark's colour, `back` the one surface it is drawn on, and
/// `high_contrast` whether the colour scheme in use is one of high contrast.
///
/// - TV-10: the answer is the colour that [`readable`] finds on that surface
///   alone, for 4.5:1, or in high contrast for 7:1 where any mix has that.
///   It always has 4.5:1, since white or black has it on every single
///   colour, so there is always an answer. In high contrast it has 7:1
///   whenever any mix has it, which is where white or black does. A colour
///   that has the contrast is not changed.
/// - TV-9: the function has no precondition and never panics.
pub fn mark_colour(colour: Rgb, back: Rgb, high_contrast: bool) -> (r: Rgb)
    ensures
        r == spec_mark_colour(colour, back, high_contrast),
        // TV-10, a second time: 4.5:1, whatever the colours are.
        spec_contrasts(r, back, Contrast::FourAndAHalf),
        // TV-10. In high contrast 7:1 whenever any mix has it.
        high_contrast && (exists|steps: int, pole: Pole|
            0 <= steps <= 255 && spec_contrasts(
                #[trigger] spec_mix(colour, pole, steps),
                back,
                Contrast::Seven,
            )) ==> spec_contrasts(r, back, Contrast::Seven),
        // TV-10, a second time: and that is exactly where white or black
        // has it.
        high_contrast ==> (spec_contrasts(r, back, Contrast::Seven) <==> spec_mark_need(
            back,
            true,
        ) is Seven),
        // TV-10, a second time: the need said of the surface alone, and the
        // answer the mix that has it after the fewest steps, white before
        // black.
        ({
            let need = spec_mark_need(back, high_contrast);
            &&& spec_contrasts(r, back, need)
            &&& spec_contrasts(colour, back, need) ==> r == colour
            &&& exists|steps: int|
                {
                    &&& 0 <= steps <= 255
                    &&& r == #[trigger] spec_mix(colour, Pole::White, steps) || (r == spec_mix(
                        colour,
                        Pole::Black,
                        steps,
                    ) && !spec_contrasts(spec_mix(colour, Pole::White, steps), back, need))
                    &&& forall|fewer: int, pole: Pole|
                        0 <= fewer < steps ==> !spec_contrasts(
                            #[trigger] spec_mix(colour, pole, fewer),
                            back,
                            need,
                        )
                }
        }),
{
    let backs = [back];
    proof {
        assert(backs@ =~= seq![back]);
        lemma_one_surface(colour, back, Contrast::Seven);
    }
    let strict = if high_contrast {
        readable(colour, &backs, Contrast::Seven)
    } else {
        None
    };
    if let Some(strict) = strict {
        proof {
            lemma_tk7_as_the_theme_check_counts(strict, back);
        }
        return strict;
    }
    match readable(colour, &backs, Contrast::FourAndAHalf) {
        Some(found) => found,
        None => colour,
    }
}

/// TV-1. What the search finds: the first theme of its kind with the id.
proof fn lemma_first_of(themes: Seq<ThemeEntry>, id: Seq<char>, own: bool, at: int)
    requires
        0 <= at <= themes.len() <= usize::MAX,
    ensures
        match spec_first_of(themes, id, own, at) {
            Some(place) => {
                &&& at <= place < themes.len()
                &&& themes[place as int].own == own
                &&& themes[place as int].id@ == id
                &&& forall|i: int|
                    at <= i < place ==> (#[trigger] themes[i]).own != own || themes[i].id@ != id
            },
            None => forall|i: int|
                at <= i < themes.len() ==> (#[trigger] themes[i]).own != own || themes[i].id@ != id,
        },
    decreases themes.len() - at,
{
    if at < themes.len() && !(themes[at].own == own && themes[at].id@ == id) {
        lemma_first_of(themes, id, own, at + 1);
    }
}

/// TV-1. The search and the statement of the theme itself agree, and only
/// one theme is the one named.
proof fn lemma_named(themes: Seq<ThemeEntry>, by: Option<usize>, id: Seq<char>)
    requires
        themes.len() <= usize::MAX,
    ensures
        forall|place: usize| #[trigger]
            spec_is_named(themes, by, id, place) <==> spec_named(themes, by, id) == Some(place),
        by is None && spec_named(themes, by, id) is None ==> !spec_has(themes, id, true)
            && !spec_has(themes, id, false),
        spec_named(themes, by, id) matches Some(place) ==> place < themes.len()
            && themes[place as int].id@ == id,
{
    lemma_first_of(themes, id, true, 0);
    lemma_first_of(themes, id, false, 0);
}

/// TV-2. A chain with the theme that is named next is still one.
proof fn lemma_link_added(
    themes: Seq<ThemeEntry>,
    id: Seq<char>,
    chain: Seq<usize>,
    next: Seq<char>,
    place: usize,
)
    requires
        themes.len() <= usize::MAX,
        spec_links(themes, id, chain),
        chain.len() < 8,
        chain.len() == 0 ==> next == id,
        chain.len() > 0 ==> spec_extends(themes[chain.last() as int]) == Some(next),
        spec_named(themes, spec_by(chain), next) == Some(place),
        !chain.contains(place),
    ensures
        place < themes.len(),
        spec_links(themes, id, chain.push(place)),
{
    reveal(spec_links);
    lemma_named(themes, spec_by(chain), next);
}

/// TV-3. A chain is whole where its last theme extends nothing.
proof fn lemma_chain_whole(themes: Seq<ThemeEntry>, id: Seq<char>, chain: Seq<usize>)
    requires
        spec_links(themes, id, chain),
        chain.len() > 0,
        spec_extends(themes[chain.last() as int]) is None,
    ensures
        spec_is_chain(themes, id, chain, None),
{
    lemma_first_link(themes, id, chain);
    lemma_chain_is(themes, id, chain, None);
}

/// TV-2 and TV-3. The two halves of `spec_is_chain` make it whole.
proof fn lemma_chain_is(
    themes: Seq<ThemeEntry>,
    id: Seq<char>,
    chain: Seq<usize>,
    fault: Option<ChainFault>,
)
    requires
        spec_links(themes, id, chain),
        spec_ends(themes, id, chain, fault),
    ensures
        spec_is_chain(themes, id, chain, fault),
{
    reveal(spec_links);
}

/// TV-2. The first theme of a chain has the id asked for.
proof fn lemma_first_link(themes: Seq<ThemeEntry>, id: Seq<char>, chain: Seq<usize>)
    requires
        spec_links(themes, id, chain),
    ensures
        chain.len() <= 8,
        chain.len() > 0 ==> spec_has(themes, id, true) || spec_has(themes, id, false),
{
    reveal(spec_links);
}

/// TV-3. Where the walk stops, and why, as `spec_is_chain` says it.
proof fn lemma_chain_stops(
    themes: Seq<ThemeEntry>,
    id: Seq<char>,
    chain: Seq<usize>,
    next: Seq<char>,
)
    requires
        themes.len() <= usize::MAX,
        spec_links(themes, id, chain),
        chain.len() == 0 ==> next == id,
        chain.len() > 0 ==> spec_extends(themes[chain.last() as int]) == Some(next),
    ensures
        chain.len() <= 8,
        match spec_named(themes, spec_by(chain), next) {
            None => spec_is_chain(themes, id, chain, Some(ChainFault::Missing)),
            Some(place) => {
                &&& chain.contains(place) ==> spec_is_chain(
                    themes,
                    id,
                    chain,
                    Some(ChainFault::Circle),
                )
                &&& !chain.contains(place) && chain.len() == 8 ==> spec_is_chain(
                    themes,
                    id,
                    chain,
                    Some(ChainFault::TooLong),
                )
            },
        },
{
    lemma_first_link(themes, id, chain);
    let by = spec_by(chain);
    lemma_named(themes, by, next);
    match spec_named(themes, by, next) {
        None => {
            lemma_chain_is(themes, id, chain, Some(ChainFault::Missing));
        },
        Some(place) => {
            if chain.len() > 0 {
                assert(spec_is_named(themes, Some(chain.last()), next, place));
                assert(spec_extends(themes[chain.last() as int])->Some_0 == next);
            }
            if chain.contains(place) {
                lemma_chain_is(themes, id, chain, Some(ChainFault::Circle));
            } else if chain.len() == 8 {
                lemma_chain_is(themes, id, chain, Some(ChainFault::TooLong));
            }
        },
    }
}

/// TV-4. One more place is added where it is new.
pub(crate) proof fn lemma_first_times_push(places: Seq<usize>, place: usize)
    ensures
        spec_first_times(places.push(place)) == if spec_first_times(places).contains(place) {
            spec_first_times(places)
        } else {
            spec_first_times(places).push(place)
        },
{
    assert(places.push(place).drop_last() =~= places);
}

/// TV-4. The places kept are those of the list, and none twice.
pub(crate) proof fn lemma_first_times_keep_all(places: Seq<usize>)
    ensures
        spec_first_times(places).no_duplicates(),
        forall|place: usize| #[trigger]
            spec_first_times(places).contains(place) <==> places.contains(place),
    decreases places.len(),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if places.len() > 0 {
        lemma_first_times_keep_all(places.drop_last());
        assert(places.drop_last().push(places.last()) =~= places);
    }
}

/// TV-4. Of two lists that each hold no place twice, the first stays whole
/// and what is new of the second follows.
proof fn lemma_first_times_of_two(first: Seq<usize>, second: Seq<usize>)
    requires
        first.no_duplicates(),
        second.no_duplicates(),
    ensures
        spec_first_times(first + second) == first + spec_without(second, first),
    decreases first.len() + second.len(),
{
    reveal(Seq::filter);
    if second.len() > 0 {
        let less = second.drop_last();
        lemma_first_times_of_two(first, less);
        lemma_first_times_push(first + less, second.last());
        assert((first + less).push(second.last()) =~= first + second);
        lemma_first_times_keep_all(first + less);
        assert((first + less).contains(second.last()) <==> first.contains(second.last())) by {
            if first.contains(second.last()) {
                let k = first.index_of(second.last());
                assert((first + less)[k] == second.last());
            }
        }
    } else if first.len() > 0 {
        let less = first.drop_last();
        lemma_first_times_of_two(less, second);
    }
}

/// TV-4. What `part_order` answers over the two chains `first` and `chosen`.
proof fn lemma_order(
    themes: Seq<ThemeEntry>,
    first: Seq<usize>,
    chosen: Seq<usize>,
    kyubi: Seq<char>,
)
    requires
        themes.len() <= usize::MAX,
        first.no_duplicates(),
        chosen.no_duplicates(),
        forall|k: int| 0 <= k < first.len() ==> #[trigger] first[k] < themes.len(),
        forall|k: int| 0 <= k < chosen.len() ==> #[trigger] chosen[k] < themes.len(),
    ensures
        ({
            let both = first + spec_without(chosen, first);
            let whole = spec_first_times(first + chosen + spec_kyubi(themes, kyubi));
            &&& spec_first_times(first + chosen) == both
            &&& !spec_has(themes, kyubi, false) ==> whole == both && spec_first_of(
                themes,
                kyubi,
                false,
                0,
            ) is None
            &&& forall|place: usize| #[trigger]
                spec_is_kyubis(themes, kyubi, place) ==> spec_first_of(themes, kyubi, false, 0)
                    == Some(place) && whole == if both.contains(place) {
                    both
                } else {
                    both.push(place)
                }
            &&& spec_first_of(themes, kyubi, false, 0) matches Some(place) ==> spec_is_kyubis(
                themes,
                kyubi,
                place,
            ) && whole.contains(place)
            &&& spec_has(themes, kyubi, false) ==> exists|k: int|
                0 <= k < whole.len() && spec_is_kyubis(themes, kyubi, #[trigger] whole[k])
            &&& whole.no_duplicates()
            &&& forall|k: int| 0 <= k < whole.len() ==> #[trigger] whole[k] < themes.len()
            &&& forall|k: int|
                0 <= k < whole.len() && themes[(#[trigger] whole[k]) as int].own ==> first.contains(
                    whole[k],
                ) || chosen.contains(whole[k])
        }),
{
    let own = spec_kyubi(themes, kyubi);
    let two = first + chosen;
    let whole = spec_first_times(two + own);
    lemma_first_of(themes, kyubi, false, 0);
    lemma_first_times_of_two(first, chosen);
    lemma_first_times_keep_all(two + own);
    if own.len() > 0 {
        lemma_first_times_push(two, own[0]);
        assert(two + own =~= two.push(own[0]));
        assert(whole.contains(own[0]));
    }
    assert forall|k: int| 0 <= k < whole.len() implies #[trigger] whole[k] < themes.len() && (
    themes[whole[k] as int].own ==> first.contains(whole[k]) || chosen.contains(whole[k])) by {
        assert(whole.contains(whole[k]));
    }
}

/// TV-1 and TV-2. What other components need of a chain: its places are of
/// the list, none comes twice, and it has none exactly when no theme has the
/// id.
pub(crate) proof fn lemma_places_of_a_chain(
    themes: Seq<ThemeEntry>,
    id: Seq<char>,
    chain: Seq<usize>,
    fault: Option<ChainFault>,
)
    requires
        spec_is_chain(themes, id, chain, fault),
    ensures
        chain.no_duplicates(),
        forall|k: int| 0 <= k < chain.len() ==> #[trigger] chain[k] < themes.len(),
        chain.len() == 0 <==> !spec_has(themes, id, true) && !spec_has(themes, id, false),
{
}

/// TV-2. What the specification has of a chain is its places and its fault.
pub(crate) proof fn lemma_of_chain(chain: ThemeChain)
    ensures
        spec_of_chain(chain) == (chain.places@, chain.fault),
{
}

/// TV-1 and TV-2. The chain of an id that no theme has is empty.
pub(crate) proof fn lemma_no_chain(themes: Seq<ThemeEntry>, id: Seq<char>)
    requires
        !spec_has(themes, id, true),
        !spec_has(themes, id, false),
    ensures
        spec_chain(themes, id).0.len() == 0,
{
    lemma_not_first(themes, id, true, 0);
    lemma_not_first(themes, id, false, 0);
}

/// TV-1. The search finds nothing where no theme has the id.
proof fn lemma_not_first(themes: Seq<ThemeEntry>, id: Seq<char>, own: bool, at: int)
    requires
        0 <= at,
        !spec_has(themes, id, own),
    ensures
        spec_first_of(themes, id, own, at) is None,
    decreases themes.len() - at,
{
    if at < themes.len() {
        lemma_not_first(themes, id, own, at + 1);
    }
}

/// TV-4. Kyubi's own theme as a list has just the one that is Kyubi's own,
/// and one whenever a bundled theme has the id.
pub(crate) proof fn lemma_kyubis(themes: Seq<ThemeEntry>, kyubi: Seq<char>)
    requires
        themes.len() <= usize::MAX,
    ensures
        forall|place: usize| #[trigger]
            spec_kyubi(themes, kyubi).contains(place) <==> spec_is_kyubis(themes, kyubi, place),
        forall|place: usize| #[trigger]
            spec_is_kyubis(themes, kyubi, place) ==> place < themes.len(),
        spec_has(themes, kyubi, false) ==> spec_kyubi(themes, kyubi).len() > 0,
{
    lemma_first_of(themes, kyubi, false, 0);
    let own = spec_kyubi(themes, kyubi);
    assert forall|place: usize| #[trigger]
        spec_is_kyubis(themes, kyubi, place) implies own.contains(place) by {
        assert(own[0] == place);
    }
}

/// TV-5. Whether `value` is what the first of the layers from `at` on that
/// sets a key gives it, said of the layers and not of a search.
spec fn spec_first_is<T>(layers: Seq<&[Option<T>]>, key: int, at: int, value: Option<T>) -> bool {
    &&& value is Some ==> exists|i: int|
        at <= i < layers.len() && spec_sets((#[trigger] layers[i])@, key) && value
            == layers[i]@[key] && forall|j: int|
            at <= j < i ==> !spec_sets((#[trigger] layers[j])@, key)
    &&& value is None ==> forall|i: int|
        at <= i < layers.len() ==> !spec_sets((#[trigger] layers[i])@, key)
}

/// TV-5. The search finds what the first layer that sets the key gives it.
proof fn lemma_first_set<T>(layers: Seq<&[Option<T>]>, key: int, at: int)
    requires
        0 <= at <= layers.len(),
    ensures
        spec_first_is(layers, key, at, spec_first_set(layers, key, at)),
    decreases layers.len() - at,
{
    if at < layers.len() && !spec_sets(layers[at]@, key) {
        lemma_first_set(layers, key, at + 1);
    }
}

/// TV-6. The mix with its products of two variables written as one.
proof fn lemma_mixes(channel: int)
    ensures
        forall|pole: Pole, steps: int| #[trigger]
            spec_mix_channel(channel, pole, steps) == (255 * channel - channel * steps + (
            if pole is White {
                255 * steps
            } else {
                0
            }) + 127) / 255,
{
    assert forall|pole: Pole, steps: int| #[trigger]
        spec_mix_channel(channel, pole, steps) == (255 * channel - channel * steps + (
        if pole is White {
            255 * steps
        } else {
            0
        }) + 127) / 255 by {
        assert((255 - steps) * channel == 255 * channel - channel * steps) by (nonlinear_arith);
    }
}

/// TV-6. No step is the colour itself, and 255 steps are white or black.
pub(crate) proof fn lemma_no_step_is_the_colour(colour: Rgb)
    ensures
        forall|pole: Pole| #[trigger] spec_mix(colour, pole, 0) == colour,
        spec_mix(colour, Pole::White, 255) == (Rgb { red: 255, green: 255, blue: 255 }),
        spec_mix(colour, Pole::Black, 255) == (Rgb { red: 0, green: 0, blue: 0 }),
{
    lemma_mixes(colour.red as int);
    lemma_mixes(colour.green as int);
    lemma_mixes(colour.blue as int);
}

/// TV-7. The three contrasts with their ratios written out.
pub(crate) proof fn lemma_contrasts_are(fore: Rgb, back: Rgb, need: Contrast)
    ensures
        spec_contrasts(fore, back, need) <==> ({
            let one = spec_luminance(fore) + 5_000_000;
            let other = spec_luminance(back) + 5_000_000;
            match need {
                Contrast::Three => one >= 3 * other || other >= 3 * one,
                Contrast::FourAndAHalf => 2 * one >= 9 * other || 2 * other >= 9 * one,
                Contrast::Seven => one >= 7 * other || other >= 7 * one,
            }
        }),
{
    lemma_hs7_luminance_lies_between_black_and_white(fore);
    lemma_hs7_luminance_lies_between_black_and_white(back);
    let one = spec_luminance(fore) + 5_000_000;
    let other = spec_luminance(back) + 5_000_000;
    let tenfold = match need {
        Contrast::Three => 30int,
        Contrast::FourAndAHalf => 45,
        Contrast::Seven => 70,
    };
    assert(tenfold == spec_tenfold(need));
    match need {
        Contrast::Three => {
            assert(tenfold * one == 30 * one && tenfold * other == 30 * other);
        },
        Contrast::FourAndAHalf => {
            assert(tenfold * one == 45 * one && tenfold * other == 45 * other);
        },
        Contrast::Seven => {
            assert(tenfold * one == 70 * one && tenfold * other == 70 * other);
        },
    }
}

/// TV-7. What has 4.5:1 has 3:1.
proof fn lemma_text_is_enough(fore: Rgb, back: Rgb)
    ensures
        spec_contrasts(fore, back, Contrast::FourAndAHalf) ==> spec_contrasts(
            fore,
            back,
            Contrast::Three,
        ),
{
    lemma_contrasts_are(fore, back, Contrast::Three);
    lemma_contrasts_are(fore, back, Contrast::FourAndAHalf);
    lemma_hs7_luminance_lies_between_black_and_white(fore);
    lemma_hs7_luminance_lies_between_black_and_white(back);
}

/// TV-7. What has a contrast on a colour leaves white or black with it.
proof fn lemma_white_or_black_has_the_most(fore: Rgb, back: Rgb, need: Contrast)
    requires
        spec_contrasts(fore, back, need),
    ensures
        spec_contrasts(Rgb { red: 255, green: 255, blue: 255 }, back, need) || spec_contrasts(
            Rgb { red: 0, green: 0, blue: 0 },
            back,
            need,
        ),
{
    let white = Rgb { red: 255, green: 255, blue: 255 };
    let black = Rgb { red: 0, green: 0, blue: 0 };
    lemma_hs7_luminance_lies_between_black_and_white(fore);
    lemma_contrasts_are(fore, back, need);
    lemma_contrasts_are(white, back, need);
    lemma_contrasts_are(black, back, need);
}

/// TV-8. After 255 steps one background has 4.5:1 with white or with black.
proof fn lemma_the_last_step_reaches(colour: Rgb, backs: Seq<Rgb>, need: Contrast)
    requires
        backs.len() <= 1,
        !(need is Seven),
    ensures
        exists|pole: Pole| spec_reads_on(#[trigger] spec_mix(colour, pole, 255), backs, need),
{
    if backs.len() == 1 {
        lemma_tk10_white_or_black_can_be_read(backs[0]);
        lemma_text_is_enough(spec_mix(colour, Pole::White, 255), backs[0]);
        lemma_text_is_enough(spec_mix(colour, Pole::Black, 255), backs[0]);
    }
    assert(spec_reads_on(spec_mix(colour, Pole::White, 255), backs, need) || spec_reads_on(
        spec_mix(colour, Pole::Black, 255),
        backs,
        need,
    ));
}

/// TV-10. On one surface, being readable is having the contrast with it, and
/// some mix has 7:1 exactly where white or black has.
proof fn lemma_one_surface(colour: Rgb, back: Rgb, need: Contrast)
    ensures
        forall|fore: Rgb| #[trigger]
            spec_reads_on(fore, seq![back], need) <==> spec_contrasts(fore, back, need),
        need is Seven ==> (spec_mark_need(back, true) is Seven <==> exists|steps: int, pole: Pole|
            0 <= steps <= 255 && spec_contrasts(
                #[trigger] spec_mix(colour, pole, steps),
                back,
                need,
            )),
{
    assert forall|fore: Rgb| #[trigger]
        spec_reads_on(fore, seq![back], need) <==> spec_contrasts(fore, back, need) by {
        assert(seq![back][0] == back);
    }
    if need is Seven {
        if spec_mark_need(back, true) is Seven {
            assert(spec_contrasts(spec_mix(colour, Pole::White, 255), back, need) || spec_contrasts(
                spec_mix(colour, Pole::Black, 255),
                back,
                need,
            ));
        }
        assert forall|steps: int, pole: Pole|
            0 <= steps <= 255 && spec_contrasts(
                #[trigger] spec_mix(colour, pole, steps),
                back,
                need,
            ) implies spec_mark_need(back, true) is Seven by {
            lemma_white_or_black_has_the_most(spec_mix(colour, pole, steps), back, need);
        }
    }
}

/// TV-8. Steps at which neither mix can be read are passed over.
/// Strengthened colour schemes use it too (HC-5).
pub(crate) proof fn lemma_steps_passed(
    colour: Rgb,
    backs: Seq<Rgb>,
    need: Contrast,
    from: int,
    to: int,
)
    requires
        0 <= from <= to <= 256,
        forall|steps: int, pole: Pole|
            from <= steps < to ==> !spec_reads_on(
                #[trigger] spec_mix(colour, pole, steps),
                backs,
                need,
            ),
    ensures
        spec_readable_from(colour, backs, need, from) == spec_readable_from(
            colour,
            backs,
            need,
            to,
        ),
    decreases to - from,
{
    if from < to {
        lemma_steps_passed(colour, backs, need, from + 1, to);
    }
}

/// TV-8. What the search for a readable colour is made of, for the one that
/// asks the same of see-through surfaces (TW-7).
pub(crate) proof fn lemma_tk8_a_step_of_the_search(
    colour: Rgb,
    backs: Seq<Rgb>,
    need: Contrast,
    steps: int,
)
    ensures
        spec_readable(colour, backs, need) == spec_readable_from(colour, backs, need, 0),
        spec_readable_from(colour, backs, need, steps) == if steps < 0 || steps > 255 {
            None
        } else if spec_reads_on(spec_mix(colour, Pole::White, steps), backs, need) {
            Some(spec_mix(colour, Pole::White, steps))
        } else if spec_reads_on(spec_mix(colour, Pole::Black, steps), backs, need) {
            Some(spec_mix(colour, Pole::Black, steps))
        } else {
            spec_readable_from(colour, backs, need, steps + 1)
        },
        forall|fore: Rgb| #[trigger]
            spec_reads_on(fore, backs, need) <==> forall|i: int|
                0 <= i < backs.len() ==> spec_contrasts(fore, #[trigger] backs[i], need),
{
}

/// TV-6. A colour is mixed channel by channel, for the modules that mix
/// colours other than greys (HC-1).
pub(crate) proof fn lemma_tk6_a_mix_by_channels(colour: Rgb, pole: Pole, steps: int)
    requires
        0 <= steps <= 255,
    ensures
        spec_mix(colour, pole, steps).red == spec_mix_channel(colour.red as int, pole, steps),
        spec_mix(colour, pole, steps).green == spec_mix_channel(colour.green as int, pole, steps),
        spec_mix(colour, pole, steps).blue == spec_mix_channel(colour.blue as int, pole, steps),
{
    lemma_tk6_a_mix_is_the_nearest(colour.red as int, steps);
    lemma_tk6_a_mix_is_the_nearest(colour.green as int, steps);
    lemma_tk6_a_mix_is_the_nearest(colour.blue as int, steps);
}

/// The grey with one value in all three channels.
pub(crate) open spec fn spec_grey(value: int) -> Rgb {
    Rgb { red: value as u8, green: value as u8, blue: value as u8 }
}

/// TV-6. A grey mixed with white or black is a grey, no darker or no lighter
/// than it was, and which one.
pub(crate) proof fn lemma_tk6_a_grey_stays_a_grey(value: int, pole: Pole, steps: int)
    requires
        0 <= value <= 255,
        0 <= steps <= 255,
    ensures
        spec_mix(spec_grey(value), pole, steps) == spec_grey(spec_mix_channel(value, pole, steps)),
        pole is White ==> value <= spec_mix_channel(value, pole, steps) <= 255,
        pole is Black ==> 0 <= spec_mix_channel(value, pole, steps) <= value,
        spec_mix_channel(value, pole, steps) == ((255 - steps) * value + (if pole is White {
            255 * steps
        } else {
            0
        }) + 127) / 255,
{
    lemma_tk6_a_mix_is_the_nearest(value, steps);
    assert(0 <= (255 - value) * steps && 0 <= value * steps) by (nonlinear_arith)
        requires
            0 <= value <= 255,
            0 <= steps,
    ;
}

/// TV-7. What the contrast of two greys is, over HS-7's linear values.
pub(crate) proof fn lemma_greys_contrast(fore: int, back: int, need: Contrast)
    requires
        0 <= fore <= 255,
        0 <= back <= 255,
    ensures
        spec_contrasts(spec_grey(fore), spec_grey(back), need) <==> ({
            let one = spec_linear(fore) + 500;
            let other = spec_linear(back) + 500;
            match need {
                Contrast::Three => one >= 3 * other || other >= 3 * one,
                Contrast::FourAndAHalf => 2 * one >= 9 * other || 2 * other >= 9 * one,
                Contrast::Seven => one >= 7 * other || other >= 7 * one,
            }
        }),
{
    lemma_contrasts_are(spec_grey(fore), spec_grey(back), need);
    lemma_hs7_the_luminance_of_a_grey(fore as u8);
    lemma_hs7_the_luminance_of_a_grey(back as u8);
}

/// TV-7. A grey between two greys that lack a contrast on a third lacks it
/// too.
pub(crate) proof fn lemma_grey_between(
    darkest: int,
    grey: int,
    lightest: int,
    back: int,
    need: Contrast,
)
    requires
        0 <= darkest <= grey <= lightest <= 255,
        0 <= back <= 255,
        !spec_contrasts(spec_grey(darkest), spec_grey(back), need),
        !spec_contrasts(spec_grey(lightest), spec_grey(back), need),
    ensures
        !spec_contrasts(spec_grey(grey), spec_grey(back), need),
{
    lemma_greys_contrast(darkest, back, need);
    lemma_greys_contrast(grey, back, need);
    lemma_greys_contrast(lightest, back, need);
    lemma_hs7_linear_rises(darkest, grey);
    lemma_hs7_linear_rises(grey, lightest);
}

/// TV-8. The steps up to `to` of a grey on one grey are passed over, when
/// their mixes all lie between two greys that lack the contrast.
proof fn lemma_greys_passed(
    value: int,
    back: int,
    need: Contrast,
    darkest: int,
    lightest: int,
    to: int,
)
    requires
        0 <= value <= 255,
        0 <= back <= 255,
        0 <= darkest <= lightest <= 255,
        0 <= to <= 256,
        !spec_contrasts(spec_grey(darkest), spec_grey(back), need),
        !spec_contrasts(spec_grey(lightest), spec_grey(back), need),
        forall|steps: int, pole: Pole|
            0 <= steps < to ==> darkest <= #[trigger] spec_mix_channel(value, pole, steps)
                <= lightest,
    ensures
        spec_readable(spec_grey(value), seq![spec_grey(back)], need) == spec_readable_from(
            spec_grey(value),
            seq![spec_grey(back)],
            need,
            to,
        ),
{
    let grey = spec_grey(value);
    lemma_one_surface(grey, spec_grey(back), need);
    assert forall|steps: int, pole: Pole| 0 <= steps < to implies !spec_reads_on(
        #[trigger] spec_mix(grey, pole, steps),
        seq![spec_grey(back)],
        need,
    ) by {
        let mixed = spec_mix_channel(value, pole, steps);
        lemma_grey_between(darkest, mixed, lightest, back, need);
    }
    lemma_steps_passed(grey, seq![spec_grey(back)], need, 0, to);
}

/// TV-1 to TV-3. Along themes that each extend the next, with no id twice,
/// a chain goes on one place at a time.
proof fn lemma_line(themes: Seq<ThemeEntry>, from: int, count: int)
    requires
        themes.len() <= usize::MAX,
        0 <= from,
        1 <= count <= 8,
        from + count <= themes.len(),
        forall|i: int, j: int|
            0 <= i < j < themes.len() ==> (#[trigger] themes[i]).id@ != (#[trigger] themes[j]).id@,
        forall|i: int|
            from <= i < from + count - 1 ==> spec_extends(#[trigger] themes[i]) == Some(
                themes[i + 1].id@,
            ),
    ensures
        spec_chain(themes, themes[from].id@) == spec_chain_on(
            themes,
            Seq::new(count as nat, |i: int| (from + i) as usize),
            spec_extends(themes[from + count - 1]),
        ),
    decreases count,
{
    let sofar = Seq::new((count - 1) as nat, |i: int| (from + i) as usize);
    let at = from + count - 1;
    let id = themes[at].id@;
    if count > 1 {
        lemma_line(themes, from, count - 1);
    } else {
        assert(sofar =~= Seq::empty());
    }
    lemma_unique(themes, spec_by(sofar), at);
    assert(sofar.push(at as usize) =~= Seq::new(count as nat, |i: int| (from + i) as usize));
}

/// TV-1. An id that one theme has names that theme in every other one.
proof fn lemma_unique(themes: Seq<ThemeEntry>, by: Option<usize>, at: int)
    requires
        0 <= at < themes.len() <= usize::MAX,
        by matches Some(place) ==> place < themes.len() && place != at,
        forall|i: int, j: int|
            0 <= i < j < themes.len() ==> (#[trigger] themes[i]).id@ != (#[trigger] themes[j]).id@,
    ensures
        spec_named(themes, by, themes[at].id@) == Some(at as usize),
{
    lemma_named(themes, by, themes[at].id@);
    assert(spec_is_named(themes, by, themes[at].id@, at as usize));
}

/// TV-4. One step along a list, in values: the places kept of its first
/// `count` give those of one more.
proof fn lemma_first_times_step(places: Seq<usize>, count: int, kept: Seq<usize>)
    requires
        0 <= count < places.len(),
        spec_first_times(places.take(count)) =~= kept,
    ensures
        spec_first_times(places.take(count + 1)) == if kept.contains(places[count]) {
            kept
        } else {
            kept.push(places[count])
        },
        count + 1 == places.len() ==> places.take(count + 1) == places,
{
    lemma_first_times_push(places.take(count), places[count]);
    assert(places.take(count).push(places[count]) =~= places.take(count + 1));
}

/// TV-1 and TV-3, D881's rule in values: the user's own `x`, a changed copy
/// of the bundled `x` that extends it, is whole and has the bundled one
/// second; the same id inside any other theme names the user's own.
pub proof fn lemma_tk1_a_changed_copy_extends_the_bundled_one(
    themes: Seq<ThemeEntry>,
    x: Seq<char>,
    y: Seq<char>,
)
    requires
        themes.len() == 3,
        x != y,
        // The bundled `x`, the user's own `x`, and a bundled `y`.
        themes[0].id@ == x && !themes[0].own && spec_extends(themes[0]) is None,
        themes[1].id@ == x && themes[1].own && spec_extends(themes[1]) == Some(x),
        themes[2].id@ == y && !themes[2].own && spec_extends(themes[2]) == Some(x),
    ensures
        spec_chain(themes, x) == (seq![1usize, 0usize], None::<ChainFault>),
        spec_chain(themes, y) == (seq![2usize, 1usize, 0usize], None::<ChainFault>),
{
    reveal_with_fuel(spec_chain_on, 4);
    reveal_with_fuel(spec_first_of, 4);
}

/// TV-3, in values: what makes a circle. Two themes that extend each other;
/// the user's own `x` over a bundled `x` that comes back to it through `y`;
/// and the user's own `x` that extends itself with no bundled one, which is
/// no circle: the bundled `x` is missing.
pub proof fn lemma_tk3_circles(themes: Seq<ThemeEntry>, x: Seq<char>, y: Seq<char>)
    requires
        x != y,
        themes.len() >= 2,
    ensures
        themes.len() == 2 && themes[0].id@ == x && spec_extends(themes[0]) == Some(y)
            && themes[1].id@ == y && spec_extends(themes[1]) == Some(x) ==> spec_chain(themes, x)
            == (seq![0usize, 1usize], Some(ChainFault::Circle)) && spec_chain(themes, y) == (
            seq![1usize, 0usize],
            Some(ChainFault::Circle),
        ),
        themes.len() == 3 && themes[0].id@ == x && themes[0].own && spec_extends(themes[0]) == Some(
            x,
        ) && themes[1].id@ == x && !themes[1].own && spec_extends(themes[1]) == Some(y)
            && themes[2].id@ == y && spec_extends(themes[2]) == Some(x) ==> spec_chain(themes, x)
            == (seq![0usize, 1usize, 2usize], Some(ChainFault::Circle)),
        themes.len() == 2 && themes[0].id@ == x && themes[0].own && spec_extends(themes[0]) == Some(
            x,
        ) && themes[1].id@ == y ==> spec_chain(themes, x) == (
            seq![0usize],
            Some(ChainFault::Missing),
        ),
{
    reveal_with_fuel(spec_chain_on, 4);
    reveal_with_fuel(spec_first_of, 4);
    let empty = Seq::<usize>::empty();
    assert(empty.push(1).push(0) =~= seq![1usize, 0usize]);
    assert(empty.push(0).push(1).push(2) =~= seq![0usize, 1usize, 2usize]);
}

/// TV-2 and TV-3, in values: of themes in a line, each extending the next,
/// eight are a whole chain, of nine the ninth is left out, and where the
/// eighth names no theme or an earlier one, that is said and not that the
/// chain is too long.
pub proof fn lemma_tk3_eight_and_no_more(themes: Seq<ThemeEntry>)
    requires
        8 <= themes.len() <= 9,
        forall|i: int, j: int|
            0 <= i < j < themes.len() ==> (#[trigger] themes[i]).id@ != (#[trigger] themes[j]).id@,
        forall|i: int| 0 <= i < 7 ==> spec_extends(#[trigger] themes[i]) == Some(themes[i + 1].id@),
    ensures
        themes.len() == 8 && spec_extends(themes[7]) is None ==> spec_chain(themes, themes[0].id@)
            == (
            seq![0usize, 1usize, 2usize, 3usize, 4usize, 5usize, 6usize, 7usize],
            None::<ChainFault>,
        ),
        themes.len() == 9 && spec_extends(themes[7]) == Some(themes[8].id@) ==> spec_chain(
            themes,
            themes[0].id@,
        ) == (
            seq![0usize, 1usize, 2usize, 3usize, 4usize, 5usize, 6usize, 7usize],
            Some(ChainFault::TooLong),
        ),
        themes.len() == 9 && spec_extends(themes[7]) == Some(themes[8].id@) && spec_extends(
            themes[8],
        ) is None ==> spec_chain(themes, themes[1].id@) == (
            seq![1usize, 2usize, 3usize, 4usize, 5usize, 6usize, 7usize, 8usize],
            None::<ChainFault>,
        ),
        spec_extends(themes[7]) == Some(themes[3].id@) ==> spec_chain(themes, themes[0].id@).1
            == Some(ChainFault::Circle),
        spec_extends(themes[7]) matches Some(gone) && !spec_has(themes, gone, true) && !spec_has(
            themes,
            gone,
            false,
        ) ==> spec_chain(themes, themes[0].id@).1 == Some(ChainFault::Missing),
{
    let first = Seq::new(8, |i: int| (0 + i) as usize);
    lemma_line(themes, 0, 8);
    if let Some(named) = spec_extends(themes[7]) {
        lemma_named(themes, Some(7usize), named);
        if themes.len() == 9 && named == themes[8].id@ {
            lemma_unique(themes, Some(7usize), 8);
            lemma_line(themes, 1, 8);
        }
        if named == themes[3].id@ {
            lemma_unique(themes, Some(7usize), 3);
            assert(first[3] == 3usize);
        }
    }
}

/// TV-4, in values: with Kyubi's theme at 9, a part taken from the chain 4,
/// 2 under the chosen chain 3, 2, 5 counts 4, 2, 3, 5, 9. Where the first
/// chain ends in Kyubi's theme, that stands before the chosen themes, and
/// only there.
pub proof fn lemma_tk4_in_values()
    ensures
        spec_first_times(seq![4usize, 2usize] + seq![3usize, 2usize, 5usize] + seq![9usize])
            == seq![4usize, 2usize, 3usize, 5usize, 9usize],
        spec_first_times(seq![4usize, 9usize] + seq![3usize, 9usize] + seq![9usize]) == seq![
            4usize,
            9usize,
            3usize,
        ],
{
    let one = seq![4usize, 2usize, 3usize, 2usize, 5usize, 9usize];
    let other = seq![4usize, 9usize, 3usize, 9usize, 9usize];
    assert(seq![4usize, 2usize] + seq![3usize, 2usize, 5usize] + seq![9usize] =~= one);
    assert(seq![4usize, 9usize] + seq![3usize, 9usize] + seq![9usize] =~= other);
    lemma_first_times_step(one, 0, seq![]);
    lemma_first_times_step(one, 1, seq![4]);
    lemma_first_times_step(one, 2, seq![4, 2]);
    lemma_first_times_step(one, 3, seq![4, 2, 3]);
    lemma_first_times_step(one, 4, seq![4, 2, 3]);
    lemma_first_times_step(other, 0, seq![]);
    lemma_first_times_step(other, 1, seq![4]);
    lemma_first_times_step(other, 2, seq![4, 9]);
    lemma_first_times_step(other, 3, seq![4, 9, 3]);
}

/// TV-4, in values, D885's two rules. The user's own `kyubi`, which extends
/// the bundled one or nothing, and a bundled `nord`: under `nord` the
/// bundled `kyubi` is the last theme and the user's own is none of them; the
/// user's own, chosen, stands before the bundled one; and without a bundled
/// `kyubi` nothing follows `nord`. And a part taken from a theme that extends
/// `kyubi` has Kyubi's values before the chosen theme's, while one taken from
/// a theme that extends nothing has them after.
pub proof fn lemma_tk4_the_last_theme_is_the_bundled_one(
    themes: Seq<ThemeEntry>,
    kyubi: Seq<char>,
    nord: Seq<char>,
    aizome: Seq<char>,
)
    requires
        kyubi != nord && kyubi != aizome && nord != aizome,
        themes.len() == 4,
        themes[0].id@ == kyubi && themes[0].own,
        themes[1].id@ == nord && !themes[1].own && spec_extends(themes[1]) is None,
        themes[2].id@ == kyubi && spec_extends(themes[2]) is None,
        themes[3].id@ == aizome && !themes[3].own,
    ensures
// The one at 2 is bundled.

        !themes[2].own ==> spec_first_times(spec_chain(themes, nord).0 + spec_kyubi(themes, kyubi))
            == seq![1usize, 2usize],
        !themes[2].own && (spec_extends(themes[0]) is None || spec_extends(themes[0]) == Some(
            kyubi,
        )) ==> spec_first_times(spec_chain(themes, kyubi).0 + spec_kyubi(themes, kyubi)) == seq![
            0usize,
            2usize,
        ],
        // It is the user's own too, so none is.
        themes[2].own ==> spec_first_times(spec_chain(themes, nord).0 + spec_kyubi(themes, kyubi))
            == seq![1usize],
        // A part taken from `aizome` under `nord`.
        !themes[2].own && spec_extends(themes[3]) is None ==> spec_first_times(
            spec_chain(themes, aizome).0 + spec_chain(themes, nord).0 + spec_kyubi(themes, kyubi),
        ) == seq![3usize, 1usize, 2usize],
        // Its `extends = "kyubi"` names the user's own `kyubi`, which here
        // extends the bundled one.
        !themes[2].own && spec_extends(themes[3]) == Some(kyubi) && spec_extends(themes[0]) == Some(
            kyubi,
        ) ==> spec_first_times(
            spec_chain(themes, aizome).0 + spec_chain(themes, nord).0 + spec_kyubi(themes, kyubi),
        ) == seq![3usize, 0usize, 2usize, 1usize],
{
    reveal_with_fuel(spec_chain_on, 4);
    reveal_with_fuel(spec_first_of, 5);
    let empty = Seq::<usize>::empty();
    if themes[2].own {
        lemma_first_times_step(seq![1usize], 0, empty);
    } else {
        let last = seq![2usize];
        let one = seq![1usize, 2usize];
        assert(seq![1usize] + last =~= one);
        lemma_first_times_step(one, 0, empty);
        if spec_extends(themes[0]) is None {
            let two = seq![0usize, 2usize];
            assert(spec_chain(themes, kyubi).0 + last =~= two);
            lemma_first_times_step(two, 0, empty);
        }
        if spec_extends(themes[0]) == Some(kyubi) {
            let three = seq![0usize, 2usize, 2usize];
            assert(seq![0usize, 2usize] + last =~= three);
            lemma_first_times_step(three, 0, empty);
            lemma_first_times_step(three, 1, seq![0usize]);
            lemma_first_times_step(three, 2, seq![0usize, 2usize]);
        }
        if spec_extends(themes[3]) is None {
            let four = seq![3usize, 1usize, 2usize];
            assert(seq![3usize] + seq![1usize] + last =~= four);
            lemma_first_times_step(four, 0, empty);
            lemma_first_times_step(four, 1, seq![3usize]);
        }
        if spec_extends(themes[3]) == Some(kyubi) && spec_extends(themes[0]) == Some(kyubi) {
            let five = seq![3usize, 0usize, 2usize, 1usize, 2usize];
            assert(spec_chain(themes, aizome).0 =~= seq![3usize, 0usize, 2usize]);
            assert(seq![3usize, 0usize, 2usize] + seq![1usize] + last =~= five);
            lemma_first_times_step(five, 0, empty);
            lemma_first_times_step(five, 1, seq![3usize]);
            lemma_first_times_step(five, 2, seq![3usize, 0usize]);
            lemma_first_times_step(five, 3, seq![3usize, 0usize, 2usize]);
            lemma_first_times_step(five, 4, seq![3usize, 0usize, 2usize, 1usize]);
        }
    }
}

/// TV-6, in values: the ends, and the rounding of the first step, of one in
/// the middle and of the last but one.
pub proof fn lemma_tk6_mixes_in_values()
    ensures
        forall|c: int, pole: Pole| 0 <= c <= 255 ==> #[trigger] spec_mix_channel(c, pole, 0) == c,
        forall|c: int|
            0 <= c <= 255 ==> #[trigger] spec_mix_channel(c, Pole::White, 255) == 255
                && spec_mix_channel(c, Pole::Black, 255) == 0,
        // 0 and 1; 254 and 255; 100.61, 200.22 and 99.61, 199.22.
        spec_mix_channel(0, Pole::White, 1) == 1,
        spec_mix_channel(255, Pole::Black, 1) == 254,
        spec_mix_channel(100, Pole::White, 1) == 101,
        spec_mix_channel(200, Pole::White, 1) == 200,
        spec_mix_channel(100, Pole::Black, 1) == 100,
        spec_mix_channel(200, Pole::Black, 1) == 199,
        // 191.75 and 63.75; 254.50 is 254.498.
        spec_mix_channel(128, Pole::White, 128) == 192,
        spec_mix_channel(128, Pole::Black, 128) == 64,
        spec_mix_channel(127, Pole::White, 254) == 254,
        spec_mix_channel(128, Pole::Black, 254) == 1,
{
}

/// TV-6, a second time: a mix is the whole number nearest to the exact
/// value, less than half a step away from it, and a value of a channel.
pub proof fn lemma_tk6_a_mix_is_the_nearest(channel: int, steps: int)
    requires
        0 <= channel <= 255,
        0 <= steps <= 255,
    ensures
        0 <= spec_mix_channel(channel, Pole::White, steps) <= 255,
        0 <= spec_mix_channel(channel, Pole::Black, steps) <= 255,
        -127 <= 255 * spec_mix_channel(channel, Pole::White, steps) - (255 * channel + (255
            - channel) * steps) <= 127,
        -127 <= 255 * spec_mix_channel(channel, Pole::Black, steps) - (255 * channel - channel
            * steps) <= 127,
{
    let part = channel * steps;
    assert((255 - steps) * channel == 255 * channel - part) by (nonlinear_arith)
        requires
            part == channel * steps,
    ;
    assert((255 - channel) * steps == 255 * steps - part) by (nonlinear_arith)
        requires
            part == channel * steps,
    ;
    assert(0 <= part <= 255 * channel && part <= 255 * steps && 255 * channel + 255 * steps - part
        <= 255 * 255) by (nonlinear_arith)
        requires
            part == channel * steps,
            0 <= channel <= 255,
            0 <= steps <= 255,
    ;
}

/// TV-7, a second time: 3:1 and 4.5:1 are what the theme check counts as
/// such (BC-1), so a colour made readable is no finding of it.
pub proof fn lemma_tk7_as_the_theme_check_counts(fore: Rgb, back: Rgb)
    ensures
        spec_contrasts(fore, back, Contrast::Three) <==> spec_meets(fore, back, Need::NonText),
        spec_contrasts(fore, back, Contrast::FourAndAHalf) <==> spec_meets(fore, back, Need::Text),
        // The stricter need includes the others, either way round.
        spec_contrasts(fore, back, Contrast::Seven) ==> spec_contrasts(
            fore,
            back,
            Contrast::FourAndAHalf,
        ),
        forall|need: Contrast| #[trigger]
            spec_contrasts(fore, back, need) == spec_contrasts(back, fore, need),
{
    lemma_bc1_what_a_contrast_is(fore, back, Need::Text);
    lemma_contrasts_are(fore, back, Contrast::Three);
    lemma_contrasts_are(fore, back, Contrast::FourAndAHalf);
    lemma_contrasts_are(fore, back, Contrast::Seven);
}

/// TV-7 and TV-8, in values, the greys known for WCAG's ratios: on white,
/// `#767676` is the lightest grey with 4.5:1, `#595959` with 7:1 and
/// `#949494` with 3:1. So `#888888` stays as it is at 3:1 and becomes the
/// first two at the others; and black on black becomes `#5a5a5a` at 3:1.
pub proof fn lemma_tk8_greys_in_values()
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            let white = grey(255);
            &&& spec_contrasts(grey(0x94), white, Contrast::Three)
            &&& !spec_contrasts(grey(0x95), white, Contrast::Three)
            &&& spec_contrasts(grey(0x76), white, Contrast::FourAndAHalf)
            &&& !spec_contrasts(grey(0x77), white, Contrast::FourAndAHalf)
            &&& spec_contrasts(grey(0x59), white, Contrast::Seven)
            &&& !spec_contrasts(grey(0x5a), white, Contrast::Seven)
            &&& spec_readable(grey(0x88), seq![white], Contrast::Three) == Some(grey(0x88))
            &&& spec_readable(grey(0x88), seq![white], Contrast::FourAndAHalf) == Some(grey(0x76))
            &&& spec_readable(grey(0x88), seq![white], Contrast::Seven) == Some(grey(0x59))
            &&& spec_readable(grey(0), seq![grey(0)], Contrast::Three) == Some(grey(0x5a))
        }),
{
    lemma_hs7_linear_in_values(0x88);
    lemma_hs7_linear_at_wcags_greys();
    lemma_hs7_linear_at_the_marks_greys();
    lemma_greys_contrast(0x94, 255, Contrast::Three);
    lemma_greys_contrast(0x95, 255, Contrast::Three);
    lemma_greys_contrast(0x76, 255, Contrast::FourAndAHalf);
    lemma_greys_contrast(0x77, 255, Contrast::FourAndAHalf);
    lemma_greys_contrast(0x59, 255, Contrast::Seven);
    lemma_greys_contrast(0x5a, 255, Contrast::Seven);
    lemma_greys_contrast(0x88, 255, Contrast::Three);
    lemma_greys_contrast(0x59, 0, Contrast::Three);
    lemma_greys_contrast(0x5a, 0, Contrast::Three);
    // `#888888` on white is its own answer at 3:1, 33 steps give `#767676`
    // and 88 steps `#595959`; 90 steps from black give `#5a5a5a`.
    lemma_greys_passed(0x88, 255, Contrast::FourAndAHalf, 0x77, 255, 33);
    lemma_grey_between(
        0x77,
        spec_mix_channel(0x88, Pole::White, 33),
        255,
        255,
        Contrast::FourAndAHalf,
    );
    lemma_greys_passed(0x88, 255, Contrast::Seven, 0x5a, 255, 88);
    lemma_grey_between(0x5a, spec_mix_channel(0x88, Pole::White, 88), 255, 255, Contrast::Seven);
    lemma_greys_passed(0, 0, Contrast::Three, 0, 0x59, 90);
}

/// TV-8, in values: no colour has 7:1 on white and on black, so the answer
/// is that none can be made, whatever the colour.
pub proof fn lemma_tk8_black_and_white_at_seven(colour: Rgb)
    ensures
        spec_readable(
            colour,
            seq![Rgb { red: 0, green: 0, blue: 0 }, Rgb { red: 255, green: 255, blue: 255 }],
            Contrast::Seven,
        ) is None,
{
    let black = Rgb { red: 0, green: 0, blue: 0 };
    let white = Rgb { red: 255, green: 255, blue: 255 };
    let backs = seq![black, white];
    assert forall|steps: int, pole: Pole| 0 <= steps < 256 implies !spec_reads_on(
        #[trigger] spec_mix(colour, pole, steps),
        backs,
        Contrast::Seven,
    ) by {
        let mixed = spec_mix(colour, pole, steps);
        lemma_hs7_luminance_lies_between_black_and_white(mixed);
    }
    lemma_steps_passed(colour, backs, Contrast::Seven, 0, 256);
}

/// TV-10: white or black has 4.5:1 on every single colour, which is why a
/// mark always has an answer.
pub proof fn lemma_tk10_white_or_black_can_be_read(back: Rgb)
    ensures
        spec_contrasts(Rgb { red: 255, green: 255, blue: 255 }, back, Contrast::FourAndAHalf)
            || spec_contrasts(Rgb { red: 0, green: 0, blue: 0 }, back, Contrast::FourAndAHalf),
{
    lemma_hs7_luminance_lies_between_black_and_white(back);
    lemma_contrasts_are(Rgb { red: 255, green: 255, blue: 255 }, back, Contrast::FourAndAHalf);
    lemma_contrasts_are(Rgb { red: 0, green: 0, blue: 0 }, back, Contrast::FourAndAHalf);
}

/// TV-10, in values, with the greys known for WCAG's ratios. `#888888` on
/// white becomes `#767676`, and in high contrast `#595959`, as `#767676`
/// itself does, though it has 4.5:1. A mark in the
/// colour of its surface, which could not be seen at all: on `#5a5a5a`,
/// where neither white nor black has 7:1, it becomes `#d1d1d1` in high
/// contrast as well; on `#595959`, the lightest grey on which white has 7:1,
/// it becomes white in high contrast; and on `#959595`, the darkest on which
/// black has it, black. White on `#5a5a5a` stays white.
pub proof fn lemma_tk10_marks_in_values()
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            let white = grey(255);
            &&& spec_mark_colour(grey(0x88), white, false) == grey(0x76)
            &&& spec_mark_colour(grey(0x88), white, true) == grey(0x59)
            &&& spec_mark_colour(grey(0x76), white, false) == grey(0x76)
            &&& spec_mark_colour(grey(0x76), white, true) == grey(0x59)
            &&& spec_mark_colour(grey(0x5a), grey(0x5a), false) == grey(0xd1)
            &&& spec_mark_colour(grey(0x5a), grey(0x5a), true) == grey(0xd1)
            &&& spec_mark_colour(grey(0x59), grey(0x59), true) == white
            &&& spec_mark_colour(grey(0x95), grey(0x95), true) == grey(0)
            &&& spec_mark_colour(white, grey(0x5a), true) == white
        }),
{
    lemma_tk8_greys_in_values();
    lemma_hs7_linear_in_values(0x88);
    lemma_hs7_linear_at_wcags_greys();
    lemma_hs7_linear_at_the_marks_greys();
    lemma_greys_contrast(0, 0x5a, Contrast::FourAndAHalf);
    lemma_greys_contrast(0xd0, 0x5a, Contrast::FourAndAHalf);
    lemma_greys_contrast(0xd1, 0x5a, Contrast::FourAndAHalf);
    lemma_greys_contrast(255, 0x5a, Contrast::FourAndAHalf);
    lemma_greys_contrast(0, 0x59, Contrast::Seven);
    lemma_greys_contrast(254, 0x59, Contrast::Seven);
    lemma_greys_contrast(1, 0x95, Contrast::Seven);
    lemma_greys_contrast(0, 0x95, Contrast::Seven);
    // `#767676` on white: its own answer at 4.5:1, 62 steps at 7:1.
    lemma_greys_passed(0x76, 255, Contrast::Seven, 0x5a, 255, 62);
    lemma_grey_between(0x5a, spec_mix_channel(0x76, Pole::White, 62), 255, 255, Contrast::Seven);
    // On `#5a5a5a` nothing has 7:1; 184 steps give `#d1d1d1`.
    lemma_greys_passed(0x5a, 0x5a, Contrast::Seven, 0, 255, 256);
    lemma_greys_passed(0x5a, 0x5a, Contrast::FourAndAHalf, 0, 0xd0, 184);
    lemma_greys_passed(255, 0x5a, Contrast::Seven, 0, 255, 256);
    // The ends, which only the last step reaches.
    lemma_greys_passed(0x59, 0x59, Contrast::Seven, 0, 254, 255);
    lemma_greys_passed(0x95, 0x95, Contrast::Seven, 1, 255, 255);
}

} // verus!
