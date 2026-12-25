// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Theme lookup: which themes give a part of the interface its values, in
//! what order, which value wins, and the nearest colour that can be read.
//!
//! Component 156 of [verification.md](../../../docs/verification.md),
//! properties TK-1 to TK-10, from D881, D883 and D885 and the plan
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
use crate::rich_text::Rgb;
#[cfg(verus_only)]
use crate::rich_text::spec_luminance;
#[cfg(verus_only)]
use crate::theme::{Need, spec_meets};
use vstd::prelude::*;

verus! {

/// TK-2. The most themes a chain has (D881).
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

/// TK-3. Why a chain stopped before it was whole. What was found up to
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

/// A theme with what it extends (TK-2).
pub struct ThemeChain {
    /// The themes' places in the list, the theme asked for first, each
    /// before the one it extends.
    pub places: Vec<usize>,
    /// Why the chain stopped early, or `None` when it is whole.
    pub fault: Option<ChainFault>,
}

/// The themes that give one part its values (TK-4).
pub struct PartOrder {
    /// The themes' places in the list, the first that counts first.
    pub places: Vec<usize>,
    /// The chain of the theme the part is taken from, if it is taken from
    /// one.
    pub from: Option<ThemeChain>,
    /// The chain of the chosen theme.
    pub chosen: ThemeChain,
}

/// TK-7. The contrast that [`readable`] is asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Contrast {
    /// 3:1, for what is not text (WCAG 2.2 SC 1.4.11), as `Need::NonText`.
    Three,
    /// 4.5:1, for text (SC 1.4.3), as `Need::Text`.
    FourAndAHalf,
    /// 7:1, for text in high contrast (SC 1.4.6).
    Seven,
}

/// TK-6. What is mixed into a colour.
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

/// TK-1. The first place, from `at` on, of a theme with this id that is the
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

/// TK-1. The theme an id names: the user's own before the bundled one. `by`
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

/// TK-2 and TK-3. The chain that goes on from the themes `sofar`, the next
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

/// TK-2 and TK-3. The chain of the theme an id names in the user's
/// settings, and why it stopped early.
pub closed spec fn spec_chain(themes: Seq<ThemeEntry>, id: Seq<char>) -> (
    Seq<usize>,
    Option<ChainFault>,
) {
    spec_chain_on(themes, Seq::empty(), Some(id))
}

/// TK-1, a second time: whether some theme of this kind has this id.
pub closed spec fn spec_has(themes: Seq<ThemeEntry>, id: Seq<char>, own: bool) -> bool {
    exists|i: int| 0 <= i < themes.len() && (#[trigger] themes[i]).own == own && themes[i].id@ == id
}

/// TK-1, a second time: whether the theme at `place` is the one an id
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

/// TK-2 and TK-3, a second time: whether `chain` and `fault` are the chain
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

/// TK-2. The themes a chain names, and why it stopped, of the exec type.
pub closed spec fn spec_of_chain(chain: ThemeChain) -> (Seq<usize>, Option<ChainFault>) {
    (chain.places@, chain.fault)
}

/// TK-4. A list with only the first of each place that comes up in it more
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

/// TK-4. The place of Kyubi's own theme as a list: the first bundled theme
/// with its id, and empty when no bundled theme has it. A theme of the
/// user's own with that id is never the one.
pub closed spec fn spec_kyubi(themes: Seq<ThemeEntry>, kyubi: Seq<char>) -> Seq<usize> {
    match spec_first_of(themes, kyubi, false, 0) {
        Some(place) => seq![place],
        None => Seq::empty(),
    }
}

/// TK-4, a second time: whether the theme at `place` is Kyubi's own, said of
/// the themes and not of a search: it is bundled, it has the id, and no
/// bundled theme before it has.
pub closed spec fn spec_is_kyubis(themes: Seq<ThemeEntry>, kyubi: Seq<char>, place: usize) -> bool {
    &&& place < themes.len()
    &&& !themes[place as int].own
    &&& themes[place as int].id@ == kyubi
    &&& forall|i: int| 0 <= i < place ==> (#[trigger] themes[i]).own || themes[i].id@ != kyubi
}

/// TK-4, a second time: `places` without those that `taken` holds.
pub closed spec fn spec_without(places: Seq<usize>, taken: Seq<usize>) -> Seq<usize> {
    places.filter(|place: usize| !taken.contains(place))
}

/// TK-5. Whether the first of the layers from `at` on that sets a key, and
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

/// TK-5, a second time: whether a layer sets a key. A key past the end of
/// its row is one that it does not set.
pub open spec fn spec_sets<T>(row: Seq<Option<T>>, key: int) -> bool {
    0 <= key < row.len() && row[key] is Some
}

/// TK-5. Whether a layer sets each of the first `keys` keys.
pub open spec fn spec_sets_every<T>(row: Seq<Option<T>>, keys: int) -> bool {
    forall|key: int| 0 <= key < keys ==> #[trigger] spec_sets(row, key)
}

/// TK-6. A channel of a colour mixed with white or black, `steps` parts in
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

/// TK-6. A colour mixed with white or black: no step is the colour itself,
/// and 255 steps are white or black.
pub closed spec fn spec_mix(colour: Rgb, pole: Pole, steps: int) -> Rgb {
    Rgb {
        red: spec_mix_channel(colour.red as int, pole, steps) as u8,
        green: spec_mix_channel(colour.green as int, pole, steps) as u8,
        blue: spec_mix_channel(colour.blue as int, pole, steps) as u8,
    }
}

/// TK-7. Ten times the ratio that is asked for.
pub closed spec fn spec_tenfold(need: Contrast) -> int {
    match need {
        Contrast::Three => 30,
        Contrast::FourAndAHalf => 45,
        Contrast::Seven => 70,
    }
}

/// TK-7. Whether two colours have at least the contrast asked for: WCAG's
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

/// TK-8. Whether a colour has the contrast asked for on every background.
pub closed spec fn spec_reads_on(fore: Rgb, backs: Seq<Rgb>, need: Contrast) -> bool {
    forall|i: int| 0 <= i < backs.len() ==> spec_contrasts(fore, #[trigger] backs[i], need)
}

/// TK-8. The first mix of at least `steps` steps that has the contrast on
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

/// TK-8. The colour changed as little as it takes to be read, or `None`.
pub closed spec fn spec_readable(colour: Rgb, backs: Seq<Rgb>, need: Contrast) -> Option<Rgb> {
    spec_readable_from(colour, backs, need, 0)
}

/// TK-10. The colour of a security mark on the surface it is drawn on: in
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

/// TK-10, a second time: what a mark is made to have on a surface. It is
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

/// Finds the chain of a theme: the theme that `id` names, the one that it
/// extends, and so on.
///
/// - TK-1: an id names the user's own theme before the bundled one, except
///   that inside the user's own theme with that id it names the bundled
///   one.
/// - TK-2: the chain has the places of its themes in `themes`, the one
///   asked for first, and at most eight.
/// - TK-3: it stops early where the theme named next is missing, is in the
///   chain already, or would be the ninth, looked at in that order, and the
///   answer says which. What was found up to there is in the answer.
/// - TK-9: the function has no precondition and never panics.
pub fn theme_chain(themes: &[ThemeEntry], id: &str) -> (r: ThemeChain)
    ensures
        spec_of_chain(r) == spec_chain(themes@, id@),
        // TK-1 to TK-3, a second time, link by link.
        spec_is_chain(themes@, id@, r.places@, r.fault),
{
    let _ = (themes, id);
    ThemeChain { places: Vec::new(), fault: Some(ChainFault::Missing) }
}

/// Finds the themes that give one part of the interface its values, in the
/// order in which they count. `from` is the id of the theme that the part is
/// taken from, if it is taken from one, `chosen` the id of the chosen theme,
/// and `kyubi` the id of Kyubi's own theme.
///
/// - TK-4: first the chain of `from`, then the chain of `chosen`, then
///   Kyubi's own theme, each theme only where it comes first. Kyubi's own is
///   the first bundled entry with the id `kyubi`; a theme of the user's own
///   with that id is never taken for it. Where it is in one of the chains, it
///   stands there and not at the end. When no bundled entry has the id,
///   nothing is added: the order is the two chains and may be empty. The
///   answer holds both chains, so that their faults can be told.
/// - TK-9: the function has no precondition and never panics.
pub fn part_order(themes: &[ThemeEntry], from: Option<&str>, chosen: &str, kyubi: &str) -> (r:
    PartOrder)
    ensures
// The two chains, as `theme_chain` answers them.

        r.from is Some <==> from is Some,
        from matches Some(id) ==> spec_of_chain(r.from->Some_0) == spec_chain(themes@, id@),
        spec_of_chain(r.chosen) == spec_chain(themes@, chosen@),
        // TK-4, a part that is not taken from another theme.
        from is None ==> r.places@ == spec_first_times(
            r.chosen.places@ + spec_kyubi(themes@, kyubi@),
        ),
        // TK-4, a part that is.
        from is Some ==> r.places@ == spec_first_times(
            r.from->Some_0.places@ + r.chosen.places@ + spec_kyubi(themes@, kyubi@),
        ),
        // TK-4, a second time: the first chain whole, then what is new of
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
        // TK-4. Every place is one of the list, and none comes twice.
        forall|k: int| 0 <= k < r.places@.len() ==> #[trigger] r.places@[k] < themes@.len(),
        r.places@.no_duplicates(),
        // TK-4. Kyubi's own theme is among them whenever a bundled theme has
        // its id, so the order is then never empty.
        spec_has(themes@, kyubi@, false) ==> exists|k: int|
            0 <= k < r.places@.len() && spec_is_kyubis(themes@, kyubi@, #[trigger] r.places@[k]),
        // TK-4. A theme of the user's own, whatever its id, is among them
        // only because one of the two chains has it.
        forall|k: int|
            0 <= k < r.places@.len() && themes@[(#[trigger] r.places@[k]) as int].own
                ==> r.chosen.places@.contains(r.places@[k]) || (r.from matches Some(chain)
                && chain.places@.contains(r.places@[k])),
{
    let _ = (themes, from, chosen, kyubi);
    PartOrder {
        places: Vec::new(),
        from: None,
        chosen: ThemeChain { places: Vec::new(), fault: Some(ChainFault::Missing) },
    }
}

/// Merges layers of values, the first layer that sets a key winning. Each
/// layer is a row with a place for each key; the answer has `keys` places.
///
/// - TK-5: the value of a key is that of the first layer that sets it, and
///   `None` exactly when no layer does. A row that is too short does not set
///   the keys past its end, and what a row has past `keys` is not read. When
///   any one layer sets every key, every key has a value.
/// - TK-9: the function has no precondition and never panics.
pub fn merge_layers<T: Copy>(layers: &[&[Option<T>]], keys: usize) -> (r: Vec<Option<T>>)
    ensures
        r@.len() == keys,
        forall|key: int| 0 <= key < keys ==> #[trigger] r@[key] == spec_first_set(layers@, key, 0),
        // TK-5, a second time: a value is a layer's, and no layer before
        // that one sets the key.
        forall|key: int|
            0 <= key < keys && #[trigger] r@[key] is Some ==> exists|i: int|
                0 <= i < layers@.len() && spec_sets((#[trigger] layers@[i])@, key) && r@[key]
                    == layers@[i]@[key] && forall|j: int|
                    0 <= j < i ==> !spec_sets((#[trigger] layers@[j])@, key),
        forall|key: int|
            0 <= key < keys && #[trigger] r@[key] is None ==> forall|i: int|
                0 <= i < layers@.len() ==> !spec_sets((#[trigger] layers@[i])@, key),
        // TK-5. One layer that sets every key is enough, wherever it stands.
        (exists|i: int|
            0 <= i < layers@.len() && spec_sets_every((#[trigger] layers@[i])@, keys as int)) ==> (
        forall|key: int| 0 <= key < keys ==> #[trigger] r@[key] is Some),
{
    let _ = (layers, keys);
    Vec::new()
}

/// Makes a colour readable: the colour itself where it has the contrast
/// asked for on every background, and otherwise the mix with white or with
/// black that has it after the fewest steps of 1/255.
///
/// - TK-6: a mix is made channel by channel in sRGB, rounded to the nearest.
/// - TK-7: the contrast is WCAG's, over HS-7's luminance.
/// - TK-8: a colour that has the contrast is not changed; with as many steps
///   either way it is white that is mixed in; and the answer is `None`
///   exactly when no mix, white and black themselves included, has the
///   contrast on every background. That does not happen for one background
///   at 3:1 or 4.5:1. Without a background the colour is not changed.
/// - TK-9: the function has no precondition and never panics.
pub fn readable(colour: Rgb, backs: &[Rgb], need: Contrast) -> (r: Option<Rgb>)
    ensures
        r == spec_readable(colour, backs@, need),
        // TK-8, a second time: what is answered can be read, and no mix with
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
        // TK-8. Nothing exactly when no mix can be read.
        r is None <==> forall|steps: int, pole: Pole|
            0 <= steps <= 255 ==> !spec_reads_on(
                #[trigger] spec_mix(colour, pole, steps),
                backs@,
                need,
            ),
        // TK-8. A colour that has the contrast is not changed.
        spec_reads_on(colour, backs@, need) ==> r == Some(colour),
        // TK-8. One background can always be answered below 7:1.
        backs@.len() <= 1 && !(need is Seven) ==> r is Some,
{
    let _ = (colour, backs, need);
    None
}

/// Finds the colour in which a security mark is drawn on a surface. `colour`
/// is the mark's colour, `back` the one surface it is drawn on, and
/// `high_contrast` whether the colour scheme in use is one of high contrast.
///
/// - TK-10: the answer is the colour that [`readable`] finds on that surface
///   alone, for 4.5:1, or in high contrast for 7:1 where any mix has that.
///   It always has 4.5:1, since white or black has it on every single
///   colour, so there is always an answer. In high contrast it has 7:1
///   whenever any mix has it, which is where white or black does. A colour
///   that has the contrast is not changed.
/// - TK-9: the function has no precondition and never panics.
pub fn mark_colour(colour: Rgb, back: Rgb, high_contrast: bool) -> (r: Rgb)
    ensures
        r == spec_mark_colour(colour, back, high_contrast),
        // TK-10, a second time: 4.5:1, whatever the colours are.
        spec_contrasts(r, back, Contrast::FourAndAHalf),
        // TK-10. In high contrast 7:1 whenever any mix has it.
        high_contrast && (exists|steps: int, pole: Pole|
            0 <= steps <= 255 && spec_contrasts(
                #[trigger] spec_mix(colour, pole, steps),
                back,
                Contrast::Seven,
            )) ==> spec_contrasts(r, back, Contrast::Seven),
        // TK-10, a second time: and that is exactly where white or black
        // has it.
        high_contrast ==> (spec_contrasts(r, back, Contrast::Seven) <==> spec_mark_need(
            back,
            true,
        ) is Seven),
        // TK-10, a second time: the need said of the surface alone, and the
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
    let _ = (back, high_contrast);
    colour
}

/// TK-1 and TK-3, D881's rule in values: the user's own `x`, a changed copy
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
}

/// TK-3, in values: what makes a circle. Two themes that extend each other;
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
}

/// TK-2 and TK-3, in values: of themes in a line, each extending the next,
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
}

/// TK-4, in values: with Kyubi's theme at 9, a part taken from the chain 4,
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
}

/// TK-4, in values, D885's two rules. The user's own `kyubi`, which extends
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
}

/// TK-6, in values: the ends, and the rounding of the first step, of one in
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

/// TK-6, a second time: a mix is the whole number nearest to the exact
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
}

/// TK-7, a second time: 3:1 and 4.5:1 are what the theme check counts as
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
}

/// TK-7 and TK-8, in values, the greys known for WCAG's ratios: on white,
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
}

/// TK-8, in values: no colour has 7:1 on white and on black, so the answer
/// is that none can be made, whatever the colour.
pub proof fn lemma_tk8_black_and_white_at_seven(colour: Rgb)
    ensures
        spec_readable(
            colour,
            seq![Rgb { red: 0, green: 0, blue: 0 }, Rgb { red: 255, green: 255, blue: 255 }],
            Contrast::Seven,
        ) is None,
{
}

/// TK-10: white or black has 4.5:1 on every single colour, which is why a
/// mark always has an answer.
pub proof fn lemma_tk10_white_or_black_can_be_read(back: Rgb)
    ensures
        spec_contrasts(Rgb { red: 255, green: 255, blue: 255 }, back, Contrast::FourAndAHalf)
            || spec_contrasts(Rgb { red: 0, green: 0, blue: 0 }, back, Contrast::FourAndAHalf),
{
}

/// TK-10, in values, with the greys known for WCAG's ratios. `#888888` on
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
}

} // verus!
