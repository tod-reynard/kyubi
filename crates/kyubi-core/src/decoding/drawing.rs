// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Received drawings, that is SVG pictures: which message declares one, which
//! file is drawn as one, when it may be handed to a decoding process, which
//! answer is believed, and how long it may take.
//!
//! Component 161 of [verification.md](../../../../docs/verification.md),
//! "Received drawings", properties DS-1 to DS-7, DS-14 and DS-15, for D930, D931,
//! D1202 and D1203 of
//! [architecture.md](../../../../docs/architecture.md#decision-records). A
//! drawing goes to a process of its own like every received file
//! ([`super`], component 153). It differs from a picture in three things: it
//! is small, it gets little time, and it is asked for once, since tiny files
//! that never finish are easy to make. The shell asks:
//!
//! - [`declares_drawing`] of the type a message declares, before anything is
//!   fetched: [`crate::egress::preview_fetch`] has a rule of its own for a
//!   drawing.
//! - [`is_drawing`] of every file that a picture is to be made from, once it is
//!   there. Whatever was declared, this says whether it is asked for here or as
//!   a picture ([`super::request`]).
//! - [`request_drawing`] for the [`DrawingRequest`] of a file that is one,
//!   which spends the [`DecodePermit`].
//! - [`is_packed`], in the decoding process, whether the file it was handed for a
//!   drawing is to be unpacked first.
//! - [`DrawingRequest::limit_ms`] for how long the process may take, from
//!   being handed the file to the last byte of its answer.
//! - [`DrawingRequest::answer_bytes`] with the size an answer names, before a
//!   byte of its pixels is read or room is made for them. `None` ends the
//!   process.
//!
//! What gets no whole answer in that time is shown as a file. Nothing takes a
//! [`DrawingRequest`] to say what follows it, so there is no
//! [`super::Again`] for a drawing.
use vstd::prelude::*;

#[cfg(verus_only)]
use super::{Bound, PROTOCOL, spec_answer_bytes, spec_askable, spec_pixel_bytes, spec_side};
use super::{DecodePermit, MOST_LONGER_SIDE};
use crate::egress::{PreviewFetch, PreviewFile};
use crate::media_limits::MediaLimits;
#[cfg(verus_only)]
use crate::media_limits::{lemma_bl4_the_defaults_in_values, spec_default_limits};
use crate::text_file::{characters, folded, type_places};
#[cfg(verus_only)]
use crate::text_file::{
    lemma_type_parts, spec_before_parameters, spec_folded, spec_small, spec_without_first_spaces,
    spec_without_last_spaces,
};

verus! {

/// DS-15. The most bytes that a packed drawing may have once the decoding process
/// has unpacked it: 16 MiB. One with more is refused there, before it is read as a
/// drawing. No decision here reads it: it is the decoding process's.
pub const MOST_UNPACKED_BYTES: u64 = 16 * 1024 * 1024;

/// DS-1. Whether a drawing of so many bytes may be asked for, with neither
/// side over `side` pixels: where a picture might be, and the drawing has no more
/// than a drawing may.
pub closed spec fn spec_drawable(side: u32, bytes: u64, limits: MediaLimits) -> bool {
    spec_askable(Bound::Longer(side), bytes) && bytes <= limits.spec_svg_bytes()
}

/// DS-2. How many bytes of pixels follow an answer to a drawing, or none when it
/// does not fit what was asked: its longer side has to be just the side that was
/// asked for, where 0 counts as 1, and the shorter one at least a pixel.
pub closed spec fn spec_drawn_bytes(side: u32, width: int, height: int) -> Option<int> {
    let shorter = if width <= height {
        width
    } else {
        height
    };
    let longer = if width <= height {
        height
    } else {
        width
    };
    if longer == spec_side(side) && shorter >= 1 {
        Some(spec_pixel_bytes(width, height))
    } else {
        None
    }
}

/// DS-6. XML's white space: space, tab, line feed and carriage return.
pub closed spec fn spec_white(byte: u8) -> bool {
    byte == 0x20 || byte == 0x09 || byte == 0x0A || byte == 0x0D
}

/// DS-6. A file without the UTF-8 byte order mark it begins with, if it does.
pub closed spec fn spec_without_mark(file: Seq<u8>) -> Seq<u8> {
    if file.len() >= 3 && file[0] == 0xEF && file[1] == 0xBB && file[2] == 0xBF {
        file.skip(3)
    } else {
        file
    }
}

/// DS-6. Bytes without the white space they begin with.
pub closed spec fn spec_without_white(bytes: Seq<u8>) -> Seq<u8>
    decreases bytes.len(),
{
    if bytes.len() > 0 && spec_white(bytes[0]) {
        spec_without_white(bytes.drop_first())
    } else {
        bytes
    }
}

/// DS-6. Whether a file is a drawing as it is: what is left of it after a byte
/// order mark and white space begins with `<`.
pub closed spec fn spec_opens_as_a_drawing(file: Seq<u8>) -> bool {
    let text = spec_without_white(spec_without_mark(file));
    text.len() > 0 && text[0] == 0x3C
}

/// DS-14. Whether a file begins as a gzip member does: with its two bytes and
/// then deflate, the one method there is.
pub closed spec fn spec_is_packed(file: Seq<u8>) -> bool {
    file.len() >= 3 && file.take(3) == seq![0x1Fu8, 0x8B, 0x08]
}

/// DS-6. Whether a file is drawn: it is no homeserver's thumbnail, and it begins
/// as a drawing does, or as a packed file.
pub closed spec fn spec_is_drawing(fetch: PreviewFetch, file: Seq<u8>) -> bool {
    match fetch {
        PreviewFetch::Fetch(PreviewFile::ServerThumbnail)
        | PreviewFetch::NeedsClick
        | PreviewFetch::TooLarge => false,
        PreviewFetch::Fetch(
            PreviewFile::SenderThumbnail
            | PreviewFile::Image
            | PreviewFile::Drawing,
        )
        | PreviewFetch::Stored => spec_opens_as_a_drawing(file) || spec_is_packed(file),
    }
}

/// DS-6, by places and in literal terms: at `at` stands `<`, and ahead of it
/// nothing but space, tab, line feed and carriage return, or first the three
/// bytes of a byte order mark and then nothing but those.
pub closed spec fn spec_opens_at(file: Seq<u8>, at: int) -> bool {
    &&& 0 <= at < file.len()
    &&& file[at] == 0x3C
    &&& {
        ||| forall|k: int|
            0 <= k < at ==> {
                ||| #[trigger] file[k] == 0x20
                ||| file[k] == 0x09
                ||| file[k] == 0x0A
                ||| file[k] == 0x0D
            }
        ||| {
            &&& at >= 3
            &&& file[0] == 0xEF
            &&& file[1] == 0xBB
            &&& file[2] == 0xBF
            &&& forall|k: int|
                3 <= k < at ==> {
                    ||| #[trigger] file[k] == 0x20
                    ||| file[k] == 0x09
                    ||| file[k] == 0x0A
                    ||| file[k] == 0x0D
                }
        }
    }
}

/// DS-7. Whether a declared type is a drawing's: as TF-3 of component 124 reads
/// one, without its parameters and the spaces about it, each ASCII capital as
/// its small letter.
pub closed spec fn spec_declares_drawing(declared: Seq<char>) -> bool {
    spec_folded(
        spec_without_last_spaces(spec_without_first_spaces(spec_before_parameters(declared))),
    ) == "image/svg+xml"@
}

/// DS-7, by places and with none of component 124's functions: from `at` on
/// stand the 13 characters of the type, each as it is or as its capital, and
/// between them and `end`, as before them, spaces alone; and `end` is a
/// semicolon or the end.
pub closed spec fn spec_svg_at(declared: Seq<char>, at: int, end: int) -> bool {
    let named = "image/svg+xml"@;
    &&& 0 <= at && at + 13 <= end <= declared.len()
    &&& end < declared.len() ==> declared[end] == ';'
    &&& forall|k: int| 0 <= k < at || at + 13 <= k < end ==> #[trigger] declared[k] == ' '
    &&& forall|k: int|
        0 <= k < 13 ==> {
            let c = declared[at + k];
            ||| c == #[trigger] named[k]
            ||| 'a' <= named[k] <= 'z' && c as int + 32 == named[k] as int
        }
}

/// One drawing to be made pixels, and how large it may become. Only
/// [`request_drawing`] makes one, and it cannot be copied. The shell sends it
/// once and drops it with the process.
///
/// One permit, one drawing, and what the shell may ask of it:
///
/// ```
/// use kyubi_core::decoding::drawing::{DrawingRequest, request_drawing};
/// use kyubi_core::decoding::{Again, DecodePermit, NextStep, Request, Unanswered};
/// use kyubi_core::decoding::{after_unanswered, request_again};
/// use kyubi_core::media_limits::MediaLimits;
/// fn drawing(permit: DecodePermit) -> Option<DrawingRequest> {
///     request_drawing(permit, 640, 1, &MediaLimits::defaults())
/// }
/// fn asked(request: &DrawingRequest) -> (u32, u64, u64, Option<u64>) {
///     let answer = request.answer_bytes(640, 480);
///     (request.side(), request.bytes(), request.limit_ms(), answer)
/// }
/// // Of a picture, for the tests below: these take its request and its `Again`.
/// fn after_a_picture(request: Request) -> NextStep {
///     after_unanswered(Unanswered::Ended, request)
/// }
/// fn a_picture_again(permit: DecodePermit, again: Again) -> Request {
///     request_again(permit, again)
/// }
/// ```
///
/// Not two, since the first took the permit:
///
/// ```compile_fail,E0382
/// use kyubi_core::decoding::DecodePermit;
/// use kyubi_core::decoding::drawing::{DrawingRequest, request_drawing};
/// use kyubi_core::media_limits::MediaLimits;
/// fn twice(permit: DecodePermit) -> Option<DrawingRequest> {
///     request_drawing(permit, 640, 1, &MediaLimits::defaults());
///     request_drawing(permit, 640, 1, &MediaLimits::defaults())
/// }
/// ```
///
/// Nor a picture after it, from the same process:
///
/// ```compile_fail,E0382
/// use kyubi_core::decoding::drawing::request_drawing;
/// use kyubi_core::decoding::{Bound, DecodePermit, Request, request};
/// use kyubi_core::media_limits::MediaLimits;
/// fn both(permit: DecodePermit) -> Option<Request> {
///     request_drawing(permit, 640, 1, &MediaLimits::defaults());
///     request(permit, Bound::Longer(640), 1)
/// }
/// ```
///
/// There is no second request:
///
/// ```compile_fail,E0599
/// use kyubi_core::decoding::drawing::DrawingRequest;
/// fn copy(request: &DrawingRequest) -> DrawingRequest {
///     DrawingRequest::clone(request)
/// }
/// ```
///
/// What follows a picture does not follow a drawing:
///
/// ```compile_fail,E0308
/// use kyubi_core::decoding::drawing::DrawingRequest;
/// use kyubi_core::decoding::{NextStep, Unanswered, after_unanswered};
/// fn after(request: DrawingRequest) -> NextStep {
///     after_unanswered(Unanswered::Ended, request)
/// }
/// ```
///
/// ```compile_fail,E0308
/// use kyubi_core::decoding::drawing::DrawingRequest;
/// use kyubi_core::decoding::{DecodePermit, Request, request_again};
/// fn again(permit: DecodePermit, drawing: DrawingRequest) -> Request {
///     request_again(permit, drawing)
/// }
/// ```
///
/// And none becomes a picture's request, or the leave to ask again:
///
/// ```compile_fail,E0277
/// use kyubi_core::decoding::Request;
/// use kyubi_core::decoding::drawing::DrawingRequest;
/// fn picture(drawing: DrawingRequest) -> Request {
///     Request::from(drawing)
/// }
/// ```
///
/// ```compile_fail,E0277
/// use kyubi_core::decoding::Again;
/// use kyubi_core::decoding::drawing::DrawingRequest;
/// fn again(drawing: DrawingRequest) -> Again {
///     Again::from(drawing)
/// }
/// ```
pub struct DrawingRequest {
    side: u32,
    bytes: u64,
    limit_ms: u64,
}

impl DrawingRequest {
    /// DS-1. The most pixels either side may have.
    pub closed spec fn spec_side(self) -> u32 {
        self.side
    }

    /// DS-1. How many bytes the file has.
    pub closed spec fn spec_bytes(self) -> u64 {
        self.bytes
    }

    /// DS-3. How many milliseconds the process may take.
    pub closed spec fn spec_limit_ms(self) -> u64 {
        self.limit_ms
    }

    /// DS-1, DS-3. No request is for more than the settings may allow.
    #[verifier::type_invariant]
    spec fn within_the_most(self) -> bool {
        &&& spec_askable(Bound::Longer(self.side), self.bytes)
        &&& self.bytes <= 16_777_216
        &&& 1_000 <= self.limit_ms <= 30_000
    }

    /// The most pixels either side may have, for the message to the process,
    /// which draws the longer side at just that.
    ///
    /// DS-1: the side that was asked for, and never one over 8192. DS-5: no
    /// precondition, never panics.
    pub fn side(&self) -> (side: u32)
        ensures
            side == self.spec_side(),
            side <= 8_192,
    {
        proof {
            use_type_invariant(self);
        }
        self.side
    }

    /// How many bytes the file has, and so how many are written after the
    /// request.
    ///
    /// DS-1: the length that was asked for, and never more than 16 MiB. DS-5:
    /// no precondition, never panics.
    pub fn bytes(&self) -> (bytes: u64)
        ensures
            bytes == self.spec_bytes(),
            bytes <= 16_777_216,
    {
        proof {
            use_type_invariant(self);
        }
        self.bytes
    }

    /// How many milliseconds the process may take, from being handed the file
    /// to the last byte of its answer. After them the shell ends it, and the
    /// drawing has no answer.
    ///
    /// DS-3: what the settings said when it was asked for, from one second to
    /// thirty. DS-5: no precondition, never panics.
    pub fn limit_ms(&self) -> (limit: u64)
        ensures
            limit == self.spec_limit_ms(),
            1_000 <= limit <= 30_000,
    {
        proof {
            use_type_invariant(self);
        }
        self.limit_ms
    }

    /// Decides whether an answer of `width` by `height` pixels fits what was
    /// asked, and how many bytes of pixels then follow it.
    ///
    /// - DS-2: it fits exactly when its longer side is the side of this request,
    ///   where a side of 0 counts as 1, and its shorter side is at least 1; and
    ///   there follow four bytes for each pixel. A picture may be smaller than
    ///   what was asked ([`super::Request::answer_bytes`]); a drawing has no
    ///   size of its own, so a smaller one is not what was asked for.
    /// - DS-5: no precondition, never panics, never overflows.
    pub fn answer_bytes(&self, width: u32, height: u32) -> (r: Option<u64>)
        ensures
            match r {
                Some(bytes) => spec_drawn_bytes(self.spec_side(), width as int, height as int)
                    == Some(bytes as int),
                None => spec_drawn_bytes(self.spec_side(), width as int, height as int) is None,
            },
            // DS-2. Each side by itself, and nothing about the pixels.
            r is Some <==> {
                &&& width >= 1
                &&& height >= 1
                &&& if self.spec_side() == 0 {
                    width == 1 && height == 1
                } else {
                    ||| width == self.spec_side() && height <= self.spec_side()
                    ||| height == self.spec_side() && width <= self.spec_side()
                }
            },
            // DS-2. The number itself, and the most of it.
            r is Some ==> r->0 as int == 4 * (width as int) * (height as int) && r->0
                <= 268_435_456,
    {
        proof {
            use_type_invariant(self);
        }
        let (shorter, longer) = if width <= height {
            (width, height)
        } else {
            (height, width)
        };
        let asked = if self.side == 0 {
            1
        } else {
            self.side
        };
        if longer == asked && shorter >= 1 {
            proof {
                let (w, h) = (width as int, height as int);
                assert(4 * w * h <= 268_435_456) by (nonlinear_arith)
                    requires
                        1 <= w <= 8_192,
                        1 <= h <= 8_192,
                ;
            }
            Some(4 * u64::from(width) * u64::from(height))
        } else {
            None
        }
    }
}

/// Whether a message declares a drawing, by `declared`, the type it names for
/// its image or sticker (`info.mimetype`), or the empty text where it names
/// none. This is asked before anything is fetched, and answers
/// [`crate::egress::PreviewImage::drawing`]. What the bytes are, [`is_drawing`]
/// says.
///
/// - DS-7: true exactly for `image/svg+xml`, without its parameters and the
///   spaces about it, in any ASCII case: the same reading of a declared type as
///   [`crate::text_file::text_claim`]'s (TF-3).
/// - DS-5: no precondition, never panics.
pub fn declares_drawing(declared: &str) -> (r: bool)
    ensures
        r == spec_declares_drawing(declared@),
        // DS-7. By places, and nothing of component 124.
        r <==> exists|at: int, end: int| #[trigger] spec_svg_at(declared@, at, end),
{
    let declared = characters(declared);
    let declared = declared.as_slice();
    let places = type_places(declared);
    let named = folded(declared, places.0, places.1);
    let r = named.as_str() == "image/svg+xml";
    proof {
        let (from, to, end) = (places.0 as int, places.1 as int, places.2 as int);
        lemma_declared_so(declared@, from, to, end);
        if r {
            lemma_named_by_places(declared@, from, to, end);
        }
        assert forall|at: int, end: int| #[trigger]
            spec_svg_at(declared@, at, end) implies spec_declares_drawing(declared@) by {
            lemma_places_declare(declared@, at, end);
        }
    }
    r
}

/// Decides whether a received file is drawn, that is asked for by
/// [`request_drawing`], or goes the way of pictures ([`super::request`]).
/// `fetch` is where its bytes came from: the answer of
/// [`crate::egress::preview_fetch`] that they were fetched, or read from a
/// store, for. The media viewer, which fetches the image itself, passes
/// `Fetch(Image)`; and whoever has a homeserver's thumbnail passes
/// `Fetch(ServerThumbnail)`, whatever it is of.
///
/// - DS-6: a homeserver's thumbnail never is. Any other file is exactly when
///   its first byte is `<`, after a UTF-8 byte order mark and XML's white space
///   (space, tab, line feed, carriage return) if there are any; or when it begins
///   with 1F 8B 08, as a gzip member does (D1203; [`is_packed`]). Nothing else is
///   looked at, so not what the message declared, nor how long the file is. An
///   answer for which nothing is fetched has no bytes, and none is drawn.
/// - DS-5: no precondition, never panics.
pub fn is_drawing(fetch: PreviewFetch, file: &[u8]) -> (r: bool)
    ensures
        r == spec_is_drawing(fetch, file@),
        // DS-6. In literal terms and by places.
        r <==> {
            &&& fetch is Stored || {
                &&& fetch is Fetch
                &&& fetch != PreviewFetch::Fetch(PreviewFile::ServerThumbnail)
            }
            &&& {
                ||| exists|at: int| #[trigger] spec_opens_at(file@, at)
                ||| file@.len() > 2 && file@[0] == 31 && file@[1] == 139 && file@[2] == 8
            }
        },
{
    proof {
        lemma_ds14_as_it_is_or_packed(file@);
    }
    match fetch {
        PreviewFetch::Fetch(PreviewFile::ServerThumbnail)
        | PreviewFetch::NeedsClick
        | PreviewFetch::TooLarge => false,
        PreviewFetch::Fetch(
            PreviewFile::SenderThumbnail
            | PreviewFile::Image
            | PreviewFile::Drawing,
        )
        | PreviewFetch::Stored => opens_as_a_drawing(file) || is_packed(file),
    }
}

/// Says whether a file that is a drawing ([`is_drawing`]) has to be unpacked
/// first. The decoding process asks it of the file it was handed for one, and
/// then unpacks up to [`MOST_UNPACKED_BYTES`]. What comes out is a drawing as it
/// is, or none: it is not unpacked once more.
///
/// - DS-14: exactly when its first three bytes are 1F 8B 08: a gzip member, packed
///   with deflate, the one method there is.
/// - DS-5: no precondition, never panics.
pub fn is_packed(file: &[u8]) -> (r: bool)
    ensures
        r == spec_is_packed(file@),
        // DS-14. Byte by byte.
        r <==> file@.len() > 2 && file@[0] == 31 && file@[1] == 139 && file@[2] == 8,
        // DS-14. So it is no drawing as it is.
        r ==> !spec_opens_as_a_drawing(file@),
{
    proof {
        lemma_ds14_as_it_is_or_packed(file@);
    }
    file.len() > 2 && file[0] == 0x1F && file[1] == 0x8B && file[2] == 0x08
}

/// Whether a file's first byte is `<`, after a byte order mark and white space
/// (DS-6).
pub(super) fn opens_as_a_drawing(file: &[u8]) -> (r: bool)
    ensures
        r == spec_opens_as_a_drawing(file@),
        r <==> exists|at: int| #[trigger] spec_opens_at(file@, at),
{
    let marked = file.len() >= 3 && file[0] == 0xEF && file[1] == 0xBB && file[2] == 0xBF;
    let start: usize = if marked {
        3
    } else {
        0
    };
    let mut at = start;
    while at < file.len() && matches!(file[at], b' ' | b'\t' | b'\n' | b'\r')
        invariant
            start <= at <= file@.len(),
            forall|k: int| start <= k < at ==> spec_white(#[trigger] file@[k]),
        decreases file@.len() - at,
    {
        at += 1;
    }
    let r = at < file.len() && file[at] == b'<';
    proof {
        let text = spec_without_mark(file@);
        lemma_without_white(text, at - start);
        if r {
            assert(spec_opens_at(file@, at as int));
        }
        assert forall|other: int| #[trigger] spec_opens_at(file@, other) implies r by {
            assert(other == at);
        }
    }
    r
}

/// Decides whether a drawing of `bytes` bytes may be asked for at all, from the
/// process that `permit` was issued for, with neither side over `side` pixels.
/// The permit is spent, also where there is no request.
///
/// - DS-1: there is a request exactly when the drawing has at most
///   [`MediaLimits::svg_bytes`] bytes, as it was sent, and `side` is at most
///   [`super::MOST_LONGER_SIDE`], for what was asked and nothing else; and there
///   is none without a permit, so none for a process that is not confined or
///   speaks another version. `None` means that the drawing is shown as a file.
/// - DS-3: it may take [`MediaLimits::svg_ms`].
/// - DS-4: the permit is taken, so there is no second request under it.
/// - DS-5: no precondition, never panics.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the permission is spent, so that the process gets one file"
)]
pub fn request_drawing(permit: DecodePermit, side: u32, bytes: u64, limits: &MediaLimits) -> (r:
    Option<DrawingRequest>)
    ensures
        r is Some <==> spec_drawable(side, bytes, *limits),
        // DS-1. In literal terms, and nothing else than what was asked.
        r is Some <==> bytes <= limits.spec_svg_bytes() && side <= 8_192,
        r is Some ==> bytes <= 16_777_216,
        r is Some ==> r->0.spec_side() == side && r->0.spec_bytes() == bytes,
        // DS-3. With the time the settings give a drawing.
        r is Some ==> r->0.spec_limit_ms() == limits.spec_svg_ms(),
        // DS-1. Whatever is asked is asked of a process that could do nothing.
        ({
            let report = permit.report();
            &&& report.protocol == PROTOCOL
            &&& !report.reads_files
            &&& !report.writes_files
            &&& !report.network
            &&& !report.programs
            &&& !report.parent
            &&& !report.new_code
        }),
{
    proof {
        use_type_invariant(&permit);
    }
    let _ = permit;
    if side <= MOST_LONGER_SIDE && bytes <= limits.svg_bytes() {
        Some(DrawingRequest { side, bytes, limit_ms: limits.svg_ms() })
    } else {
        None
    }
}

/// DS-6. What is left of bytes that begin with so many of white space, and with
/// no more.
proof fn lemma_without_white(bytes: Seq<u8>, count: int)
    requires
        0 <= count <= bytes.len(),
        forall|k: int| 0 <= k < count ==> spec_white(#[trigger] bytes[k]),
        count < bytes.len() ==> !spec_white(bytes[count]),
    ensures
        spec_without_white(bytes) == bytes.skip(count),
    decreases count,
{
    if count > 0 {
        lemma_without_white(bytes.drop_first(), count - 1);
    } else {
        assert(bytes.skip(0) =~= bytes);
    }
}

/// DS-7. What has `small` for its small letter, where that is no capital: itself
/// or its capital.
proof fn lemma_itself_or_its_capital(c: char, small: char)
    requires
        !('A' <= small <= 'Z'),
    ensures
        spec_small(c) == small <==> {
            ||| c == small
            ||| 'a' <= small <= 'z' && c as int + 32 == small as int
        },
{
}

/// DS-7. A type that names a drawing does so by its places too.
proof fn lemma_named_by_places(declared: Seq<char>, from: int, to: int, end: int)
    requires
        0 <= from <= to <= end <= declared.len(),
        end < declared.len() ==> declared[end] == ';',
        forall|k: int| 0 <= k < from || to <= k < end ==> #[trigger] declared[k] == ' ',
        spec_folded(declared.subrange(from, to)) == "image/svg+xml"@,
    ensures
        spec_svg_at(declared, from, end),
{
    let named = "image/svg+xml"@;
    reveal_strlit("image/svg+xml");
    let small = spec_folded(declared.subrange(from, to));
    assert(small.len() == 13);
    assert forall|k: int| 0 <= k < 13 implies ({
        let c = declared[from + k];
        ||| c == #[trigger] named[k]
        ||| 'a' <= named[k] <= 'z' && c as int + 32 == named[k] as int
    }) by {
        assert(small[k] == spec_small(declared[from + k]));
        lemma_itself_or_its_capital(declared[from + k], named[k]);
    }
}

/// DS-7. A type that names a drawing by its places does so without its
/// parameters, spaces and case.
proof fn lemma_places_declare(declared: Seq<char>, at: int, end: int)
    requires
        spec_svg_at(declared, at, end),
    ensures
        spec_declares_drawing(declared),
{
    let named = "image/svg+xml"@;
    reveal_strlit("image/svg+xml");
    assert forall|k: int| 0 <= k < 13 implies spec_small(#[trigger] declared[at + k]) == named[k]
        && declared[at + k] != ';' && declared[at + k] != ' ' by {
        lemma_itself_or_its_capital(declared[at + k], named[k]);
    }
    assert forall|k: int| 0 <= k < end implies #[trigger] declared[k] != ';' by {
        if at <= k < at + 13 {
            assert(declared[at + (k - at)] != ';');
        }
    }
    assert(declared[at + 0] != ' ' && declared[at + 12] != ' ');
    lemma_declared_so(declared, at, at + 13, end);
    assert(spec_folded(declared.subrange(at, at + 13)) =~= named);
}

/// DS-1, DS-3. What may be asked for where no setting says anything, in values: 1
/// MiB is 1,048,576 bytes, for two seconds, and the
/// sides are those of a message, of the viewer, and either side of the limit.
pub proof fn lemma_ds1_what_may_be_asked_in_values()
    ensures
        spec_default_limits().spec_svg_bytes() == 1_048_576,
        spec_default_limits().spec_svg_ms() == 2_000,
        MOST_UNPACKED_BYTES == 16_777_216,
        spec_drawable(640, 452_000, spec_default_limits()),
        spec_drawable(2_560, 452_000, spec_default_limits()),
        spec_drawable(640, 1_048_576, spec_default_limits()),
        spec_drawable(8_192, 1_048_576, spec_default_limits()),
        spec_drawable(0, 0, spec_default_limits()),
        !spec_drawable(640, 1_048_577, spec_default_limits()),
        !spec_drawable(1, 8_388_608, spec_default_limits()),
        !spec_drawable(1, u64::MAX, spec_default_limits()),
        !spec_drawable(8_193, 1, spec_default_limits()),
        !spec_drawable(u32::MAX, 1, spec_default_limits()),
{
    lemma_bl4_the_defaults_in_values();
}

/// DS-1. A drawing against a picture, under the same bound: what may be asked
/// for as a drawing might be as a picture; a file that might be as a picture may
/// be as a drawing up to some length and no further, whatever the side; and a
/// drawing that may be asked for may be at a smaller side, and with fewer bytes.
pub proof fn lemma_ds1_a_drawing_is_a_small_picture(
    side: u32,
    bytes: u64,
    smaller: u32,
    fewer: u64,
    limits: MediaLimits,
)
    ensures
        spec_drawable(side, bytes, limits) ==> spec_askable(Bound::Longer(side), bytes),
        spec_askable(Bound::Longer(side), bytes) && spec_drawable(smaller, bytes, limits)
            ==> spec_drawable(side, bytes, limits),
        spec_drawable(side, bytes, limits) && smaller <= side && fewer <= bytes ==> spec_drawable(
            smaller,
            fewer,
            limits,
        ),
{
}

/// DS-1, under higher limits: a drawing that might be asked for still may be, and
/// under any other limits than the defaults it is their number that counts, not 1
/// MiB: with 3 MiB, just that and no more.
pub proof fn lemma_ds1_a_higher_limit_refuses_nothing_more(
    side: u32,
    bytes: u64,
    lower: MediaLimits,
    higher: MediaLimits,
)
    requires
        lower.spec_nowhere_over(higher),
    ensures
        spec_drawable(side, bytes, lower) ==> spec_drawable(side, bytes, higher),
        lower.spec_svg_bytes() == 3_145_728 ==> spec_drawable(2_560, 3_145_728, lower)
            && !spec_drawable(2_560, 3_145_729, lower),
{
}

/// DS-2. Answers to a drawing, in values: a square and two shapes at 640 pixels,
/// as in a message, at 2560, as in the viewer, and at the largest side; the same
/// shapes a pixel smaller and a pixel larger; an empty one; and a side of 0,
/// which counts as 1.
pub proof fn lemma_ds2_answers_in_values()
    ensures
        ({
            let to = |side: u32, width: int, height: int| spec_drawn_bytes(side, width, height);
            &&& to(640, 640, 640) == Some(1_638_400int)
            &&& to(640, 640, 480) == Some(1_228_800int)
            &&& to(640, 480, 640) == Some(1_228_800int)
            &&& to(640, 640, 1) == Some(2_560int)
            &&& to(640, 1, 640) == Some(2_560int)
            &&& to(640, 639, 639) is None
            &&& to(640, 639, 480) is None
            &&& to(640, 24, 24) is None
            &&& to(640, 641, 480) is None
            &&& to(640, 640, 641) is None
            &&& to(640, 640, 0) is None
            &&& to(640, 0, 640) is None
            &&& to(2_560, 2_560, 2_560) == Some(26_214_400int)
            &&& to(2_560, 640, 480) is None
            &&& to(2_560, 2_561, 2_560) is None
            &&& to(8_192, 8_192, 8_192) == Some(268_435_456int)
            &&& to(8_192, 8_193, 1) is None
            &&& to(0, 1, 1) == Some(4int)
            &&& to(0, 0, 0) is None
            &&& to(0, 1, 2) is None
        }),
{
}

/// DS-2. A drawing's answers against a picture's under the same bound: just
/// those of them that reach the bound on one side fit, and as many bytes follow.
/// So what component 153 refuses is refused here too, and the most is the same.
pub proof fn lemma_ds2_a_drawing_reaches_its_bound(side: u32, width: int, height: int)
    requires
        side <= 8_192,
    ensures
        ({
            let picture = spec_answer_bytes(Bound::Longer(side), width, height);
            let most = if side == 0 {
                1
            } else {
                side as int
            };
            &&& spec_drawn_bytes(side, width, height) is Some <==> {
                &&& picture is Some
                &&& width == most || height == most
            }
            &&& spec_drawn_bytes(side, width, height) is Some ==> spec_drawn_bytes(
                side,
                width,
                height,
            ) == picture
        }),
{
    if width >= 1 && height >= 1 && width <= 8_192 && height <= 8_192 {
        assert(4 * width * height <= 268_435_456) by (nonlinear_arith)
            requires
                1 <= width <= 8_192,
                1 <= height <= 8_192,
        ;
    }
}

/// DS-6, DS-14. An image's own file is drawn as it is or unpacked first, and never
/// both: for [`super::code_block`], where only the first counts.
pub(super) proof fn lemma_ds14_as_it_is_or_packed(file: Seq<u8>)
    ensures
        ({
            let packed = file.len() > 2 && file[0] == 31 && file[1] == 139 && file[2] == 8;
            &&& spec_is_drawing(PreviewFetch::Fetch(PreviewFile::Image), file) <==> {
                ||| spec_opens_as_a_drawing(file)
                ||| packed
            }
            &&& packed ==> !spec_opens_as_a_drawing(file)
            &&& packed <==> spec_is_packed(file)
        }),
{
    reveal_with_fuel(spec_without_white, 1);
    if file.len() >= 3 {
        let begins = file.take(3);
        assert(begins[0] == file[0] && begins[1] == file[1] && begins[2] == file[2]);
        if file[0] == 31 && file[1] == 139 && file[2] == 8 {
            assert(begins =~= seq![0x1Fu8, 0x8B, 0x08]);
        }
    }
}

/// DS-6, in values. First where bytes may come from, with the shortest drawing
/// there is; then how a file may begin, read from the message's own file: with
/// `<svg`, `<?xml`, a byte order mark, white space of each kind and both; and
/// what is none: nothing, white space or the mark alone, half a mark, a mark that
/// is not first or comes twice, the other bytes that some count as white space,
/// letters, two marks of UTF-16, and the first bytes of PNG, JPEG, GIF, WebP,
/// BMP and AVIF. And a packed file, from the same places: with the three bytes,
/// and not with two of them, another method, the bytes in another order, or
/// anything before them.
pub proof fn lemma_ds6_files_in_values()
    ensures
        ({
            let from = |file: PreviewFile| spec_is_drawing(PreviewFetch::Fetch(file), seq![0x3Cu8]);
            &&& from(PreviewFile::Drawing)
            &&& from(PreviewFile::Image)
            &&& from(PreviewFile::SenderThumbnail)
            &&& !from(PreviewFile::ServerThumbnail)
            &&& spec_is_drawing(PreviewFetch::Stored, seq![0x3Cu8])
            &&& !spec_is_drawing(PreviewFetch::NeedsClick, seq![0x3Cu8])
            &&& !spec_is_drawing(PreviewFetch::TooLarge, seq![0x3Cu8])
        }),
        // A packed one, by the same conditions.
        ({
            let packed = seq![0x1Fu8, 0x8B, 0x08];
            let from = |file: PreviewFile| spec_is_drawing(PreviewFetch::Fetch(file), packed);
            &&& from(PreviewFile::Drawing)
            &&& from(PreviewFile::Image)
            &&& from(PreviewFile::SenderThumbnail)
            &&& !from(PreviewFile::ServerThumbnail)
            &&& spec_is_drawing(PreviewFetch::Stored, packed)
            &&& !spec_is_drawing(PreviewFetch::NeedsClick, packed)
            &&& !spec_is_drawing(PreviewFetch::TooLarge, packed)
        }),
        ({
            let drawn = |file: Seq<u8>|
                spec_is_drawing(PreviewFetch::Fetch(PreviewFile::Image), file);
            &&& drawn(seq![0x3Cu8, 0x73, 0x76, 0x67])
            &&& drawn(seq![0x3Cu8, 0x3F, 0x78, 0x6D, 0x6C])
            &&& drawn(seq![0xEFu8, 0xBB, 0xBF, 0x3C])
            &&& drawn(seq![0x20u8, 0x09, 0x0A, 0x0D, 0x3C])
            &&& drawn(seq![0xEFu8, 0xBB, 0xBF, 0x0D, 0x0A, 0x3C, 0x00])
            &&& !drawn(seq![])
            &&& !drawn(seq![0x20u8, 0x0A])
            &&& !drawn(seq![0xEFu8, 0xBB, 0xBF])
            &&& !drawn(seq![0xEFu8, 0xBB, 0x3C])
            &&& !drawn(seq![0x20u8, 0xEF, 0xBB, 0xBF, 0x3C])
            &&& !drawn(seq![0xEFu8, 0xBB, 0xBF, 0xEF, 0xBB, 0xBF, 0x3C])
            &&& !drawn(seq![0x0Bu8, 0x3C])
            &&& !drawn(seq![0x0Cu8, 0x3C])
            &&& !drawn(seq![0x00u8, 0x3C])
            &&& !drawn(seq![0xC2u8, 0xA0, 0x3C])
            &&& !drawn(seq![0x73u8, 0x76, 0x67, 0x3C])
            &&& !drawn(seq![0xFFu8, 0xFE, 0x3C, 0x00])
            &&& !drawn(seq![0xFEu8, 0xFF, 0x00, 0x3C])
            &&& !drawn(seq![0x89u8, 0x50, 0x4E, 0x47])
            &&& !drawn(seq![0xFFu8, 0xD8, 0xFF, 0xE0])
            &&& !drawn(seq![0x47u8, 0x49, 0x46, 0x38])
            &&& !drawn(seq![0x52u8, 0x49, 0x46, 0x46])
            &&& !drawn(seq![0x42u8, 0x4D, 0x3C, 0x3C])
            &&& drawn(seq![0x1Fu8, 0x8B, 0x08])
            &&& drawn(seq![0x1Fu8, 0x8B, 0x08, 0x00, 0x3C])
            &&& !drawn(seq![0x1Fu8, 0x8B])
            &&& !drawn(seq![0x1Fu8, 0x8B, 0x00, 0x3C])
            &&& !drawn(seq![0x8Bu8, 0x1F, 0x08])
            &&& !drawn(seq![0x20u8, 0x1F, 0x8B, 0x08])
            &&& !drawn(seq![0xEFu8, 0xBB, 0xBF, 0x1F, 0x8B, 0x08])
            &&& !drawn(seq![0x00u8, 0x00, 0x00, 0x3C])
        }),
{
    reveal_with_fuel(spec_without_white, 6);
    lemma_ds14_as_it_is_or_packed(seq![0x1Fu8, 0x8B, 0x08]);
    lemma_ds14_as_it_is_or_packed(seq![0x1Fu8, 0x8B, 0x08, 0x00, 0x3C]);
    lemma_ds14_as_it_is_or_packed(seq![0x1Fu8, 0x8B, 0x00, 0x3C]);
    assert(seq![0x20u8, 0x0A].drop_first().drop_first().len() == 0);
}

/// DS-7. The type that a text declares, by the places of its parts.
proof fn lemma_declared_so(declared: Seq<char>, from: int, to: int, end: int)
    requires
        0 <= from <= to <= end <= declared.len(),
        forall|k: int| 0 <= k < end ==> #[trigger] declared[k] != ';',
        end < declared.len() ==> declared[end] == ';',
        forall|k: int| 0 <= k < from || to <= k < end ==> #[trigger] declared[k] == ' ',
        from < to ==> declared[from] != ' ' && declared[to - 1] != ' ',
    ensures
        spec_declares_drawing(declared) == (spec_folded(declared.subrange(from, to))
            == "image/svg+xml"@),
{
    lemma_type_parts(declared, from, to, end);
}

/// DS-7. What a type declares in the words of TF-3, for component 232 (SG-7).
pub(crate) proof fn lemma_drawing_type(declared: Seq<char>)
    ensures
        spec_declares_drawing(declared) <==> spec_folded(
            spec_without_last_spaces(spec_without_first_spaces(spec_before_parameters(declared))),
        ) == "image/svg+xml"@,
{
}

/// DS-7, in values: the type as it is and in capitals, with parameters and with
/// spaces about it; and what is none: no type, others that are near it, a type
/// after a semicolon or with another before or behind it, a tab for a space, a
/// space within, and a letter that only Unicode counts as an S.
pub proof fn lemma_ds7_types_in_values()
    ensures
        ({
            let drawing = |declared: &str| spec_declares_drawing(declared@);
            &&& drawing("image/svg+xml")
            &&& drawing("IMAGE/SVG+XML")
            &&& drawing("Image/svg+XML; charset=utf-8")
            &&& drawing("  image/svg+xml ;a=b;c")
            &&& drawing("image/svg+xml;")
            &&& !drawing("")
            &&& !drawing(" ")
            &&& !drawing("image/svg")
            &&& !drawing("image/svg+xm")
            &&& !drawing("image/svg+xml2")
            &&& !drawing("image/svg-xml")
            &&& !drawing("image/png")
            &&& !drawing("text/xml")
            &&& !drawing("text/html;image/svg+xml")
            &&& !drawing(";image/svg+xml")
            &&& !drawing("image/svg+xml,image/png")
            &&& !drawing("\timage/svg+xml")
            &&& !drawing("image /svg+xml")
            &&& !drawing("image/\u{17f}vg+xml")
        }),
{
    reveal_strlit("image/svg+xml");
    lemma_declared_so("image/svg+xml"@, 0, 13, 13);
    assert(spec_folded("image/svg+xml"@.subrange(0, 13)) =~= "image/svg+xml"@);
    reveal_strlit("IMAGE/SVG+XML");
    lemma_declared_so("IMAGE/SVG+XML"@, 0, 13, 13);
    assert(spec_folded("IMAGE/SVG+XML"@.subrange(0, 13)) =~= "image/svg+xml"@);
    reveal_strlit("Image/svg+XML; charset=utf-8");
    lemma_declared_so("Image/svg+XML; charset=utf-8"@, 0, 13, 13);
    assert(spec_folded("Image/svg+XML; charset=utf-8"@.subrange(0, 13)) =~= "image/svg+xml"@);
    reveal_strlit("  image/svg+xml ;a=b;c");
    lemma_declared_so("  image/svg+xml ;a=b;c"@, 2, 15, 16);
    assert(spec_folded("  image/svg+xml ;a=b;c"@.subrange(2, 15)) =~= "image/svg+xml"@);
    reveal_strlit("image/svg+xml;");
    lemma_declared_so("image/svg+xml;"@, 0, 13, 13);
    assert(spec_folded("image/svg+xml;"@.subrange(0, 13)) =~= "image/svg+xml"@);
    reveal_strlit("");
    lemma_declared_so(""@, 0, 0, 0);
    assert(spec_folded(""@.subrange(0, 0)).len() != 13);
    reveal_strlit(" ");
    lemma_declared_so(" "@, 0, 0, 1);
    assert(spec_folded(" "@.subrange(0, 0)).len() != 13);
    reveal_strlit("image/svg");
    lemma_declared_so("image/svg"@, 0, 9, 9);
    assert(spec_folded("image/svg"@.subrange(0, 9)).len() != 13);
    reveal_strlit("image/svg+xm");
    lemma_declared_so("image/svg+xm"@, 0, 12, 12);
    assert(spec_folded("image/svg+xm"@.subrange(0, 12)).len() != 13);
    reveal_strlit("image/svg+xml2");
    lemma_declared_so("image/svg+xml2"@, 0, 14, 14);
    assert(spec_folded("image/svg+xml2"@.subrange(0, 14)).len() != 13);
    reveal_strlit("image/svg-xml");
    lemma_declared_so("image/svg-xml"@, 0, 13, 13);
    assert(spec_folded("image/svg-xml"@.subrange(0, 13))[9] != "image/svg+xml"@[9]);
    reveal_strlit("image/png");
    lemma_declared_so("image/png"@, 0, 9, 9);
    assert(spec_folded("image/png"@.subrange(0, 9)).len() != 13);
    reveal_strlit("text/xml");
    lemma_declared_so("text/xml"@, 0, 8, 8);
    assert(spec_folded("text/xml"@.subrange(0, 8)).len() != 13);
    reveal_strlit("text/html;image/svg+xml");
    lemma_declared_so("text/html;image/svg+xml"@, 0, 9, 9);
    assert(spec_folded("text/html;image/svg+xml"@.subrange(0, 9)).len() != 13);
    reveal_strlit(";image/svg+xml");
    lemma_declared_so(";image/svg+xml"@, 0, 0, 0);
    assert(spec_folded(";image/svg+xml"@.subrange(0, 0)).len() != 13);
    reveal_strlit("image/svg+xml,image/png");
    lemma_declared_so("image/svg+xml,image/png"@, 0, 23, 23);
    assert(spec_folded("image/svg+xml,image/png"@.subrange(0, 23)).len() != 13);
    reveal_strlit("\timage/svg+xml");
    lemma_declared_so("\timage/svg+xml"@, 0, 14, 14);
    assert(spec_folded("\timage/svg+xml"@.subrange(0, 14)).len() != 13);
    reveal_strlit("image /svg+xml");
    lemma_declared_so("image /svg+xml"@, 0, 14, 14);
    assert(spec_folded("image /svg+xml"@.subrange(0, 14)).len() != 13);
    reveal_strlit("image/\u{17f}vg+xml");
    lemma_declared_so("image/\u{17f}vg+xml"@, 0, 13, 13);
    assert(spec_folded("image/\u{17f}vg+xml"@.subrange(0, 13))[6] != "image/svg+xml"@[6]);
}

} // verus!
