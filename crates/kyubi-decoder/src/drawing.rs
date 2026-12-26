// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Drawing a received SVG picture (D930, D931), with resvg.
//!
//! resvg runs no scripts and asks for nothing by itself, but it crashes and
//! runs without end on files made for that, and by default opens the local
//! files an SVG names. So it runs only in the decoding process, for two
//! seconds, and gets a resolver that opens nothing.

use std::sync::Arc;

use image::RgbaImage;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::fontdb::{Database, ID, Source};
use resvg::usvg::{self, Font, FontFamily, FontResolver, ImageHrefResolver, Options, Tree};

/// The start of a gzip file, which usvg would unpack.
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

/// The SVG in `bytes`, drawn so that its longer side is `side` pixels (at
/// least 1), whatever size it gives itself. `None` when it is no SVG.
#[expect(
    clippy::disallowed_methods,
    reason = "the decoding process is where these run (D930)"
)]
pub(crate) fn drawing(bytes: &[u8], side: u32) -> Option<RgbaImage> {
    // Not `Tree::from_data`, which unpacks a compressed one (D930).
    let text = std::str::from_utf8(bytes).ok()?;
    let tree = Tree::from_str(text, &options(Fonts::load()?)).ok()?;
    let (width, height, scale) = drawn_at(tree.size().width(), tree.size().height(), side)?;
    let mut pixels = Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    RgbaImage::from_raw(width, height, pixels.take_demultiplied())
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
