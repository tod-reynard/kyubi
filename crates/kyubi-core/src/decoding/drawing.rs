// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Received drawings, that is SVG pictures: when one may be handed to a
//! decoding process, which answer is believed, and how long it may take.
//!
//! Component 161 of [verification.md](../../../../docs/verification.md),
//! "Received drawings", properties DS-1 to DS-5, for D930 and D931 of
//! [architecture.md](../../../../docs/architecture.md#decision-records). A
//! drawing goes to a process of its own like every received file
//! ([`super`], component 153). It differs from a picture in three things: it
//! is small, it gets little time, and it is asked for once, since tiny files
//! that never finish are easy to make. The shell asks:
//!
//! - [`request_drawing`] for the [`DrawingRequest`] of a file whose bytes say
//!   that it is one, which spends the [`DecodePermit`].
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

use super::DecodePermit;
#[cfg(verus_only)]
use super::{Bound, PROTOCOL, spec_answer_bytes, spec_askable};

verus! {

/// DS-1. The most bytes a drawing may have: 1 MiB. Component 82 fetches no
/// drawing declared larger, and holds its body to the same number.
pub const MOST_DRAWING_BYTES: u64 = 1024 * 1024;

/// DS-3. How long a process may take over a drawing: two seconds.
pub const DRAWING_LIMIT_MS: u64 = 2_000;

/// DS-1. Whether a drawing of so many bytes may be asked for, with neither
/// side over `side` pixels: where a picture might be, and the drawing is small.
pub closed spec fn spec_drawable(side: u32, bytes: u64) -> bool {
    spec_askable(Bound::Longer(side), bytes) && bytes <= MOST_DRAWING_BYTES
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
/// fn drawing(permit: DecodePermit) -> Option<DrawingRequest> {
///     request_drawing(permit, 640, 1)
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
/// fn twice(permit: DecodePermit) -> Option<DrawingRequest> {
///     request_drawing(permit, 640, 1);
///     request_drawing(permit, 640, 1)
/// }
/// ```
///
/// Nor a picture after it, from the same process:
///
/// ```compile_fail,E0382
/// use kyubi_core::decoding::drawing::request_drawing;
/// use kyubi_core::decoding::{Bound, DecodePermit, Request, request};
/// fn both(permit: DecodePermit) -> Option<Request> {
///     request_drawing(permit, 640, 1);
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

    /// DS-1. No request is for more than may be asked.
    #[verifier::type_invariant]
    spec fn within_the_most(self) -> bool {
        spec_drawable(self.side, self.bytes)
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
    /// DS-1: the length that was asked for, and never more than 1 MiB. DS-5:
    /// no precondition, never panics.
    pub fn bytes(&self) -> (bytes: u64)
        ensures
            bytes == self.spec_bytes(),
            bytes <= 1_048_576,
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
    /// DS-3: two seconds, whatever was asked. DS-5: no precondition, never
    /// panics.
    #[expect(
        clippy::unused_self,
        reason = "the limit is the request's, and all have the same one"
    )]
    pub fn limit_ms(&self) -> (limit: u64)
        ensures
            limit == DRAWING_LIMIT_MS,
            limit == 2_000,
    {
        // A stub until the verus-prover writes the body: no time at all.
        0
    }

    /// Decides whether an answer of `width` by `height` pixels fits what was
    /// asked, and how many bytes of pixels then follow it.
    ///
    /// - DS-2: it fits exactly when both sides are at least 1 and neither is
    ///   over the side of this request, where a side of 0 counts as 1; and
    ///   there follow four bytes for each pixel. It is the answer that
    ///   [`super::Request::answer_bytes`] gives for a picture asked for under
    ///   [`super::Bound::Longer`] of that side.
    /// - DS-5: no precondition, never panics, never overflows.
    pub fn answer_bytes(&self, width: u32, height: u32) -> (r: Option<u64>)
        ensures
            match r {
                Some(bytes) => spec_answer_bytes(
                    Bound::Longer(self.spec_side()),
                    width as int,
                    height as int,
                ) == Some(bytes as int),
                None => spec_answer_bytes(
                    Bound::Longer(self.spec_side()),
                    width as int,
                    height as int,
                ) is None,
            },
            // DS-2. Each side by itself, and nothing about the pixels.
            r is Some <==> {
                &&& width >= 1
                &&& height >= 1
                &&& if self.spec_side() == 0 {
                    width == 1 && height == 1
                } else {
                    width <= self.spec_side() && height <= self.spec_side()
                }
            },
            // DS-2. The number itself, and the most of it.
            r is Some ==> r->0 as int == 4 * (width as int) * (height as int) && r->0
                <= 268_435_456,
    {
        // A stub until the verus-prover writes the body: no answer fits.
        let _ = (self, width, height);
        None
    }
}

/// Decides whether a drawing of `bytes` bytes may be asked for at all, from the
/// process that `permit` was issued for, with neither side over `side` pixels.
/// The permit is spent, also where there is no request.
///
/// - DS-1: there is a request exactly when the drawing has at most
///   [`MOST_DRAWING_BYTES`] bytes and `side` is at most
///   [`super::MOST_LONGER_SIDE`], for what was asked and nothing else; and there
///   is none without a permit, so none for a process that is not confined or
///   speaks another version. `None` means that the drawing is shown as a file.
/// - DS-4: the permit is taken, so there is no second request under it.
/// - DS-5: no precondition, never panics.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the permission is spent, so that the process gets one file"
)]
pub fn request_drawing(permit: DecodePermit, side: u32, bytes: u64) -> (r: Option<DrawingRequest>)
    ensures
        r is Some <==> spec_drawable(side, bytes),
        // DS-1. In literal terms, and nothing else than what was asked.
        r is Some <==> bytes <= 1_048_576 && side <= 8_192,
        r is Some ==> r->0.spec_side() == side && r->0.spec_bytes() == bytes,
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
    // A stub until the verus-prover writes the body: nothing is asked for.
    let _ = permit;
    let _ = (side, bytes);
    None
}

/// DS-1. What may be asked for, in values: 1 MiB is 1,048,576 bytes, and the
/// sides are those of a message, of the viewer, and either side of the limit.
pub proof fn lemma_ds1_what_may_be_asked_in_values()
    ensures
        MOST_DRAWING_BYTES == 1_048_576,
        spec_drawable(640, 452_000),
        spec_drawable(2_560, 452_000),
        spec_drawable(640, 1_048_576),
        spec_drawable(8_192, 1_048_576),
        spec_drawable(0, 0),
        !spec_drawable(640, 1_048_577),
        !spec_drawable(1, 8_388_608),
        !spec_drawable(1, u64::MAX),
        !spec_drawable(8_193, 1),
        !spec_drawable(u32::MAX, 1),
{
}

/// DS-1. A drawing against a picture, under the same bound: what may be asked
/// for as a drawing might be as a picture; a file that might be as a picture may
/// be as a drawing up to some length and no further, whatever the side; and a
/// drawing that may be asked for may be at a smaller side, and with fewer bytes.
pub proof fn lemma_ds1_a_drawing_is_a_small_picture(side: u32, bytes: u64, smaller: u32, fewer: u64)
    ensures
        spec_drawable(side, bytes) ==> spec_askable(Bound::Longer(side), bytes),
        spec_askable(Bound::Longer(side), bytes) && spec_drawable(smaller, bytes) ==> spec_drawable(
            side,
            bytes,
        ),
        spec_drawable(side, bytes) && smaller <= side && fewer <= bytes ==> spec_drawable(
            smaller,
            fewer,
        ),
{
}

/// DS-2. Answers to a drawing, in values: a square and two shapes at 640 pixels,
/// as in a message, at 2560, as in the viewer, and at the largest side; one
/// pixel more; an empty one; and a side of 0, which counts as 1.
pub proof fn lemma_ds2_answers_in_values()
    ensures
        ({
            let to = |side: u32, width: int, height: int|
                spec_answer_bytes(Bound::Longer(side), width, height);
            &&& to(640, 640, 640) == Some(1_638_400int)
            &&& to(640, 640, 480) == Some(1_228_800int)
            &&& to(640, 1, 640) == Some(2_560int)
            &&& to(640, 24, 24) == Some(2_304int)
            &&& to(640, 641, 1) is None
            &&& to(640, 1, 641) is None
            &&& to(640, 640, 0) is None
            &&& to(640, 0, 640) is None
            &&& to(2_560, 2_560, 2_560) == Some(26_214_400int)
            &&& to(2_560, 2_561, 2_560) is None
            &&& to(8_192, 8_192, 8_192) == Some(268_435_456int)
            &&& to(8_192, 8_193, 1) is None
            &&& to(0, 1, 1) == Some(4int)
            &&& to(0, 1, 2) is None
        }),
{
}

} // verus!
