// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Received files: what opening a message does, whether the media viewer
//! fetches an image whole and which body it accepts, the viewer's zoom, and
//! the permit for what may happen to a received file's bytes.
//!
//! Component 97 of [verification.md](../../../docs/verification.md),
//! "Received files", properties RF-1 to RF-18, for D301, D841 and D1202 of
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
//! shown, and so is a video and a file that claims to be text (D570), a sound
//! plays, another file is saved, and a message without a file has its first link
//! opened. [`zoom_stepped`] and [`zoom_clicked`] give the viewer's next
//! [`ViewZoom`], in whole thousandths of a device pixel for each image pixel.
//! The shell measures the scale the image has and the one that fits it, and
//! keeps the geometry in floating point: the fit itself, the zoom round the
//! pointer and the bounds of a moved image.
//!
//! [`file_permit`] says whether the bytes of a received file may be kept in
//! the account's media store, saved, opened in another program or sent on
//! (RF-12 to RF-17; D841), and gives a [`FilePermit`] for it or the reason
//! against it. The function that does one of the four takes the permit and
//! asks [`FilePermit::allows`] first. No other place has a [`FileUse`], so
//! none can be asked for: no temporary file, no cache beside the store, not
//! the clipboard, not the system's notifications.
//!
//! Saving a file has no limit of size (D300), so none is decided here.
//! Stepping from one image to the next is
//! [`crate::navigator::move_selection`], over the images the panel has loaded.
use vstd::prelude::*;

use crate::key_pool::AcctId;
use crate::media_limits::MediaLimits;
#[cfg(verus_only)]
use crate::media_limits::{lemma_bl4_the_defaults_in_values, spec_default_limits};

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
    /// A video, which the viewer can play (D851).
    Video,
    /// A sound, which the message can play (D851).
    Sound,
    /// Any other file.
    Other,
}

/// What `enter` or `o` on a message does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Opens {
    /// It opens the media viewer on the message's image, text file or video.
    Viewer,
    /// It plays the message's sound where the message is, or pauses it.
    Play,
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
        MessageFile::Image | MessageFile::Text | MessageFile::Video => Opens::Viewer,
        MessageFile::Sound => Opens::Play,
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

/// RF-1 to RF-3. What the viewer does for an image: it reads a pending
/// upload from the account's own store, does not fetch an image known to be
/// larger than the limit, and fetches any other.
pub closed spec fn spec_image_fetch(image: ReceivedImage, limits: MediaLimits) -> WholeFetch {
    if image.pending {
        WholeFetch::Stored
    } else {
        match image.size {
            Some(bytes) => if bytes <= limits.spec_largest_bytes() {
                WholeFetch::Fetch
            } else {
                WholeFetch::TooLarge
            },
            None => WholeFetch::Fetch,
        }
    }
}

/// RF-4. Whether a body of `body` bytes is accepted.
pub closed spec fn spec_image_kept(body: u64, limits: MediaLimits) -> bool {
    body <= limits.spec_largest_bytes()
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
    /// Fetch nothing: the image is known to be larger than
    /// [`MediaLimits::largest_bytes`].
    TooLarge,
}

/// Decides what the viewer does for the image it is to show.
///
/// - RF-1: a pending upload is read from the account's own store, whatever
///   its size, and only a pending upload is.
/// - RF-2: any other image is too large exactly when its size is known and
///   more than [`MediaLimits::largest_bytes`].
/// - RF-3: any other image is fetched exactly when its size is not known, or
///   is at most [`MediaLimits::largest_bytes`].
/// - RF-6: the function has no precondition and never panics.
pub fn image_fetch(image: &ReceivedImage, limits: &MediaLimits) -> (answer: WholeFetch)
    ensures
        answer == spec_image_fetch(*image, *limits),
        // RF-1. The account's own store, exactly for a pending upload.
        answer == WholeFetch::Stored <==> image.pending,
        // RF-2. Too large, exactly when the size is known and over the
        // limit.
        answer == WholeFetch::TooLarge <==> {
            &&& !image.pending
            &&& image.size is Some
            &&& image.size->0 > limits.spec_largest_bytes()
        },
        // RF-3. Fetched, exactly when nothing known speaks against it.
        answer == WholeFetch::Fetch <==> {
            &&& !image.pending
            &&& (image.size is None || image.size->0 <= limits.spec_largest_bytes())
        },
{
    if image.pending {
        return WholeFetch::Stored;
    }
    match image.size {
        Some(bytes) if bytes > limits.largest_bytes() => WholeFetch::TooLarge,
        _ => WholeFetch::Fetch,
    }
}

/// Says whether a body of `body` measured bytes is accepted, whether it was
/// read from the store or fetched. A refused one is neither kept nor
/// decoded, and the shell gives its length from then on as the image's size.
///
/// RF-4: it is accepted exactly when it has at most
/// [`MediaLimits::largest_bytes`] bytes.
/// RF-6: the function has no precondition and never panics.
pub fn image_kept(body: u64, limits: &MediaLimits) -> (kept: bool)
    ensures
        kept == spec_image_kept(body, *limits),
        kept <==> body <= limits.spec_largest_bytes(),
        // RF-4. And never more than 256 MiB, whatever the settings say.
        kept ==> body <= 268_435_456,
{
    body <= limits.largest_bytes()
}

/// RF-1. Nothing but its being a pending upload matters to one: two of them,
/// of any sizes, are answered alike, and no other image shares the answer.
pub proof fn lemma_rf1_a_pending_upload_is_read_from_the_store(
    a: ReceivedImage,
    b: ReceivedImage,
    limits: MediaLimits,
)
    ensures
        a.pending && b.pending ==> spec_image_fetch(a, limits) == spec_image_fetch(b, limits),
        a.pending && !b.pending ==> spec_image_fetch(a, limits) != spec_image_fetch(b, limits),
{
}

/// RF-2 and RF-3. A smaller image is never refused where a larger one is
/// fetched, and an image of unknown size is answered as one of no bytes.
pub proof fn lemma_rf2_only_a_size_refuses(smaller: u64, larger: u64, limits: MediaLimits)
    requires
        smaller <= larger,
    ensures
        spec_image_fetch(ReceivedImage { pending: false, size: Some(larger) }, limits) is Fetch
            ==> spec_image_fetch(
            ReceivedImage { pending: false, size: Some(smaller) },
            limits,
        ) is Fetch,
        spec_image_fetch(ReceivedImage { pending: false, size: None }, limits) == spec_image_fetch(
            ReceivedImage { pending: false, size: Some(0) },
            limits,
        ),
{
}

/// RF-5. A refused body is not fetched again, and an accepted one is not
/// refused: an image that is no pending upload, asked about with the measured
/// length of its body as its size, is too large exactly when that body is
/// refused, and fetched exactly when it is accepted.
pub proof fn lemma_rf5_a_refused_body_is_not_fetched_again(body: u64, limits: MediaLimits)
    ensures
        spec_image_fetch(ReceivedImage { pending: false, size: Some(body) }, limits) is TooLarge
            <==> !spec_image_kept(body, limits),
        spec_image_fetch(ReceivedImage { pending: false, size: Some(body) }, limits) is Fetch
            <==> spec_image_kept(body, limits),
{
}

/// RF-1 to RF-4, in values: 64 MiB is 67,108,864 bytes, and the sizes on
/// either side of it.
pub proof fn lemma_rf4_the_limit_in_values()
    ensures
        spec_default_limits().spec_largest_bytes() == 67_108_864,
        spec_image_kept(0, spec_default_limits()),
        spec_image_kept(67_108_864, spec_default_limits()),
        !spec_image_kept(67_108_865, spec_default_limits()),
        !spec_image_kept(u64::MAX, spec_default_limits()),
        ({
            let limits = spec_default_limits();
            let answer = |pending: bool, size: Option<u64>|
                spec_image_fetch(ReceivedImage { pending, size }, limits);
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
    lemma_bl4_the_defaults_in_values();
}

/// RF-18. Under higher limits nothing is too large, and no body is refused, that
/// was not before; and what was fetched or read from the store still is.
pub proof fn lemma_rf18_a_higher_limit_refuses_nothing_more(
    image: ReceivedImage,
    body: u64,
    lower: MediaLimits,
    higher: MediaLimits,
)
    requires
        lower.spec_nowhere_over(higher),
    ensures
        !(spec_image_fetch(image, lower) is TooLarge) ==> spec_image_fetch(image, higher)
            == spec_image_fetch(image, lower),
        spec_image_kept(body, lower) ==> spec_image_kept(body, higher),
{
}

/// RF-18, in values: a user who wants nothing over 100 MiB, and nothing over 1
/// MiB. The limit for what loads by itself has no say here.
pub proof fn lemma_rf18_limits_of_ones_own_in_values(limits: MediaLimits)
    ensures
        ({
            let answer = |size: u64|
                spec_image_fetch(ReceivedImage { pending: false, size: Some(size) }, limits);
            &&& limits.spec_largest_bytes() == 104_857_600 ==> {
                &&& answer(104_857_600) is Fetch && spec_image_kept(104_857_600, limits)
                &&& answer(104_857_601) is TooLarge && !spec_image_kept(104_857_601, limits)
            }
            &&& limits.spec_largest_bytes() == 1_048_576 ==> {
                &&& answer(1_048_576) is Fetch && spec_image_kept(1_048_576, limits)
                &&& answer(1_048_577) is TooLarge && !spec_image_kept(1_048_577, limits)
            }
        }),
{
}

/// Decides what `enter` or `o` does on a message, from the file it carries
/// and whether it holds a link.
///
/// - RF-7: an image, a video and a file that claims to be text (D570) open the
///   viewer; a sound plays; any other file is saved; without a file the first link opens when there
///   is one, and nothing happens otherwise. A file decides alone: a link in
///   its caption does not matter.
/// - RF-6: the function has no precondition and never panics.
pub fn message_opens(file: MessageFile, links: bool) -> (opens: Opens)
    ensures
        opens == spec_message_opens(file, links),
        // RF-7. Each answer, exactly when.
        opens == Opens::Viewer <==> file == MessageFile::Image || file == MessageFile::Text || file
            == MessageFile::Video,
        opens == Opens::Play <==> file == MessageFile::Sound,
        opens == Opens::Save <==> file == MessageFile::Other,
        opens == Opens::Link <==> file == MessageFile::None && links,
        opens == Opens::Nothing <==> file == MessageFile::None && !links,
{
    match file {
        MessageFile::Image | MessageFile::Text | MessageFile::Video => Opens::Viewer,
        MessageFile::Sound => Opens::Play,
        MessageFile::Other => Opens::Save,
        MessageFile::None if links => Opens::Link,
        MessageFile::None => Opens::Nothing,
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
/// the viewer, plays or saves. A text file is opened as an image is, and never as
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
        spec_message_opens(MessageFile::Video, true) == Opens::Viewer,
        spec_message_opens(MessageFile::Video, false) == Opens::Viewer,
        spec_message_opens(MessageFile::Sound, true) == Opens::Play,
        spec_message_opens(MessageFile::Sound, false) == Opens::Play,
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

/// What is known of the SHA-256 that the event of an encrypted file gives for
/// the whole of it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HashCheck {
    /// These bytes were not compared with it: the file has none, or is not all
    /// here yet, or nobody looked.
    NotChecked,
    /// These bytes, all of them, have it.
    Matched,
    /// They do not have it: whoever served the file changed it.
    Mismatched,
}

/// What is known of a received file's bytes when something is to be done with
/// them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ReceivedFacts {
    /// The account whose file it is, since a key names one file in one account.
    pub acct: AcctId,
    /// Which file it is: a key the shell gives it, never its URI. The
    /// function that spends the permit names the same key.
    pub file: u64,
    /// Whether these are the account's own file that is still being sent,
    /// read from its own store: the same fact as [`ReceivedImage::pending`].
    /// A file the account sent earlier, or from another device, is not one.
    pub pending: bool,
    /// Whether the event gives the file as encrypted, and so with a hash.
    pub encrypted: bool,
    /// Whether every byte of the file is here, the parts that seeking skipped
    /// included.
    pub whole: bool,
    /// What is known of its hash. Bytes read from the account's store count as
    /// `Matched` only once they were compared again, or where nothing but
    /// checked bytes can lie: that they are in the store does not say so.
    pub hash: HashCheck,
}

/// What is to be done with a received file, with the fact that speaks for it.
/// There is no other use, so no permit can be asked for one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FileUse {
    /// Keep it in the account's own media store.
    Keep {
        /// Whether that store writes nothing to the disk unencrypted: it was
        /// opened with the account's store key, or lives in memory alone.
        encrypted: bool,
    },
    /// Save it to a file.
    Save {
        /// Whether the user chose that file, in the dialog or by its path.
        chosen: bool,
    },
    /// Open it in another program, by way of a file that program reads.
    Open {
        /// Whether the user asked for that.
        asked: bool,
    },
    /// Send it on to another room, by way of that room's attachment review.
    SendOn {
        /// Whether the user asked for that.
        asked: bool,
    },
}

/// What a [`FilePermit`] is for: a [`FileUse`] without its fact.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FilePurpose {
    /// To keep the file in the account's own media store.
    Keep,
    /// To save it to the file the user chose.
    Save,
    /// To open it in another program.
    Open,
    /// To send it on.
    SendOn,
}

/// Why a received file gets no permit. Of several reasons the first of this
/// list is given: what no waiting cures comes before what it does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FileRefusal {
    /// The file does not have the hash its event gives. The user is warned,
    /// and nothing is ever done with these bytes.
    Altered,
    /// The account's store would write it unencrypted.
    StoreNotEncrypted,
    /// The user did not ask for this, or chose no file.
    NotAsked,
    /// Not every byte is here yet.
    Incomplete,
    /// Its hash has not been compared yet.
    NotChecked,
}

/// RF-12 to RF-15. The first reason against a use of a received file, and
/// none where it may be done.
pub closed spec fn spec_file_refusal(facts: ReceivedFacts, asked: FileUse) -> Option<FileRefusal> {
    if facts.hash is Mismatched {
        Some(FileRefusal::Altered)
    } else if asked == (FileUse::Keep { encrypted: false }) {
        Some(FileRefusal::StoreNotEncrypted)
    } else if asked == (FileUse::Save { chosen: false }) || asked == (FileUse::Open {
        asked: false,
    }) || asked == (FileUse::SendOn { asked: false }) {
        Some(FileRefusal::NotAsked)
    } else if !facts.whole {
        Some(FileRefusal::Incomplete)
    } else if facts.encrypted && !facts.pending && facts.hash is NotChecked {
        Some(FileRefusal::NotChecked)
    } else {
        None
    }
}

/// RF-16. What a permit given for a use is for.
pub closed spec fn spec_file_purpose(asked: FileUse) -> FilePurpose {
    match asked {
        FileUse::Keep { .. } => FilePurpose::Keep,
        FileUse::Save { .. } => FilePurpose::Save,
        FileUse::Open { .. } => FilePurpose::Open,
        FileUse::SendOn { .. } => FilePurpose::SendOn,
    }
}

/// The permission to do one thing, once, with the bytes of one received file.
/// Its fields are private and it cannot be copied: the only way to one is
/// [`file_permit`], and the function that does the thing takes it by value
/// and asks [`FilePermit::allows`] (RF-16).
pub struct FilePermit {
    /// The account whose file it is.
    acct: AcctId,
    /// The file.
    file: u64,
    /// What may be done with it.
    purpose: FilePurpose,
    /// What was known of the file, and what was asked for, when the permit was
    /// issued. It is ghost state, erased from the built code; the underscore
    /// tells rustc the field is unread there on purpose.
    _issued: Ghost<(ReceivedFacts, FileUse)>,
}

impl FilePermit {
    /// RF-16. What was known of the file when the permit was issued.
    pub closed spec fn facts(self) -> ReceivedFacts {
        self._issued@.0
    }

    /// RF-16. The use the permit was issued for.
    pub closed spec fn asked(self) -> FileUse {
        self._issued@.1
    }

    /// RF-16. A permit exists only for a file and a use with nothing against
    /// them, and names both.
    #[verifier::type_invariant]
    spec fn issued_with_nothing_against_it(self) -> bool {
        &&& spec_file_refusal(self._issued@.0, self._issued@.1) is None
        &&& self.acct == self._issued@.0.acct
        &&& self.file == self._issued@.0.file
        &&& self.purpose == spec_file_purpose(self._issued@.1)
    }

    /// Spends the permit: says whether it allows `purpose` for `file`. The
    /// function that writes the bytes, or hands them on, asks before it does
    /// anything else, with its own purpose and the account and key of the file
    /// whose bytes it holds, and does nothing where the answer is no.
    ///
    /// - RF-16: it does exactly for the file and the purpose it was issued
    ///   for, and then the file was whole, checked where it had to be, and not
    ///   altered.
    /// - RF-17: the function has no precondition and never panics.
    #[must_use]
    pub fn allows(self, acct: AcctId, file: u64, purpose: FilePurpose) -> (allowed: bool)
        ensures
            allowed <==> self.facts().acct == acct && self.facts().file == file
                && spec_file_purpose(self.asked()) == purpose,
            // RF-16. Each purpose, by the use it was asked for with its fact.
            purpose is Keep ==> (allowed <==> self.facts().acct == acct && self.facts().file == file
                && self.asked() == (FileUse::Keep { encrypted: true })),
            purpose is Save ==> (allowed <==> self.facts().acct == acct && self.facts().file == file
                && self.asked() == (FileUse::Save { chosen: true })),
            purpose is Open ==> (allowed <==> self.facts().acct == acct && self.facts().file == file
                && self.asked() == (FileUse::Open { asked: true })),
            purpose is SendOn ==> (allowed <==> self.facts().acct == acct && self.facts().file
                == file && self.asked() == (FileUse::SendOn { asked: true })),
            // RF-16. What held of the file, in every permit.
            self.facts().whole,
            !(self.facts().hash is Mismatched),
            self.facts().encrypted && !self.facts().pending ==> self.facts().hash is Matched,
    {
        proof {
            use_type_invariant(&self);
        }
        let same_purpose =
            matches!(
            (self.purpose, purpose),
            (FilePurpose::Keep, FilePurpose::Keep)
                | (FilePurpose::Save, FilePurpose::Save)
                | (FilePurpose::Open, FilePurpose::Open)
                | (FilePurpose::SendOn, FilePurpose::SendOn)
        );
        self.acct.same(acct) && self.file == file && same_purpose
    }
}

/// Decides whether something may be done with the bytes of a received file.
/// The answer is a permit for that alone, or the first reason against it.
///
/// - RF-12: a file whose hash does not match is refused as `Altered`,
///   whatever else is known of it and whatever is asked.
/// - RF-13: otherwise a file must be whole, and one that its event gives as
///   encrypted must have been compared with its hash, unless it is the
///   account's own that is still being sent.
/// - RF-14: it is kept only in a store that writes nothing unencrypted, saved
///   only to a file the user chose, and opened or sent on only when they
///   asked.
/// - RF-15: of several reasons the first of [`FileRefusal`]'s order is given,
///   so `Incomplete` and `NotChecked` say that waiting helps.
/// - RF-16: the permit names the file and the use.
/// - RF-17: the function has no precondition and never panics.
///
/// # Errors
///
/// The first of [`FileRefusal`]'s reasons that holds.
pub fn file_permit(facts: ReceivedFacts, asked: FileUse) -> (answer: Result<
    FilePermit,
    FileRefusal,
>)
    ensures
        answer is Ok <==> spec_file_refusal(facts, asked) is None,
        answer matches Err(why) ==> spec_file_refusal(facts, asked) == Some(why),
        // RF-12 to RF-14. A permit, exactly when.
        answer is Ok <==> {
            &&& facts.hash != HashCheck::Mismatched
            &&& facts.whole
            &&& facts.pending || !facts.encrypted || facts.hash == HashCheck::Matched
            &&& match asked {
                FileUse::Keep { encrypted } => encrypted,
                FileUse::Save { chosen } => chosen,
                FileUse::Open { asked } => asked,
                FileUse::SendOn { asked } => asked,
            }
        },
        // RF-12, RF-15. Each reason, exactly when it is the first that holds.
        (answer matches Err(FileRefusal::Altered)) <==> facts.hash == HashCheck::Mismatched,
        (answer matches Err(FileRefusal::StoreNotEncrypted)) <==> {
            &&& facts.hash != HashCheck::Mismatched
            &&& asked == (FileUse::Keep { encrypted: false })
        },
        (answer matches Err(FileRefusal::NotAsked)) <==> {
            &&& facts.hash != HashCheck::Mismatched
            &&& match asked {
                FileUse::Keep { .. } => false,
                FileUse::Save { chosen } => !chosen,
                FileUse::Open { asked } => !asked,
                FileUse::SendOn { asked } => !asked,
            }
        },
        (answer matches Err(FileRefusal::Incomplete)) <==> {
            &&& facts.hash != HashCheck::Mismatched
            &&& !facts.whole
            &&& match asked {
                FileUse::Keep { encrypted } => encrypted,
                FileUse::Save { chosen } => chosen,
                FileUse::Open { asked } => asked,
                FileUse::SendOn { asked } => asked,
            }
        },
        (answer matches Err(FileRefusal::NotChecked)) <==> {
            &&& facts.hash == HashCheck::NotChecked
            &&& facts.whole && facts.encrypted && !facts.pending
            &&& match asked {
                FileUse::Keep { encrypted } => encrypted,
                FileUse::Save { chosen } => chosen,
                FileUse::Open { asked } => asked,
                FileUse::SendOn { asked } => asked,
            }
        },
        // RF-16. The permit is for this file, as it was known, and this use.
        answer matches Ok(permit) ==> permit.facts() == facts && permit.asked() == asked,
{
    if matches!(facts.hash, HashCheck::Mismatched) {
        return Err(FileRefusal::Altered);
    }
    let purpose = match asked {
        FileUse::Keep { encrypted: false } => return Err(FileRefusal::StoreNotEncrypted),
        FileUse::Save { chosen: false }
        | FileUse::Open { asked: false }
        | FileUse::SendOn { asked: false } => return Err(FileRefusal::NotAsked),
        FileUse::Keep { encrypted: true } => FilePurpose::Keep,
        FileUse::Save { chosen: true } => FilePurpose::Save,
        FileUse::Open { asked: true } => FilePurpose::Open,
        FileUse::SendOn { asked: true } => FilePurpose::SendOn,
    };
    if !facts.whole {
        return Err(FileRefusal::Incomplete);
    }
    if facts.encrypted && !facts.pending && matches!(facts.hash, HashCheck::NotChecked) {
        return Err(FileRefusal::NotChecked);
    }
    Ok(FilePermit { acct: facts.acct, file: facts.file, purpose, _issued: Ghost((facts, asked)) })
}

/// RF-12. An altered file is refused alike whatever else is known of it and
/// whatever is asked, and no other file gets that answer. In values: a file
/// that is not encrypted, the account's own that is still being sent, and one
/// for whom everything else speaks against it too.
pub proof fn lemma_rf12_an_altered_file_is_refused_for_that(
    facts: ReceivedFacts,
    asked: FileUse,
    other: ReceivedFacts,
    also: FileUse,
)
    ensures
        facts.hash is Mismatched && other.hash is Mismatched ==> spec_file_refusal(facts, asked)
            == spec_file_refusal(other, also),
        facts.hash is Mismatched && !(other.hash is Mismatched) ==> spec_file_refusal(facts, asked)
            != spec_file_refusal(other, also),
        ({
            let altered = |pending: bool, encrypted: bool, whole: bool, asked: FileUse|
                spec_file_refusal(
                    ReceivedFacts {
                        acct: facts.acct,
                        file: 7,
                        pending,
                        encrypted,
                        whole,
                        hash: HashCheck::Mismatched,
                    },
                    asked,
                ) == Some(FileRefusal::Altered);
            &&& altered(false, true, true, FileUse::Save { chosen: true })
            &&& altered(false, false, true, FileUse::Keep { encrypted: true })
            &&& altered(true, true, true, FileUse::SendOn { asked: true })
            &&& altered(false, true, false, FileUse::Open { asked: false })
            &&& altered(false, true, false, FileUse::Keep { encrypted: false })
        }),
{
}

/// RF-13. Every file that is not altered, in values, to be saved where the
/// user chose. The account's own file that is still being sent is answered as
/// one that is not encrypted, so nothing but the check is spared it.
pub proof fn lemma_rf13_whole_and_checked_in_values(facts: ReceivedFacts, asked: FileUse)
    ensures
        ({
            let saved = |pending: bool, encrypted: bool, whole: bool, hash: HashCheck|
                spec_file_refusal(
                    ReceivedFacts { acct: facts.acct, file: 7, pending, encrypted, whole, hash },
                    FileUse::Save { chosen: true },
                );
            // Encrypted, from the server or from the store.
            &&& saved(false, true, true, HashCheck::Matched) is None
            &&& saved(false, true, true, HashCheck::NotChecked) == Some(FileRefusal::NotChecked)
            &&& saved(false, true, false, HashCheck::NotChecked) == Some(FileRefusal::Incomplete)
            &&& saved(false, true, false, HashCheck::Matched) == Some(
                FileRefusal::Incomplete,
            )
            // Not encrypted.
            &&& saved(false, false, true, HashCheck::NotChecked) is None
            &&& saved(false, false, true, HashCheck::Matched) is None
            &&& saved(false, false, false, HashCheck::NotChecked) == Some(FileRefusal::Incomplete)
            &&& saved(false, false, false, HashCheck::Matched) == Some(
                FileRefusal::Incomplete,
            )
            // The account's own, still being sent.
            &&& saved(true, true, true, HashCheck::NotChecked) is None
            &&& saved(true, true, true, HashCheck::Matched) is None
            &&& saved(true, false, true, HashCheck::NotChecked) is None
            &&& saved(true, false, true, HashCheck::Matched) is None
            &&& saved(true, true, false, HashCheck::NotChecked) == Some(FileRefusal::Incomplete)
            &&& saved(true, true, false, HashCheck::Matched) == Some(FileRefusal::Incomplete)
            &&& saved(true, false, false, HashCheck::NotChecked) == Some(FileRefusal::Incomplete)
            &&& saved(true, false, false, HashCheck::Matched) == Some(FileRefusal::Incomplete)
        }),
        spec_file_refusal(ReceivedFacts { pending: true, ..facts }, asked) == spec_file_refusal(
            ReceivedFacts { encrypted: false, ..facts },
            asked,
        ),
{
}

/// RF-14. The four uses ask the same of a file: with its own fact given, each
/// is answered as the others are. Without it none is allowed for any file, in
/// values for a checked file and for one of a room that is not encrypted.
pub proof fn lemma_rf14_each_use_needs_its_own_fact(facts: ReceivedFacts)
    ensures
        ({
            let keep = spec_file_refusal(facts, FileUse::Keep { encrypted: true });
            &&& spec_file_refusal(facts, FileUse::Save { chosen: true }) == keep
            &&& spec_file_refusal(facts, FileUse::Open { asked: true }) == keep
            &&& spec_file_refusal(facts, FileUse::SendOn { asked: true }) == keep
        }),
        !(spec_file_refusal(facts, FileUse::Keep { encrypted: false }) is None),
        !(spec_file_refusal(facts, FileUse::Save { chosen: false }) is None),
        !(spec_file_refusal(facts, FileUse::Open { asked: false }) is None),
        !(spec_file_refusal(facts, FileUse::SendOn { asked: false }) is None),
        ({
            let checked = ReceivedFacts {
                acct: facts.acct,
                file: 7,
                pending: false,
                encrypted: true,
                whole: true,
                hash: HashCheck::Matched,
            };
            let plain = ReceivedFacts {
                acct: facts.acct,
                file: 7,
                pending: false,
                encrypted: false,
                whole: true,
                hash: HashCheck::NotChecked,
            };
            &&& spec_file_refusal(checked, FileUse::Keep { encrypted: false }) == Some(
                FileRefusal::StoreNotEncrypted,
            )
            &&& spec_file_refusal(plain, FileUse::Keep { encrypted: false }) == Some(
                FileRefusal::StoreNotEncrypted,
            )
            &&& spec_file_refusal(checked, FileUse::Save { chosen: false }) == Some(
                FileRefusal::NotAsked,
            )
            &&& spec_file_refusal(plain, FileUse::Open { asked: false }) == Some(
                FileRefusal::NotAsked,
            )
            &&& spec_file_refusal(plain, FileUse::SendOn { asked: false }) == Some(
                FileRefusal::NotAsked,
            )
        }),
{
}

/// RF-15. What waiting does, once every byte is here and has the hash: a file
/// that was `Incomplete` or `NotChecked` gets its permit, one that had it has
/// it still, and any other refusal stays what it was, but for an altered file,
/// which no check makes good. In values: two and three reasons at once.
pub proof fn lemma_rf15_what_waiting_cures(facts: ReceivedFacts, asked: FileUse)
    ensures
        ({
            let now = spec_file_refusal(facts, asked);
            let later = spec_file_refusal(
                ReceivedFacts { whole: true, hash: HashCheck::Matched, ..facts },
                asked,
            );
            &&& now is None ==> later is None
            &&& now == Some(FileRefusal::Incomplete) ==> later is None
            &&& now == Some(FileRefusal::NotChecked) ==> later is None
            &&& now == Some(FileRefusal::StoreNotEncrypted) ==> later == now
            &&& now == Some(FileRefusal::NotAsked) ==> later == now
        }),
        ({
            let streaming = ReceivedFacts {
                acct: facts.acct,
                file: 7,
                pending: false,
                encrypted: true,
                whole: false,
                hash: HashCheck::NotChecked,
            };
            &&& spec_file_refusal(streaming, FileUse::Save { chosen: true }) == Some(
                FileRefusal::Incomplete,
            )
            &&& spec_file_refusal(streaming, FileUse::Save { chosen: false }) == Some(
                FileRefusal::NotAsked,
            )
            &&& spec_file_refusal(streaming, FileUse::Keep { encrypted: false }) == Some(
                FileRefusal::StoreNotEncrypted,
            )
        }),
{
}

} // verus!
