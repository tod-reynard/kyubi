// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Theme contrast: which of a theme's colours do not reach the contrast the
//! design asks of them.
//! Also which of its hashed colours a sender, a room or a space gets.
//!
//! Component 37 of [verification.md](../../../docs/verification.md),
//! properties BC-1 to BC-5
//! ([ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#theme-files-and-tokens)).
//! The theme validator converts a theme's tokens to [`ThemeColours`] and
//! calls [`contrast_findings`] when the theme loads, and in a test for the
//! built-in themes. Each finding is a diagnostic; the theme still loads.
//!
//! The pairs checked are the design's: the text tokens on each surface at
//! 4.5:1 (WCAG 2.2 SC 1.4.3), and the focus ring, the border, the accent and
//! the account colours on each surface at 3:1 (SC 1.4.11), with the hint
//! labels' text on their own background. The luminance of a colour is the
//! rich-text sanitizer's (HS-7), from its integer table, so nothing here is
//! floating point.
//!
//! Component 42, properties UC-1 to UC-6: [`user_colour`] picks the colour a
//! sender's name and fallback avatar take from a theme's `hashed_colors`
//! (`user_colors` until D106, which gave it rooms' and spaces' fallback
//! avatars too), the one whose hue is nearest to the hue the seed asks for
//! ([ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#hashed-colours)).
//! Hues are in hundredths of a degree, and again nothing is floating point.
use crate::rich_text::{Rgb, luminance};
#[cfg(verus_only)]
use crate::rich_text::{spec_contrast_ok, spec_luminance};
#[cfg(verus_only)]
use vstd::arithmetic::div_mod::{
    lemma_fundamental_div_mod, lemma_fundamental_div_mod_converse, lemma_mod_bound,
};
use vstd::prelude::*;

verus! {

/// BC-1. Whether two colours have at least the contrast a need asks for:
/// WCAG's (L1 + 0.05) / (L2 + 0.05), with L1 the luminance of the lighter
/// colour, is at least 4.5 for text and at least 3 for what is not text.
/// Computed in integers over HS-7's luminance in hundred-millionths:
/// 2 (L1 + 0.05) >= 9 (L2 + 0.05), and L1 + 0.05 >= 3 (L2 + 0.05).
pub closed spec fn spec_meets(fore: Rgb, back: Rgb, need: Need) -> bool {
    let a = spec_luminance(fore);
    let b = spec_luminance(back);
    let lighter = if a >= b {
        a
    } else {
        b
    };
    let darker = if a >= b {
        b
    } else {
        a
    };
    match need {
        Need::Text => 2 * (lighter + 5_000_000) >= 9 * (darker + 5_000_000),
        Need::NonText => lighter + 5_000_000 >= 3 * (darker + 5_000_000),
    }
}

/// BC-2. Whether a token is one of the four surfaces text and indicators
/// are drawn on.
pub closed spec fn spec_surface(token: Token) -> bool {
    token is Background || token is Surface || token is SurfaceRaised || token is Overlay
}

/// BC-2. Whether a token is one of the four colours of text.
pub closed spec fn spec_text_token(token: Token) -> bool {
    token is Text || token is TextMuted || token is TextDisabled || token is Link
}

/// BC-2. Whether a token is one the design asks 3:1 of: the focus ring, the
/// border, the accent, or one of the `accounts` account colours the theme
/// gives.
pub closed spec fn spec_indicator(token: Token, accounts: int) -> bool {
    token is FocusRing || token is Border || token is Accent || (token matches Token::Account(
        position,
    ) && position < accounts)
}

/// BC-2. Whether a pair of tokens is checked at a need, in a theme with
/// `accounts` account colours: a text token on a surface as text, an
/// indicator on a surface as what is not text, and the hint labels' text on
/// their background as text.
pub closed spec fn spec_checked(accounts: int, finding: ContrastFinding) -> bool {
    ||| spec_surface(finding.back) && spec_text_token(finding.fore) && finding.need is Text
    ||| spec_surface(finding.back) && spec_indicator(finding.fore, accounts)
        && finding.need is NonText
    ||| finding.fore is HintLabelText && finding.back is HintLabelBackground && finding.need is Text
}

/// The colour a theme gives a token. An account colour the theme does not
/// have is never read (BC-2).
pub closed spec fn spec_colour(theme: ThemeColours, token: Token) -> Rgb {
    match token {
        Token::Background => theme.background,
        Token::Surface => theme.surface,
        Token::SurfaceRaised => theme.surface_raised,
        Token::Overlay => theme.overlay,
        Token::Text => theme.text,
        Token::TextMuted => theme.text_muted,
        Token::TextDisabled => theme.text_disabled,
        Token::Link => theme.link,
        Token::FocusRing => theme.focus_ring,
        Token::Border => theme.border,
        Token::Accent => theme.accent,
        Token::Account(position) => if position < theme.accounts@.len() {
            theme.accounts@[position as int]
        } else {
            theme.background
        },
        Token::HintLabelText => theme.hint_label_text,
        Token::HintLabelBackground => theme.hint_label_background,
    }
}

/// BC-3. Whether a pair is a finding of a theme: it is checked, and its two
/// colours do not have the contrast its need asks for.
pub closed spec fn spec_fails(theme: ThemeColours, finding: ContrastFinding) -> bool {
    spec_checked(theme.accounts@.len() as int, finding) && !spec_meets(
        spec_colour(theme, finding.fore),
        spec_colour(theme, finding.back),
        finding.need,
    )
}

/// BC-4. Where a background stands in the order of the findings: the four
/// surfaces, then the hint labels' background.
pub closed spec fn spec_back_rank(token: Token) -> int {
    match token {
        Token::Background => 0,
        Token::Surface => 1,
        Token::SurfaceRaised => 2,
        Token::Overlay => 3,
        Token::HintLabelBackground => 4,
        _ => 5,
    }
}

/// BC-4. Where a foreground stands in the order of the findings: the text
/// tokens, the indicators, the account colours by position, the hint
/// labels' text.
pub closed spec fn spec_fore_rank(token: Token) -> int {
    match token {
        Token::Text => 0,
        Token::TextMuted => 1,
        Token::TextDisabled => 2,
        Token::Link => 3,
        Token::FocusRing => 4,
        Token::Border => 5,
        Token::Accent => 6,
        Token::Account(position) => 7 + position,
        _ => 0,
    }
}

/// BC-4. Whether one finding is listed before another: its background comes
/// first, or the two share a background and its foreground comes first.
pub closed spec fn spec_listed_before(one: ContrastFinding, other: ContrastFinding) -> bool {
    spec_back_rank(one.back) < spec_back_rank(other.back) || (spec_back_rank(one.back)
        == spec_back_rank(other.back) && spec_fore_rank(one.fore) < spec_fore_rank(other.fore))
}

/// BC-3 and BC-4. Whether `found` is the list of a theme's findings: it
/// holds exactly the pairs that fail, and each before every pair listed
/// after it, so none twice.
pub closed spec fn spec_findings(theme: ThemeColours, found: Seq<ContrastFinding>) -> bool {
    &&& forall|finding: ContrastFinding| #[trigger]
        found.contains(finding) <==> spec_fails(theme, finding)
    &&& forall|j: int, k: int|
        0 <= j < k < found.len() ==> spec_listed_before(#[trigger] found[j], #[trigger] found[k])
}

/// The findings while one surface is checked, once the foregrounds ranked
/// below `upto` are: those there before, then the failing pairs on `back`
/// with those foregrounds, in their order.
closed spec fn spec_surface_done(
    theme: ThemeColours,
    start: Seq<ContrastFinding>,
    found: Seq<ContrastFinding>,
    back: Token,
    upto: int,
) -> bool {
    &&& start.len() <= found.len()
    &&& forall|k: int|
        0 <= k < start.len() ==> spec_back_rank((#[trigger] found[k]).back) < spec_back_rank(back)
    &&& forall|k: int|
        start.len() <= k < found.len() ==> (#[trigger] found[k]).back == back && spec_fore_rank(
            found[k].fore,
        ) < upto
    &&& forall|finding: ContrastFinding| #[trigger]
        found.contains(finding) <==> start.contains(finding) || (finding.back == back && spec_fails(
            theme,
            finding,
        ) && spec_fore_rank(finding.fore) < upto)
    &&& forall|j: int, k: int|
        0 <= j < k < found.len() ==> spec_listed_before(#[trigger] found[j], #[trigger] found[k])
}

/// What a pair of colours is asked to reach (BC-1).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Text on its surface: 4.5:1 (WCAG 2.2 SC 1.4.3).
    Text,
    /// What is not text against what it is drawn beside: 3:1 (SC 1.4.11).
    NonText,
}

/// A theme token the validator checks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Token {
    /// `background`.
    Background,
    /// `surface`.
    Surface,
    /// `surface_raised`.
    SurfaceRaised,
    /// `overlay`.
    Overlay,
    /// `text`.
    Text,
    /// `text_muted`.
    TextMuted,
    /// `text_disabled`.
    TextDisabled,
    /// `link`.
    Link,
    /// `focus_ring`.
    FocusRing,
    /// `border`.
    Border,
    /// `accent`.
    Accent,
    /// The account colour at this palette position, from 0: `account_1` is
    /// position 0.
    Account(usize),
    /// `hint_label_text`.
    HintLabelText,
    /// `hint_label_background`.
    HintLabelBackground,
}

/// The colours of a theme that the validator checks, as 8-bit sRGB.
pub struct ThemeColours {
    /// `background`.
    pub background: Rgb,
    /// `surface`.
    pub surface: Rgb,
    /// `surface_raised`.
    pub surface_raised: Rgb,
    /// `overlay`.
    pub overlay: Rgb,
    /// `text`.
    pub text: Rgb,
    /// `text_muted`.
    pub text_muted: Rgb,
    /// `text_disabled`.
    pub text_disabled: Rgb,
    /// `link`.
    pub link: Rgb,
    /// `focus_ring`.
    pub focus_ring: Rgb,
    /// `border`.
    pub border: Rgb,
    /// `accent`.
    pub accent: Rgb,
    /// The account colours, `account_1` first. A theme has eight; every one
    /// given is checked.
    pub accounts: Vec<Rgb>,
    /// `hint_label_text`.
    pub hint_label_text: Rgb,
    /// `hint_label_background`.
    pub hint_label_background: Rgb,
}

/// A pair of a theme's tokens whose colours do not have the contrast the
/// design asks of them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ContrastFinding {
    /// The token drawn: text, or an indicator.
    pub fore: Token,
    /// The token it is drawn on or beside.
    pub back: Token,
    /// The contrast the pair does not reach.
    pub need: Need,
}

/// Decides whether two colours have at least the contrast a need asks for.
///
/// - BC-1: WCAG's contrast ratio of the two is at least 4.5 for text and at
///   least 3 for what is not text, over HS-7's luminance. The answer is the
///   same whichever of the two is drawn on the other, and a pair that
///   reaches the ratio for text reaches the one for what is not text.
/// - BC-5: the function has no precondition and never panics.
pub fn meets(fore: Rgb, back: Rgb, need: Need) -> (ok: bool)
    ensures
        ok == spec_meets(fore, back, need),
        // BC-1. The same either way round.
        ok == spec_meets(back, fore, need),
        // BC-1. 4.5:1 is more than 3:1.
        need is Text && ok ==> spec_meets(fore, back, Need::NonText),
{
    let a = luminance(fore);
    let b = luminance(back);
    let (lighter, darker) = if a >= b {
        (a, b)
    } else {
        (b, a)
    };
    match need {
        Need::Text => 2 * (lighter + 5_000_000) >= 9 * (darker + 5_000_000),
        Need::NonText => lighter + 5_000_000 >= 3 * (darker + 5_000_000),
    }
}

/// Adds the pair to the findings when its colours do not meet its need.
fn check(
    found: &mut Vec<ContrastFinding>,
    fore: Token,
    fore_colour: Rgb,
    back: Token,
    back_colour: Rgb,
    need: Need,
)
    ensures
        final(found)@ == if spec_meets(fore_colour, back_colour, need) {
            old(found)@
        } else {
            old(found)@.push(ContrastFinding { fore, back, need })
        },
{
    if !meets(fore_colour, back_colour, need) {
        found.push(ContrastFinding { fore, back, need });
    }
}

/// Adds the findings of one surface: the text tokens on it, then the
/// indicators and the account colours beside it.
fn check_surface(theme: &ThemeColours, found: &mut Vec<ContrastFinding>, back: Token)
    requires
        spec_surface(back),
        forall|k: int|
            0 <= k < old(found)@.len() ==> spec_back_rank((#[trigger] old(found)@[k]).back)
                < spec_back_rank(back),
        forall|j: int, k: int|
            0 <= j < k < old(found)@.len() ==> spec_listed_before(
                #[trigger] old(found)@[j],
                #[trigger] old(found)@[k],
            ),
    ensures
        forall|finding: ContrastFinding| #[trigger]
            final(found)@.contains(finding) <==> old(found)@.contains(finding) || (finding.back
                == back && spec_fails(*theme, finding)),
        forall|k: int|
            0 <= k < final(found)@.len() ==> spec_back_rank((#[trigger] final(found)@[k]).back)
                <= spec_back_rank(back),
        forall|j: int, k: int|
            0 <= j < k < final(found)@.len() ==> spec_listed_before(
                #[trigger] final(found)@[j],
                #[trigger] final(found)@[k],
            ),
{
    let ghost start = found@;
    let colour = surface_colour(theme, back);
    let ghost before = found@;
    check(found, Token::Text, theme.text, back, colour, Need::Text);
    proof {
        lemma_surface_step(*theme, start, before, found@, back, Token::Text, Need::Text);
    }
    let ghost before = found@;
    check(found, Token::TextMuted, theme.text_muted, back, colour, Need::Text);
    proof {
        lemma_surface_step(*theme, start, before, found@, back, Token::TextMuted, Need::Text);
    }
    let ghost before = found@;
    check(found, Token::TextDisabled, theme.text_disabled, back, colour, Need::Text);
    proof {
        lemma_surface_step(*theme, start, before, found@, back, Token::TextDisabled, Need::Text);
    }
    let ghost before = found@;
    check(found, Token::Link, theme.link, back, colour, Need::Text);
    proof {
        lemma_surface_step(*theme, start, before, found@, back, Token::Link, Need::Text);
    }
    let ghost before = found@;
    check(found, Token::FocusRing, theme.focus_ring, back, colour, Need::NonText);
    proof {
        lemma_surface_step(*theme, start, before, found@, back, Token::FocusRing, Need::NonText);
    }
    let ghost before = found@;
    check(found, Token::Border, theme.border, back, colour, Need::NonText);
    proof {
        lemma_surface_step(*theme, start, before, found@, back, Token::Border, Need::NonText);
    }
    let ghost before = found@;
    check(found, Token::Accent, theme.accent, back, colour, Need::NonText);
    proof {
        lemma_surface_step(*theme, start, before, found@, back, Token::Accent, Need::NonText);
    }
    let mut position: usize = 0;
    while position < theme.accounts.len()
        invariant
            spec_surface(back),
            colour == spec_colour(*theme, back),
            position <= theme.accounts@.len(),
            spec_surface_done(*theme, start, found@, back, 7 + position),
            forall|finding: ContrastFinding|
                finding.back == back && #[trigger] spec_fails(*theme, finding) ==> spec_fore_rank(
                    finding.fore,
                ) < 7 + theme.accounts@.len(),
        decreases theme.accounts.len() - position,
    {
        let ghost before = found@;
        check(
            found,
            Token::Account(position),
            theme.accounts.as_slice()[position],
            back,
            colour,
            Need::NonText,
        );
        proof {
            lemma_surface_step(
                *theme,
                start,
                before,
                found@,
                back,
                Token::Account(position),
                Need::NonText,
            );
        }
        position += 1;
    }
}

/// The colour a theme gives a surface.
fn surface_colour(theme: &ThemeColours, back: Token) -> (colour: Rgb)
    requires
        spec_surface(back),
    ensures
        colour == spec_colour(*theme, back),
{
    match back {
        Token::Surface => theme.surface,
        Token::SurfaceRaised => theme.surface_raised,
        Token::Overlay => theme.overlay,
        _ => theme.background,
    }
}

/// Decides which of a theme's colours do not have the contrast the design
/// asks of them. The answer lists each failing pair once, surface by
/// surface.
///
/// - BC-2: the pairs checked are each of `text`, `text_muted`,
///   `text_disabled` and `link` on each of `background`, `surface`,
///   `surface_raised` and `overlay` at 4.5:1; each of `focus_ring`,
///   `border`, `accent` and the account colours given on each of those
///   surfaces at 3:1; and `hint_label_text` on `hint_label_background` at
///   4.5:1.
/// - BC-3: a pair is in the answer exactly when it is checked and its
///   colours do not reach its ratio. A theme with no finding meets every
///   pair.
/// - BC-4: the findings come surface by surface, on each the text tokens,
///   then the indicators, then the account colours by position, and the
///   hint labels last; none comes twice.
/// - BC-5: the function has no precondition and never panics, whatever
///   the colours and however many account colours there are.
pub fn contrast_findings(theme: &ThemeColours) -> (found: Vec<ContrastFinding>)
    ensures
        spec_findings(*theme, found@),
        // BC-3. Exactly the checked pairs that fail.
        forall|finding: ContrastFinding| #[trigger]
            found@.contains(finding) <==> spec_checked(theme.accounts@.len() as int, finding)
                && !spec_meets(
                spec_colour(*theme, finding.fore),
                spec_colour(*theme, finding.back),
                finding.need,
            ),
        // BC-4. None twice.
        found@.no_duplicates(),
{
    let mut found: Vec<ContrastFinding> = Vec::new();
    check_surface(theme, &mut found, Token::Background);
    check_surface(theme, &mut found, Token::Surface);
    check_surface(theme, &mut found, Token::SurfaceRaised);
    check_surface(theme, &mut found, Token::Overlay);
    let ghost before = found@;
    check(
        &mut found,
        Token::HintLabelText,
        theme.hint_label_text,
        Token::HintLabelBackground,
        theme.hint_label_background,
        Need::Text,
    );
    proof {
        lemma_hint_labels_last(*theme, before, found@);
    }
    found
}

/// UC-3. The hue of a colour on the HSV colour wheel, in hundredths of a
/// degree from 0 up to 36,000, rounded down: red is 0, green 12,000 and blue
/// 24,000. A grey, whose three channels are equal, has no hue and counts as
/// red's, 0.
pub closed spec fn spec_hue(colour: Rgb) -> int {
    let (red, green, blue) = (colour.red as int, colour.green as int, colour.blue as int);
    let most = if red >= green && red >= blue {
        red
    } else if green >= blue {
        green
    } else {
        blue
    };
    let least = if red <= green && red <= blue {
        red
    } else if green <= blue {
        green
    } else {
        blue
    };
    let spread = most - least;
    // How far round the wheel, where a sixth of it is `spread`.
    let along = if red == most {
        if green >= blue {
            green - blue
        } else {
            6 * spread + green - blue
        }
    } else if green == most {
        2 * spread + blue - red
    } else {
        4 * spread + red - green
    };
    if spread == 0 {
        0
    } else {
        (6_000 * along) / spread
    }
}

/// UC-2. The hue a seed asks for, in hundredths of a degree: a whole degree,
/// the remainder of the seed by 360.
pub closed spec fn spec_seed_hue(seed: u64) -> int {
    (seed as int % 360) * 100
}

/// UC-4. How far apart two hues are, the shorter way round the wheel, in
/// hundredths of a degree.
pub closed spec fn spec_hue_distance(one: int, other: int) -> int {
    let apart = if one >= other {
        one - other
    } else {
        other - one
    };
    if apart <= 18_000 {
        apart
    } else {
        36_000 - apart
    }
}

/// UC-4. Whether the colour at `place` is the one a seed gets: no colour's
/// hue is nearer to the hue the seed asks for, and every colour before it is
/// farther from it.
pub closed spec fn spec_user_colour(seed: u64, colours: Seq<Rgb>, place: int) -> bool {
    &&& 0 <= place < colours.len()
    &&& forall|j: int|
        0 <= j < colours.len() ==> spec_hue_distance(spec_seed_hue(seed), spec_hue(colours[place]))
            <= spec_hue_distance(spec_seed_hue(seed), spec_hue(#[trigger] colours[j]))
    &&& forall|j: int|
        0 <= j < place ==> spec_hue_distance(spec_seed_hue(seed), spec_hue(colours[place]))
            < spec_hue_distance(spec_seed_hue(seed), spec_hue(#[trigger] colours[j]))
}

/// UC-3. A colour's hue, in hundredths of a degree. The identity colours
/// and the palette's expansion read it too (UC-8, PX-4).
pub(crate) fn hue_of(colour: Rgb) -> (hue: u32)
    ensures
        hue == spec_hue(colour),
        hue < 36_000,
{
    let red = u32::from(colour.red);
    let green = u32::from(colour.green);
    let blue = u32::from(colour.blue);
    let most = if red >= green && red >= blue {
        red
    } else if green >= blue {
        green
    } else {
        blue
    };
    let least = if red <= green && red <= blue {
        red
    } else if green <= blue {
        green
    } else {
        blue
    };
    let spread = most - least;
    if spread == 0 {
        return 0;
    }
    let along = if red == most {
        if green >= blue {
            green - blue
        } else {
            6 * spread + green - blue
        }
    } else if green == most {
        2 * spread + blue - red
    } else {
        4 * spread + red - green
    };
    proof {
        lemma_share_of_the_wheel(along as int, spread as int);
    }
    (6_000 * along) / spread
}

/// UC-4. How far apart two hues are, the shorter way round the wheel.
#[expect(clippy::manual_abs_diff, reason = "vstd does not specify `abs_diff`")]
pub(crate) fn hue_distance(one: u32, other: u32) -> (distance: u32)
    requires
        one < 36_000,
        other < 36_000,
    ensures
        distance == spec_hue_distance(one as int, other as int),
{
    let apart = if one >= other {
        one - other
    } else {
        other - one
    };
    if apart <= 18_000 {
        apart
    } else {
        36_000 - apart
    }
}

/// Decides which of a theme's `hashed_colors` a sender gets, as a place in
/// `colours`. `seed` is the number the account's actor makes of the sender's
/// Matrix ID, or of a room's ID for a room or a space; the ID itself never
/// comes here.
///
/// The actor sends a whole degree, a `seed` below 360, and not the hash it
/// made, so that no wider hash of a Matrix ID leaves it: many IDs share a
/// degree, where a wide hash could be matched against known IDs. Nothing is
/// lost by that, since only the remainder by 360 counts
/// (`lemma_uc2_the_seed_counts_by_its_remainder`).
///
/// - UC-1: the answer is `None` exactly when the theme gives no colour, and
///   a place in the list otherwise.
/// - UC-2: the seed asks for a hue, the whole degree `seed % 360`.
/// - UC-3: a colour's hue is its HSV hue in hundredths of a degree, and a
///   grey's is 0, which is red's.
/// - UC-4: the colour whose hue is nearest to the one asked for, round the
///   wheel either way, is the answer, and of several as near the first.
/// - UC-6: the function has no precondition and never panics.
pub fn user_colour(seed: u64, colours: &[Rgb]) -> (place: Option<usize>)
    ensures
// UC-1. None only for an empty list.

        place is None <==> colours@.len() == 0,
        // UC-4. The nearest, and the first of those as near.
        place matches Some(at) ==> at < colours@.len() && spec_user_colour(
            seed,
            colours@,
            at as int,
        ),
{
    if colours.is_empty() {
        return None;
    }
    let asked = (seed % 360) as u32 * 100;
    let mut at: usize = 0;
    let mut nearest = hue_distance(asked, hue_of(colours[0]));
    let mut i: usize = 1;
    while i < colours.len()
        invariant
            at < i <= colours@.len(),
            asked < 36_000,
            asked == spec_seed_hue(seed),
            nearest == spec_hue_distance(asked as int, spec_hue(colours@[at as int])),
            forall|j: int|
                0 <= j < i ==> nearest <= spec_hue_distance(
                    asked as int,
                    spec_hue(#[trigger] colours@[j]),
                ),
            forall|j: int|
                0 <= j < at ==> nearest < spec_hue_distance(
                    asked as int,
                    spec_hue(#[trigger] colours@[j]),
                ),
        decreases colours@.len() - i,
    {
        let distance = hue_distance(asked, hue_of(colours[i]));
        if distance < nearest {
            at = i;
            nearest = distance;
        }
        i += 1;
    }
    Some(at)
}

/// UC-3. How far round the wheel a colour is, and what a sixth of the wheel
/// counts in that measure. The proofs of the hue's lemmas reason about the
/// two numbers `spec_hue` divides.
spec fn spec_wheel(colour: Rgb) -> (int, int) {
    let (red, green, blue) = (colour.red as int, colour.green as int, colour.blue as int);
    if red >= green && green >= blue {
        (green - blue, red - blue)
    } else if red >= blue && blue >= green {
        (6 * (red - green) + green - blue, red - green)
    } else if green >= red && red >= blue {
        (2 * (green - blue) + blue - red, green - blue)
    } else if green >= blue && blue >= red {
        (2 * (green - red) + blue - red, green - red)
    } else if red >= green {
        (4 * (blue - green) + red - green, blue - green)
    } else {
        (4 * (blue - red) + red - green, blue - red)
    }
}

/// UC-3. A share of the wheel rounded down: it is on the wheel, and within
/// one of the share.
proof fn lemma_share_of_the_wheel(along: int, spread: int)
    requires
        0 <= along < 6 * spread,
    ensures
        0 <= (6_000 * along) / spread < 36_000,
        (6_000 * along) / spread * spread <= 6_000 * along < ((6_000 * along) / spread + 1)
            * spread,
{
    let hue = (6_000 * along) / spread;
    lemma_fundamental_div_mod(6_000 * along, spread);
    assert(hue * spread <= 6_000 * along < (hue + 1) * spread) by (nonlinear_arith)
        requires
            6_000 * along == spread * hue + (6_000 * along) % spread,
            0 <= (6_000 * along) % spread < spread,
    ;
    assert(0 <= hue < 36_000) by (nonlinear_arith)
        requires
            hue * spread <= 6_000 * along < (hue + 1) * spread,
            0 <= along < 6 * spread,
    ;
}

/// UC-3. A share of the wheel some whole sixths further on.
proof fn lemma_share_turned(along: int, spread: int, sixths: int)
    requires
        0 < spread,
    ensures
        (6_000 * (along + sixths * spread)) / spread == (6_000 * along) / spread + 6_000 * sixths,
{
    let hue = (6_000 * along) / spread;
    let rest = (6_000 * along) % spread;
    lemma_fundamental_div_mod(6_000 * along, spread);
    assert(6_000 * (along + sixths * spread) == (hue + 6_000 * sixths) * spread + rest)
        by (nonlinear_arith)
        requires
            6_000 * along == spread * hue + rest,
    ;
    lemma_fundamental_div_mod_converse(
        6_000 * (along + sixths * spread),
        spread,
        hue + 6_000 * sixths,
        rest,
    );
}

/// UC-5. How far a colour's hue is from its place's multiple of 15 degrees.
spec fn spec_off_even(colours: Seq<Rgb>, j: int) -> int {
    spec_hue(colours[j]) - 1_500 * j
}

/// UC-5. Whether the first `n` colours, and the first and the 24th, stand
/// near enough to the multiples of 15 degrees: none is as much as a degree
/// off, nor are two neighbours together.
spec fn spec_stand_even(colours: Seq<Rgb>, n: nat) -> bool
    decreases n,
{
    if n == 0 {
        0 <= spec_off_even(colours, 0) && -100 < spec_off_even(colours, 23) + spec_off_even(
            colours,
            0,
        ) < 100
    } else {
        &&& -100 < spec_off_even(colours, n - 1) < 100
        &&& n >= 2 ==> -100 < spec_off_even(colours, n - 2) + spec_off_even(colours, n - 1) < 100
        &&& spec_stand_even(colours, (n - 1) as nat)
    }
}

/// UC-5. What `spec_stand_even` says of one colour and the next.
proof fn lemma_stand_even(colours: Seq<Rgb>, n: nat, j: int)
    requires
        spec_stand_even(colours, n),
        0 <= j < n,
    ensures
        -100 < spec_off_even(colours, j) < 100,
        j + 1 < n ==> -100 < spec_off_even(colours, j) + spec_off_even(colours, j + 1) < 100,
        0 <= spec_off_even(colours, 0),
        -100 < spec_off_even(colours, 23) + spec_off_even(colours, 0) < 100,
    decreases n,
{
    reveal_with_fuel(spec_stand_even, 2);
    if n > 1 {
        lemma_stand_even(
            colours,
            (n - 1) as nat,
            if j + 1 < n {
                j
            } else {
                0
            },
        );
    }
}

/// UC-5. 24 colours that stand so each get the 15 whole degrees around
/// their own.
proof fn lemma_even_slices(seed: u64, colours: Seq<Rgb>)
    requires
        colours.len() == 24,
        spec_stand_even(colours, 24),
    ensures
        spec_user_colour(seed, colours, ((seed as int % 360 + 7) / 15) % 24),
{
    let place = ((seed as int % 360 + 7) / 15) % 24;
    let asked = spec_seed_hue(seed);
    lemma_stand_even(colours, 24, place);
    if place > 0 {
    }
    assert forall|j: int| 0 <= j < 24 implies {
        let here = spec_hue_distance(asked, spec_hue(colours[place]));
        let there = spec_hue_distance(asked, spec_hue(#[trigger] colours[j]));
        here <= there && (j < place ==> here < there)
    } by {
        lemma_stand_even(colours, 24, j);
    }
}

/// UC-5. The colours of the Suzuri proposal's dark theme.
spec fn spec_suzuri_dark() -> Seq<Rgb> {
    seq![
        Rgb { red: 0xED, green: 0x8A, blue: 0x8A },
        Rgb { red: 0xED, green: 0x8D, blue: 0x6D },
        Rgb { red: 0xE3, green: 0x98, blue: 0x4D },
        Rgb { red: 0xC9, green: 0xA7, blue: 0x40 },
        Rgb { red: 0xB2, green: 0xB2, blue: 0x4B },
        Rgb { red: 0xA0, green: 0xB8, blue: 0x58 },
        Rgb { red: 0x8F, green: 0xBA, blue: 0x65 },
        Rgb { red: 0x81, green: 0xBD, blue: 0x6D },
        Rgb { red: 0x77, green: 0xBF, blue: 0x77 },
        Rgb { red: 0x6D, green: 0xC2, blue: 0x82 },
        Rgb { red: 0x59, green: 0xC2, blue: 0x8D },
        Rgb { red: 0x3F, green: 0xC4, blue: 0xA3 },
        Rgb { red: 0x08, green: 0xC2, blue: 0xC2 },
        Rgb { red: 0x37, green: 0xBA, blue: 0xE6 },
        Rgb { red: 0x68, green: 0xB0, blue: 0xF7 },
        Rgb { red: 0x8C, green: 0xA7, blue: 0xFA },
        Rgb { red: 0xA0, green: 0xA0, blue: 0xFA },
        Rgb { red: 0xB1, green: 0x9B, blue: 0xF2 },
        Rgb { red: 0xBE, green: 0x95, blue: 0xE8 },
        Rgb { red: 0xCC, green: 0x90, blue: 0xE0 },
        Rgb { red: 0xD6, green: 0x8D, blue: 0xD6 },
        Rgb { red: 0xDB, green: 0x8C, blue: 0xC8 },
        Rgb { red: 0xE6, green: 0x8A, blue: 0xB8 },
        Rgb { red: 0xEB, green: 0x88, blue: 0xA1 },
    ]
}

/// UC-5. The colours of the Suzuri proposal's light theme.
spec fn spec_suzuri_light() -> Seq<Rgb> {
    seq![
        Rgb { red: 0x9C, green: 0x35, blue: 0x35 },
        Rgb { red: 0x99, green: 0x3B, blue: 0x1C },
        Rgb { red: 0x8F, green: 0x47, blue: 0x00 },
        Rgb { red: 0x75, green: 0x59, blue: 0x02 },
        Rgb { red: 0x63, green: 0x63, blue: 0x00 },
        Rgb { red: 0x4E, green: 0x69, blue: 0x00 },
        Rgb { red: 0x3B, green: 0x6E, blue: 0x09 },
        Rgb { red: 0x2E, green: 0x6E, blue: 0x18 },
        Rgb { red: 0x22, green: 0x70, blue: 0x22 },
        Rgb { red: 0x12, green: 0x70, blue: 0x2A },
        Rgb { red: 0x00, green: 0x70, blue: 0x38 },
        Rgb { red: 0x00, green: 0x6E, blue: 0x52 },
        Rgb { red: 0x00, green: 0x6B, blue: 0x6B },
        Rgb { red: 0x00, green: 0x67, blue: 0x8A },
        Rgb { red: 0x17, green: 0x5E, blue: 0xA6 },
        Rgb { red: 0x3D, green: 0x58, blue: 0xA8 },
        Rgb { red: 0x51, green: 0x51, blue: 0xA8 },
        Rgb { red: 0x61, green: 0x4B, blue: 0xA3 },
        Rgb { red: 0x70, green: 0x46, blue: 0x99 },
        Rgb { red: 0x7C, green: 0x42, blue: 0x8F },
        Rgb { red: 0x85, green: 0x3D, blue: 0x85 },
        Rgb { red: 0x8C, green: 0x3B, blue: 0x78 },
        Rgb { red: 0x94, green: 0x35, blue: 0x65 },
        Rgb { red: 0x99, green: 0x34, blue: 0x4D },
    ]
}

/// UC-4. One answer: no two places of a list are both the one a seed gets.
pub proof fn lemma_uc4_one_colour_for_a_seed(seed: u64, colours: Seq<Rgb>, a: int, b: int)
    requires
        spec_user_colour(seed, colours, a),
        spec_user_colour(seed, colours, b),
    ensures
        a == b,
{
    let (one, other) = (colours[a], colours[b]);
}

/// UC-2. Two seeds with the same remainder by 360 get the same colour, and
/// the hues asked for are the 360 whole degrees.
pub proof fn lemma_uc2_the_seed_counts_by_its_remainder(
    seed: u64,
    other: u64,
    colours: Seq<Rgb>,
    place: int,
)
    ensures
        seed % 360 == other % 360 ==> spec_user_colour(seed, colours, place) == spec_user_colour(
            other,
            colours,
            place,
        ),
        0 <= spec_seed_hue(seed) <= 35_900,
        spec_seed_hue(0) == 0,
        spec_seed_hue(359) == 35_900,
        spec_seed_hue(360) == 0,
        spec_seed_hue(725) == 500,
{
}

/// UC-3, in values: the corners of the wheel, whatever their brightness; a
/// grey, black and white; and five swatches of the Suzuri proposal, whose
/// table gives them 0, 15, 30, 240 and 345 degrees.
pub proof fn lemma_uc3_hues_in_values()
    ensures
        ({
            let hue = |red: u8, green: u8, blue: u8| spec_hue(Rgb { red, green, blue });
            &&& hue(255, 0, 0) == 0
            &&& hue(255, 255, 0) == 6_000
            &&& hue(0, 255, 0) == 12_000
            &&& hue(0, 255, 255) == 18_000
            &&& hue(0, 0, 255) == 24_000
            &&& hue(255, 0, 255) == 30_000
            &&& hue(90, 40, 40) == 0
            &&& hue(0, 0, 0) == 0
            &&& hue(128, 128, 128) == 0
            &&& hue(255, 255, 255) == 0
            &&& hue(0xED, 0x8A, 0x8A) == 0
            &&& hue(0xED, 0x8D, 0x6D) == 1_500
            &&& hue(0xE3, 0x98, 0x4D) == 3_000
            &&& hue(0x51, 0x51, 0xA8) == 24_000
            &&& hue(0xEB, 0x88, 0xA1) == 34_484
        }),
{
    assert(spec_hue(Rgb { red: 255, green: 0, blue: 0 }) == 0) by (compute_only);
    assert(spec_hue(Rgb { red: 255, green: 255, blue: 0 }) == 6000) by (compute_only);
    assert(spec_hue(Rgb { red: 0, green: 255, blue: 0 }) == 12000) by (compute_only);
    assert(spec_hue(Rgb { red: 0, green: 255, blue: 255 }) == 18000) by (compute_only);
    assert(spec_hue(Rgb { red: 0, green: 0, blue: 255 }) == 24000) by (compute_only);
    assert(spec_hue(Rgb { red: 255, green: 0, blue: 255 }) == 30000) by (compute_only);
    assert(spec_hue(Rgb { red: 90, green: 40, blue: 40 }) == 0) by (compute_only);
    assert(spec_hue(Rgb { red: 0, green: 0, blue: 0 }) == 0) by (compute_only);
    assert(spec_hue(Rgb { red: 128, green: 128, blue: 128 }) == 0) by (compute_only);
    assert(spec_hue(Rgb { red: 255, green: 255, blue: 255 }) == 0) by (compute_only);
    assert(spec_hue(Rgb { red: 0xED, green: 0x8A, blue: 0x8A }) == 0) by (compute_only);
    assert(spec_hue(Rgb { red: 0xED, green: 0x8D, blue: 0x6D }) == 1500) by (compute_only);
    assert(spec_hue(Rgb { red: 0xE3, green: 0x98, blue: 0x4D }) == 3000) by (compute_only);
    assert(spec_hue(Rgb { red: 0x51, green: 0x51, blue: 0xA8 }) == 24000) by (compute_only);
    assert(spec_hue(Rgb { red: 0xEB, green: 0x88, blue: 0xA1 }) == 34484) by (compute_only);
}

/// UC-3. The wheel's three thirds are alike: moving each channel's value on
/// to the next channel turns a hue by a third of the wheel. Every hue is on
/// the wheel, and only a colour with three equal channels is a grey.
pub proof fn lemma_uc3_turning_the_channels_turns_the_hue(colour: Rgb)
    ensures
        0 <= spec_hue(colour) < 36_000,
        !(colour.red == colour.green && colour.green == colour.blue) ==> spec_hue(
            Rgb { red: colour.blue, green: colour.red, blue: colour.green },
        ) == (spec_hue(colour) + 12_000) % 36_000,
        colour.red == colour.green && colour.green == colour.blue ==> spec_hue(colour) == 0,
{
    let turned = Rgb { red: colour.blue, green: colour.red, blue: colour.green };
    let (along, spread) = spec_wheel(colour);
    let (next, _) = spec_wheel(turned);
    if spread > 0 {
        let sixths: int = if along < 4 * spread {
            2
        } else {
            -4
        };
        lemma_share_of_the_wheel(along, spread);
        lemma_share_of_the_wheel(next, spread);
        lemma_share_turned(along, spread, sixths);
    }
}

/// UC-3. Between red and yellow, where red is the largest channel and blue
/// the smallest, the hue is the part of a sixth of the wheel that green has
/// covered from blue's value to red's, rounded down to a hundredth of a
/// degree. The other sixths follow from this one, from
/// `lemma_uc3_turning_the_channels_turns_the_hue`, and from the sixth
/// between red and magenta, where the hue runs back from a full turn.
pub proof fn lemma_uc3_the_sixths_beside_red(colour: Rgb)
    ensures
        colour.red >= colour.green && colour.green >= colour.blue && colour.red > colour.blue ==> ({
            let spread = colour.red - colour.blue;
            spec_hue(colour) * spread <= 6_000 * (colour.green - colour.blue) < (spec_hue(colour)
                + 1) * spread
        }),
        colour.red >= colour.blue && colour.blue > colour.green ==> ({
            let spread = colour.red - colour.green;
            (36_000 - spec_hue(colour) - 1) * spread < 6_000 * (colour.blue - colour.green) <= (
            36_000 - spec_hue(colour)) * spread
        }),
{
    let (along, spread) = spec_wheel(colour);
    if spread > 0 {
        let hue = spec_hue(colour);
        lemma_share_of_the_wheel(along, spread);
        assert((36_000 - hue) * spread == 36_000 * spread - hue * spread) by (nonlinear_arith);
        assert((36_000 - hue - 1) * spread == 36_000 * spread - (hue + 1) * spread)
            by (nonlinear_arith);
    }
}

/// UC-4, in values: red, green and blue, in that order. Round the wheel, 359
/// degrees is beside red. At 60 degrees red and green are as near, at 180
/// green and blue, and at 300 blue and red: the first in the list wins. A
/// grey stands for red, and a second red never gets a sender.
pub proof fn lemma_uc4_cases(place: int)
    ensures
        ({
            let red = Rgb { red: 255, green: 0, blue: 0 };
            let green = Rgb { red: 0, green: 255, blue: 0 };
            let blue = Rgb { red: 0, green: 0, blue: 255 };
            let grey = Rgb { red: 128, green: 128, blue: 128 };
            let colours = seq![red, green, blue];
            &&& spec_user_colour(0, colours, 0)
            &&& spec_user_colour(59, colours, 0)
            &&& spec_user_colour(60, colours, 0)
            &&& spec_user_colour(61, colours, 1)
            &&& spec_user_colour(180, colours, 1)
            &&& spec_user_colour(181, colours, 2)
            &&& spec_user_colour(299, colours, 2)
            &&& spec_user_colour(300, colours, 0)
            &&& spec_user_colour(359, colours, 0)
            &&& spec_user_colour(480, colours, 1)
            &&& spec_user_colour(350, seq![blue, grey, red], 1)
            &&& spec_user_colour(200, seq![grey], 0)
            &&& !spec_user_colour(0, Seq::empty(), place)
        }),
{
    lemma_uc3_hues_in_values();
}

/// UC-5. A colour added at the end of a theme's list takes senders to itself
/// and moves none between the others.
pub proof fn lemma_uc5_an_added_colour_moves_senders_only_to_itself(
    seed: u64,
    colours: Seq<Rgb>,
    added: Rgb,
    before: int,
    after: int,
)
    requires
        spec_user_colour(seed, colours, before),
        spec_user_colour(seed, colours.push(added), after),
    ensures
        after == before || after == colours.len(),
{
    let more = colours.push(added);
    assert(more[before] == colours[before]);
    if after < colours.len() {
    }
}

/// UC-5. Even slices: in the Suzuri proposal's dark and light themes, whose
/// 24 colours stand 15 degrees apart, each gets exactly the 15 whole degrees
/// around its own, seven to each side. So a sender keeps its place in the
/// list when the window changes between the two.
pub proof fn lemma_uc5_even_slices_for_the_suzuri_themes(seed: u64)
    ensures
        ({
            let rgb = |red: u8, green: u8, blue: u8| Rgb { red, green, blue };
            let dark = seq![
                rgb(0xED, 0x8A, 0x8A),
                rgb(0xED, 0x8D, 0x6D),
                rgb(0xE3, 0x98, 0x4D),
                rgb(0xC9, 0xA7, 0x40),
                rgb(0xB2, 0xB2, 0x4B),
                rgb(0xA0, 0xB8, 0x58),
                rgb(0x8F, 0xBA, 0x65),
                rgb(0x81, 0xBD, 0x6D),
                rgb(0x77, 0xBF, 0x77),
                rgb(0x6D, 0xC2, 0x82),
                rgb(0x59, 0xC2, 0x8D),
                rgb(0x3F, 0xC4, 0xA3),
                rgb(0x08, 0xC2, 0xC2),
                rgb(0x37, 0xBA, 0xE6),
                rgb(0x68, 0xB0, 0xF7),
                rgb(0x8C, 0xA7, 0xFA),
                rgb(0xA0, 0xA0, 0xFA),
                rgb(0xB1, 0x9B, 0xF2),
                rgb(0xBE, 0x95, 0xE8),
                rgb(0xCC, 0x90, 0xE0),
                rgb(0xD6, 0x8D, 0xD6),
                rgb(0xDB, 0x8C, 0xC8),
                rgb(0xE6, 0x8A, 0xB8),
                rgb(0xEB, 0x88, 0xA1),
            ];
            let light = seq![
                rgb(0x9C, 0x35, 0x35),
                rgb(0x99, 0x3B, 0x1C),
                rgb(0x8F, 0x47, 0x00),
                rgb(0x75, 0x59, 0x02),
                rgb(0x63, 0x63, 0x00),
                rgb(0x4E, 0x69, 0x00),
                rgb(0x3B, 0x6E, 0x09),
                rgb(0x2E, 0x6E, 0x18),
                rgb(0x22, 0x70, 0x22),
                rgb(0x12, 0x70, 0x2A),
                rgb(0x00, 0x70, 0x38),
                rgb(0x00, 0x6E, 0x52),
                rgb(0x00, 0x6B, 0x6B),
                rgb(0x00, 0x67, 0x8A),
                rgb(0x17, 0x5E, 0xA6),
                rgb(0x3D, 0x58, 0xA8),
                rgb(0x51, 0x51, 0xA8),
                rgb(0x61, 0x4B, 0xA3),
                rgb(0x70, 0x46, 0x99),
                rgb(0x7C, 0x42, 0x8F),
                rgb(0x85, 0x3D, 0x85),
                rgb(0x8C, 0x3B, 0x78),
                rgb(0x94, 0x35, 0x65),
                rgb(0x99, 0x34, 0x4D),
            ];
            let place = ((seed as int % 360 + 7) / 15) % 24;
            &&& spec_user_colour(seed, dark, place)
            &&& spec_user_colour(seed, light, place)
        }),
{
    assert(spec_stand_even(spec_suzuri_dark(), 24)) by (compute_only);
    assert(spec_stand_even(spec_suzuri_light(), 24)) by (compute_only);
    lemma_even_slices(seed, spec_suzuri_dark());
    lemma_even_slices(seed, spec_suzuri_light());
}

/// BC-1. What a contrast is. A pair meets the need for text exactly when
/// twice the lighter luminance plus 0.05 is at least nine times the darker
/// plus 0.05, which is WCAG's ratio at 4.5, and the need for what is not
/// text exactly when the lighter plus 0.05 is at least three times the
/// darker plus 0.05. The answer is the same either way round; for text it
/// is the rich-text sanitizer's check; a pair that meets the need for text
/// meets the other; black and white meet both; and no colour meets either
/// against itself.
pub proof fn lemma_bc1_what_a_contrast_is(fore: Rgb, back: Rgb, need: Need)
    ensures
        ({
            let a = spec_luminance(fore);
            let b = spec_luminance(back);
            let lighter = if a >= b {
                a
            } else {
                b
            };
            let darker = if a >= b {
                b
            } else {
                a
            };
            &&& spec_meets(fore, back, Need::Text) <==> 2 * (lighter + 5_000_000) >= 9 * (darker
                + 5_000_000)
            &&& spec_meets(fore, back, Need::NonText) <==> lighter + 5_000_000 >= 3 * (darker
                + 5_000_000)
        }),
        spec_meets(fore, back, need) == spec_meets(back, fore, need),
        spec_meets(fore, back, Need::Text) == spec_contrast_ok(fore, back),
        spec_meets(fore, back, Need::Text) ==> spec_meets(fore, back, Need::NonText),
        spec_meets(
            Rgb { red: 0, green: 0, blue: 0 },
            Rgb { red: 255, green: 255, blue: 255 },
            need,
        ),
        !spec_meets(fore, fore, need),
{
    crate::rich_text::lemma_hs7_contrast_is_the_ratio_of_luminances(fore, back);
    crate::rich_text::lemma_hs7_luminance_lies_between_black_and_white(fore);
}

/// BC-2. The pairs the design names: a pair is checked exactly when it is
/// one of the four text tokens on one of the four surfaces, as text; or the
/// focus ring, the border, the accent or an account colour the theme gives
/// on one of the four surfaces, as what is not text; or the hint labels'
/// text on their background, as text. Nothing else is checked, and no pair
/// at both needs.
pub proof fn lemma_bc2_the_pairs_the_design_names(accounts: int, finding: ContrastFinding)
    ensures
        ({
            let surface = finding.back is Background || finding.back is Surface
                || finding.back is SurfaceRaised || finding.back is Overlay;
            let text = finding.fore is Text || finding.fore is TextMuted
                || finding.fore is TextDisabled || finding.fore is Link;
            let indicator = finding.fore is FocusRing || finding.fore is Border
                || finding.fore is Accent || (finding.fore matches Token::Account(position)
                && position < accounts);
            spec_checked(accounts, finding) <==> (surface && text && finding.need is Text) || (
            surface && indicator && finding.need is NonText) || (finding.fore is HintLabelText
                && finding.back is HintLabelBackground && finding.need is Text)
        }),
        spec_checked(accounts, finding) ==> !spec_checked(
            accounts,
            ContrastFinding {
                fore: finding.fore,
                back: finding.back,
                need: if finding.need is Text {
                    Need::NonText
                } else {
                    Need::Text
                },
            },
        ),
{
}

/// BC-3. Exactly the pairs that fail: a pair is in a theme's findings
/// exactly when it is checked and its colours do not reach its ratio. So a
/// theme without a finding meets every pair the design names.
pub proof fn lemma_bc3_the_findings_are_exactly_the_pairs_that_fail(
    theme: ThemeColours,
    found: Seq<ContrastFinding>,
    finding: ContrastFinding,
)
    requires
        spec_findings(theme, found),
    ensures
        found.contains(finding) <==> spec_checked(theme.accounts@.len() as int, finding)
            && !spec_meets(
            spec_colour(theme, finding.fore),
            spec_colour(theme, finding.back),
            finding.need,
        ),
        found.len() == 0 && spec_checked(theme.accounts@.len() as int, finding) ==> spec_meets(
            spec_colour(theme, finding.fore),
            spec_colour(theme, finding.back),
            finding.need,
        ),
{
    if found.len() == 0 {
        assert(!found.contains(finding));
    }
}

/// BC-4. One list, in one order: no finding is listed twice, the findings
/// of a surface stand together and the surfaces in their order, and two
/// lists of one theme's findings are the same list.
pub proof fn lemma_bc4_the_findings_come_once_in_one_order(
    theme: ThemeColours,
    found: Seq<ContrastFinding>,
    other: Seq<ContrastFinding>,
    j: int,
    k: int,
)
    requires
        spec_findings(theme, found),
        spec_findings(theme, other),
        0 <= j < k < found.len(),
    ensures
        found.no_duplicates(),
        found[j] != found[k],
        spec_back_rank(found[j].back) <= spec_back_rank(found[k].back),
        found[j].back == found[k].back ==> spec_fore_rank(found[j].fore) < spec_fore_rank(
            found[k].fore,
        ),
        found == other,
{
    lemma_one_list(found, other);
}

/// Two lists of the same findings, each in the order of
/// `spec_listed_before`, are one list.
proof fn lemma_one_list(one: Seq<ContrastFinding>, other: Seq<ContrastFinding>)
    requires
        forall|j: int, k: int|
            0 <= j < k < one.len() ==> spec_listed_before(#[trigger] one[j], #[trigger] one[k]),
        forall|j: int, k: int|
            0 <= j < k < other.len() ==> spec_listed_before(
                #[trigger] other[j],
                #[trigger] other[k],
            ),
        forall|finding: ContrastFinding|
            #![trigger one.contains(finding)]
            #![trigger other.contains(finding)]
            one.contains(finding) <==> other.contains(finding),
    ensures
        one == other,
    decreases one.len(),
{
    if one.len() == 0 {
        if other.len() > 0 {
            assert(other.contains(other[0]));
        }
    } else {
        assert(one.contains(one[0]));
        assert(other.contains(other[0]));
        let m = choose|m: int| 0 <= m < other.len() && other[m] == one[0];
        let n = choose|n: int| 0 <= n < one.len() && one[n] == other[0];
        let first = one[0];
        let rest = one.drop_first();
        let others = other.drop_first();
        assert forall|finding: ContrastFinding| #[trigger]
            rest.contains(finding) <==> others.contains(finding) by {
            if rest.contains(finding) {
                let i = choose|i: int| 0 <= i < rest.len() && rest[i] == finding;
                assert(one.contains(finding));
                let k = choose|k: int| 0 <= k < other.len() && other[k] == finding;
                assert(others[k - 1] == finding);
            }
            if others.contains(finding) {
                let i = choose|i: int| 0 <= i < others.len() && others[i] == finding;
                assert(other.contains(finding));
                let k = choose|k: int| 0 <= k < one.len() && one[k] == finding;
                assert(rest[k - 1] == finding);
            }
        }
        lemma_one_list(rest, others);
        assert(other =~= seq![first] + others);
    }
}

/// One check of a surface: the foreground ranked `upto` on `back` at its
/// need, whose finding is added when its colours do not meet the need.
proof fn lemma_surface_step(
    theme: ThemeColours,
    start: Seq<ContrastFinding>,
    before: Seq<ContrastFinding>,
    after: Seq<ContrastFinding>,
    back: Token,
    fore: Token,
    need: Need,
)
    requires
        spec_surface(back),
        spec_surface_done(theme, start, before, back, spec_fore_rank(fore)),
        spec_checked(theme.accounts@.len() as int, ContrastFinding { fore, back, need }),
        after == if spec_meets(spec_colour(theme, fore), spec_colour(theme, back), need) {
            before
        } else {
            before.push(ContrastFinding { fore, back, need })
        },
    ensures
        spec_surface_done(theme, start, after, back, spec_fore_rank(fore) + 1),
{
    let new = ContrastFinding { fore, back, need };
    let upto = spec_fore_rank(fore);
    assert forall|finding: ContrastFinding|
        finding.back == back && spec_checked(theme.accounts@.len() as int, finding)
            && spec_fore_rank(finding.fore) == upto implies finding == new by {}
    if !spec_meets(spec_colour(theme, fore), spec_colour(theme, back), need) {
        assert(after[before.len() as int] == new);
        assert forall|finding: ContrastFinding| #[trigger]
            after.contains(finding) <==> before.contains(finding) || finding == new by {
            if after.contains(finding) && finding != new {
                let i = choose|i: int| 0 <= i < after.len() && after[i] == finding;
            }
            if before.contains(finding) {
                let i = choose|i: int| 0 <= i < before.len() && before[i] == finding;
                assert(after[i] == finding);
            }
        }
    }
}

/// The hint labels' pair comes after the four surfaces, and with it the
/// findings are exactly the pairs that fail.
proof fn lemma_hint_labels_last(
    theme: ThemeColours,
    before: Seq<ContrastFinding>,
    found: Seq<ContrastFinding>,
)
    requires
        forall|finding: ContrastFinding| #[trigger]
            before.contains(finding) <==> spec_surface(finding.back) && spec_fails(theme, finding),
        forall|k: int| 0 <= k < before.len() ==> spec_back_rank((#[trigger] before[k]).back) <= 3,
        forall|j: int, k: int|
            0 <= j < k < before.len() ==> spec_listed_before(
                #[trigger] before[j],
                #[trigger] before[k],
            ),
        found == if spec_meets(theme.hint_label_text, theme.hint_label_background, Need::Text) {
            before
        } else {
            before.push(
                ContrastFinding {
                    fore: Token::HintLabelText,
                    back: Token::HintLabelBackground,
                    need: Need::Text,
                },
            )
        },
    ensures
        spec_findings(theme, found),
        found.no_duplicates(),
{
    let new = ContrastFinding {
        fore: Token::HintLabelText,
        back: Token::HintLabelBackground,
        need: Need::Text,
    };
    if !spec_meets(theme.hint_label_text, theme.hint_label_background, Need::Text) {
        assert(found[before.len() as int] == new);
        assert forall|finding: ContrastFinding| #[trigger]
            found.contains(finding) <==> before.contains(finding) || finding == new by {
            if found.contains(finding) && finding != new {
                let i = choose|i: int| 0 <= i < found.len() && found[i] == finding;
            }
            if before.contains(finding) {
                let i = choose|i: int| 0 <= i < before.len() && before[i] == finding;
                assert(found[i] == finding);
            }
        }
    }
}

/// UC-2, for the identity colours (UC-7): the hue a seed asks for, as its
/// definition gives it.
pub proof fn lemma_uc2_the_seed_hue_is(seed: u64)
    ensures
        spec_seed_hue(seed) == (seed as int % 360) * 100,
{
}

/// UC-4, for the identity colours (UC-9, UC-10): how far apart two hues
/// are, as its definition gives it.
pub proof fn lemma_uc4_the_hue_distance_is(one: int, other: int)
    ensures
        spec_hue_distance(one, other) == (if (if one >= other {
            one - other
        } else {
            other - one
        }) <= 18_000 {
            if one >= other {
                one - other
            } else {
                other - one
            }
        } else {
            36_000 - (if one >= other {
                one - other
            } else {
                other - one
            })
        }),
{
}

/// UC-4, for the identity colours (UC-10): the colour a seed gets, as its
/// definition gives it.
pub proof fn lemma_uc4_the_user_colour_is(seed: u64, colours: Seq<Rgb>, place: int)
    ensures
        spec_user_colour(seed, colours, place) == (0 <= place < colours.len() && (forall|j: int|
            0 <= j < colours.len() ==> spec_hue_distance(
                spec_seed_hue(seed),
                spec_hue(colours[place]),
            ) <= spec_hue_distance(spec_seed_hue(seed), spec_hue(#[trigger] colours[j]))) && (
        forall|j: int|
            0 <= j < place ==> spec_hue_distance(spec_seed_hue(seed), spec_hue(colours[place]))
                < spec_hue_distance(spec_seed_hue(seed), spec_hue(#[trigger] colours[j])))),
{
}

/// UC-3, in values, for the identity colours (UC-10): red's hue and a dull
/// olive's, 45 degrees.
pub proof fn lemma_uc3_the_hue_of_an_olive()
    ensures
        spec_hue(Rgb { red: 255, green: 0, blue: 0 }) == 0,
        spec_hue(Rgb { red: 128, green: 112, blue: 64 }) == 4_500,
{
    assert(spec_hue(Rgb { red: 255, green: 0, blue: 0 }) == 0) by (compute_only);
    assert(spec_hue(Rgb { red: 128, green: 112, blue: 64 }) == 4500) by (compute_only);
}

} // verus!
