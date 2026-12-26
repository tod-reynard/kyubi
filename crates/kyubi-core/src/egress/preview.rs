// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The preview of an image message: which file it is fetched from, and how
//! large that file may be.
//!
//! Component 82 of [verification.md](../../../../docs/verification.md),
//! "Image previews", properties PI-1 to PI-10, for
//! [plans/media.md](../../../../docs/plans/media.md), "Image previews", and
//! for D931 of [architecture.md](../../../../docs/architecture.md#decision-records),
//! which has rules of its own for a *drawing*, an SVG picture (PI-10). The
//! request goes to the account's own homeserver over the account's route
//! (egress inventory row 3).
//!
//! [`preview_fetch`] names the file, or says that the preview waits for a
//! click, is too large, or is read from the account's own media store, where
//! the image of an upload still being sent is. Whether anything is fetched
//! without a click stays [`super::media_loads`]'s decision (EG-24, EG-27):
//! the shell asks it about the server of the file named here, with the same
//! `clicked`, and fetches only when both allow it. A read from the store
//! sends no request, so nothing is asked about it. [`preview_limit`] says
//! how many bytes the shell accepts once it has the body, and
//! [`preview_over`] what the preview is when the body is larger.
//!
//! The sizes are the sender's statements, and the SDK reads a body whole
//! before the shell can measure it. So these functions bound what is fetched
//! by its *declared* size, and what is kept and decoded by its true one; a
//! file of undeclared or falsely declared size is downloaded whole first. The
//! shell remembers the length of a body it refused, and gives it from then on
//! as the size of the file it came of, the image's or its sender's
//! thumbnail's, so that body is not downloaded again only to be refused
//! again. The account's client gives a fetch 60 seconds, so on a slow route a
//! file these functions answer with may never arrive.
//!
//! The two byte limits are proposed values, the subject of Q355, which the
//! owner has not answered.
use vstd::prelude::*;

use crate::decoding::drawing::MOST_DRAWING_BYTES;

verus! {

/// PI-6. The most bytes a preview is made from without a click, and the most
/// a homeserver's thumbnail may have at all: 8 MiB. A larger declared size is
/// not fetched without a click, and a larger body is refused after its
/// download. A proposed value (Q355).
pub const PREVIEW_AUTO_BYTES: u64 = 8 * 1024 * 1024;

/// PI-6. The most bytes a preview is made from at all: of an encrypted image
/// the user clicked, from its sender's thumbnail or from the image itself, or
/// of an upload read from the account's own store: 64 MiB. No file *declared*
/// larger is fetched. One of undeclared or falsely declared size is downloaded
/// whole, and refused before it is kept or decoded. A proposed value (Q355).
pub const PREVIEW_CLICK_BYTES: u64 = 64 * 1024 * 1024;

/// PI-2. Whether the preview is the sender's thumbnail, clicked or not: the
/// image is no pending upload and is encrypted, and its thumbnail is
/// encrypted too and not declared larger than a preview may be without a
/// click.
pub closed spec fn spec_sender_thumbnail_used(image: PreviewImage) -> bool {
    !image.pending && image.encrypted && match image.thumbnail {
        SenderThumbnail::Absent | SenderThumbnail::Plain => false,
        SenderThumbnail::Encrypted { size: None } => true,
        SenderThumbnail::Encrypted { size: Some(bytes) } => bytes <= PREVIEW_AUTO_BYTES,
    }
}

/// PI-2. Whether the preview is the sender's thumbnail on a click alone: the
/// image is no pending upload and is encrypted, its thumbnail is encrypted
/// too and declared larger than a preview may be without a click, but not
/// than one may be on it, and the image itself is not known to be small
/// enough to need none.
pub closed spec fn spec_sender_thumbnail_waits(image: PreviewImage) -> bool {
    !image.pending && image.encrypted && match image.thumbnail {
        SenderThumbnail::Encrypted { size: Some(bytes) } => PREVIEW_AUTO_BYTES < bytes
            <= PREVIEW_CLICK_BYTES,
        SenderThumbnail::Absent
        | SenderThumbnail::Plain
        | SenderThumbnail::Encrypted { size: None } => false,
    } && match image.size {
        Some(bytes) => bytes > PREVIEW_AUTO_BYTES,
        None => true,
    }
}

/// PI-1 to PI-4 and PI-8. What the preview of an image that is no drawing is
/// made from: the account's own store for a pending upload; the homeserver's
/// thumbnail of an image that is not encrypted; the sender's thumbnail of an
/// encrypted one, where it is used, or on a click where it waits for one; and
/// otherwise the encrypted image itself, by its declared size, if it has one,
/// and the click.
pub closed spec fn spec_picture_fetch(image: PreviewImage) -> PreviewFetch {
    if image.pending {
        PreviewFetch::Stored
    } else if !image.encrypted {
        PreviewFetch::Fetch(PreviewFile::ServerThumbnail)
    } else if spec_sender_thumbnail_used(image) {
        PreviewFetch::Fetch(PreviewFile::SenderThumbnail)
    } else if spec_sender_thumbnail_waits(image) {
        if image.clicked {
            PreviewFetch::Fetch(PreviewFile::SenderThumbnail)
        } else {
            PreviewFetch::NeedsClick
        }
    } else {
        match image.size {
            Some(bytes) => if bytes > PREVIEW_CLICK_BYTES {
                PreviewFetch::TooLarge
            } else if bytes <= PREVIEW_AUTO_BYTES || image.clicked {
                PreviewFetch::Fetch(PreviewFile::Image)
            } else {
                PreviewFetch::NeedsClick
            },
            None => PreviewFetch::Fetch(PreviewFile::Image),
        }
    }
}

/// PI-10. What the preview of a drawing that is no pending upload is made
/// from: the sender's thumbnail of an encrypted one, where it is used for any
/// image, clicked or not; and otherwise the drawing itself, unless it is
/// declared larger than one may be.
pub closed spec fn spec_drawing_fetch(image: PreviewImage) -> PreviewFetch {
    if spec_sender_thumbnail_used(image) {
        PreviewFetch::Fetch(PreviewFile::SenderThumbnail)
    } else {
        match image.size {
            Some(bytes) => if bytes <= MOST_DRAWING_BYTES {
                PreviewFetch::Fetch(PreviewFile::Drawing)
            } else {
                PreviewFetch::TooLarge
            },
            None => PreviewFetch::Fetch(PreviewFile::Drawing),
        }
    }
}

/// PI-1 to PI-4, PI-8 and PI-10. What a preview is made from. A drawing has a
/// rule of its own, except while it is being sent.
pub closed spec fn spec_preview_fetch(image: PreviewImage) -> PreviewFetch {
    if image.drawing && !image.pending {
        spec_drawing_fetch(image)
    } else {
        spec_picture_fetch(image)
    }
}

/// PI-6 and PI-10. How many bytes of the body that came of an answer are
/// accepted.
pub closed spec fn spec_preview_limit(fetch: PreviewFetch, clicked: bool) -> u64 {
    match fetch {
        PreviewFetch::Fetch(file) => match file {
            PreviewFile::ServerThumbnail => PREVIEW_AUTO_BYTES,
            PreviewFile::SenderThumbnail | PreviewFile::Image => if clicked {
                PREVIEW_CLICK_BYTES
            } else {
                PREVIEW_AUTO_BYTES
            },
            PreviewFile::Drawing => MOST_DRAWING_BYTES,
        },
        PreviewFetch::Stored => PREVIEW_CLICK_BYTES,
        PreviewFetch::NeedsClick | PreviewFetch::TooLarge => 0,
    }
}

/// PI-9. What a preview is whose body, of `body` bytes, was over its limit:
/// it waits for a click where a click is still to come, would raise the limit
/// and would then accept the body.
pub closed spec fn spec_preview_over(fetch: PreviewFetch, clicked: bool, body: u64) -> PreviewOver {
    if !clicked && spec_preview_limit(fetch, true) > spec_preview_limit(fetch, false) && body
        <= spec_preview_limit(fetch, true) {
        PreviewOver::NeedsClick
    } else {
        PreviewOver::TooLarge
    }
}

/// The thumbnail the sender attached to an image message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SenderThumbnail {
    /// The event names no thumbnail.
    Absent,
    /// The event names a thumbnail that is not encrypted
    /// (`info.thumbnail_url`).
    Plain,
    /// The event names an encrypted thumbnail (`info.thumbnail_file`).
    Encrypted {
        /// The thumbnail's size in bytes: the length of its body where the
        /// shell has measured one, which it does when it refuses the
        /// thumbnail for its size ([`preview_over`]); else as the sender
        /// declared it (`info.thumbnail_info.size`); `None` when neither is
        /// known.
        size: Option<u64>,
    },
}

/// What an image message says about its files, and whether the user asked
/// for the preview.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PreviewImage {
    /// Whether the image is the account's own upload that is still being
    /// sent, so that its bytes are in the account's own media store and on no
    /// server yet. The shell sets it only for the account's own local echo
    /// whose source is the SDK's local URI, never from what a remote event
    /// says.
    pub pending: bool,
    /// Whether the image's own file is encrypted: the event names it by
    /// `file` and not by `url`. It is a fact about the file, not about the
    /// room or the event.
    pub encrypted: bool,
    /// Whether the image is a drawing: the image message or sticker declares
    /// the type `image/svg+xml` (`info.mimetype`). It is the sender's
    /// statement, not what the bytes are. The shell sets it for nothing else,
    /// so never for an avatar, a custom emoji or a pack's picture.
    pub drawing: bool,
    /// The thumbnail the sender attached.
    pub thumbnail: SenderThumbnail,
    /// The image's size in bytes: the length of its body where the shell has
    /// measured one, which it does when it refuses the image itself for its
    /// size ([`preview_over`]); else as the sender declared it (`info.size`);
    /// `None` when neither is known. The length of a thumbnail's body never
    /// goes here: that of the sender's is the thumbnail's own size.
    pub size: Option<u64>,
    /// Whether the user asked for this preview: the same value
    /// [`super::MediaItem`] carries.
    pub clicked: bool,
}

/// A file an image's preview can be fetched from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PreviewFile {
    /// The thumbnail the homeserver makes of the image.
    ServerThumbnail,
    /// The thumbnail the sender attached.
    SenderThumbnail,
    /// The image itself, whole, where it is no drawing.
    Image,
    /// The drawing itself, whole, encrypted or not.
    Drawing,
}

/// What to do for the preview of an image.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PreviewFetch {
    /// Fetch this file, if [`super::media_loads`] allows it too.
    Fetch(PreviewFile),
    /// Read the image from the account's own media store. No request goes
    /// out, so [`super::media_loads`] is not asked.
    Stored,
    /// Fetch nothing until the user clicks.
    NeedsClick,
    /// Fetch nothing, clicked or not: the image is declared larger than any
    /// preview may be, or than a drawing may be, and has no encrypted thumbnail
    /// that may be fetched.
    TooLarge,
}

/// What a preview is whose body was larger than [`preview_limit`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PreviewOver {
    /// It waits for the user's click, which raises the limit to one that
    /// accepts the body.
    NeedsClick,
    /// It is too large, clicked or not.
    TooLarge,
}

/// Decides what the preview of an image message is made from.
///
/// - PI-8: the preview of a pending upload is read from the account's own
///   store, whatever else the event says and clicked or not, and only a
///   pending upload's is. The other properties are about every other image.
/// - PI-10: the preview of a drawing is the sender's thumbnail exactly when
///   the drawing and the thumbnail are both encrypted and the thumbnail's
///   declared size is absent or at most [`PREVIEW_AUTO_BYTES`]; else the
///   drawing itself, when its size is not known or at most
///   [`MOST_DRAWING_BYTES`]; and else it is `TooLarge`. A click changes nothing
///   and is never waited for. PI-1 to PI-4 are about images that are no
///   drawings.
/// - PI-1: the preview of an image that is not encrypted is the homeserver's
///   thumbnail of it, whatever thumbnail the sender attached and whatever
///   size the event declares, and only such an image's is.
/// - PI-2: the preview of an encrypted image is the sender's thumbnail
///   exactly when that is encrypted too and its declared size is absent or at
///   most [`PREVIEW_AUTO_BYTES`], or, on a click, at most
///   [`PREVIEW_CLICK_BYTES`] beside an image that is not known to have
///   [`PREVIEW_AUTO_BYTES`] or fewer. A thumbnail that is not encrypted is
///   never used.
/// - PI-3: otherwise it is the encrypted image itself: when its size is known
///   and at most [`PREVIEW_AUTO_BYTES`], clicked or not; and where there is
///   no encrypted thumbnail of at most [`PREVIEW_CLICK_BYTES`] either, when
///   its size is not known, clicked or not, and on a click when that is at
///   most [`PREVIEW_CLICK_BYTES`].
/// - PI-4: an encrypted image left over is `NeedsClick` when a click would
///   fetch its thumbnail or the image itself, and otherwise `TooLarge`,
///   clicked or not.
/// - PI-7: the function has no precondition and never panics.
pub fn preview_fetch(image: &PreviewImage) -> (answer: PreviewFetch)
    ensures
        answer == spec_preview_fetch(*image),
        // PI-8. The account's own store, exactly for a pending upload.
        answer == PreviewFetch::Stored <==> image.pending,
        // PI-1, PI-10. The homeserver's thumbnail, exactly for a plain image
        // that is no drawing.
        answer == PreviewFetch::Fetch(PreviewFile::ServerThumbnail) <==> !image.pending
            && !image.encrypted && !image.drawing,
        // PI-10. The drawing itself, exactly when it is not known to have more
        // than 1 MiB and no encrypted thumbnail of an encrypted one comes
        // before it. The click is not in it.
        answer == PreviewFetch::Fetch(PreviewFile::Drawing) <==> {
            &&& image.drawing
            &&& !image.pending
            &&& image.size is None || image.size->0 <= 1_048_576
            &&& image.encrypted && image.thumbnail is Encrypted ==> {
                &&& image.thumbnail->size is Some
                &&& image.thumbnail->size->0 > 8_388_608
            }
        },
        // PI-2, PI-10. The sender's thumbnail, exactly when both are encrypted
        // and the thumbnail is not declared too large: for a preview without a
        // click, or for a clicked one of an image that is no drawing and not
        // known to be small.
        answer == PreviewFetch::Fetch(PreviewFile::SenderThumbnail) <==> {
            &&& !image.pending
            &&& image.encrypted
            &&& image.thumbnail is Encrypted
            &&& {
                ||| image.thumbnail->size is None
                ||| image.thumbnail->size->0 <= PREVIEW_AUTO_BYTES
                ||| {
                    &&& image.clicked
                    &&& !image.drawing
                    &&& image.thumbnail->size->0 <= PREVIEW_CLICK_BYTES
                    &&& (image.size is None || image.size->0 > PREVIEW_AUTO_BYTES)
                }
            }
        },
        // PI-3. The encrypted image itself: one known to be small, where no
        // thumbnail is fetched without a click; or one of unknown size, or on
        // a click one that is not too large, where none is on a click either.
        answer == PreviewFetch::Fetch(PreviewFile::Image) <==> {
            &&& !image.pending
            &&& !image.drawing
            &&& image.encrypted
            &&& {
                ||| {
                    &&& image.size is Some
                    &&& image.size->0 <= PREVIEW_AUTO_BYTES
                    &&& image.thumbnail is Encrypted ==> {
                        &&& image.thumbnail->size is Some
                        &&& image.thumbnail->size->0 > PREVIEW_AUTO_BYTES
                    }
                }
                ||| {
                    &&& (image.size is None || image.clicked)
                    &&& (image.size is None || image.size->0 <= PREVIEW_CLICK_BYTES)
                    &&& image.thumbnail is Encrypted ==> {
                        &&& image.thumbnail->size is Some
                        &&& image.thumbnail->size->0 > PREVIEW_CLICK_BYTES
                    }
                }
            }
        },
        // PI-4. A click is waited for exactly when nothing is fetched
        // without one and it would fetch the thumbnail or the image. Never for
        // a drawing (PI-10).
        answer == PreviewFetch::NeedsClick <==> {
            &&& !image.pending
            &&& !image.drawing
            &&& image.encrypted
            &&& !image.clicked
            &&& (image.size is None || image.size->0 > PREVIEW_AUTO_BYTES)
            &&& image.thumbnail is Encrypted ==> {
                &&& image.thumbnail->size is Some
                &&& image.thumbnail->size->0 > PREVIEW_AUTO_BYTES
            }
            &&& {
                ||| {
                    &&& image.thumbnail is Encrypted
                    &&& image.thumbnail->size->0 <= PREVIEW_CLICK_BYTES
                }
                ||| {
                    &&& image.size is Some
                    &&& image.size->0 <= PREVIEW_CLICK_BYTES
                }
            }
        },
        // PI-4. Too large, clicked or not: the image, and the thumbnail too
        // where there is an encrypted one.
        !image.drawing ==> (answer == PreviewFetch::TooLarge <==> {
            &&& !image.pending
            &&& image.encrypted
            &&& image.size is Some
            &&& image.size->0 > PREVIEW_CLICK_BYTES
            &&& image.thumbnail is Encrypted ==> {
                &&& image.thumbnail->size is Some
                &&& image.thumbnail->size->0 > PREVIEW_CLICK_BYTES
            }
        }),
        // PI-10. A drawing is too large above 1 MiB, clicked or not, where its
        // thumbnail is not used.
        image.drawing ==> (answer == PreviewFetch::TooLarge <==> {
            &&& !image.pending
            &&& image.size is Some
            &&& image.size->0 > 1_048_576
            &&& image.encrypted && image.thumbnail is Encrypted ==> {
                &&& image.thumbnail->size is Some
                &&& image.thumbnail->size->0 > 8_388_608
            }
        }),
{
    // Until the verus-prover writes it, a drawing is answered as any other
    // image, which PI-10's clauses refuse.
    if image.pending {
        return PreviewFetch::Stored;
    }
    if !image.encrypted {
        return PreviewFetch::Fetch(PreviewFile::ServerThumbnail);
    }
    let thumbnail_used = match image.thumbnail {
        SenderThumbnail::Absent | SenderThumbnail::Plain => false,
        SenderThumbnail::Encrypted { size: None } => true,
        SenderThumbnail::Encrypted { size: Some(bytes) } => bytes <= PREVIEW_AUTO_BYTES,
    };
    if thumbnail_used {
        return PreviewFetch::Fetch(PreviewFile::SenderThumbnail);
    }
    // A larger thumbnail comes before the image too, but on a click alone,
    // and not before an image that needs none.

    let thumbnail_on_a_click = match image.thumbnail {
        SenderThumbnail::Encrypted { size: Some(bytes) } => bytes <= PREVIEW_CLICK_BYTES,
        SenderThumbnail::Absent
        | SenderThumbnail::Plain
        | SenderThumbnail::Encrypted { size: None } => false,
    };
    let small_image = match image.size {
        Some(bytes) => bytes <= PREVIEW_AUTO_BYTES,
        None => false,
    };
    if thumbnail_on_a_click && !small_image {
        if image.clicked {
            return PreviewFetch::Fetch(PreviewFile::SenderThumbnail);
        }
        return PreviewFetch::NeedsClick;
    }
    match image.size {
        Some(bytes) => if bytes > PREVIEW_CLICK_BYTES {
            PreviewFetch::TooLarge
        } else if bytes <= PREVIEW_AUTO_BYTES || image.clicked {
            PreviewFetch::Fetch(PreviewFile::Image)
        } else {
            PreviewFetch::NeedsClick
        },
        None => PreviewFetch::Fetch(PreviewFile::Image),
    }
}

/// Says how many bytes the shell accepts of the body that came of `fetch`,
/// an answer of [`preview_fetch`], given the `clicked` that call was made
/// with. A body larger than this is refused, neither kept nor decoded, and
/// [`preview_over`] says what the preview then is; a body of exactly this
/// size is accepted. The limit does not stop the download, which the SDK
/// finishes before the body can be measured.
///
/// PI-6: [`PREVIEW_CLICK_BYTES`] for the sender's thumbnail and for the image
/// itself on a click, and for an upload read from the account's own store,
/// clicked or not; [`PREVIEW_AUTO_BYTES`] for those two without a click and
/// for the homeserver's thumbnail, clicked or not; and 0 for an answer that
/// fetches nothing. PI-10: [`MOST_DRAWING_BYTES`] for a drawing itself, clicked
/// or not. PI-7: the function has no precondition and never panics.
pub fn preview_limit(fetch: PreviewFetch, clicked: bool) -> (limit: u64)
    ensures
        limit == spec_preview_limit(fetch, clicked),
        fetch is Stored ==> limit == PREVIEW_CLICK_BYTES,
        fetch == PreviewFetch::Fetch(PreviewFile::SenderThumbnail) && clicked ==> limit
            == PREVIEW_CLICK_BYTES,
        fetch == PreviewFetch::Fetch(PreviewFile::Image) && clicked ==> limit
            == PREVIEW_CLICK_BYTES,
        fetch is Fetch && fetch != PreviewFetch::Fetch(PreviewFile::Drawing) && !clicked ==> limit
            == PREVIEW_AUTO_BYTES,
        // PI-10. 1 MiB, and the click is not in it.
        fetch == PreviewFetch::Fetch(PreviewFile::Drawing) ==> limit == 1_048_576,
        fetch == PreviewFetch::Fetch(PreviewFile::ServerThumbnail) ==> limit == PREVIEW_AUTO_BYTES,
        fetch is NeedsClick || fetch is TooLarge ==> limit == 0,
{
    match fetch {
        PreviewFetch::Fetch(file) => match file {
            PreviewFile::ServerThumbnail => PREVIEW_AUTO_BYTES,
            PreviewFile::SenderThumbnail | PreviewFile::Image => if clicked {
                PREVIEW_CLICK_BYTES
            } else {
                PREVIEW_AUTO_BYTES
            },
            // A stub until the verus-prover writes it: nothing is accepted.
            PreviewFile::Drawing => 0,
        },
        PreviewFetch::Stored => PREVIEW_CLICK_BYTES,
        PreviewFetch::NeedsClick | PreviewFetch::TooLarge => 0,
    }
}

/// Says what a preview is whose body, of `body` bytes, was larger than
/// [`preview_limit`] of the same `fetch` and `clicked`. Of a body within that
/// limit the answer says nothing.
///
/// PI-9: it waits for a click exactly when it was not clicked, the body is
/// the sender's thumbnail or the encrypted image itself, and the body is at
/// most the click limit, [`PREVIEW_CLICK_BYTES`]; otherwise it is too large.
/// So a click is never answered with a wait for another, and none is asked
/// for that could only be refused. PI-10: a drawing itself is always too large
/// then, clicked or not. PI-7: the function has no precondition and
/// never panics.
pub fn preview_over(fetch: PreviewFetch, clicked: bool, body: u64) -> (over: PreviewOver)
    ensures
        over == spec_preview_over(fetch, clicked, body),
        over == PreviewOver::NeedsClick <==> {
            &&& !clicked
            &&& {
                ||| fetch == PreviewFetch::Fetch(PreviewFile::SenderThumbnail)
                ||| fetch == PreviewFetch::Fetch(PreviewFile::Image)
            }
            &&& body <= PREVIEW_CLICK_BYTES
        },
        over == PreviewOver::TooLarge <==> {
            ||| clicked
            ||| {
                &&& fetch != PreviewFetch::Fetch(PreviewFile::SenderThumbnail)
                &&& fetch != PreviewFetch::Fetch(PreviewFile::Image)
            }
            ||| body > PREVIEW_CLICK_BYTES
        },
        // PI-10. No click brings a drawing that is over its limit.
        fetch == PreviewFetch::Fetch(PreviewFile::Drawing) ==> over == PreviewOver::TooLarge,
{
    // Only the sender's thumbnail and the image itself have a higher limit on
    // a click than without one.
    let on_a_click = preview_limit(fetch, true);
    if !clicked && on_a_click > preview_limit(fetch, false) && body <= on_a_click {
        PreviewOver::NeedsClick
    } else {
        PreviewOver::TooLarge
    }
}

/// PI-1. Nothing but its not being encrypted matters to an image that is not
/// encrypted, no pending upload and no drawing: two such images, with any
/// thumbnails, sizes and clicks, are previewed from the same file, and that is
/// neither the image itself nor a drawing.
pub proof fn lemma_pi1_a_plain_image_is_never_fetched_whole(a: PreviewImage, b: PreviewImage)
    ensures
        !a.pending && !b.pending && !a.encrypted && !b.encrypted && !a.drawing && !b.drawing
            ==> spec_preview_fetch(a) == spec_preview_fetch(b),
        !a.encrypted ==> spec_preview_fetch(a) != PreviewFetch::Fetch(PreviewFile::Image),
        !a.drawing ==> spec_preview_fetch(a) != PreviewFetch::Fetch(PreviewFile::Drawing),
{
}

/// PI-2. A thumbnail that is not encrypted counts for nothing: an image that
/// carries one is answered as the same image without a thumbnail. And what
/// an encrypted image is previewed from is always an encrypted file: the
/// image or the drawing itself, or a thumbnail that is encrypted.
pub proof fn lemma_pi2_a_plain_thumbnail_counts_for_nothing(image: PreviewImage)
    ensures
        spec_preview_fetch(PreviewImage { thumbnail: SenderThumbnail::Plain, ..image })
            == spec_preview_fetch(PreviewImage { thumbnail: SenderThumbnail::Absent, ..image }),
        image.encrypted && spec_preview_fetch(image) is Fetch ==> {
            ||| spec_preview_fetch(image) == PreviewFetch::Fetch(PreviewFile::Image)
            ||| spec_preview_fetch(image) == PreviewFetch::Fetch(PreviewFile::Drawing)
            ||| {
                &&& spec_preview_fetch(image) == PreviewFetch::Fetch(PreviewFile::SenderThumbnail)
                &&& image.thumbnail is Encrypted
            }
        },
{
}

/// PI-2. Of an encrypted thumbnail and the image, the image itself is fetched
/// only where it is the smaller by what is declared, clicked or not; and the
/// preview of an image that is no drawing is too large only where such a
/// thumbnail is as well.
pub proof fn lemma_pi2_the_image_is_never_the_larger_download(image: PreviewImage)
    ensures
        image.thumbnail is Encrypted && spec_preview_fetch(image) == PreviewFetch::Fetch(
            PreviewFile::Image,
        ) ==> {
            &&& image.thumbnail->size is Some
            &&& image.size is Some ==> image.size->0 < image.thumbnail->size->0
        },
        !image.drawing && image.thumbnail is Encrypted && spec_preview_fetch(image) is TooLarge
            ==> {
            &&& image.thumbnail->size is Some
            &&& image.thumbnail->size->0 > PREVIEW_CLICK_BYTES
        },
{
}

/// PI-5. A click only adds. What is fetched without a click is fetched with
/// one, from the same file; what is read from the store is read from it
/// either way; what waits for a click is fetched on it, as the sender's
/// thumbnail where an encrypted one is small enough for a click, and else as
/// the image itself; what is too large stays so; and a clicked preview never
/// waits for a click.
pub proof fn lemma_pi5_a_click_only_adds(image: PreviewImage)
    ensures
        ({
            let before = spec_preview_fetch(PreviewImage { clicked: false, ..image });
            let after = spec_preview_fetch(PreviewImage { clicked: true, ..image });
            &&& before is Fetch ==> after == before
            &&& before is Stored <==> after is Stored
            &&& before is NeedsClick ==> {
                ||| after == PreviewFetch::Fetch(PreviewFile::SenderThumbnail)
                ||| {
                    &&& after == PreviewFetch::Fetch(PreviewFile::Image)
                    &&& image.thumbnail is Encrypted ==> image.thumbnail->size->0
                        > PREVIEW_CLICK_BYTES
                }
            }
            &&& before is TooLarge <==> after is TooLarge
            &&& !(after is NeedsClick)
        }),
{
}

/// PI-6. The limit agrees with the choice of the file: a file that is
/// fetched and whose size the sender declared truly is within the limit its
/// body is held to, so an honest sender's preview of a declared size is never
/// refused after its fetch. And a click never lowers a limit.
pub proof fn lemma_pi6_a_declared_size_is_within_the_limit(image: PreviewImage, fetch: PreviewFetch)
    ensures
        spec_preview_fetch(image) == PreviewFetch::Fetch(PreviewFile::Image) && image.size is Some
            ==> image.size->0 <= spec_preview_limit(spec_preview_fetch(image), image.clicked),
        spec_preview_fetch(image) == PreviewFetch::Fetch(PreviewFile::SenderThumbnail)
            && image.thumbnail->size is Some ==> image.thumbnail->size->0 <= spec_preview_limit(
            spec_preview_fetch(image),
            image.clicked,
        ),
        spec_preview_fetch(image) == PreviewFetch::Fetch(PreviewFile::Drawing) && image.size is Some
            ==> image.size->0 <= spec_preview_limit(spec_preview_fetch(image), image.clicked),
        spec_preview_limit(fetch, false) <= spec_preview_limit(fetch, true),
{
}

/// PI-8. Nothing but its being pending matters to a pending upload: any two
/// have one answer, one limit and, for a body of any length, one refusal,
/// whatever they declare and clicked or not. And no other image is ever read
/// from the store.
pub proof fn lemma_pi8_a_pending_upload_is_read_from_the_store(
    a: PreviewImage,
    b: PreviewImage,
    body: u64,
)
    ensures
        a.pending && b.pending ==> {
            &&& spec_preview_fetch(a) == spec_preview_fetch(b)
            &&& spec_preview_limit(spec_preview_fetch(a), a.clicked) == spec_preview_limit(
                spec_preview_fetch(b),
                b.clicked,
            )
            &&& spec_preview_over(spec_preview_fetch(a), a.clicked, body) == spec_preview_over(
                spec_preview_fetch(b),
                b.clicked,
                body,
            )
        },
        a.pending && !b.pending ==> spec_preview_fetch(a) != spec_preview_fetch(b),
{
}

/// PI-9. The refusal of a body ends: a clicked one never waits for another
/// click. And where an unclicked one waits, the click fetches the same file
/// again under a higher limit, which accepts a body of that length.
pub proof fn lemma_pi9_a_click_is_asked_for_once(
    image: PreviewImage,
    fetch: PreviewFetch,
    body: u64,
)
    ensures
        spec_preview_over(fetch, true, body) is TooLarge,
        spec_preview_over(spec_preview_fetch(image), image.clicked, body) is NeedsClick ==> {
            let clicked = spec_preview_fetch(PreviewImage { clicked: true, ..image });
            &&& !image.clicked
            &&& clicked == spec_preview_fetch(image)
            &&& spec_preview_limit(clicked, true) > spec_preview_limit(clicked, false)
            &&& body <= spec_preview_limit(clicked, true)
        },
{
}

/// PI-9. A refused body is answered as if its length had been declared: where
/// the image itself was fetched and its body is over the limit, the preview
/// waits for a click, or is too large, exactly when the same image with that
/// length as its size does, but for one case. That is a body over the click
/// limit of an image declared small, beside an encrypted thumbnail that a
/// click may fetch: the refusal, which is not told of the thumbnail, is too
/// large, while the image asked about again with the length measured waits
/// for a click, and on one is previewed from the thumbnail. So the shell may
/// give the length it measured as the image's size the next time, and is
/// answered with no fetch of the image.
pub proof fn lemma_pi9_a_refused_body_is_answered_as_if_declared(image: PreviewImage, body: u64)
    ensures
        spec_preview_fetch(image) == PreviewFetch::Fetch(PreviewFile::Image) && body
            > spec_preview_limit(spec_preview_fetch(image), image.clicked) ==> {
            let over = spec_preview_over(spec_preview_fetch(image), image.clicked, body);
            let declared = spec_preview_fetch(PreviewImage { size: Some(body), ..image });
            let spared = {
                &&& body > PREVIEW_CLICK_BYTES
                &&& image.thumbnail is Encrypted
                &&& image.thumbnail->size->0 <= PREVIEW_CLICK_BYTES
            };
            &&& !spared ==> (over is NeedsClick <==> declared is NeedsClick)
            &&& !spared ==> (over is TooLarge <==> declared is TooLarge)
            &&& spared ==> over is TooLarge
            &&& spared && !image.clicked ==> declared is NeedsClick
            &&& spared && image.clicked ==> declared == PreviewFetch::Fetch(
                PreviewFile::SenderThumbnail,
            )
        },
{
}

/// PI-1 to PI-4 and PI-8, in values: 8 MiB is 8,388,608 bytes and 64 MiB is
/// 67,108,864, and the sizes on either side of each limit.
pub proof fn lemma_pi3_previews_in_values()
    ensures
        ({
            // An encrypted image of a known, small size, with no thumbnail.
            let small = PreviewImage {
                pending: false,
                encrypted: true,
                drawing: false,
                thumbnail: SenderThumbnail::Absent,
                size: Some(200_000u64),
                clicked: false,
            };
            let whole = PreviewFetch::Fetch(PreviewFile::Image);
            let sent = PreviewFetch::Fetch(PreviewFile::SenderThumbnail);
            let served = PreviewFetch::Fetch(PreviewFile::ServerThumbnail);
            let thumb = |size: Option<u64>| SenderThumbnail::Encrypted { size };
            // Without a click: up to 8 MiB, and when the size is unknown.
            &&& spec_preview_fetch(small) == whole
            &&& spec_preview_fetch(PreviewImage { size: Some(8_388_608u64), ..small }) == whole
            &&& spec_preview_fetch(PreviewImage { size: Some(8_388_609u64), ..small })
                == PreviewFetch::NeedsClick
            &&& spec_preview_fetch(PreviewImage { size: None, ..small }) == whole
            &&& spec_preview_fetch(PreviewImage { size: Some(67_108_864u64), ..small })
                == PreviewFetch::NeedsClick
            &&& spec_preview_fetch(PreviewImage { size: Some(67_108_865u64), ..small })
                == PreviewFetch::TooLarge
            // On a click: up to 64 MiB, and when the size is unknown.
            &&& spec_preview_fetch(
                PreviewImage { size: Some(8_388_609u64), clicked: true, ..small },
            ) == whole
            &&& spec_preview_fetch(PreviewImage { size: None, clicked: true, ..small }) == whole
            &&& spec_preview_fetch(
                PreviewImage { size: Some(67_108_864u64), clicked: true, ..small },
            ) == whole
            &&& spec_preview_fetch(
                PreviewImage { size: Some(67_108_865u64), clicked: true, ..small },
            )
                == PreviewFetch::TooLarge
            // The sender's encrypted thumbnail, also of an image too large
            // to be fetched itself, and before a small image.
            &&& spec_preview_fetch(PreviewImage { thumbnail: thumb(None), ..small }) == sent
            &&& spec_preview_fetch(
                PreviewImage {
                    thumbnail: thumb(Some(8_388_608u64)),
                    size: Some(67_108_865u64),
                    ..small
                },
            ) == sent
            &&& spec_preview_fetch(
                PreviewImage { thumbnail: thumb(Some(8_388_609u64)), size: None, ..small },
            ) == PreviewFetch::NeedsClick
            &&& spec_preview_fetch(
                PreviewImage {
                    thumbnail: thumb(Some(8_388_609u64)),
                    size: Some(8_388_609u64),
                    ..small
                },
            ) == PreviewFetch::NeedsClick
            &&& spec_preview_fetch(
                PreviewImage { thumbnail: thumb(Some(8_388_609u64)), clicked: true, ..small },
            ) == whole
            // A plain thumbnail of an encrypted image.
            &&& spec_preview_fetch(PreviewImage { thumbnail: SenderThumbnail::Plain, ..small })
                == whole
            &&& spec_preview_fetch(
                PreviewImage { thumbnail: SenderThumbnail::Plain, size: None, ..small },
            ) == whole
            &&& spec_preview_fetch(
                PreviewImage {
                    thumbnail: SenderThumbnail::Plain,
                    size: Some(8_388_609u64),
                    ..small
                },
            )
                == PreviewFetch::NeedsClick
            // An image that is not encrypted.
            &&& spec_preview_fetch(PreviewImage { encrypted: false, ..small }) == served
            &&& spec_preview_fetch(
                PreviewImage { encrypted: false, size: Some(67_108_865u64), ..small },
            ) == served
            &&& spec_preview_fetch(
                PreviewImage {
                    pending: false,
                    encrypted: false,
                    drawing: false,
                    thumbnail: thumb(Some(1_000u64)),
                    size: None,
                    clicked: true,
                },
            ) == served
            // The same images as uploads still being sent.
            &&& spec_preview_fetch(PreviewImage { pending: true, encrypted: false, ..small })
                == PreviewFetch::Stored
            &&& spec_preview_fetch(PreviewImage { pending: true, thumbnail: thumb(None), ..small })
                == PreviewFetch::Stored
            &&& spec_preview_fetch(
                PreviewImage { pending: true, size: Some(67_108_865u64), ..small },
            ) == PreviewFetch::Stored
            &&& spec_preview_fetch(
                PreviewImage { pending: true, size: Some(8_388_609u64), clicked: true, ..small },
            ) == PreviewFetch::Stored
        }),
{
}

/// PI-2 to PI-4, in values: an encrypted thumbnail of one byte over 8 MiB, of
/// 64 MiB and of one byte over that, beside an image of 200,000 bytes, of 8
/// MiB and one byte more, of undeclared size, of 60 MiB, of 64 MiB, and of one
/// byte over that, without a click and with one.
pub proof fn lemma_pi2_large_thumbnails_in_values()
    ensures
        ({
            let answer = |thumbnail: u64, size: Option<u64>, clicked: bool|
                spec_preview_fetch(
                    PreviewImage {
                        pending: false,
                        encrypted: true,
                        drawing: false,
                        thumbnail: SenderThumbnail::Encrypted { size: Some(thumbnail) },
                        size,
                        clicked,
                    },
                );
            let whole = PreviewFetch::Fetch(PreviewFile::Image);
            let sent = PreviewFetch::Fetch(PreviewFile::SenderThumbnail);
            let waits = PreviewFetch::NeedsClick;
            let refused = PreviewFetch::TooLarge;
            // One byte over 8 MiB: on a click, but beside a small image.
            &&& answer(8_388_609, Some(200_000u64), false) == whole
            &&& answer(8_388_609, Some(200_000u64), true) == whole
            &&& answer(8_388_609, Some(8_388_608u64), false) == whole
            &&& answer(8_388_609, Some(8_388_608u64), true) == whole
            &&& answer(8_388_609, Some(8_388_609u64), false) == waits
            &&& answer(8_388_609, Some(8_388_609u64), true) == sent
            &&& answer(8_388_609, None, false) == waits
            &&& answer(8_388_609, None, true) == sent
            &&& answer(8_388_609, Some(62_914_560u64), false) == waits
            &&& answer(8_388_609, Some(62_914_560u64), true) == sent
            &&& answer(8_388_609, Some(67_108_865u64), false) == waits
            &&& answer(8_388_609, Some(67_108_865u64), true)
                == sent
            // 64 MiB: the same.
            &&& answer(67_108_864, Some(200_000u64), false) == whole
            &&& answer(67_108_864, Some(200_000u64), true) == whole
            &&& answer(67_108_864, None, false) == waits
            &&& answer(67_108_864, None, true) == sent
            &&& answer(67_108_864, Some(62_914_560u64), false) == waits
            &&& answer(67_108_864, Some(62_914_560u64), true) == sent
            &&& answer(67_108_864, Some(67_108_865u64), false) == waits
            &&& answer(67_108_864, Some(67_108_865u64), true)
                == sent
            // One byte over 64 MiB: as if there were no thumbnail.
            &&& answer(67_108_865, Some(200_000u64), false) == whole
            &&& answer(67_108_865, Some(200_000u64), true) == whole
            &&& answer(67_108_865, None, false) == whole
            &&& answer(67_108_865, None, true) == whole
            &&& answer(67_108_865, Some(62_914_560u64), false) == waits
            &&& answer(67_108_865, Some(62_914_560u64), true) == whole
            &&& answer(67_108_865, Some(67_108_864u64), true) == whole
            &&& answer(67_108_865, Some(67_108_865u64), false) == refused
            &&& answer(67_108_865, Some(67_108_865u64), true) == refused
        }),
{
}

/// PI-6 and PI-9, in values: the limit of each file with and without a
/// click, and what a body over it leaves, with the lengths on either side of
/// the click limit.
pub proof fn lemma_pi6_limits_in_values()
    ensures
        ({
            let whole = PreviewFetch::Fetch(PreviewFile::Image);
            let sent = PreviewFetch::Fetch(PreviewFile::SenderThumbnail);
            let served = PreviewFetch::Fetch(PreviewFile::ServerThumbnail);
            &&& spec_preview_limit(whole, false) == 8_388_608
            &&& spec_preview_limit(whole, true) == 67_108_864
            &&& spec_preview_limit(sent, false) == 8_388_608
            &&& spec_preview_limit(sent, true) == 67_108_864
            &&& spec_preview_limit(served, false) == 8_388_608
            &&& spec_preview_limit(served, true) == 8_388_608
            &&& spec_preview_limit(PreviewFetch::Stored, false) == 67_108_864
            &&& spec_preview_limit(PreviewFetch::Stored, true) == 67_108_864
            &&& spec_preview_over(whole, false, 8_388_609) == PreviewOver::NeedsClick
            &&& spec_preview_over(whole, false, 67_108_864) == PreviewOver::NeedsClick
            &&& spec_preview_over(whole, false, 67_108_865) == PreviewOver::TooLarge
            &&& spec_preview_over(whole, true, 67_108_865) == PreviewOver::TooLarge
            &&& spec_preview_over(sent, false, 8_388_609) == PreviewOver::NeedsClick
            &&& spec_preview_over(sent, false, 67_108_864) == PreviewOver::NeedsClick
            &&& spec_preview_over(sent, false, 67_108_865) == PreviewOver::TooLarge
            &&& spec_preview_over(sent, true, 67_108_865) == PreviewOver::TooLarge
            &&& spec_preview_over(served, false, 8_388_609) == PreviewOver::TooLarge
            &&& spec_preview_over(served, true, 8_388_609) == PreviewOver::TooLarge
            &&& spec_preview_over(PreviewFetch::Stored, false, 67_108_865) == PreviewOver::TooLarge
            &&& spec_preview_over(PreviewFetch::Stored, true, 67_108_865) == PreviewOver::TooLarge
        }),
{
}

/// PI-10. A click changes nothing about a drawing: what it is made from is the
/// same with one, and it never waits for one. It is never the homeserver's
/// thumbnail, nor fetched under the limits of another image. And it is the
/// sender's thumbnail exactly where the same message would be that says it is
/// some other image, without a click.
pub proof fn lemma_pi10_a_click_changes_nothing_about_a_drawing(image: PreviewImage)
    ensures
        image.drawing ==> {
            let answer = spec_preview_fetch(image);
            &&& answer == spec_preview_fetch(PreviewImage { clicked: !image.clicked, ..image })
            &&& !(answer is NeedsClick)
            &&& answer != PreviewFetch::Fetch(PreviewFile::ServerThumbnail)
            &&& answer != PreviewFetch::Fetch(PreviewFile::Image)
            &&& answer == PreviewFetch::Fetch(PreviewFile::SenderThumbnail) <==> spec_preview_fetch(
                PreviewImage { drawing: false, clicked: false, ..image },
            ) == PreviewFetch::Fetch(PreviewFile::SenderThumbnail)
        },
{
}

/// PI-10. A refused body of a drawing is answered as if its length had been
/// declared: too large, clicked or not. And where the body of its sender's
/// thumbnail was over the limit without a click, the drawing with that length as
/// its thumbnail's size is made from the drawing itself or is too large, as if
/// there were no thumbnail.
pub proof fn lemma_pi10_a_refused_body_is_answered_as_if_declared(image: PreviewImage, body: u64)
    ensures
        spec_preview_fetch(image) == PreviewFetch::Fetch(PreviewFile::Drawing) && body
            > spec_preview_limit(spec_preview_fetch(image), image.clicked) ==> {
            &&& spec_preview_over(spec_preview_fetch(image), image.clicked, body) is TooLarge
            &&& spec_preview_fetch(PreviewImage { size: Some(body), ..image }) is TooLarge
        },
        image.drawing && spec_preview_fetch(image) == PreviewFetch::Fetch(
            PreviewFile::SenderThumbnail,
        ) && body > spec_preview_limit(spec_preview_fetch(image), image.clicked) ==> {
            let next = spec_preview_fetch(
                PreviewImage {
                    thumbnail: SenderThumbnail::Encrypted { size: Some(body) },
                    ..image
                },
            );
            &&& next == spec_preview_fetch(
                PreviewImage { thumbnail: SenderThumbnail::Absent, ..image },
            )
            &&& next == PreviewFetch::Fetch(PreviewFile::Drawing) || next is TooLarge
        },
{
}

/// PI-10, in values: 1 MiB is 1,048,576 bytes. Drawings of the largest everyday
/// size, of 1 MiB and one byte more, of 5 MiB and of undeclared size, encrypted
/// or not, with each kind of thumbnail, without a click and with one.
pub proof fn lemma_pi10_drawings_in_values(clicked: bool)
    ensures
        ({
            // A drawing that is not encrypted, or is, by its thumbnail and size.
            let open = |thumbnail: SenderThumbnail, size: Option<u64>|
                spec_preview_fetch(
                    PreviewImage {
                        pending: false,
                        encrypted: false,
                        drawing: true,
                        thumbnail,
                        size,
                        clicked,
                    },
                );
            let sealed = |thumbnail: SenderThumbnail, size: Option<u64>|
                spec_preview_fetch(
                    PreviewImage {
                        pending: false,
                        encrypted: true,
                        drawing: true,
                        thumbnail,
                        size,
                        clicked,
                    },
                );
            let none = SenderThumbnail::Absent;
            let plain = SenderThumbnail::Plain;
            let thumb = |size: Option<u64>| SenderThumbnail::Encrypted { size };
            let drawn = PreviewFetch::Fetch(PreviewFile::Drawing);
            let sent = PreviewFetch::Fetch(PreviewFile::SenderThumbnail);
            let refused = PreviewFetch::TooLarge;
            // Not encrypted: its size alone.
            &&& open(none, Some(452_000u64)) == drawn
            &&& open(none, None) == drawn
            &&& open(none, Some(1_048_576u64)) == drawn
            &&& open(none, Some(1_048_577u64)) == refused
            &&& open(none, Some(5_242_880u64)) == refused
            &&& open(plain, Some(452_000u64)) == drawn
            &&& open(plain, Some(5_242_880u64)) == refused
            &&& open(thumb(Some(1_000u64)), Some(452_000u64)) == drawn
            &&& open(thumb(None), Some(5_242_880u64))
                == refused
            // Encrypted, with no thumbnail that is.
            &&& sealed(none, Some(452_000u64)) == drawn
            &&& sealed(none, None) == drawn
            &&& sealed(none, Some(1_048_576u64)) == drawn
            &&& sealed(none, Some(1_048_577u64)) == refused
            &&& sealed(plain, Some(452_000u64)) == drawn
            &&& sealed(plain, Some(5_242_880u64))
                == refused
            // Encrypted, with one: up to 8 MiB it comes first, also before a
            // small drawing and in place of a large one.
            &&& sealed(thumb(Some(1_000u64)), Some(452_000u64)) == sent
            &&& sealed(thumb(None), None) == sent
            &&& sealed(thumb(Some(8_388_608u64)), Some(5_242_880u64)) == sent
            &&& sealed(thumb(Some(8_388_609u64)), Some(452_000u64)) == drawn
            &&& sealed(thumb(Some(8_388_609u64)), None) == drawn
            &&& sealed(thumb(Some(8_388_609u64)), Some(5_242_880u64))
                == refused
            // Still being sent.
            &&& spec_preview_fetch(
                PreviewImage {
                    pending: true,
                    encrypted: false,
                    drawing: true,
                    thumbnail: none,
                    size: Some(5_242_880u64),
                    clicked,
                },
            ) == PreviewFetch::Stored
            // The body.
            &&& spec_preview_limit(drawn, clicked) == 1_048_576
            &&& spec_preview_over(drawn, clicked, 1_048_577) == PreviewOver::TooLarge
            &&& spec_preview_over(drawn, clicked, 8_388_608) == PreviewOver::TooLarge
        }),
{
}

} // verus!
