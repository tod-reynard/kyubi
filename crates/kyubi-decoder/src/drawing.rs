// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Drawing a received SVG picture (D930, D931), with resvg.
//!
//! resvg runs no scripts and asks for nothing by itself, but it crashes and
//! runs without end on files made for that, and by default opens the local
//! files an SVG names. So it runs only in the decoding process, for as long
//! as the user's limit says, and gets a resolver that opens nothing.

use std::borrow::Cow;
use std::io::Read as _;
use std::sync::Arc;

use flate2::read::GzDecoder;
use image::RgbaImage;
use kyubi_core::decoding::drawing::{MOST_UNPACKED_BYTES, is_packed};
use resvg::tiny_skia::{Color, Pixmap, Transform};
use resvg::usvg::fontdb::{Database, ID, Source};
use resvg::usvg::roxmltree::{Document, ParsingOptions};
use resvg::usvg::{self, Font, FontFamily, FontResolver, ImageHrefResolver, Options, Tree};

use crate::theme::{Palette, fill};
use crate::wire::Says;

/// The start of a gzip file, which usvg would unpack where a data URL names
/// one. Those stay out: a file could nest them, each its own limit.
const GZIP: [u8; 2] = [0x1f, 0x8b];

/// The weight from which text is drawn bold.
const BOLD: u16 = 600;

/// Kyubi's own fonts, the only ones text is drawn with: the process can open
/// no others.
struct Fonts {
    all: Arc<Database>,
    regular: ID,
    italic: ID,
    bold: ID,
    code: ID,
}

impl Fonts {
    fn load() -> Option<Self> {
        let mut all = Database::new();
        let mut add = |font: &'static [u8]| {
            let faces = all.load_font_source(Source::Binary(Arc::new(font)));
            faces.first().copied()
        };
        let regular = add(include_bytes!(
            "../../kyubi-ui/assets/fonts/SourceSans3-Regular.ttf"
        ))?;
        let italic = add(include_bytes!(
            "../../kyubi-ui/assets/fonts/SourceSans3-It.ttf"
        ))?;
        let bold = add(include_bytes!(
            "../../kyubi-ui/assets/fonts/SourceSans3-Bold.ttf"
        ))?;
        let code = add(include_bytes!(
            "../../kyubi-ui/assets/fonts/SourceCodePro-Regular.ttf"
        ))?;
        Some(Self {
            all: Arc::new(all),
            regular,
            italic,
            bold,
            code,
        })
    }

    /// The font for what an SVG asks for. It never has the one it names.
    fn select(&self, wanted: &Font) -> ID {
        let first = wanted.families().first();
        let fixed_width = match first {
            Some(FontFamily::Monospace) => true,
            Some(FontFamily::Named(name)) => {
                let name = name.to_ascii_lowercase();
                ["mono", "courier", "consol", "code"]
                    .iter()
                    .any(|part| name.contains(part))
            }
            _ => false,
        };
        if fixed_width {
            self.code
        } else if wanted.weight() >= BOLD {
            self.bold
        } else if wanted.style() == usvg::FontStyle::Normal {
            self.regular
        } else {
            self.italic
        }
    }
}

/// How usvg reads the file: a picture embedded in it is drawn, and a link to
/// anything else is no picture.
fn options(fonts: Fonts) -> Options<'static> {
    let embedded = ImageHrefResolver::default_data_resolver();
    Options {
        fontdb: Arc::clone(&fonts.all),
        font_resolver: FontResolver {
            select_font: Box::new(move |wanted, _| Some(fonts.select(wanted))),
            select_fallback: FontResolver::default_fallback_selector(),
        },
        image_href_resolver: ImageHrefResolver {
            resolve_data: Box::new(move |mime, data, options| {
                if data.starts_with(&GZIP) {
                    return None;
                }
                embedded(mime, data, options)
            }),
            resolve_string: Box::new(|_, _| None),
        },
        ..Options::default()
    }
}

/// A drawing, and what its file says (D932, D933).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawing {
    /// Its pixels.
    pub image: RgbaImage,
    /// What the process said of its file.
    pub says: Says,
}

/// The SVG in `bytes`, drawn so that its longer side is `side` pixels (at
/// least 1), whatever size it gives itself, and in the colours of `palette`
/// where it asks for the reader's. `None` when it is no SVG.
#[expect(
    clippy::disallowed_methods,
    reason = "the decoding process is where these run (D930)"
)]
pub(crate) fn drawing(bytes: &[u8], side: u32, palette: &Palette) -> Option<Drawing> {
    // Not `Tree::from_data`, which unpacks one to any size.
    let bytes = unpacked(bytes)?;
    let text = std::str::from_utf8(&bytes).ok()?;
    // As `Tree::from_str` reads it.
    let reading = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    let file = Document::parse_with_options(text, reading).ok()?;
    let filled = fill(text, &file, palette);
    let options = options(Fonts::load()?);
    let tree = match &filled.text {
        Some(text) => Tree::from_str(text, &options),
        None => Tree::from_xmltree(&file, &options),
    }
    .ok()?;
    let own = tree.size();
    let (width, height, scale) = drawn_at(own.width(), own.height(), side)?;
    let mut pixels = Pixmap::new(width, height)?;
    if let Some(ground) = filled.ground.as_deref().and_then(colour) {
        pixels.fill(ground);
    }
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    Some(Drawing {
        image: RgbaImage::from_raw(width, height, pixels.take_demultiplied())?,
        says: Says {
            own_side: whole(own.width().max(own.height())),
            follows_theme: filled.follows_theme,
            missing_text: filled.missing_text,
        },
    })
}

/// The SVG in `file`, which may be packed with gzip (D1203): as text, once
/// and no further, and `None` where it is too large or broken.
fn unpacked(file: &[u8]) -> Option<Cow<'_, [u8]>> {
    if !is_packed(file) {
        return Some(Cow::Borrowed(file));
    }
    let mut text = Vec::new();
    let mut packed = GzDecoder::new(file).take(MOST_UNPACKED_BYTES + 1);
    let length = packed.read_to_end(&mut text).ok()?;
    (length as u64 <= MOST_UNPACKED_BYTES).then_some(Cow::Owned(text))
}

/// The colour that resvg reads in `written`, or `None` for one it does not
/// know. A line has it, since a line of no known colour is not drawn.
#[expect(
    clippy::disallowed_methods,
    reason = "the decoding process is where these run (D930)"
)]
fn colour(written: &str) -> Option<Color> {
    let line = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"1\">\
         <path d=\"M-9 0H9\" stroke-width=\"9\" stroke=\"{written}\"/></svg>"
    );
    let tree = Tree::from_str(&line, &Options::default()).ok()?;
    let mut pixel = Pixmap::new(1, 1)?;
    resvg::render(&tree, Transform::identity(), &mut pixel.as_mut());
    let shown = pixel.pixel(0, 0)?.demultiply();
    Some(Color::from_rgba8(
        shown.red(),
        shown.green(),
        shown.blue(),
        shown.alpha(),
    ))
}

/// A length in whole pixels, at least one.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a cast of a float keeps to the bounds of the whole number"
)]
fn whole(length: f32) -> u32 {
    (length.round() as u32).max(1)
}

/// The pixels each way, and the scale, at which a picture of `width` by
/// `height` has exactly `side` on its longer side. `None` for a size so
/// small that no scale brings it there.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a side is at most 8192, and what is rounded lies between 0 and it"
)]
fn drawn_at(width: f32, height: f32, side: u32) -> Option<(u32, u32, f32)> {
    let side = side.max(1);
    let scale = side as f32 / width.max(height);
    if !scale.is_normal() {
        return None;
    }
    let shorter = (width.min(height) * scale).round() as u32;
    let shorter = shorter.clamp(1, side);
    Some(if width >= height {
        (side, shorter, scale)
    } else {
        (shorter, side, scale)
    })
}

#[cfg(test)]
mod tests {
    use super::drawn_at;

    #[test]
    fn the_longer_side_is_the_one_asked_for() {
        for (width, height, side, drawn) in [
            (24., 24., 640, (640, 640)),
            (300., 150., 640, (640, 320)),
            (3., 4000., 640, (1, 640)),
            (1e30, 1e-30, 2560, (2560, 1)),
            (24., 24., 0, (1, 1)),
        ] {
            let (width, height, _) = drawn_at(width, height, side).expect("it has a size");
            assert_eq!((width, height), drawn);
        }
        assert_eq!(drawn_at(1e-40, 1e-40, 640), None);
    }
}
