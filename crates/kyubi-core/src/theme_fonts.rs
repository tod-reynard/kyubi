// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Fonts a theme brings: which files may be one font, what is done about a font
//! before and after the user was asked about it, and which font a name means.
//!
//! Component 173 of [verification.md](../../../docs/verification.md),
//! properties FT-1 to FT-6, from D1006, with D1005, D888 and D881. The shell
//! reads the files of a theme's folder, hashes and cleans them and hands them to
//! the system. It asks [`which_font`] what a name in the settings means,
//! [`one_font`] whether a folder's files are looked at any further, and
//! [`font_step`] what to do about them next.
use crate::decoding::MOST_TO_CLEAN_BYTES;
use vstd::prelude::*;

verus! {

/// FT-1. The most files that make one font (D1006). Four weights, upright and
/// slanted, are eight.
pub const MOST_FONT_FILES: usize = 16;

/// FT-1. The most bytes that all files of one font have together: 64 MiB
/// (D1006).
pub const MOST_FONT_BYTES: u64 = 64 * 1024 * 1024;

/// What the user said about exactly these files.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The font may be used.
    Yes,
    /// It may not.
    No,
}

/// How far a font is on its way through the cleaner, all its files taken
/// together.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cleaning {
    /// Its files were not handed to the cleaner.
    NotYet,
    /// The cleaner has them, or is being waited for since none starts.
    Underway,
    /// Every file is cleaned.
    Ready,
    /// The cleaner takes no such files, or none started for a while. It isn't
    /// asked again before the themes are read anew.
    Refused,
}

/// What is done about a font that a theme brings. Text is drawn in Kyubi's own
/// font with every step but [`FontStep::Draw`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FontStep {
    /// Ask the user whether these files may be used.
    Ask,
    /// Hand the files to the cleaner.
    Clean,
    /// Wait for the cleaner.
    Wait,
    /// Draw in the font. What the cleaner made of it is handed to the system for
    /// that, where that was not done yet.
    Draw,
    /// Stay with Kyubi's own font, as the user said. Nothing is wrong, and
    /// nothing is said.
    KeepOwn,
    /// Stay with Kyubi's own font, and say that this one can't be used.
    Unusable,
}

/// Where a font of one name is to be found.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FontPlaces {
    /// Whether a theme that the fonts are taken from has a folder of that name.
    pub theme: bool,
    /// Whether Kyubi brings a font of that name.
    pub kyubi: bool,
    /// Whether the system has one.
    pub system: bool,
}

/// Whose font a name means.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FontSource {
    /// The one in a theme's folder.
    Theme,
    /// The one that Kyubi brings.
    Kyubi,
    /// The one that the system has.
    System,
}

/// FT-1. How many bytes files of these sizes have together.
pub open spec fn spec_total(sizes: Seq<u64>) -> int
    decreases sizes.len(),
{
    if sizes.len() == 0 {
        0
    } else {
        spec_total(sizes.drop_last()) + sizes.last()
    }
}

/// FT-1. Whether files of these sizes may be one font: there are some and not too
/// many, the cleaner takes each, and all together are not too large.
pub closed spec fn spec_one_font(sizes: Seq<u64>) -> bool {
    &&& 0 < sizes.len() <= MOST_FONT_FILES
    &&& forall|i: int| 0 <= i < sizes.len() ==> #[trigger] sizes[i] <= MOST_TO_CLEAN_BYTES
    &&& spec_total(sizes) <= MOST_FONT_BYTES
}

/// FT-2 to FT-4. What is done about a font: the answer decides, and how far the
/// font is counts only after a yes.
pub closed spec fn spec_font_step(answer: Option<Answer>, cleaning: Cleaning) -> FontStep {
    match answer {
        None => FontStep::Ask,
        Some(Answer::No) => FontStep::KeepOwn,
        Some(Answer::Yes) => match cleaning {
            Cleaning::NotYet => FontStep::Clean,
            Cleaning::Underway => FontStep::Wait,
            Cleaning::Ready => FontStep::Draw,
            Cleaning::Refused => FontStep::Unusable,
        },
    }
}

/// FT-5. The first place that has the font: a theme, then Kyubi, then the system.
pub closed spec fn spec_which_font(places: FontPlaces) -> Option<FontSource> {
    if places.theme {
        Some(FontSource::Theme)
    } else if places.kyubi {
        Some(FontSource::Kyubi)
    } else if places.system {
        Some(FontSource::System)
    } else {
        None
    }
}

/// Decides whether files of these `sizes`, in bytes, may be one font. A folder
/// whose files may not is a fault: the user isn't asked about it, and none of its
/// files goes to the cleaner.
///
/// - FT-1: they may exactly when there are 1 to [`MOST_FONT_FILES`] of them, each
///   has at most [`MOST_TO_CLEAN_BYTES`] and all together have at most
///   [`MOST_FONT_BYTES`].
/// - FT-6: no precondition, never panics, and no sum overflows, whatever the
///   sizes.
pub fn one_font(sizes: &[u64]) -> (fits: bool)
    ensures
        fits == spec_one_font(sizes@),
        // FT-1. In literal terms.
        fits <==> {
            &&& 1 <= sizes@.len() <= 16
            &&& forall|i: int| 0 <= i < sizes@.len() ==> #[trigger] sizes@[i] <= 33_554_432
            &&& spec_total(sizes@) <= 67_108_864
        },
{
    if sizes.is_empty() || sizes.len() > MOST_FONT_FILES {
        return false;
    }
    let mut left = MOST_FONT_BYTES;
    let mut at: usize = 0;
    while at < sizes.len()
        invariant
            0 < sizes@.len() <= MOST_FONT_FILES,
            at <= sizes@.len(),
            forall|i: int| 0 <= i < at ==> #[trigger] sizes@[i] <= MOST_TO_CLEAN_BYTES,
            spec_total(sizes@.take(at as int)) + left == MOST_FONT_BYTES,
        decreases sizes@.len() - at,
    {
        let size = sizes[at];
        proof {
            assert(sizes@.take(at + 1).drop_last() =~= sizes@.take(at as int));
        }
        if size > MOST_TO_CLEAN_BYTES || size > left {
            proof {
                lemma_part_of_total(sizes@, at + 1);
            }
            return false;
        }
        left -= size;
        at += 1;
    }
    proof {
        assert(sizes@.take(at as int) =~= sizes@);
    }
    true
}

/// Decides what is done about a font that a theme brings. `answer` is what the
/// user said about exactly these files, if anything, and `cleaning` how far they
/// are.
///
/// - FT-2: files go to the cleaner, and the font is drawn or handed to the system,
///   only after a yes that still stands, whatever `cleaning` is.
/// - FT-3: the user is asked exactly when there is no answer. After a no nothing is
///   asked, done or said.
/// - FT-4: after a yes the files go to the cleaner once, the font is waited for,
///   and it is drawn once it is ready. That it can't be used is said exactly when
///   the user said yes and the cleaner refused it.
/// - FT-6: no precondition, never panics.
pub fn font_step(answer: Option<Answer>, cleaning: Cleaning) -> (r: FontStep)
    ensures
        r == spec_font_step(answer, cleaning),
        // FT-2. Nothing without a yes.
        r is Clean || r is Draw ==> answer == Some(Answer::Yes),
        // FT-3. By what is done.
        r is Ask <==> answer is None,
        r is KeepOwn <==> answer == Some(Answer::No),
        // FT-4. By what is done.
        r is Clean <==> answer == Some(Answer::Yes) && cleaning is NotYet,
        r is Wait <==> answer == Some(Answer::Yes) && cleaning is Underway,
        r is Draw <==> answer == Some(Answer::Yes) && cleaning is Ready,
        r is Unusable <==> answer == Some(Answer::Yes) && cleaning is Refused,
{
    match answer {
        None => FontStep::Ask,
        Some(Answer::No) => FontStep::KeepOwn,
        Some(Answer::Yes) => match cleaning {
            Cleaning::NotYet => FontStep::Clean,
            Cleaning::Underway => FontStep::Wait,
            Cleaning::Ready => FontStep::Draw,
            Cleaning::Refused => FontStep::Unusable,
        },
    }
}

/// Decides which font a name in the settings means, from the places that have one
/// of that name.
///
/// - FT-5: a theme's folder comes before Kyubi's own font, and that before one the
///   system has. There is none exactly when no place has it. A later place doesn't
///   change what an earlier one settles, so it need not be looked in.
/// - FT-6: no precondition, never panics.
pub fn which_font(places: FontPlaces) -> (r: Option<FontSource>)
    ensures
        r == spec_which_font(places),
        // FT-5. By the answer.
        r == Some(FontSource::Theme) <==> places.theme,
        r == Some(FontSource::Kyubi) <==> !places.theme && places.kyubi,
        r == Some(FontSource::System) <==> !places.theme && !places.kyubi && places.system,
        r is None <==> !places.theme && !places.kyubi && !places.system,
{
    if places.theme {
        Some(FontSource::Theme)
    } else if places.kyubi {
        Some(FontSource::Kyubi)
    } else if places.system {
        Some(FontSource::System)
    } else {
        None
    }
}

/// FT-1. Folders, in values: none, one and sixteen files and one more, a file at the
/// cleaner's limit and over it, and sums at the limit, over it, and over what a
/// number of 64 bits holds.
pub proof fn lemma_ft1_folders_in_values()
    ensures
        !spec_one_font(seq![]),
        spec_one_font(seq![0]),
        spec_one_font(seq![33_554_432]),
        !spec_one_font(seq![33_554_433]),
        !spec_one_font(seq![1, 33_554_433]),
        !spec_one_font(seq![33_554_433, 1]),
        spec_one_font(seq![33_554_432, 33_554_432]),
        !spec_one_font(seq![33_554_432, 33_554_432, 1]),
        !spec_one_font(seq![1, 33_554_432, 33_554_432]),
        spec_one_font(seq![22_369_621, 22_369_621, 22_369_622]),
        !spec_one_font(seq![22_369_621, 22_369_622, 22_369_622]),
        !spec_one_font(seq![u64::MAX, 1]),
        spec_one_font(Seq::new(16, |i: int| 4_194_304u64)),
        !spec_one_font(Seq::new(16, |i: int| 4_194_305u64)),
        !spec_one_font(Seq::new(17, |i: int| 1u64)),
{
    reveal_with_fuel(spec_total, 4);
    lemma_total_of_equal(Seq::new(16, |i: int| 4_194_304u64), 4_194_304);
    lemma_total_of_equal(Seq::new(16, |i: int| 4_194_305u64), 4_194_305);
}

/// FT-1. The order of the files doesn't count, since systems list a folder in
/// different ones: what is behind any place may as well stand before it.
pub proof fn lemma_ft1_the_order_does_not_count(first: Seq<u64>, second: Seq<u64>)
    ensures
        spec_one_font(first + second) == spec_one_font(second + first),
{
    lemma_total_of_two(first, second);
    lemma_total_of_two(second, first);
    assert forall|a: Seq<u64>, b: Seq<u64>| #[trigger] spec_one_font(a + b) implies forall|i: int|
        0 <= i < (b + a).len() ==> #[trigger] (b + a)[i] <= MOST_TO_CLEAN_BYTES by {
        assert forall|i: int| 0 <= i < (b + a).len() implies #[trigger] (b + a)[i]
            <= MOST_TO_CLEAN_BYTES by {
            if i < b.len() {
                assert((a + b)[a.len() + i] == b[i]);
            } else {
                assert((a + b)[i - b.len()] == a[i - b.len()]);
            }
        }
    }
}

/// FT-2 to FT-4. Every case, by what goes in. The lines on a font that is ready,
/// or that the cleaner has, without a yes are a yes that was taken back.
pub proof fn lemma_ft2_to_ft4_every_case()
    ensures
        spec_font_step(None, Cleaning::NotYet) == FontStep::Ask,
        spec_font_step(None, Cleaning::Underway) == FontStep::Ask,
        spec_font_step(None, Cleaning::Ready) == FontStep::Ask,
        spec_font_step(None, Cleaning::Refused) == FontStep::Ask,
        spec_font_step(Some(Answer::No), Cleaning::NotYet) == FontStep::KeepOwn,
        spec_font_step(Some(Answer::No), Cleaning::Underway) == FontStep::KeepOwn,
        spec_font_step(Some(Answer::No), Cleaning::Ready) == FontStep::KeepOwn,
        spec_font_step(Some(Answer::No), Cleaning::Refused) == FontStep::KeepOwn,
        spec_font_step(Some(Answer::Yes), Cleaning::NotYet) == FontStep::Clean,
        spec_font_step(Some(Answer::Yes), Cleaning::Underway) == FontStep::Wait,
        spec_font_step(Some(Answer::Yes), Cleaning::Ready) == FontStep::Draw,
        spec_font_step(Some(Answer::Yes), Cleaning::Refused) == FontStep::Unusable,
{
}

/// FT-5. A place more never takes the font from an earlier one, and the answer is
/// always a place that has it.
pub proof fn lemma_ft5_an_earlier_place_settles_it(kyubi: bool, system: bool)
    ensures
        spec_which_font(FontPlaces { theme: true, kyubi, system }) == Some(FontSource::Theme),
        spec_which_font(FontPlaces { theme: false, kyubi: true, system }) == Some(
            FontSource::Kyubi,
        ),
        spec_which_font(FontPlaces { theme: false, kyubi: false, system: true }) == Some(
            FontSource::System,
        ),
        spec_which_font(FontPlaces { theme: false, kyubi: false, system: false }) is None,
{
}

/// FT-1. The total of two lists, one behind the other.
proof fn lemma_total_of_two(first: Seq<u64>, second: Seq<u64>)
    ensures
        spec_total(first + second) == spec_total(first) + spec_total(second),
    decreases second.len(),
{
    if second.len() > 0 {
        lemma_total_of_two(first, second.drop_last());
        assert((first + second).drop_last() =~= first + second.drop_last());
    }
}

/// FT-1. The first `count` files have no more bytes than all of them.
proof fn lemma_part_of_total(sizes: Seq<u64>, count: int)
    requires
        0 <= count <= sizes.len(),
    ensures
        spec_total(sizes.take(count)) <= spec_total(sizes),
    decreases sizes.len() - count,
{
    if count < sizes.len() {
        lemma_part_of_total(sizes, count + 1);
        assert(sizes.take(count + 1).drop_last() =~= sizes.take(count));
    } else {
        assert(sizes.take(count) =~= sizes);
    }
}

/// FT-1. The total of files that all have one size.
proof fn lemma_total_of_equal(sizes: Seq<u64>, size: u64)
    requires
        forall|i: int| 0 <= i < sizes.len() ==> #[trigger] sizes[i] == size,
    ensures
        spec_total(sizes) == sizes.len() * size,
    decreases sizes.len(),
{
    if sizes.len() > 0 {
        lemma_total_of_equal(sizes.drop_last(), size);
        assert(sizes.len() * size == (sizes.len() - 1) * size + size) by (nonlinear_arith);
    }
}

} // verus!
