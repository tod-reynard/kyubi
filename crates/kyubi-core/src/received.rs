// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Received files: what opening a message does, whether the media viewer
//! fetches an image whole and which body it accepts, and the viewer's zoom.
//!
//! Component 97 of [verification.md](../../../docs/verification.md),
//! "Received files", properties RF-1 to RF-11, for D301 of
//! [architecture.md](../../../docs/architecture.md#decision-records). The
//! viewer shows the image itself and never a thumbnail, so its question is
//! smaller than the preview's ([`crate::egress::preview_fetch`]): opening it
//! is the user's own wish, and only the image's size can speak against it.
//!
//! [`image_fetch`] says whether the image is read from the account's own
//! media store, fetched, or too large. [`image_kept`] says whether the body
//! that came, of a measured length, is accepted. The size `image_fetch`
//! reads is the sender's statement until the shell has measured a body, and
//! the SDK reads a body whole before the shell can measure it. So the first
//! bounds what is fetched by its declared size and the second what is kept
//! and decoded by its true one. The shell remembers the length of a body it
//! refused and gives it from then on as the image's size, and such an image
//! is not fetched again (RF-5).
//!
//! [`message_opens`] says what `enter` or `o` does on a message: an image is
//! shown, and so is a file that claims to be text (D570), another file is
//! saved, and a message without a file has its first link opened. [`zoom_stepped`] and [`zoom_clicked`] give the viewer's next
//! [`ViewZoom`], in whole thousandths of a device pixel for each image pixel.
//! The shell measures the scale the image has and the one that fits it, and
//! keeps the geometry in floating point: the fit itself, the zoom round the
//! pointer and the bounds of a moved image.
//!
//! Saving a file has no decision here: D300 sets no limit of size. Stepping
//! from one image to the next is [`crate::navigator::move_selection`], over
//! the images the panel has loaded.
use vstd::prelude::*;

verus! {

/// The file a message carries, as the message's type says it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MessageFile {
    /// None: a text, a notice, a poll and whatever else has no file.
    None,
    /// An image, which the viewer can show.
    Image,
    /// A file that claims to be text ([`crate::text_file::text_claim`]), which
    /// the viewer can show (D570).
    Text,
    /// Any other file: a video, sound or a plain file.
    Other,
}

/// What `enter` or `o` on a message does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Opens {
    /// It opens the media viewer on the message's image or text file.
    Viewer,
    /// It saves the message's file (D300).
    Save,
    /// It opens the message's first link.
    Link,
    /// It does nothing.
    Nothing,
}

/// The scale of the image in the viewer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ViewZoom {
    /// Fitted to the window, whatever scale that is, and fitted again when
    /// the window changes.
    Fit,
    /// So many thousandths of one device pixel for each image pixel: 1000
    /// shows one image pixel for each device pixel.
    Scale(u32),
}

/// RF-7. What opening a message does: its file decides when it has one, and
/// its links only when it has none.
pub closed spec fn spec_message_opens(file: MessageFile, links: bool) -> Opens {
    match file {
        MessageFile::Image | MessageFile::Text => Opens::Viewer,
        MessageFile::Other => Opens::Save,
        MessageFile::None => if links {
            Opens::Link
        } else {
            Opens::Nothing
        },
    }
}

/// RF-8, RF-9. The viewer's fixed steps, in thousandths: 50, 100, 250, 330,
/// 500, 670, 1000, 1500, 2000, 3000, 4000, 6000 and 8000, and nothing else.
pub closed spec fn spec_is_view_step(scale: u32) -> bool {
    ||| scale == 50
    ||| scale == 100
    ||| scale == 250
    ||| scale == 330
    ||| scale == 500
    ||| scale == 670
    ||| scale == 1000
    ||| scale == 1500
    ||| scale == 2000
    ||| scale == 3000
    ||| scale == 4000
    ||| scale == 6000
    ||| scale == 8000
}

/// RF-8. The least step over a scale; none from 8000 on.
pub closed spec fn spec_step_over(scale: u32) -> Option<u32> {
    if scale < 50 {
        Some(50)
    } else if scale < 100 {
        Some(100)
    } else if scale < 250 {
        Some(250)
    } else if scale < 330 {
        Some(330)
    } else if scale < 500 {
        Some(500)
    } else if scale < 670 {
        Some(670)
    } else if scale < 1000 {
        Some(1000)
    } else if scale < 1500 {
        Some(1500)
    } else if scale < 2000 {
        Some(2000)
    } else if scale < 3000 {
        Some(3000)
    } else if scale < 4000 {
        Some(4000)
    } else if scale < 6000 {
        Some(6000)
    } else if scale < 8000 {
        Some(8000)
    } else {
        None
    }
}

/// RF-9. The greatest step under a scale; none up to 50.
pub closed spec fn spec_step_under(scale: u32) -> Option<u32> {
    if scale > 8000 {
        Some(8000)
    } else if scale > 6000 {
        Some(6000)
    } else if scale > 4000 {
        Some(4000)
    } else if scale > 3000 {
        Some(3000)
    } else if scale > 2000 {
        Some(2000)
    } else if scale > 1500 {
        Some(1500)
    } else if scale > 1000 {
        Some(1000)
    } else if scale > 670 {
        Some(670)
    } else if scale > 500 {
        Some(500)
    } else if scale > 330 {
        Some(330)
    } else if scale > 250 {
        Some(250)
    } else if scale > 100 {
        Some(100)
    } else if scale > 50 {
        Some(50)
    } else {
        None
    }
}

/// RF-8, RF-9. The zoom after one step. Closer is the least step over the
/// scale shown, and that scale itself where there is none. Farther is the
/// greatest step under it where that is over the scale that fits, and
/// otherwise the fit.
pub closed spec fn spec_zoom_stepped(shown: u32, fit: u32, closer: bool) -> ViewZoom {
    if closer {
        match spec_step_over(shown) {
            Some(step) => ViewZoom::Scale(step),
            None => ViewZoom::Scale(shown),
        }
    } else {
        match spec_step_under(shown) {
            Some(step) => if step > fit {
                ViewZoom::Scale(step)
            } else {
                ViewZoom::Fit
            },
            None => ViewZoom::Fit,
        }
    }
}

/// RF-10. The scale the image has on screen under a zoom, where `fit` is the
/// one that fits it.
pub closed spec fn spec_view_shown(zoom: ViewZoom, fit: u32) -> u32 {
    match zoom {
        ViewZoom::Fit => fit,
        ViewZoom::Scale(scale) => scale,
    }
}

/// RF-10. The zoom after so many steps one way, each from the scale the one
/// before it left on screen, in a window that does not change.
pub closed spec fn spec_view_walk(zoom: ViewZoom, fit: u32, closer: bool, steps: nat) -> ViewZoom
    decreases steps,
{
    if steps == 0 {
        zoom
    } else {
        spec_zoom_stepped(
            spec_view_shown(spec_view_walk(zoom, fit, closer, (steps - 1) as nat), fit),
            fit,
            closer,
        )
    }
}

/// RF-11. The zoom after a click on the image: from the fit to one image
/// pixel for each device pixel, unless the fit is that or more already, and
/// from any scale to the fit.
pub closed spec fn spec_zoom_clicked(zoom: ViewZoom, fit: u32) -> ViewZoom {
    match zoom {
        ViewZoom::Fit => if fit < 1000 {
            ViewZoom::Scale(1000)
        } else {
            ViewZoom::Fit
        },
        ViewZoom::Scale(_) => ViewZoom::Fit,
    }
}

/// RF-4. The most bytes an image may have to be shown in the viewer: 64 MiB.
/// An image known to be larger is not fetched, and a larger body is refused
/// before it is kept or decoded. A proposed value (Q355).
pub const VIEW_BYTES: u64 = 64 * 1024 * 1024;

/// RF-1 to RF-3. What the viewer does for an image: it reads a pending
/// upload from the account's own store, does not fetch an image known to be
/// larger than the limit, and fetches any other.
pub closed spec fn spec_image_fetch(image: ReceivedImage) -> WholeFetch {
    if image.pending {
        WholeFetch::Stored
    } else {
        match image.size {
            Some(bytes) => if bytes <= VIEW_BYTES {
                WholeFetch::Fetch
            } else {
                WholeFetch::TooLarge
            },
            None => WholeFetch::Fetch,
        }
    }
}

/// RF-4. Whether a body of `body` bytes is accepted.
pub closed spec fn spec_image_kept(body: u64) -> bool {
    body <= VIEW_BYTES
}

/// What is known of an image the user opened in the viewer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ReceivedImage {
    /// Whether the image is the account's own upload that is still being
    /// sent, so that its bytes are in the account's own media store and on no
    /// server yet. The shell sets it only for the account's own local echo
    /// whose source is the SDK's local URI, never from what a remote event
    /// says: the same fact as [`crate::egress::PreviewImage`]'s.
    pub pending: bool,
    /// The image's size in bytes: the length of its body where the shell has
    /// measured one; else as the sender declared it (`info.size`); `None`
    /// when neither is known. The length of a thumbnail's body never goes
    /// here.
    pub size: Option<u64>,
}

/// What to do for an image shown whole.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WholeFetch {
    /// Read it from the account's own media store. No request goes out.
    Stored,
    /// Fetch it, whole.
    Fetch,
    /// Fetch nothing: the image is known to be larger than [`VIEW_BYTES`].
    TooLarge,
}

/// Decides what the viewer does for the image it is to show.
///
/// - RF-1: a pending upload is read from the account's own store, whatever
///   its size, and only a pending upload is.
/// - RF-2: any other image is too large exactly when its size is known and
///   more than [`VIEW_BYTES`].
/// - RF-3: any other image is fetched exactly when its size is not known, or
///   is at most [`VIEW_BYTES`].
/// - RF-6: the function has no precondition and never panics.
pub fn image_fetch(image: &ReceivedImage) -> (answer: WholeFetch)
    ensures
        answer == spec_image_fetch(*image),
        // RF-1. The account's own store, exactly for a pending upload.
        answer == WholeFetch::Stored <==> image.pending,
        // RF-2. Too large, exactly when the size is known and over 64 MiB.
        answer == WholeFetch::TooLarge <==> {
            &&& !image.pending
            &&& image.size is Some
            &&& image.size->0 > 67_108_864
        },
        // RF-3. Fetched, exactly when nothing known speaks against it.
        answer == WholeFetch::Fetch <==> {
            &&& !image.pending
            &&& (image.size is None || image.size->0 <= 67_108_864)
        },
{
    if image.pending {
        return WholeFetch::Stored;
    }
    match image.size {
        Some(bytes) if bytes > VIEW_BYTES => WholeFetch::TooLarge,
        _ => WholeFetch::Fetch,
    }
}

/// Says whether a body of `body` measured bytes is accepted, whether it was
/// read from the store or fetched. A refused one is neither kept nor
/// decoded, and the shell gives its length from then on as the image's size.
///
/// RF-4: it is accepted exactly when it has at most [`VIEW_BYTES`] bytes.
/// RF-6: the function has no precondition and never panics.
pub fn image_kept(body: u64) -> (kept: bool)
    ensures
        kept == spec_image_kept(body),
        kept <==> body <= 67_108_864,
{
    body <= VIEW_BYTES
}

/// RF-1. Nothing but its being a pending upload matters to one: two of them,
/// of any sizes, are answered alike, and no other image shares the answer.
pub proof fn lemma_rf1_a_pending_upload_is_read_from_the_store(a: ReceivedImage, b: ReceivedImage)
    ensures
        a.pending && b.pending ==> spec_image_fetch(a) == spec_image_fetch(b),
        a.pending && !b.pending ==> spec_image_fetch(a) != spec_image_fetch(b),
{
}

/// RF-2 and RF-3. A smaller image is never refused where a larger one is
/// fetched, and an image of unknown size is answered as one of no bytes.
pub proof fn lemma_rf2_only_a_size_refuses(smaller: u64, larger: u64)
    requires
        smaller <= larger,
    ensures
        spec_image_fetch(ReceivedImage { pending: false, size: Some(larger) }) is Fetch
            ==> spec_image_fetch(ReceivedImage { pending: false, size: Some(smaller) }) is Fetch,
        spec_image_fetch(ReceivedImage { pending: false, size: None }) == spec_image_fetch(
            ReceivedImage { pending: false, size: Some(0) },
        ),
{
}

/// RF-5. A refused body is not fetched again, and an accepted one is not
/// refused: an image that is no pending upload, asked about with the measured
/// length of its body as its size, is too large exactly when that body is
/// refused, and fetched exactly when it is accepted.
pub proof fn lemma_rf5_a_refused_body_is_not_fetched_again(body: u64)
    ensures
        spec_image_fetch(ReceivedImage { pending: false, size: Some(body) }) is TooLarge
            <==> !spec_image_kept(body),
        spec_image_fetch(ReceivedImage { pending: false, size: Some(body) }) is Fetch
            <==> spec_image_kept(body),
{
}

/// RF-1 to RF-4, in values: 64 MiB is 67,108,864 bytes, and the sizes on
/// either side of it.
pub proof fn lemma_rf4_the_limit_in_values()
    ensures
        VIEW_BYTES == 67_108_864,
        spec_image_kept(0),
        spec_image_kept(67_108_864),
        !spec_image_kept(67_108_865),
        !spec_image_kept(u64::MAX),
        ({
            let answer = |pending: bool, size: Option<u64>|
                spec_image_fetch(ReceivedImage { pending, size });
            &&& answer(false, None) == WholeFetch::Fetch
            &&& answer(false, Some(0)) == WholeFetch::Fetch
            &&& answer(false, Some(200_000)) == WholeFetch::Fetch
            &&& answer(false, Some(67_108_864)) == WholeFetch::Fetch
            &&& answer(false, Some(67_108_865)) == WholeFetch::TooLarge
            &&& answer(false, Some(u64::MAX)) == WholeFetch::TooLarge
            &&& answer(true, None) == WholeFetch::Stored
            &&& answer(true, Some(200_000)) == WholeFetch::Stored
            &&& answer(true, Some(67_108_865)) == WholeFetch::Stored
        }),
{
}

/// Decides what `enter` or `o` does on a message, from the file it carries
/// and whether it holds a link.
///
/// - RF-7: an image and a file that claims to be text (D570) open the viewer;
///   any other file is saved; without a file the first link opens when there
///   is one, and nothing happens otherwise. A file decides alone: a link in
///   its caption does not matter.
/// - RF-6: the function has no precondition and never panics.
pub fn message_opens(file: MessageFile, links: bool) -> (opens: Opens)
    ensures
        opens == spec_message_opens(file, links),
        // RF-7. Each answer, exactly when.
        opens == Opens::Viewer <==> file == MessageFile::Image || file == MessageFile::Text,
        opens == Opens::Save <==> file == MessageFile::Other,
        opens == Opens::Link <==> file == MessageFile::None && links,
        opens == Opens::Nothing <==> file == MessageFile::None && !links,
{
    match file {
        MessageFile::Image => Opens::Viewer,
        MessageFile::Other => Opens::Save,
        MessageFile::None if links => Opens::Link,
        // A stub for `Text` (D71): the verus-prover gives it its own answer.
        MessageFile::Text | MessageFile::None => Opens::Nothing,
    }
}

/// The least of the fixed steps over a scale (RF-8).
fn step_over(scale: u32) -> (step: Option<u32>)
    ensures
        step == spec_step_over(scale),
{
    if scale < 50 {
        Some(50)
    } else if scale < 100 {
        Some(100)
    } else if scale < 250 {
        Some(250)
    } else if scale < 330 {
        Some(330)
    } else if scale < 500 {
        Some(500)
    } else if scale < 670 {
        Some(670)
    } else if scale < 1000 {
        Some(1000)
    } else if scale < 1500 {
        Some(1500)
    } else if scale < 2000 {
        Some(2000)
    } else if scale < 3000 {
        Some(3000)
    } else if scale < 4000 {
        Some(4000)
    } else if scale < 6000 {
        Some(6000)
    } else if scale < 8000 {
        Some(8000)
    } else {
        None
    }
}

/// The greatest of the fixed steps under a scale (RF-9).
fn step_under(scale: u32) -> (step: Option<u32>)
    ensures
        step == spec_step_under(scale),
{
    if scale > 8000 {
        Some(8000)
    } else if scale > 6000 {
        Some(6000)
    } else if scale > 4000 {
        Some(4000)
    } else if scale > 3000 {
        Some(3000)
    } else if scale > 2000 {
        Some(2000)
    } else if scale > 1500 {
        Some(1500)
    } else if scale > 1000 {
        Some(1000)
    } else if scale > 670 {
        Some(670)
    } else if scale > 500 {
        Some(500)
    } else if scale > 330 {
        Some(330)
    } else if scale > 250 {
        Some(250)
    } else if scale > 100 {
        Some(100)
    } else if scale > 50 {
        Some(50)
    } else {
        None
    }
}

/// Decides the viewer's zoom after one step closer or farther. `shown` is the
/// scale the image has on screen now and `fit` the scale at which it is
/// fitted, both in thousandths of a device pixel for each image pixel,
/// measured by the shell and rounded.
///
/// - RF-8: closer gives the least of the fixed steps over `shown`, and
///   `Scale(shown)` when there is none, from 8000 on.
/// - RF-9: farther gives the greatest step under `shown` when that is over
///   `fit`, and `Fit` otherwise, so it never shows the image smaller than
///   fitted.
/// - RF-6: the function has no precondition and never panics.
pub fn zoom_stepped(shown: u32, fit: u32, closer: bool) -> (zoom: ViewZoom)
    ensures
        zoom == spec_zoom_stepped(shown, fit, closer),
        // RF-8, by the neighbouring step.
        closer ==> zoom is Scale,
        closer && shown < 8000 ==> spec_is_view_step(zoom->0) && zoom->0 > shown,
        closer && shown < 8000 ==> forall|step: u32| #[trigger]
            spec_is_view_step(step) && step > shown ==> zoom->0 <= step,
        closer && shown >= 8000 ==> zoom == ViewZoom::Scale(shown),
        // RF-9, by the neighbouring step.
        !closer && zoom is Scale ==> spec_is_view_step(zoom->0) && fit < zoom->0 < shown,
        !closer && zoom is Scale ==> forall|step: u32| #[trigger]
            spec_is_view_step(step) && step < shown ==> step <= zoom->0,
        !closer && zoom is Fit ==> forall|step: u32| #[trigger]
            spec_is_view_step(step) && step < shown ==> step <= fit,
{
    if closer {
        return ViewZoom::Scale(step_over(shown).unwrap_or(shown));
    }
    match step_under(shown) {
        Some(step) if step > fit => ViewZoom::Scale(step),
        _ => ViewZoom::Fit,
    }
}

/// Decides the viewer's zoom after a click on the image. `fit` is the scale
/// at which it is fitted, in thousandths.
///
/// - RF-11: from the fit it goes to `Scale(1000)`, one image pixel for each
///   device pixel, and stays fitted where the fit is 1000 or more already;
///   from any scale it goes back to the fit.
/// - RF-6: the function has no precondition and never panics.
pub fn zoom_clicked(zoom: ViewZoom, fit: u32) -> (clicked: ViewZoom)
    ensures
        clicked == spec_zoom_clicked(zoom, fit),
        // RF-11. Each answer, exactly when.
        clicked == ViewZoom::Scale(1000) <==> zoom is Fit && fit < 1000,
        clicked == ViewZoom::Fit <==> zoom is Scale || fit >= 1000,
{
    match zoom {
        ViewZoom::Fit if fit < 1000 => ViewZoom::Scale(1000),
        _ => ViewZoom::Fit,
    }
}

/// RF-7. The links of a message with a file change nothing, and those of a
/// message without one are all that matters: no message without a file opens
/// the viewer or saves. A text file is opened as an image is, and never as
/// another file; and in values, each kind.
pub proof fn lemma_rf7_a_file_wins_over_links(file: MessageFile, links: bool)
    ensures
        !(file is None) ==> spec_message_opens(file, links) == spec_message_opens(file, !links),
        file is None ==> spec_message_opens(file, links) != spec_message_opens(file, !links),
        file is None ==> spec_message_opens(file, links) is Link || spec_message_opens(
            file,
            links,
        ) is Nothing,
        spec_message_opens(MessageFile::Text, links) == spec_message_opens(
            MessageFile::Image,
            links,
        ),
        spec_message_opens(MessageFile::Text, links) != spec_message_opens(
            MessageFile::Other,
            links,
        ),
        spec_message_opens(MessageFile::Text, true) == Opens::Viewer,
        spec_message_opens(MessageFile::Text, false) == Opens::Viewer,
        spec_message_opens(MessageFile::Image, true) == Opens::Viewer,
        spec_message_opens(MessageFile::Other, true) == Opens::Save,
        spec_message_opens(MessageFile::None, true) == Opens::Link,
        spec_message_opens(MessageFile::None, false) == Opens::Nothing,
{
}

/// RF-8 and RF-9 in values: the whole way closer from a fit of 120 and back
/// again; a scale between two steps; an image that is not enlarged by its
/// fit; the largest and the smallest scales; and a window that has grown, so
/// that the image is shown smaller than it would be fitted.
pub proof fn lemma_rf8_steps_in_values()
    ensures
        ({
            let closer = |shown: u32, fit: u32| spec_zoom_stepped(shown, fit, true);
            let farther = |shown: u32, fit: u32| spec_zoom_stepped(shown, fit, false);
            &&& closer(120, 120) == ViewZoom::Scale(250)
            &&& closer(250, 120) == ViewZoom::Scale(330)
            &&& closer(330, 120) == ViewZoom::Scale(500)
            &&& closer(500, 120) == ViewZoom::Scale(670)
            &&& closer(670, 120) == ViewZoom::Scale(1000)
            &&& closer(1000, 120) == ViewZoom::Scale(1500)
            &&& closer(1500, 120) == ViewZoom::Scale(2000)
            &&& closer(2000, 120) == ViewZoom::Scale(3000)
            &&& closer(3000, 120) == ViewZoom::Scale(4000)
            &&& closer(4000, 120) == ViewZoom::Scale(6000)
            &&& closer(6000, 120) == ViewZoom::Scale(8000)
            &&& closer(8000, 120) == ViewZoom::Scale(8000)
            &&& farther(8000, 120) == ViewZoom::Scale(6000)
            &&& farther(6000, 120) == ViewZoom::Scale(4000)
            &&& farther(4000, 120) == ViewZoom::Scale(3000)
            &&& farther(3000, 120) == ViewZoom::Scale(2000)
            &&& farther(2000, 120) == ViewZoom::Scale(1500)
            &&& farther(1500, 120) == ViewZoom::Scale(1000)
            &&& farther(1000, 120) == ViewZoom::Scale(670)
            &&& farther(670, 120) == ViewZoom::Scale(500)
            &&& farther(500, 120) == ViewZoom::Scale(330)
            &&& farther(330, 120) == ViewZoom::Scale(250)
            &&& farther(250, 120) == ViewZoom::Fit
            &&& farther(120, 120)
                == ViewZoom::Fit
            // Between two steps, and a step that is the fit itself.
            &&& closer(700, 120) == ViewZoom::Scale(1000)
            &&& farther(700, 120) == ViewZoom::Scale(670)
            &&& farther(330, 250)
                == ViewZoom::Fit
            // A small image, which its fit does not enlarge.
            &&& closer(1000, 1000) == ViewZoom::Scale(1500)
            &&& farther(1500, 1000) == ViewZoom::Fit
            // The ends.
            &&& closer(0, 0) == ViewZoom::Scale(50)
            &&& closer(50, 3) == ViewZoom::Scale(100)
            &&& farther(250, 3) == ViewZoom::Scale(100)
            &&& farther(100, 3) == ViewZoom::Scale(50)
            &&& farther(50, 3) == ViewZoom::Fit
            &&& closer(u32::MAX, 120) == ViewZoom::Scale(u32::MAX)
            &&& farther(u32::MAX, 120) == ViewZoom::Scale(
                8000,
            )
            // The window has grown: a scale of 500 where 900 would fit.
            &&& closer(500, 900) == ViewZoom::Scale(670)
            &&& farther(500, 900) == ViewZoom::Fit
        }),
{
}

/// RF-10. What one step does to the scale on screen, said of the scales alone.
/// Closer never makes it smaller, and makes it larger exactly under 8000.
/// Farther never leaves it smaller than fitted, and from a scale that is not
/// smaller than fitted it never makes it larger, and makes it smaller exactly
/// when it is not the fit's already. And a larger scale stays the larger one.
pub proof fn lemma_rf10_a_step_moves_the_scale_one_way(shown: u32, larger: u32, fit: u32)
    ensures
        ({
            let closer = |scale: u32| spec_view_shown(spec_zoom_stepped(scale, fit, true), fit);
            let farther = |scale: u32| spec_view_shown(spec_zoom_stepped(scale, fit, false), fit);
            &&& closer(shown) >= shown
            &&& closer(shown) > shown <==> shown < 8000
            &&& farther(shown) >= fit
            &&& fit <= shown ==> farther(shown) <= shown
            &&& fit <= shown ==> (farther(shown) < shown <==> shown != fit)
            &&& shown <= larger ==> closer(shown) <= closer(larger)
            &&& shown <= larger ==> farther(shown) <= farther(larger)
        }),
{
}

/// RF-10. A step closer is taken back by one farther: from the fit it leads
/// back to the fit, and from a step over the fit back to that step.
pub proof fn lemma_rf10_farther_takes_closer_back(shown: u32, fit: u32)
    ensures
        ({
            let closer = spec_view_shown(spec_zoom_stepped(shown, fit, true), fit);
            &&& shown == fit ==> spec_zoom_stepped(closer, fit, false) == ViewZoom::Fit
            &&& spec_is_view_step(shown) && fit < shown < 8000 ==> spec_zoom_stepped(
                closer,
                fit,
                false,
            ) == ViewZoom::Scale(shown)
        }),
{
}

/// RF-10. Stepping always ends, from any zoom and with any fit. After fourteen
/// steps farther the image is fitted, and stays so. After thirteen closer it
/// has a scale of 8000 or more, and one more changes that scale no further.
pub proof fn lemma_rf10_stepping_ends(zoom: ViewZoom, fit: u32, steps: nat)
    ensures
        steps >= 14 ==> spec_view_walk(zoom, fit, false, steps) == ViewZoom::Fit,
        steps >= 13 ==> {
            let shown = spec_view_shown(spec_view_walk(zoom, fit, true, steps), fit);
            &&& shown >= 8000
            &&& spec_view_shown(spec_view_walk(zoom, fit, true, steps + 1), fit) == shown
        },
{
    lemma_walk_farther(zoom, fit, steps);
    lemma_walk_closer(zoom, fit, steps);
}

/// RF-10. The most a scale can be after so many steps farther, from one to
/// thirteen: the fixed steps from the largest down.
spec fn farther_bound(steps: nat) -> u32 {
    if steps == 1 {
        8000
    } else if steps == 2 {
        6000
    } else if steps == 3 {
        4000
    } else if steps == 4 {
        3000
    } else if steps == 5 {
        2000
    } else if steps == 6 {
        1500
    } else if steps == 7 {
        1000
    } else if steps == 8 {
        670
    } else if steps == 9 {
        500
    } else if steps == 10 {
        330
    } else if steps == 11 {
        250
    } else if steps == 12 {
        100
    } else if steps == 13 {
        50
    } else {
        0
    }
}

/// RF-10. The least the scale on screen can be after so many steps closer:
/// the fixed steps from the smallest up, and 8000 from thirteen on.
spec fn closer_bound(steps: nat) -> u32 {
    if steps == 0 {
        0
    } else if steps == 1 {
        50
    } else if steps == 2 {
        100
    } else if steps == 3 {
        250
    } else if steps == 4 {
        330
    } else if steps == 5 {
        500
    } else if steps == 6 {
        670
    } else if steps == 7 {
        1000
    } else if steps == 8 {
        1500
    } else if steps == 9 {
        2000
    } else if steps == 10 {
        3000
    } else if steps == 11 {
        4000
    } else if steps == 12 {
        6000
    } else {
        8000
    }
}

/// Farther, step by step: the image is fitted, or its scale is at most the
/// bound for the number of steps, and from fourteen on it is fitted.
proof fn lemma_walk_farther(zoom: ViewZoom, fit: u32, steps: nat)
    ensures
        ({
            let walked = spec_view_walk(zoom, fit, false, steps);
            ||| walked is Fit
            ||| steps == 0
            ||| steps < 14 && walked->0 <= farther_bound(steps)
        }),
    decreases steps,
{
    if steps > 0 {
        lemma_walk_farther(zoom, fit, (steps - 1) as nat);
    }
}

/// Closer, step by step: the scale on screen is at least the bound for the
/// number of steps.
proof fn lemma_walk_closer(zoom: ViewZoom, fit: u32, steps: nat)
    ensures
        spec_view_shown(spec_view_walk(zoom, fit, true, steps), fit) >= closer_bound(steps),
    decreases steps,
{
    if steps > 0 {
        lemma_walk_closer(zoom, fit, (steps - 1) as nat);
    }
}

/// RF-11. A click goes between two zooms: a second one takes the first back
/// from the fit and from `Scale(1000)` where the fit is smaller, and from any
/// other scale it leads where one from the fit does. No click shows the image
/// smaller than fitted. In values: a photo fitted at 120, a small image, and
/// the scales on either side of 1000.
pub proof fn lemma_rf11_a_click_goes_between_two(zoom: ViewZoom, fit: u32)
    ensures
        ({
            let once = spec_zoom_clicked(zoom, fit);
            let twice = spec_zoom_clicked(once, fit);
            &&& zoom is Fit ==> twice == zoom
            &&& zoom == ViewZoom::Scale(1000) && fit < 1000 ==> twice == zoom
            &&& zoom is Scale ==> twice == spec_zoom_clicked(ViewZoom::Fit, fit)
            &&& spec_view_shown(once, fit) >= fit
        }),
        spec_zoom_clicked(ViewZoom::Fit, 120) == ViewZoom::Scale(1000),
        spec_zoom_clicked(ViewZoom::Fit, 999) == ViewZoom::Scale(1000),
        spec_zoom_clicked(ViewZoom::Fit, 1000) == ViewZoom::Fit,
        spec_zoom_clicked(ViewZoom::Fit, 1001) == ViewZoom::Fit,
        spec_zoom_clicked(ViewZoom::Scale(1000), 120) == ViewZoom::Fit,
        spec_zoom_clicked(ViewZoom::Scale(999), 120) == ViewZoom::Fit,
        spec_zoom_clicked(ViewZoom::Scale(50), 120) == ViewZoom::Fit,
        spec_zoom_clicked(ViewZoom::Scale(8000), 1000) == ViewZoom::Fit,
{
}

} // verus!
