// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A processed item: what the processing step made of one attachment, under
//! the handle the send permit names
//! ([verification.md §17](../../../docs/verification.md#17-attachment-decisions),
//! AT-7).
//!
//! The permit's `item` is "the handle `kyubi-media` gives one processed
//! item, so a permit names the bytes the shell will upload without the
//! core holding them". [`Prepared`] is that item. Its fields are private
//! and only [`Prepared::new`] and [`Prepared::text`] build one, the first from the bytes the user gave and
//! the processing step's answer, so the inventory the permit reads and the
//! bytes the upload sends come from the same run of [`crate::process()`]:
//! the processed bytes and their parse after a strip or a re-encode, the
//! item's own bytes and inventory when it was left as it is. Nothing outside this
//! crate can pair one item's inventory with another's bytes. The handle is
//! unique in the process.

use std::sync::atomic::{AtomicU64, Ordering};

use image::RgbaImage;
use kyubi_core::attachment::{Inventory, MimeKey, Sniffed, Stem, kept_name};

use crate::decode::{ImageFormat, OutputFormat, dimensions, write};
use crate::inventory::inventory;
use crate::process::{Outcome, Pixels, Settings, animated, on_white, process_with, strip_image};
use crate::{MediaError, sniff};

/// The next handle; 0 is never given out.
static NEXT: AtomicU64 = AtomicU64::new(1);

/// A new handle, unlike that of any other item, for a file that is sent
/// without the processing step: one that is forwarded as it is (D1372).
pub fn handle() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// What the processing step did with an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    /// Stripped; the bytes are the processed ones.
    Processed,
    /// Decoded and written again as a JPEG or a lossless WebP; the bytes and
    /// the type are the new ones.
    ReEncoded,
    /// Left as it is, with nothing found.
    AsIs,
    /// Left as it is; each finding needs the user's confirmation.
    Ask,
    /// Not to be uploaded.
    Refused,
}

/// What a text that kyubi makes a file of is declared as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextType {
    /// `text/markdown`.
    Markdown,
    /// `text/plain`.
    Plain,
}

/// A small picture that is sent beside a file: a lossless WebP with pixels and
/// nothing else.
pub struct Thumbnail {
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// Its width and height.
    pub dimensions: (u32, u32),
}

impl Thumbnail {
    fn of(image: RgbaImage) -> Result<Self, MediaError> {
        let dimensions = image.dimensions();
        let written = write(&on_white(image), OutputFormat::Webp)?;
        Ok(Self {
            bytes: strip_image(ImageFormat::Webp, &written)?,
            dimensions,
        })
    }
}

/// The size an SVG gives itself, from the longer side of it and a drawing of
/// any size.
fn own_size((width, height): (u32, u32), longer: u32) -> (u32, u32) {
    let most = u64::from(width.max(height)).max(1);
    let side = |drawn: u32| {
        let own = (u64::from(drawn) * u64::from(longer) + most / 2) / most;
        u32::try_from(own).unwrap_or(longer).max(1)
    };
    (side(width), side(height))
}

/// One processed item. It cannot be cloned or built outside this crate.
pub struct Prepared {
    item: u64,
    sniffed: Sniffed,
    done: Done,
    dimensions: Option<(u32, u32)>,
    animated: bool,
    bytes: Vec<u8>,
    inventory: Inventory,
    /// What a text kyubi made itself is declared as.
    text: Option<TextType>,
    /// Of an SVG, a small picture of it.
    thumbnail: Option<Thumbnail>,
}

impl std::fmt::Debug for Prepared {
    /// The handle, what was done and the size: never the bytes.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prepared")
            .field("item", &self.item)
            .field("done", &self.done)
            .field("len", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

impl Prepared {
    /// Runs the processing step on `bytes`, as the user gave them, under
    /// `settings`, and gives the result a new handle.
    ///
    /// # Errors
    ///
    /// What [`crate::process()`] returns: the step could not do what the core's
    /// action answered, so there is nothing to upload.
    pub fn new(bytes: Vec<u8>, settings: &Settings) -> Result<Self, MediaError> {
        Self::with(bytes, settings, None)
    }

    /// [`Prepared::new`] with the pixels of a HEIC or AVIF picture, or of an
    /// SVG, which is sent with them as its thumbnail where it is sent itself
    /// (D1375).
    ///
    /// # Errors
    ///
    /// As [`Prepared::new`].
    #[expect(clippy::disallowed_methods, reason = "a file the user sends (D850)")]
    pub fn with(
        bytes: Vec<u8>,
        settings: &Settings,
        pixels: Option<Pixels>,
    ) -> Result<Self, MediaError> {
        let drawn = pixels
            .as_ref()
            .filter(|_| settings.original_quality || !settings.strip)
            .and_then(|pixels| Some((pixels.image.clone(), pixels.own_side?)));
        let (sniffed, outcome) = process_with(&bytes, settings, pixels)?;
        let (done, bytes, inventory) = match outcome {
            Outcome::Processed {
                bytes: out,
                inventory,
            } => (Done::Processed, out, inventory),
            Outcome::ReEncoded {
                bytes: out,
                inventory,
            } => (Done::ReEncoded, out, inventory),
            Outcome::AsIs { inventory } => (Done::AsIs, bytes, inventory),
            Outcome::Ask { inventory } => (Done::Ask, bytes, inventory),
            Outcome::Refused { inventory } => (Done::Refused, bytes, inventory),
        };
        let (own_size, thumbnail) = match drawn {
            Some((image, own_side)) if sniffed.mime == Some(MimeKey::Svg) => (
                Some(own_size(image.dimensions(), own_side)),
                Some(Thumbnail::of(image)?),
            ),
            _ => (None, None),
        };
        Ok(Self {
            item: NEXT.fetch_add(1, Ordering::Relaxed),
            sniffed,
            done,
            dimensions: own_size.or_else(|| {
                ImageFormat::of(sniffed.mime).and_then(|format| dimensions(format, &bytes))
            }),
            animated: animated(sniffed.mime, &bytes),
            bytes,
            inventory,
            text: None,
            thumbnail,
        })
    }

    /// `text` as a file: a message too long to be one (D670). It holds what
    /// the user typed and nothing else, so there is no metadata to look
    /// for, and nothing is sniffed: a text that begins like a picture is
    /// still a text.
    #[must_use]
    pub fn text(text: String, declared: TextType) -> Self {
        let mime = Some(MimeKey::Text);
        let bytes = text.into_bytes();
        Self {
            item: NEXT.fetch_add(1, Ordering::Relaxed),
            sniffed: Sniffed {
                stem: Stem::File,
                mime,
            },
            done: Done::AsIs,
            dimensions: None,
            animated: false,
            inventory: inventory(mime, &bytes),
            bytes,
            text: Some(declared),
            thumbnail: None,
        }
    }

    /// The handle the send permit names.
    #[must_use]
    pub const fn item(&self) -> u64 {
        self.item
    }

    /// The type of the bytes to upload: the one sniffed from what the user
    /// gave, or after a re-encode the one it was written as.
    #[must_use]
    pub const fn sniffed(&self) -> Sniffed {
        self.sniffed
    }

    /// What the processing step did.
    #[must_use]
    pub const fn done(&self) -> Done {
        self.done
    }

    /// What the parse of the bytes to upload found: the inventory the send
    /// permit reads.
    #[must_use]
    pub const fn inventory(&self) -> &Inventory {
        &self.inventory
    }

    /// The width and height the image to upload is drawn at, read from its
    /// bytes, or that an SVG gives itself; `None` for anything but a JPEG, PNG,
    /// WebP, GIF or an SVG that could be drawn.
    #[must_use]
    pub const fn dimensions(&self) -> Option<(u32, u32)> {
        self.dimensions
    }

    /// Whether the image to upload has more than one frame, as its bytes say.
    #[must_use]
    pub const fn animated(&self) -> bool {
        self.animated
    }

    /// The original file name `original` as it stands for the bytes to
    /// upload, when the user keeps it: after a re-encode the core gives it
    /// the extension of the format written (`kept_name`, component 96), and
    /// otherwise it is unchanged. The one place that decides this, so that
    /// the review dialog, the permit and the upload hold one name.
    #[must_use]
    pub fn kept_name(&self, original: &str) -> String {
        match (self.done, self.sniffed.mime) {
            (Done::ReEncoded, Some(mime)) => kept_name(original, mime),
            _ => original.to_owned(),
        }
    }

    /// The bytes to upload.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The size of the bytes to upload.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Whether there are no bytes to upload.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// The small picture that goes with an SVG, for the clients that draw none.
    #[must_use]
    pub const fn thumbnail(&self) -> Option<&Thumbnail> {
        self.thumbnail.as_ref()
    }

    /// The MIME type the upload declares: that of [`Self::sniffed`], and
    /// Markdown for a text made as it. An SVG that can't be drawn goes as a
    /// file, and matrix-sdk takes every `image` type for a picture, so it is
    /// declared as the XML it is.
    #[must_use]
    pub const fn mime_type(&self) -> &'static str {
        match self.text {
            Some(TextType::Markdown) => "text/markdown",
            None if matches!(
                self.sniffed,
                Sniffed {
                    stem: Stem::File,
                    mime: Some(MimeKey::Svg),
                }
            ) =>
            {
                "application/xml"
            }
            Some(TextType::Plain) | None => sniff::mime_type(self.sniffed.mime),
        }
    }

    /// The bytes to upload, given up with the item.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}
