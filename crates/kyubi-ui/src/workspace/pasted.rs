// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a paste into a composer and a file dropped on a timeline attach
//! ([ui-and-keyboard.md, Composer](../../../../docs/ui-and-keyboard.md#composer)).
//!
//! A copied file or picture opens the review dialog (`attachment_review.rs`)
//! as `composer::Attach` does, so nothing is sent before the user says so.
//! Text is pasted as text: a clipboard that holds both, as one filled by a
//! word processor or a spreadsheet does, is text.
//!
//! Windows keeps a screenshot as a bitmap, which GPUI hands over as a BMP
//! file. The allow-list of `kyubi-media` has no BMP, so it is made a PNG
//! here, off the UI thread, before the processing step sees it.

use std::io::Cursor;
use std::path::PathBuf;

use gpui::{AppContext as _, ClipboardEntry, ClipboardItem, Context, Image, ImageFormat, Window};
use image::codecs::bmp::BmpDecoder;
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ImageDecoder as _, Limits};
use kyubi_core::layout::PanelId;

use super::saved_layouts::PanelAt;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::{PanelKind, Workspace};

/// The largest side of a pasted bitmap, and the most memory its pixels may
/// take: what `kyubi-media` decodes at most.
const MOST_SIDE: u32 = 16_384;
const MOST_BYTES: u64 = 512 * 1024 * 1024;

/// What a clipboard holds, as a paste into a composer takes it.
enum Pasted {
    /// Text, or nothing to attach: the composer's own paste goes on.
    Text,
    /// Files, by path.
    Files(Vec<PathBuf>),
    /// A picture kyubi can send, or make into one.
    Picture(Image),
    /// A picture of a format kyubi cannot send.
    Unknown,
}

/// Reads what `item` is to a composer.
fn pasted(item: ClipboardItem) -> Pasted {
    let mut picture = None;
    let mut text = false;
    for entry in item.into_entries() {
        match entry {
            // A file manager puts the paths beside the files as text.
            ClipboardEntry::ExternalPaths(paths) if !paths.paths().is_empty() => {
                return Pasted::Files(paths.paths().to_vec());
            }
            ClipboardEntry::ExternalPaths(_) => {}
            ClipboardEntry::String(said) => text |= !said.text().is_empty(),
            ClipboardEntry::Image(image) => picture = picture.or(Some(image)),
        }
    }
    match picture {
        Some(image) if !text => match image.format {
            ImageFormat::Png
            | ImageFormat::Jpeg
            | ImageFormat::Webp
            | ImageFormat::Gif
            | ImageFormat::Bmp => Pasted::Picture(image),
            ImageFormat::Svg | ImageFormat::Tiff | ImageFormat::Ico | ImageFormat::Pnm => {
                Pasted::Unknown
            }
        },
        _ => Pasted::Text,
    }
}

/// The bitmap `bytes` as a PNG file, or `None` when it cannot be read or is
/// too large.
fn bitmap_as_png(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut decoder = BmpDecoder::new(Cursor::new(bytes)).ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MOST_SIDE);
    limits.max_image_height = Some(MOST_SIDE);
    limits.max_alloc = Some(MOST_BYTES);
    decoder.set_limits(limits).ok()?;
    if decoder.total_bytes() > MOST_BYTES {
        return None;
    }
    let picture = DynamicImage::from_decoder(decoder).ok()?;
    let mut png = Vec::new();
    picture.write_with_encoder(PngEncoder::new(&mut png)).ok()?;
    Some(png)
}

impl Workspace {
    /// A paste into timeline panel `panel`'s composer. Answers whether it
    /// attached something, or refused to: otherwise the paste is the
    /// composer's.
    pub(super) fn paste_attachment(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if !matches!(self.panel_kind(panel), PanelKind::Timeline(..)) {
            return false;
        }
        let Some(item) = cx.read_from_clipboard() else {
            return false;
        };
        match pasted(item) {
            Pasted::Text => return false,
            Pasted::Files(paths) => self.attach_paths(panel, &paths, window, cx),
            Pasted::Picture(image) => {
                Self::attach_picture(self.panel_at(panel), image, window, cx);
            }
            Pasted::Unknown => {
                self.say_attaching("The copied picture has a format Kyubi cannot send", cx);
            }
        }
        true
    }

    /// Opens the review dialog of `panel` with a copied picture, which has
    /// no name to keep.
    fn attach_picture(at: PanelAt, image: Image, window: &mut Window, cx: &mut Context<'_, Self>) {
        let made = cx.background_spawn(async move {
            if image.format == ImageFormat::Bmp {
                bitmap_as_png(&image.bytes)
            } else {
                Some(image.bytes)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            let _opened = this.in_place(cx, |this, window, cx| {
                // It was pasted for the room that was there.
                if !this.still_shows(at, cx) {
                    return;
                }
                match made {
                    Some(bytes) => {
                        this.open_review(at.panel.raw(), bytes, String::new(), window, cx);
                    }
                    None => this.say_attaching(
                        StatusLine::failed("The copied picture could not be read"),
                        cx,
                    ),
                }
            });
        })
        .detach();
    }

    /// Opens the review dialog of timeline panel `panel` with the first of
    /// `paths`; one file is attached at a time.
    pub(super) fn attach_paths(
        &mut self,
        panel: PanelId,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((first, rest)) = paths.split_first() else {
            return;
        };
        if !rest.is_empty() {
            self.say_attaching("One file is attached at a time: this is the first", cx);
        }
        Self::attach_path(self.panel_at(panel), first.clone(), window, cx);
    }

    /// Says `words` in the status line.
    pub(super) fn say_attaching(
        &mut self,
        words: impl Into<StatusLine>,
        cx: &mut Context<'_, Self>,
    ) {
        self.status = Some(words.into());
        self.data_revision += 1;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use gpui::{ClipboardEntry, ClipboardItem, ClipboardString, ExternalPaths, Image, ImageFormat};

    use super::{Pasted, bitmap_as_png, pasted};

    fn text(said: &str) -> ClipboardEntry {
        ClipboardEntry::String(ClipboardString::new(said.to_owned()))
    }

    fn picture(format: ImageFormat) -> ClipboardEntry {
        ClipboardEntry::Image(Image::from_bytes(format, vec![1, 2, 3]))
    }

    fn files() -> ClipboardEntry {
        ClipboardEntry::ExternalPaths(ExternalPaths(
            vec![std::path::PathBuf::from("a.png")].into(),
        ))
    }

    #[test]
    fn a_clipboard_with_text_is_text_and_one_with_files_is_files() {
        let read = |entries: Vec<ClipboardEntry>| match pasted(ClipboardItem { entries }) {
            Pasted::Text => "text",
            Pasted::Files(_) => "files",
            Pasted::Picture(_) => "picture",
            Pasted::Unknown => "unknown",
        };
        assert_eq!(read(vec![]), "text");
        assert_eq!(read(vec![text("a")]), "text");
        assert_eq!(read(vec![picture(ImageFormat::Png)]), "picture");
        assert_eq!(read(vec![picture(ImageFormat::Bmp)]), "picture");
        assert_eq!(read(vec![picture(ImageFormat::Tiff)]), "unknown");
        assert_eq!(read(vec![picture(ImageFormat::Png), text("a")]), "text");
        assert_eq!(read(vec![text(""), picture(ImageFormat::Png)]), "picture");
        assert_eq!(read(vec![text("/tmp/a.png"), files()]), "files");
        assert_eq!(read(vec![files(), picture(ImageFormat::Png)]), "files");
    }

    /// A 2 by 1 bitmap of 32 bits a pixel, as Windows keeps a screenshot:
    /// the fourth byte of each pixel is unused and often 0.
    fn bitmap(width: i32) -> Vec<u8> {
        let mut bytes = b"BM".to_vec();
        bytes.extend(62_u32.to_le_bytes());
        bytes.extend([0; 4]);
        bytes.extend(54_u32.to_le_bytes());
        bytes.extend(40_u32.to_le_bytes());
        bytes.extend(width.to_le_bytes());
        bytes.extend(1_i32.to_le_bytes());
        bytes.extend(1_u16.to_le_bytes());
        bytes.extend(32_u16.to_le_bytes());
        bytes.extend([0; 24]);
        bytes.extend([10, 20, 200, 0, 30, 210, 40, 0]);
        bytes
    }

    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "the test decodes a picture it made"
    )]
    fn a_screenshot_is_opaque_and_a_broken_one_refused() {
        let png = bitmap_as_png(&bitmap(2)).expect("a bitmap reads");
        let item = kyubi_media::prepare(kyubi_media::ImageFormat::Png, &png)
            .expect("a PNG")
            .into_rgba8();
        let pixels: Vec<[u8; 4]> = item.pixels().map(|p| p.0).collect();
        assert_eq!(pixels, [[200, 20, 10, 255], [40, 210, 30, 255]]);
        assert!(bitmap_as_png(b"BM").is_none());
        assert!(bitmap_as_png(&bitmap(1_000_000)).is_none());
    }
}
