// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Text files: whether a file claims to be text, when it is fetched and which
//! body is accepted, how its bytes are read, which of its characters are
//! named instead of drawn, and the rows it is drawn in.
//!
//! Component 124 of [verification.md](../../../docs/verification.md), "Text
//! files", properties TF-1 to TF-22, for D570, D571 and D1202 of
//! [architecture.md](../../../docs/architecture.md#decision-records). The
//! sender chooses a file's name, its declared type and size, and what is in
//! it.
//!
//! [`text_claim`] says from the name and the type whether kyubi looks at all.
//! [`text_fetch`] says what is done for a file, for its preview in the
//! timeline or for the viewer, and [`text_kept`] whether the body that came is
//! accepted. As for images ([`crate::egress::preview_fetch`],
//! [`crate::received::image_fetch`]), the first reads the size the sender
//! declared until the shell has measured a body, the SDK reads a body whole
//! before the shell can measure it, and whether a server may be asked at all
//! stays [`crate::egress::media_loads`]'s.
//!
//! [`text_code`] says in which encoding the bytes are, and the shell decodes
//! them strictly. [`reads_as_text`] says of the characters whether they are a
//! text. [`char_shown`] says of one character whether it is drawn, or named
//! because it cannot be seen, [`char_name`] what its name is, and
//! [`text_rows`] cuts the text into the rows of a window and [`text_card`]
//! into those of the timeline's card.
//!
//! [`markdown_view`] says whether a Markdown file is rendered or shown as its
//! source alone, and [`line_highlighted`] which lines are coloured.
use vstd::prelude::*;

use crate::media_limits::MediaLimits;
#[cfg(verus_only)]
use crate::media_limits::{lemma_bl4_the_defaults_in_values, spec_default_limits};

mod bounds;
pub(crate) mod claim;
mod rows;

pub use bounds::{
    HIGHLIGHT_BYTES, HIGHLIGHT_LINE_BYTES, MARKDOWN_BYTES, MARKDOWN_DEPTH, MARKDOWN_RAW,
    MarkdownView, line_highlighted, markdown_view,
};
pub use claim::{TextClaim, text_claim};
// How a declared type is read (TF-3), for `crate::decoding::drawing`, and ASCII
// capitals as small letters, for `crate::attachment::svg`.
pub(crate) use claim::{characters, folded, small, type_places};
#[cfg(verus_only)]
pub(crate) use claim::{
    lemma_a_drawing_is_a_text, lemma_svg_name, lemma_type_parts, spec_before_parameters,
    spec_folded, spec_last_dot, spec_small, spec_text_claim, spec_without_first_spaces,
    spec_without_last_spaces,
};
pub use rows::{CARD_CHARS, CARD_LINES, RowModel, TextRow, text_card, text_rows};

verus! {

/// What is known of a file someone sent, and what it is wanted for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SentText {
    /// Whether the file claims to be text: [`text_claim`] of its name and its
    /// declared type is not [`TextClaim::Nothing`].
    pub claimed: bool,
    /// Whether the file's bytes were read before and are no text: they are not
    /// in the encoding [`text_code`] named, or [`reads_as_text`] refused their
    /// characters. Not set for a body that was only too large ([`text_kept`]).
    pub refused: bool,
    /// Whether the file is the account's own upload that is still being sent,
    /// so that its bytes are in the account's own media store and on no server
    /// yet. The shell sets it only for the account's own local echo whose
    /// source is the SDK's local URI, never from what a remote event says: the
    /// same fact as [`crate::egress::PreviewImage`]'s.
    pub pending: bool,
    /// The file's size in bytes: the length of its body where the shell has
    /// measured one, accepted or not; else as the sender declared it
    /// (`info.size`); `None` when neither is known.
    pub size: Option<u64>,
    /// Whether the user opened the file in the viewer. Without that it is
    /// wanted for its preview in the timeline.
    pub opened: bool,
}

/// What to do for a text file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextFetch {
    /// Read it from the account's own media store. No request goes out.
    Stored,
    /// Fetch it, whole, if [`crate::egress::media_loads`] allows it too.
    Fetch,
    /// Fetch nothing for the preview. The viewer fetches the file when the
    /// user opens it.
    NotLoaded,
    /// Fetch nothing: the file is known to be larger than
    /// [`MediaLimits::text_bytes`].
    TooLarge,
    /// Fetch nothing: the file does not claim to be text, or was read before
    /// and is none.
    NotText,
}

/// TF-9. The most bytes a body may have, by what it is wanted for.
pub closed spec fn spec_text_limit(opened: bool, limits: MediaLimits) -> u64 {
    if opened {
        limits.spec_text_bytes()
    } else {
        limits.spec_text_preview_bytes()
    }
}

/// TF-5 to TF-8. What is done for a file: nothing where it does not claim to
/// be text or proved to be none; a read from the store for a pending upload; nothing for one known
/// to be too large; and a fetch for the viewer, and for the preview where the
/// size is known and small.
pub closed spec fn spec_text_fetch(file: SentText, limits: MediaLimits) -> TextFetch {
    if !file.claimed || file.refused {
        TextFetch::NotText
    } else if file.pending {
        TextFetch::Stored
    } else {
        match file.size {
            Some(bytes) => if bytes > limits.spec_text_bytes() {
                TextFetch::TooLarge
            } else if bytes <= spec_text_limit(file.opened, limits) {
                TextFetch::Fetch
            } else {
                TextFetch::NotLoaded
            },
            None => if file.opened {
                TextFetch::Fetch
            } else {
                TextFetch::NotLoaded
            },
        }
    }
}

/// TF-9. Whether a body of `body` bytes is accepted.
pub closed spec fn spec_text_kept(body: u64, opened: bool, limits: MediaLimits) -> bool {
    body <= spec_text_limit(opened, limits)
}

/// Decides what is done for a file: for its preview in the timeline, or, where
/// the user opened it, for the viewer.
///
/// - TF-5: a file that does not claim to be text, or whose bytes were read
///   before and are none, is `NotText`, whatever else is known of it, and only
///   such a file is.
/// - TF-6: of the others, a pending upload is read from the account's own
///   store, whatever its size, and only a pending upload is.
/// - TF-7: any other is `TooLarge` exactly when its size is known and more
///   than [`MediaLimits::text_bytes`], opened or not.
/// - TF-8: what is left is fetched when it was opened. When it was not, it is
///   fetched exactly when its size is known and at most
///   [`MediaLimits::text_preview_bytes`], and is `NotLoaded` otherwise: a file
///   of unknown size is never fetched unasked.
/// - TF-17: the function has no precondition and never panics.
pub fn text_fetch(file: &SentText, limits: &MediaLimits) -> (answer: TextFetch)
    ensures
        answer == spec_text_fetch(*file, *limits),
        // TF-5. No text, exactly when nothing claims it or its bytes are none.
        answer == TextFetch::NotText <==> !file.claimed || file.refused,
        // TF-6. The account's own store, exactly for a pending upload.
        answer == TextFetch::Stored <==> file.claimed && !file.refused && file.pending,
        // TF-7. Too large, exactly when the size is known and over
        // what the viewer shows.
        answer == TextFetch::TooLarge <==> {
            &&& file.claimed
            &&& !file.refused
            &&& !file.pending
            &&& file.size is Some
            &&& file.size->0 > limits.spec_text_bytes()
        },
        // TF-8. Fetched: opened, unless it is known to be too large; or for
        // the preview, where the size is known and at most a
        // preview's.
        answer == TextFetch::Fetch <==> {
            &&& file.claimed
            &&& !file.refused
            &&& !file.pending
            &&& {
                ||| file.opened && (file.size is None || file.size->0 <= limits.spec_text_bytes())
                ||| !file.opened && file.size is Some && file.size->0
                    <= limits.spec_text_preview_bytes()
            }
        },
        // TF-8. Not loaded: a preview alone, of a size that is not known, or
        // is more than a preview's and not too large for the viewer.
        answer == TextFetch::NotLoaded <==> {
            &&& file.claimed
            &&& !file.refused
            &&& !file.pending
            &&& !file.opened
            &&& (file.size is None || limits.spec_text_preview_bytes() < file.size->0
                <= limits.spec_text_bytes())
        },
{
    if !file.claimed || file.refused {
        TextFetch::NotText
    } else if file.pending {
        TextFetch::Stored
    } else {
        match file.size {
            Some(bytes) => if bytes > limits.text_bytes() {
                TextFetch::TooLarge
            } else if text_kept(bytes, file.opened, limits) {
                TextFetch::Fetch
            } else {
                TextFetch::NotLoaded
            },
            None => if file.opened {
                TextFetch::Fetch
            } else {
                TextFetch::NotLoaded
            },
        }
    }
}

/// Says whether a body of `body` measured bytes is accepted, whether it was
/// fetched or read from the store. `opened` is that of the [`SentText`] it was
/// asked for with. A refused body is neither kept nor decoded, and the shell
/// gives its length from then on as the file's size.
///
/// TF-9: it is accepted exactly when it has at most
/// [`MediaLimits::text_bytes`] bytes for the viewer, and at most
/// [`MediaLimits::text_preview_bytes`] for the preview. TF-17: the function has no precondition and never panics.
pub fn text_kept(body: u64, opened: bool, limits: &MediaLimits) -> (kept: bool)
    ensures
        kept == spec_text_kept(body, opened, *limits),
        opened ==> (kept <==> body <= limits.spec_text_bytes()),
        !opened ==> (kept <==> body <= limits.spec_text_preview_bytes()),
        // TF-9. And never more than 64 MiB, or 4 MiB unasked, whatever the settings
        // say.
        kept ==> body <= 67_108_864,
        kept && !opened ==> body <= 4_194_304,
{
    if opened {
        body <= limits.text_bytes()
    } else {
        body <= limits.text_preview_bytes()
    }
}

/// TF-5, TF-6. Nothing else matters to a file that claims nothing or proved to
/// be no text, and nothing but its being pending to a pending upload that may
/// be one; and no other file shares the answer of either.
pub proof fn lemma_tf6_what_matters_alone(a: SentText, b: SentText, limits: MediaLimits)
    ensures
        ({
            let may_be = |file: SentText| file.claimed && !file.refused;
            &&& !may_be(a) && !may_be(b) ==> spec_text_fetch(a, limits) == spec_text_fetch(
                b,
                limits,
            )
            &&& !may_be(a) && may_be(b) ==> spec_text_fetch(a, limits) != spec_text_fetch(b, limits)
            &&& may_be(a) && may_be(b) && a.pending && b.pending ==> spec_text_fetch(a, limits)
                == spec_text_fetch(b, limits)
            &&& may_be(a) && may_be(b) && a.pending && !b.pending ==> spec_text_fetch(a, limits)
                != spec_text_fetch(b, limits)
        }),
{
}

/// TF-8. Opening a file only adds: what its preview fetches the viewer fetches
/// too, what the preview does not load the viewer fetches, and every other
/// answer is the same for both. So a file that was opened is never answered
/// with "not loaded".
pub proof fn lemma_tf8_opening_only_adds(file: SentText, limits: MediaLimits)
    requires
        limits.spec_in_bounds(),
    ensures
        ({
            let preview = spec_text_fetch(SentText { opened: false, ..file }, limits);
            let viewer = spec_text_fetch(SentText { opened: true, ..file }, limits);
            &&& preview is Fetch || preview is NotLoaded <==> viewer is Fetch
            &&& !(preview is NotLoaded) ==> viewer == preview
            &&& !(viewer is NotLoaded)
        }),
{
}

/// TF-7, TF-8. A smaller file is never held back where a larger one is
/// fetched. For the viewer a file of unknown size is answered as one of no
/// bytes, and for the preview as any, `unseen`, that is too large for it and not
/// for the viewer.
pub proof fn lemma_tf8_only_a_size_holds_back(
    smaller: u64,
    larger: u64,
    opened: bool,
    limits: MediaLimits,
    unseen: u64,
)
    requires
        smaller <= larger,
    ensures
        ({
            let answer = |size: Option<u64>, opened: bool|
                spec_text_fetch(
                    SentText { claimed: true, refused: false, pending: false, size, opened },
                    limits,
                );
            &&& answer(Some(larger), opened) is Fetch ==> answer(Some(smaller), opened) is Fetch
            &&& answer(None, true) == answer(Some(0), true)
            &&& limits.spec_text_preview_bytes() < unseen <= limits.spec_text_bytes() ==> answer(
                None,
                false,
            ) == answer(Some(unseen), false)
        }),
{
}

/// TF-9. A refused body is not fetched again for what it was refused for, and
/// an accepted one is not refused: asked about with the measured length of its
/// body as its size, a file is fetched exactly when that body is accepted. And
/// a body refused for the preview is fetched for the viewer exactly when the
/// viewer accepts it.
pub proof fn lemma_tf9_a_refused_body_is_not_fetched_again(body: u64, limits: MediaLimits)
    requires
        limits.spec_in_bounds(),
    ensures
        ({
            let answer = |opened: bool|
                spec_text_fetch(
                    SentText {
                        claimed: true,
                        refused: false,
                        pending: false,
                        size: Some(body),
                        opened,
                    },
                    limits,
                );
            &&& answer(true) is Fetch <==> spec_text_kept(body, true, limits)
            &&& answer(false) is Fetch <==> spec_text_kept(body, false, limits)
            &&& answer(true) is TooLarge <==> !spec_text_kept(body, true, limits)
            &&& answer(false) is TooLarge <==> !spec_text_kept(body, true, limits)
            &&& answer(false) is NotLoaded <==> !spec_text_kept(body, false, limits)
                && spec_text_kept(body, true, limits)
            &&& spec_text_kept(body, false, limits) ==> spec_text_kept(body, true, limits)
        }),
{
}

/// TF-5 to TF-9 in values: 256 KiB is 262,144 bytes and 4 MiB is 4,194,304,
/// and the sizes on either side of each.
pub proof fn lemma_tf7_the_limits_in_values()
    ensures
        spec_default_limits().spec_text_preview_bytes() == 262_144,
        spec_default_limits().spec_text_bytes() == 4_194_304,
        spec_text_kept(0, false, spec_default_limits()) && spec_text_kept(
            0,
            true,
            spec_default_limits(),
        ),
        spec_text_kept(262_144, false, spec_default_limits()) && spec_text_kept(
            262_145,
            true,
            spec_default_limits(),
        ),
        !spec_text_kept(262_145, false, spec_default_limits()),
        spec_text_kept(4_194_304, true, spec_default_limits()),
        !spec_text_kept(4_194_305, true, spec_default_limits()) && !spec_text_kept(
            4_194_305,
            false,
            spec_default_limits(),
        ),
        !spec_text_kept(u64::MAX, true, spec_default_limits()) && !spec_text_kept(
            u64::MAX,
            false,
            spec_default_limits(),
        ),
        ({
            let limits = spec_default_limits();
            let preview = |size: Option<u64>|
                spec_text_fetch(
                    SentText { claimed: true, refused: false, pending: false, size, opened: false },
                    limits,
                );
            let viewer = |size: Option<u64>|
                spec_text_fetch(
                    SentText { claimed: true, refused: false, pending: false, size, opened: true },
                    limits,
                );
            let upload = |size: Option<u64>, opened: bool|
                spec_text_fetch(
                    SentText { claimed: true, refused: false, pending: true, size, opened },
                    limits,
                );
            let other = |pending: bool, size: Option<u64>, opened: bool|
                spec_text_fetch(
                    SentText { claimed: false, refused: false, pending, size, opened },
                    limits,
                );
            let read = |pending: bool, size: Option<u64>, opened: bool|
                spec_text_fetch(
                    SentText { claimed: true, refused: true, pending, size, opened },
                    limits,
                );
            &&& preview(None) == TextFetch::NotLoaded
            &&& preview(Some(0)) == TextFetch::Fetch
            &&& preview(Some(262_144)) == TextFetch::Fetch
            &&& preview(Some(262_145)) == TextFetch::NotLoaded
            &&& preview(Some(4_194_304)) == TextFetch::NotLoaded
            &&& preview(Some(4_194_305)) == TextFetch::TooLarge
            &&& viewer(None) == TextFetch::Fetch
            &&& viewer(Some(0)) == TextFetch::Fetch
            &&& viewer(Some(262_145)) == TextFetch::Fetch
            &&& viewer(Some(4_194_304)) == TextFetch::Fetch
            &&& viewer(Some(4_194_305)) == TextFetch::TooLarge
            &&& viewer(Some(u64::MAX)) == TextFetch::TooLarge
            &&& upload(None, false) == TextFetch::Stored
            &&& upload(Some(4_194_305), true) == TextFetch::Stored
            &&& other(false, Some(10), false) == TextFetch::NotText
            &&& other(true, None, true) == TextFetch::NotText
            &&& read(false, Some(10), false) == TextFetch::NotText
            &&& read(false, None, true) == TextFetch::NotText
            &&& read(false, Some(4_194_305), true) == TextFetch::NotText
            &&& read(true, Some(10), true) == TextFetch::NotText
        }),
{
    lemma_bl4_the_defaults_in_values();
}

/// TF-22. Under higher limits nothing is too large, and no body is refused, that
/// was not before; what was fetched, read from the store or no text still is; and
/// what was not loaded is not too large, and may be fetched now.
pub proof fn lemma_tf22_a_higher_limit_refuses_nothing_more(
    file: SentText,
    body: u64,
    opened: bool,
    lower: MediaLimits,
    higher: MediaLimits,
)
    requires
        lower.spec_nowhere_over(higher),
        lower.spec_in_bounds(),
    ensures
        ({
            let before = spec_text_fetch(file, lower);
            let after = spec_text_fetch(file, higher);
            &&& before is Fetch || before is Stored || before is NotText ==> after == before
            &&& before is NotLoaded ==> after is NotLoaded || after is Fetch
        }),
        spec_text_kept(body, opened, lower) ==> spec_text_kept(body, opened, higher),
{
}

/// TF-22, in values: a user who has 2 MiB shown in the timeline and 20 MiB in the
/// viewer, and one who has 1 KiB and 1 MiB.
pub proof fn lemma_tf22_limits_of_ones_own_in_values(limits: MediaLimits)
    ensures
        ({
            let answer = |size: u64, opened: bool|
                spec_text_fetch(
                    SentText {
                        claimed: true,
                        refused: false,
                        pending: false,
                        size: Some(size),
                        opened,
                    },
                    limits,
                );
            &&& limits.spec_text_preview_bytes() == 2_097_152 && limits.spec_text_bytes()
                == 20_971_520 ==> {
                &&& answer(2_097_152, false) is Fetch && spec_text_kept(2_097_152, false, limits)
                &&& answer(2_097_153, false) is NotLoaded
                &&& !spec_text_kept(2_097_153, false, limits)
                &&& answer(20_971_520, true) is Fetch && spec_text_kept(20_971_520, true, limits)
                &&& answer(20_971_521, true) is TooLarge && answer(20_971_521, false) is TooLarge
                &&& !spec_text_kept(20_971_521, true, limits)
            }
            &&& limits.spec_text_preview_bytes() == 1_024 && limits.spec_text_bytes() == 1_048_576
                ==> {
                &&& answer(1_024, false) is Fetch && spec_text_kept(1_024, false, limits)
                &&& answer(1_025, false) is NotLoaded && !spec_text_kept(1_025, false, limits)
                &&& answer(1_048_576, true) is Fetch && answer(1_048_577, true) is TooLarge
            }
        }),
{
}

/// The encoding a text's bytes are in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextCode {
    /// UTF-8, which is also what bytes without a mark are read as.
    Utf8,
    /// UTF-16, the low byte of each unit first.
    Utf16Le,
    /// UTF-16, the high byte of each unit first.
    Utf16Be,
}

/// TF-10. The encoding the bytes' byte order mark names, and how many bytes
/// the mark takes.
pub closed spec fn spec_text_code(bytes: Seq<u8>) -> (TextCode, int) {
    if seq![0xEFu8, 0xBBu8, 0xBFu8].is_prefix_of(bytes) {
        (TextCode::Utf8, 3)
    } else if seq![0xFFu8, 0xFEu8].is_prefix_of(bytes) {
        (TextCode::Utf16Le, 2)
    } else if seq![0xFEu8, 0xFFu8].is_prefix_of(bytes) {
        (TextCode::Utf16Be, 2)
    } else {
        (TextCode::Utf8, 0)
    }
}

/// Says in which encoding a file's bytes are, by the byte order mark they
/// begin with, and how many bytes that mark takes. The shell decodes what
/// stands after the mark, strictly: bytes that are not in the encoding are no
/// text.
///
/// TF-10: `EF BB BF` is UTF-8, `FF FE` UTF-16 with the low byte first and
/// `FE FF` with the high byte first; without a mark the bytes are read as
/// UTF-8 from the first on. TF-17: the function has no precondition and never
/// panics.
pub fn text_code(bytes: &[u8]) -> (r: (TextCode, usize))
    ensures
        r.0 == spec_text_code(bytes@).0,
        r.1 == spec_text_code(bytes@).1,
        // TF-10. Each mark, exactly when it stands there.
        r.0 == TextCode::Utf16Le <==> bytes@.len() >= 2 && bytes@[0] == 255 && bytes@[1] == 254,
        r.0 == TextCode::Utf16Be <==> bytes@.len() >= 2 && bytes@[0] == 254 && bytes@[1] == 255,
        r.1 == 3 <==> bytes@.len() >= 3 && bytes@[0] == 239 && bytes@[1] == 187 && bytes@[2] == 191,
        r.1 == 2 <==> r.0 != TextCode::Utf8,
        r.1 == 0 || r.1 == 2 || r.1 == 3,
        // What a caller cuts the bytes by.
        r.1 <= bytes@.len(),
{
    if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        (TextCode::Utf8, 3)
    } else if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        (TextCode::Utf16Le, 2)
    } else if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        (TextCode::Utf16Be, 2)
    } else {
        (TextCode::Utf8, 0)
    }
}

/// TF-10 in values: each mark with a text after it and alone, a part of one,
/// one that does not come first, UTF-32's, whose first half reads as UTF-16's,
/// and no bytes.
pub proof fn lemma_tf10_marks_in_values()
    ensures
        spec_text_code(seq![0xEFu8, 0xBBu8, 0xBFu8, 0x61u8]) == (TextCode::Utf8, 3int),
        spec_text_code(seq![0xEFu8, 0xBBu8, 0xBFu8]) == (TextCode::Utf8, 3int),
        spec_text_code(seq![0xEFu8, 0xBBu8]) == (TextCode::Utf8, 0int),
        spec_text_code(seq![0xFFu8, 0xFEu8, 0x61u8, 0x00u8]) == (TextCode::Utf16Le, 2int),
        spec_text_code(seq![0xFEu8, 0xFFu8, 0x00u8, 0x61u8]) == (TextCode::Utf16Be, 2int),
        spec_text_code(seq![0xFFu8, 0xFEu8]) == (TextCode::Utf16Le, 2int),
        spec_text_code(seq![0xFFu8]) == (TextCode::Utf8, 0int),
        spec_text_code(seq![0x61u8, 0xFEu8, 0xFFu8]) == (TextCode::Utf8, 0int),
        spec_text_code(seq![0xFFu8, 0xFEu8, 0x00u8, 0x00u8]) == (TextCode::Utf16Le, 2int),
        spec_text_code(seq![0x00u8, 0x00u8, 0xFEu8, 0xFFu8]) == (TextCode::Utf8, 0int),
        spec_text_code(seq![0x61u8, 0x62u8, 0x63u8]) == (TextCode::Utf8, 0int),
        spec_text_code(Seq::<u8>::empty()) == (TextCode::Utf8, 0int),
{
}

/// TF-11. Whether characters are a text: none of them is NUL.
pub closed spec fn spec_reads_as_text(text: Seq<char>) -> bool {
    !text.contains('\0')
}

/// Says whether the characters a file's bytes were decoded to are a text. The
/// shell asks it of a strict decoding alone.
///
/// TF-11: they are exactly when none of them is NUL (U+0000), which programs
/// and archives hold and no text does. Nothing else speaks against it, so a
/// file of no bytes is a text. TF-17: the function has no precondition and
/// never panics.
pub fn reads_as_text(text: &[char]) -> (reads: bool)
    ensures
        reads == spec_reads_as_text(text@),
        reads <==> forall|i: int| 0 <= i < text@.len() ==> (#[trigger] text@[i]) as u32 != 0,
{
    let mut at: usize = 0;
    while at < text.len()
        invariant
            at <= text@.len(),
            forall|i: int| 0 <= i < at ==> #[trigger] text@[i] != '\0',
        decreases text@.len() - at,
    {
        if text[at] == '\0' {
            return false;
        }
        at += 1;
    }
    true
}

/// TF-11. Two parts are a text together exactly when each is one, wherever the
/// cut is; and in values, no characters, other controls, and a NUL last.
pub proof fn lemma_tf11_each_part_is_a_text(one: Seq<char>, other: Seq<char>)
    ensures
        spec_reads_as_text(one + other) <==> spec_reads_as_text(one) && spec_reads_as_text(other),
        spec_reads_as_text(Seq::<char>::empty()),
        spec_reads_as_text(seq!['a', '\u{1b}', '\u{fffd}', '\u{7}']),
        !spec_reads_as_text(seq!['\0']),
        !spec_reads_as_text(seq!['a', '\n', '\0']),
{
    let both = one + other;
    if one.contains('\0') {
        let i = choose|i: int| 0 <= i < one.len() && one[i] == '\0';
        assert(both[i] == '\0');
    }
    if other.contains('\0') {
        let i = choose|i: int| 0 <= i < other.len() && other[i] == '\0';
        assert(both[one.len() + i] == '\0');
    }
    if both.contains('\0') {
        let i = choose|i: int| 0 <= i < both.len() && both[i] == '\0';
    }
    assert(seq!['\0'][0] == '\0');
}

/// How a character of a text file is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CharShown {
    /// As itself. The two line ends are this too, though no row holds one.
    Itself,
    /// As the space up to the next stop.
    Tab,
    /// As its name in another colour, since it cannot be seen or changes how
    /// others read: [`char_name`].
    Named,
}

/// TF-12. Whether a character is a control that is no tab and ends no line:
/// the rest of C0, DEL and C1.
pub closed spec fn spec_plain_control(c: char) -> bool {
    let code = c as u32;
    ||| code <= 0x1F && code != 0x09 && code != 0x0A && code != 0x0D
    ||| 0x7F <= code <= 0x9F
}

/// TF-12. Whether a character is one of the twelve that turn the direction of
/// the text about them (Unicode's `Bidi_Control`).
pub closed spec fn spec_turns_the_text(c: char) -> bool {
    let code = c as u32;
    ||| code == 0x061C
    ||| 0x200E <= code <= 0x200F
    ||| 0x202A <= code <= 0x202E
    ||| 0x2066 <= code <= 0x2069
}

/// TF-12. Whether a character is one of the two joiners, ZWNJ and ZWJ.
pub closed spec fn spec_joiner(c: char) -> bool {
    0x200C <= c as u32 <= 0x200D
}

/// TF-12. Whether a character is a variation selector (Unicode's
/// `Variation_Selector`): Mongolian's, the sixteen of the basic plane and the
/// 240 of the supplement.
pub closed spec fn spec_selector(c: char) -> bool {
    let code = c as u32;
    ||| 0x180B <= code <= 0x180D
    ||| code == 0x180F
    ||| 0xFE00 <= code <= 0xFE0F
    ||| 0xE0100 <= code <= 0xE01EF
}

/// TF-12. Whether a joiner or a variation selector stands after a character it
/// can belong to. A joiner belongs to one of the scripts from U+0600 on, or to
/// an emoji with its selector; a selector to a character outside ASCII, and
/// U+FE0F to the twelve of the keycaps as well. Neither belongs to a joiner,
/// nor a selector to a selector.
pub closed spec fn spec_has_a_base(c: char, before: Option<char>) -> bool {
    match before {
        None => false,
        Some(base) => if spec_joiner(c) {
            base as u32 >= 0x0600 && !spec_joiner(base)
        } else {
            ||| base as u32 >= 0x80 && !spec_selector(base) && !spec_joiner(base)
            ||| c == '\u{fe0f}' && ('0' <= base <= '9' || base == '#' || base == '*')
        },
    }
}

/// TF-12. Whether a character has no width or no ink: what Unicode says a
/// program should draw as nothing (`Default_Ignorable_Code_Point`), but for
/// the two joiners and the variation selectors, and the annotation marks.
pub closed spec fn spec_unseen(c: char) -> bool {
    let code = c as u32;
    ||| code == 0x00AD
    ||| code == 0x034F
    ||| 0x115F <= code <= 0x1160
    ||| 0x17B4 <= code <= 0x17B5
    ||| code == 0x180E
    ||| code == 0x200B
    ||| 0x2060 <= code <= 0x2065
    ||| 0x206A <= code <= 0x206F
    ||| code == 0x3164
    ||| code == 0xFEFF
    ||| code == 0xFFA0
    ||| 0xFFF0 <= code <= 0xFFFB
    ||| 0x1BCA0 <= code <= 0x1BCA3
    ||| 0x1D173 <= code <= 0x1D17A
    ||| 0xE0000 <= code <= 0xE00FF
    ||| 0xE01F0 <= code <= 0xE0FFF
}

/// TF-12. How a character is drawn: a tab as space, and as its name one that
/// is a control, turns the text, is not seen, or parts lines without being a
/// line end here (U+2028 and U+2029), and a joiner or a variation selector
/// that stands after nothing it can belong to.
pub closed spec fn spec_char_shown(c: char, before: Option<char>) -> CharShown {
    if c == '\t' {
        CharShown::Tab
    } else if spec_plain_control(c) || spec_turns_the_text(c) || spec_unseen(c) || c as u32
        == 0x2028 || c as u32 == 0x2029 {
        CharShown::Named
    } else if (spec_joiner(c) || spec_selector(c)) && !spec_has_a_base(c, before) {
        CharShown::Named
    } else {
        CharShown::Itself
    }
}

/// Whether a character is a control that is no tab and ends no line (TF-12).
fn plain_control(c: char) -> (r: bool)
    ensures
        r == spec_plain_control(c),
{
    matches!(c as u32, 0x00..=0x08 | 0x0B..=0x0C | 0x0E..=0x1F | 0x7F..=0x9F)
}

/// Whether a character turns the direction of the text about it (TF-12).
fn turns_the_text(c: char) -> (r: bool)
    ensures
        r == spec_turns_the_text(c),
{
    matches!(c as u32, 0x061C | 0x200E..=0x200F | 0x202A..=0x202E | 0x2066..=0x2069)
}

/// Whether a character is ZWNJ or ZWJ (TF-12).
fn joiner(c: char) -> (r: bool)
    ensures
        r == spec_joiner(c),
{
    matches!(c as u32, 0x200C..=0x200D)
}

/// Whether a character is a variation selector (TF-12).
fn selector(c: char) -> (r: bool)
    ensures
        r == spec_selector(c),
{
    matches!(c as u32, 0x180B..=0x180D | 0x180F | 0xFE00..=0xFE0F | 0xE0100..=0xE01EF)
}

/// Whether a joiner or a variation selector stands after a character it can
/// belong to (TF-12).
fn has_a_base(c: char, before: Option<char>) -> (r: bool)
    ensures
        r == spec_has_a_base(c, before),
{
    match before {
        None => false,
        Some(base) => if joiner(c) {
            base as u32 >= 0x0600 && !joiner(base)
        } else {
            base as u32 >= 0x80 && !selector(base) && !joiner(base) || c == '\u{fe0f}'
                && matches!(base, '0'..='9' | '#' | '*')
        },
    }
}

/// Whether a character has no width or no ink (TF-12).
fn unseen(c: char) -> (r: bool)
    ensures
        r == spec_unseen(c),
{
    matches!(
        c as u32,
        0x00AD | 0x034F | 0x115F..=0x1160 | 0x17B4..=0x17B5 | 0x180E | 0x200B | 0x2060..=0x2065
            | 0x206A..=0x206F | 0x3164 | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFFB | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A | 0xE0000..=0xE00FF | 0xE01F0..=0xE0FFF
    )
}

/// Says how a character of a text file is drawn. `before` is the character
/// before it in the same line, whatever row that is in, and `None` at the
/// beginning of a line.
///
/// TF-12: a tab is `Tab`. `Named` are the controls but the tab and the two
/// line ends; the characters that turn the direction of the text; those that
/// have no width or no ink; and U+2028 and U+2029. ZWNJ and ZWJ (U+200C and
/// U+200D) are `Itself` exactly after a character from U+0600 on that is
/// neither of them, and `Named` elsewhere. A variation selector is `Itself`
/// exactly after a character from U+0080 on that is neither a selector nor a
/// joiner, and U+FE0F after an ASCII digit, `#` and `*` too, and `Named`
/// elsewhere. Every other character is `Itself`. TF-17: the function has no
/// precondition and never panics.
pub fn char_shown(c: char, before: Option<char>) -> (shown: CharShown)
    ensures
        shown == spec_char_shown(c, before),
        // TF-12. A tab, exactly.
        shown == CharShown::Tab <==> c as u32 == 9,
        // What is always drawn: the line ends, printable ASCII, the rest of
        // Latin-1 but the soft hyphen.
        c as u32 == 10 || c as u32 == 13 ==> shown == CharShown::Itself,
        32 <= c as u32 <= 126 ==> shown == CharShown::Itself,
        160 <= c as u32 <= 255 ==> (shown == CharShown::Named <==> c as u32 == 173),
        // Every other control is named.
        c as u32 <= 159 && !(32 <= c as u32 <= 126) && !(c as u32 == 9 || c as u32 == 10 || c as u32
            == 13) ==> shown == CharShown::Named,
        // A joiner, by the character before it.
        c as u32 == 8204 || c as u32 == 8205 ==> (shown == CharShown::Itself <==> {
            &&& before is Some
            &&& (before->0) as u32 >= 1536
            &&& (before->0) as u32 != 8204
            &&& (before->0) as u32 != 8205
        }),
        // No name has more than five digits.
        shown == CharShown::Named ==> c as u32 <= 0xE_0FFF,
{
    if matches!(c, ' '..='~') {
        // Most of a file: none of the questions below is asked.
        CharShown::Itself
    } else if c == '\t' {
        CharShown::Tab
    } else if plain_control(c) || turns_the_text(c) || unseen(c)
        || matches!(c as u32, 0x2028..=0x2029) || (joiner(c) || selector(c)) && !has_a_base(
        c,
        before,
    ) {
        CharShown::Named
    } else {
        CharShown::Itself
    }
}

/// TF-12 in values, the ones that are named whatever stands before them: both
/// ends of each stretch.
pub proof fn lemma_tf12_named_characters_in_values(before: Option<char>)
    ensures
        ({
            let named = |c: char| spec_char_shown(c, before) == CharShown::Named;
            // The controls.
            &&& named('\0') && named('\u{8}') && named('\u{b}') && named('\u{c}')
            &&& named('\u{e}') && named('\u{1b}') && named('\u{1f}')
            &&& named('\u{7f}') && named('\u{80}') && named('\u{85}') && named(
                '\u{9f}',
            )
            // What turns the direction of the text.
            &&& named('\u{61c}') && named('\u{200e}') && named('\u{200f}')
            &&& named('\u{202a}') && named('\u{202b}') && named('\u{202c}')
            &&& named('\u{202d}') && named('\u{202e}')
            &&& named('\u{2066}') && named('\u{2067}') && named('\u{2068}') && named(
                '\u{2069}',
            )
            // What cannot be seen.
            &&& named('\u{ad}') && named('\u{34f}') && named('\u{115f}') && named('\u{1160}')
            &&& named('\u{17b4}') && named('\u{17b5}') && named('\u{180e}') && named('\u{200b}')
            &&& named('\u{2060}') && named('\u{2064}') && named('\u{2065}')
            &&& named('\u{206a}') && named('\u{206f}') && named('\u{3164}') && named('\u{feff}')
            &&& named('\u{ffa0}') && named('\u{fff0}') && named('\u{fff9}') && named('\u{fffb}')
            &&& named('\u{1bca0}') && named('\u{1bca3}') && named('\u{1d173}') && named('\u{1d17a}')
            &&& named('\u{e0000}') && named('\u{e0001}') && named('\u{e0041}') && named('\u{e007f}')
            &&& named('\u{e00ff}') && named('\u{e01f0}') && named(
                '\u{e0fff}',
            )
            // What parts lines elsewhere.
            &&& named('\u{2028}') && named('\u{2029}')
        }),
{
}

/// TF-12 in values, the ones that are drawn whatever stands before them: the
/// neighbours of each stretch, spaces of other widths, and letters.
pub proof fn lemma_tf12_drawn_characters_in_values(before: Option<char>)
    ensures
        ({
            let drawn = |c: char| spec_char_shown(c, before) == CharShown::Itself;
            &&& spec_char_shown('\t', before) == CharShown::Tab
            &&& drawn('\n') && drawn('\r') && drawn(' ') && drawn('~') && drawn('a')
            &&& drawn('\u{a0}') && drawn('\u{ac}') && drawn('\u{ae}')
            &&& drawn('\u{34e}') && drawn('\u{350}') && drawn('\u{61b}') && drawn('\u{61d}')
            &&& drawn('\u{115e}') && drawn('\u{1161}') && drawn('\u{17b3}') && drawn('\u{17b6}')
            &&& drawn('\u{180a}') && drawn('\u{1810}') && drawn('\u{fdff}') && drawn(
                '\u{fe10}',
            )
            // Spaces, and what stands beside the stretches of U+2000.
            &&& drawn('\u{200a}') && drawn('\u{2010}') && drawn('\u{2027}') && drawn('\u{202f}')
            &&& drawn('\u{205f}') && drawn('\u{2070}') && drawn('\u{2800}') && drawn('\u{3000}')
            &&& drawn('\u{3163}') && drawn('\u{3165}') && drawn('\u{fefe}') && drawn('\u{ff00}')
            &&& drawn('\u{ff9f}') && drawn('\u{ffa1}') && drawn('\u{ffef}') && drawn('\u{fffc}')
            &&& drawn('\u{fffd}') && drawn('\u{1bc9f}') && drawn('\u{1bca4}')
            &&& drawn('\u{1d172}') && drawn('\u{1d17b}') && drawn('\u{dffff}') && drawn('\u{e1000}')
            &&& drawn('\u{301}') && drawn('\u{627}') && drawn('\u{6f22}') && drawn('\u{1f98a}')
            &&& drawn('\u{10ffff}')
        }),
{
}

/// TF-12 in values, the joiners and the variation selectors, each after what
/// it can belong to and after what it cannot.
pub proof fn lemma_tf12_joiners_and_selectors_in_values()
    ensures
        ({
            let drawn = |before: char, c: char|
                spec_char_shown(c, Some(before)) == CharShown::Itself;
            let named = |before: char, c: char|
                spec_char_shown(c, Some(before)) == CharShown::Named;
            let first = |c: char| spec_char_shown(c, None) == CharShown::Named;
            // Persian, Devanagari, a family, a heart on fire.
            &&& drawn('\u{6cc}', '\u{200c}') && drawn('\u{94d}', '\u{200d}')
            &&& drawn('\u{1f468}', '\u{200d}') && drawn('\u{fe0f}', '\u{200d}')
            &&& drawn('\u{600}', '\u{200c}') && named(
                '\u{5ff}',
                '\u{200c}',
            )
            // Between Latin letters, after another joiner, first in a line.
            &&& named('a', '\u{200c}') && named('\u{e9}', '\u{200d}')
            &&& named('1', '\u{200d}') && named(' ', '\u{200d}')
            &&& named('\u{200c}', '\u{200c}') && named('\u{200d}', '\u{200c}')
            &&& named('\u{200c}', '\u{200d}') && named('\u{200d}', '\u{200d}')
            &&& first('\u{200c}') && first(
                '\u{200d}',
            )
            // Emoji, a sign, a Japanese name, Mongolian.
            &&& drawn('\u{2764}', '\u{fe0f}') && drawn('\u{a9}', '\u{fe0e}')
            &&& drawn('\u{845b}', '\u{e0100}') && drawn('\u{845b}', '\u{e01ef}')
            &&& drawn('\u{1820}', '\u{180b}') && drawn('\u{1820}', '\u{180d}')
            &&& drawn('\u{1820}', '\u{180f}') && drawn('\u{6f22}', '\u{fe00}')
            &&& drawn('\u{80}', '\u{fe0f}') && named(
                '\u{7f}',
                '\u{fe0f}',
            )
            // The keycaps, whose selector is U+FE0F and no other.
            &&& drawn('0', '\u{fe0f}') && drawn('9', '\u{fe0f}') && drawn('#', '\u{fe0f}')
            &&& drawn('*', '\u{fe0f}') && named('1', '\u{fe0e}') && named('1', '\u{e0100}')
            &&& named('/', '\u{fe0f}') && named(':', '\u{fe0f}') && named('"', '\u{fe0f}')
            &&& named('$', '\u{fe0f}') && named(')', '\u{fe0f}') && named(
                '+',
                '\u{fe0f}',
            )
            // After ASCII, another selector or a joiner, first in a line.
            &&& named('a', '\u{fe0f}') && named('a', '\u{e0100}') && named(' ', '\u{180b}')
            &&& named('\u{fe0f}', '\u{fe0f}') && named('\u{e0100}', '\u{e01ef}')
            &&& named('\u{180b}', '\u{180d}') && named('\u{200d}', '\u{fe0f}')
            &&& named('\u{200c}', '\u{180f}')
            &&& first('\u{180b}') && first('\u{180f}') && first('\u{fe00}') && first('\u{fe0f}')
            &&& first('\u{e0100}') && first('\u{e01ef}')
        }),
{
}

/// TF-12. A run of joiners and variation selectors is seen. Of two joiners, and
/// of two selectors, the second is named; and of three of either kind in any
/// order, the second or the third is.
pub proof fn lemma_tf12_a_run_is_seen(one: char, two: char, three: char)
    ensures
        ({
            let joins = |c: char| c == '\u{200c}' || c == '\u{200d}';
            let selects = |c: char|
                {
                    ||| '\u{180b}' <= c <= '\u{180d}'
                    ||| c == '\u{180f}'
                    ||| '\u{fe00}' <= c <= '\u{fe0f}'
                    ||| '\u{e0100}' <= c <= '\u{e01ef}'
                };
            let hides = |c: char| joins(c) || selects(c);
            &&& joins(one) && joins(two) ==> spec_char_shown(two, Some(one)) is Named
            &&& selects(one) && selects(two) ==> spec_char_shown(two, Some(one)) is Named
            &&& hides(one) && hides(two) && hides(three) ==> {
                ||| spec_char_shown(two, Some(one)) is Named
                ||| spec_char_shown(three, Some(two)) is Named
            }
        }),
{
}

/// TF-12. What stands before a character counts for the joiners and the
/// variation selectors alone, and a line end before it, or a space, counts as
/// the beginning of the line does.
pub proof fn lemma_tf12_when_what_stands_before_counts(
    c: char,
    one: Option<char>,
    other: Option<char>,
)
    ensures
        spec_char_shown(c, one) != spec_char_shown(c, other) ==> {
            ||| 0x180B <= c as u32 <= 0x180F && c as u32 != 0x180E
            ||| 0x200C <= c as u32 <= 0x200D
            ||| 0xFE00 <= c as u32 <= 0xFE0F
            ||| 0xE0100 <= c as u32 <= 0xE01EF
        },
        spec_char_shown(c, Some('\n')) == spec_char_shown(c, None),
        spec_char_shown(c, Some('\r')) == spec_char_shown(c, None),
        spec_char_shown(c, Some(' ')) == spec_char_shown(c, None),
{
}

/// TF-12. What an identifier is drawn with is drawn here too: no character of
/// printable ASCII, which [`crate::id_escape`] draws as it is, is named.
pub proof fn lemma_tf12_printable_ascii_is_drawn(c: char, before: Option<char>)
    ensures
        crate::id_escape::spec_printable(c) ==> spec_char_shown(c, before) == CharShown::Itself,
{
}

/// TF-19. The name of a character: its escape as an identifier's is written
/// (IE-6), in square brackets.
pub closed spec fn spec_char_name(c: char) -> Seq<char> {
    seq!['['] + crate::id_escape::spec_escape(c) + seq![']']
}

/// Gives the name a character is drawn as where it cannot be seen: `[U+202E]`.
/// The shell asks it for the characters [`char_shown`] says are named.
///
/// TF-19: it is `[U+`, the code point in uppercase hexadecimal, and `]`. The
/// digits are four, with zeros in front where the number has fewer, or as many
/// as it needs, five or six. So the name is ASCII, reads back as the character
/// it stands for, and is as long as [`text_rows`] counts it. TF-17: the
/// function has no precondition and never panics.
pub fn char_name(c: char) -> (name: String)
    ensures
        name@ == spec_char_name(c),
        // TF-19. The length, the frame, the digits and their value.
        (c as u32) < 65_536 ==> name@.len() == 8,
        65_536 <= c as u32 && (c as u32) < 1_048_576 ==> name@.len() == 9,
        1_048_576 <= c as u32 ==> name@.len() == 10,
        name@[0] == '[' && name@[1] == 'U' && name@[2] == '+' && name@.last() == ']',
        forall|k: int|
            3 <= k < name@.len() - 1 ==> ('0' <= #[trigger] name@[k] <= '9') || ('A' <= name@[k]
                <= 'F'),
        crate::id_escape::spec_hex_value(name@.subrange(3, name@.len() - 1)) == c as u32,
{
    let escape = crate::id_escape::escape(c);
    let mut name = String::new();
    name.push('[');
    name.push_str(escape.as_str());
    name.push(']');
    proof {
        let e = escape@;
        crate::id_escape::lemma_escape(c);
        crate::id_escape::lemma_escape_length(c);
        assert(name@.subrange(3, name@.len() - 1) =~= e.subrange(2, e.len() as int));
    }
    name
}

/// TF-19 in values: four digits with zeros and without, five and six.
pub proof fn lemma_tf19_names_in_values()
    ensures
        spec_char_name('\0') == seq!['[', 'U', '+', '0', '0', '0', '0', ']'],
        spec_char_name('\u{7}') == seq!['[', 'U', '+', '0', '0', '0', '7', ']'],
        spec_char_name('\u{ad}') == seq!['[', 'U', '+', '0', '0', 'A', 'D', ']'],
        spec_char_name('\u{202e}') == seq!['[', 'U', '+', '2', '0', '2', 'E', ']'],
        spec_char_name('\u{ffff}') == seq!['[', 'U', '+', 'F', 'F', 'F', 'F', ']'],
        spec_char_name('\u{1d173}') == seq!['[', 'U', '+', '1', 'D', '1', '7', '3', ']'],
        spec_char_name('\u{e0100}') == seq!['[', 'U', '+', 'E', '0', '1', '0', '0', ']'],
        spec_char_name('\u{10ffff}') == seq!['[', 'U', '+', '1', '0', 'F', 'F', 'F', 'F', ']'],
{
    crate::id_escape::lemma_ie6_escapes_in_values();
    crate::id_escape::lemma_escapes_of_names_in_values();
    assert(spec_char_name('\0') =~= seq!['[', 'U', '+', '0', '0', '0', '0', ']']);
    assert(spec_char_name('\u{7}') =~= seq!['[', 'U', '+', '0', '0', '0', '7', ']']);
    assert(spec_char_name('\u{ad}') =~= seq!['[', 'U', '+', '0', '0', 'A', 'D', ']']);
    assert(spec_char_name('\u{202e}') =~= seq!['[', 'U', '+', '2', '0', '2', 'E', ']']);
    assert(spec_char_name('\u{ffff}') =~= seq!['[', 'U', '+', 'F', 'F', 'F', 'F', ']']);
    assert(spec_char_name('\u{1d173}') =~= seq!['[', 'U', '+', '1', 'D', '1', '7', '3', ']']);
    assert(spec_char_name('\u{e0100}') =~= seq!['[', 'U', '+', 'E', '0', '1', '0', '0', ']']);
}

} // verus!
