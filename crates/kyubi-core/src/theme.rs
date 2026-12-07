// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Theme contrast: which of a theme's colours do not reach the contrast the
//! design asks of them.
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
use crate::rich_text::{Rgb, luminance};
#[cfg(verus_only)]
use crate::rich_text::{spec_contrast_ok, spec_luminance};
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
    proof {
        lemma_surface_begun(*theme, start, back);
    }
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
        lemma_surface_ranks(*theme, back);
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
    lemma_listed_once(found);
    lemma_one_list(found, other);
}

/// No pair of findings is listed before itself, and of two findings at most
/// one is listed before the other.
proof fn lemma_listed_before_is_strict(one: ContrastFinding, other: ContrastFinding)
    ensures
        !spec_listed_before(one, one),
        spec_listed_before(one, other) ==> !spec_listed_before(other, one),
{
}

/// A list where each finding is listed before every later one holds no
/// finding twice.
proof fn lemma_listed_once(found: Seq<ContrastFinding>)
    requires
        forall|j: int, k: int|
            0 <= j < k < found.len() ==> spec_listed_before(
                #[trigger] found[j],
                #[trigger] found[k],
            ),
    ensures
        found.no_duplicates(),
{
    assert forall|j: int, k: int|
        0 <= j < found.len() && 0 <= k < found.len() && j != k implies found[j] != found[k] by {
        if j < k {
            lemma_listed_before_is_strict(found[j], found[k]);
        } else {
            lemma_listed_before_is_strict(found[k], found[j]);
        }
    }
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
        assert(one =~= other);
    } else {
        assert(one.contains(one[0]));
        assert(other.len() > 0);
        assert(other.contains(other[0]));
        let m = choose|m: int| 0 <= m < other.len() && other[m] == one[0];
        let n = choose|n: int| 0 <= n < one.len() && one[n] == other[0];
        if m > 0 {
            lemma_listed_before_is_strict(other[0], other[m]);
        }
        if n > 0 {
            lemma_listed_before_is_strict(one[0], one[n]);
        }
        assert(one[0] == other[0]);
        let first = one[0];
        let rest = one.drop_first();
        let others = other.drop_first();
        assert forall|finding: ContrastFinding| #[trigger]
            rest.contains(finding) <==> others.contains(finding) by {
            if rest.contains(finding) {
                let i = choose|i: int| 0 <= i < rest.len() && rest[i] == finding;
                lemma_listed_before_is_strict(one[0], one[i + 1]);
                assert(one.contains(finding));
                let k = choose|k: int| 0 <= k < other.len() && other[k] == finding;
                assert(k != 0);
                assert(others[k - 1] == finding);
            }
            if others.contains(finding) {
                let i = choose|i: int| 0 <= i < others.len() && others[i] == finding;
                lemma_listed_before_is_strict(other[0], other[i + 1]);
                assert(other.contains(finding));
                let k = choose|k: int| 0 <= k < one.len() && one[k] == finding;
                assert(k != 0);
                assert(rest[k - 1] == finding);
            }
        }
        lemma_one_list(rest, others);
        assert(one =~= seq![first] + rest);
        assert(other =~= seq![first] + others);
    }
}

/// Before any foreground of a surface is checked, the findings are those
/// there before.
proof fn lemma_surface_begun(theme: ThemeColours, start: Seq<ContrastFinding>, back: Token)
    requires
        spec_surface(back),
        forall|k: int|
            0 <= k < start.len() ==> spec_back_rank((#[trigger] start[k]).back) < spec_back_rank(
                back,
            ),
        forall|j: int, k: int|
            0 <= j < k < start.len() ==> spec_listed_before(
                #[trigger] start[j],
                #[trigger] start[k],
            ),
    ensures
        spec_surface_done(theme, start, start, back, 0),
{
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
                assert(before[i] == finding);
            }
            if before.contains(finding) {
                let i = choose|i: int| 0 <= i < before.len() && before[i] == finding;
                assert(after[i] == finding);
            }
        }
    }
}

/// Every failing pair on a surface has a foreground ranked below the
/// account colours' end, so once those are checked, every one is.
proof fn lemma_surface_ranks(theme: ThemeColours, back: Token)
    requires
        spec_surface(back),
    ensures
        forall|finding: ContrastFinding|
            finding.back == back && #[trigger] spec_fails(theme, finding) ==> spec_fore_rank(
                finding.fore,
            ) < 7 + theme.accounts@.len(),
{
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
                assert(before[i] == finding);
            }
            if before.contains(finding) {
                let i = choose|i: int| 0 <= i < before.len() && before[i] == finding;
                assert(found[i] == finding);
            }
        }
    }
    lemma_listed_once(found);
}

} // verus!
