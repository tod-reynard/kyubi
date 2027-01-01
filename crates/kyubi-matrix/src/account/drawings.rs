// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Received SVGs as they are shown: how much of a drawing a message shows and
//! how large (D932), and the code blocks tagged `svg`, which are drawn from
//! the message's own text.
//!
//! A code block is asked for as an image's preview is, under a [`PreviewKey`]
//! of its own, and answered the same way. No server is asked for anything:
//! the room's media settings still hold it back, since what appears is a
//! picture that somebody else chose.

use std::hash::{BuildHasher as _, RandomState};
use std::sync::{Arc, LazyLock, Weak};

use image::RgbaImage;
use kyubi_core::decoding::code_block::{DrawingPlace, drawing_place};
use kyubi_decoder::{Drawing, Palette};

use super::previews::{PreviewKey, PreviewWant};

/// The longer side a drawing is drawn at, for a message and for the viewer
/// alike (D932).
pub(super) const DRAWN_SIDE: u32 = 2560;

/// The longer side a sticker's drawing is drawn at: a sticker is drawn at most
/// 160 logical pixels a side.
const STICKER_SIDE: u32 = 640;

/// The bit that tells the key of a code block from the interner's, which
/// count from the bottom.
const CODE: u64 = 1 << 63;

/// Keyed anew in every run, so that no message can be written to have the key
/// of another.
static KEYED: LazyLock<RandomState> = LazyLock::new(RandomState::new);

impl PreviewKey {
    /// The key of the code block whose text is `text`, the same wherever that
    /// text stands.
    #[must_use]
    pub fn of_code(text: &str) -> Self {
        Self(KEYED.hash_one(text) | CODE)
    }

    /// Whether this is the key of a code block.
    #[must_use]
    pub const fn is_code(self) -> bool {
        self.0 & CODE != 0
    }
}

/// The text of a code block, which nothing prints.
#[derive(Clone, PartialEq, Eq)]
pub struct CodeText(pub Arc<str>);

impl std::fmt::Debug for CodeText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CodeText(..)")
    }
}

/// A code block the UI draws.
#[derive(Clone, Debug)]
pub struct CodeWant {
    /// Under which key ([`PreviewKey::of_code`]), in which room, by whose wish
    /// and in which colours.
    pub want: PreviewWant,
    /// Its text, just as it is shown as code.
    pub text: CodeText,
    /// The message, where another account's key opened it: once that is gone
    /// its text is not kept for this either (D46).
    pub pooled: Option<Weak<str>>,
}

impl CodeWant {
    /// Whether the message it was asked for is gone.
    pub(super) fn is_gone(&self) -> bool {
        let message = self.pooled.as_ref();
        message.is_some_and(|message| message.strong_count() == 0)
    }
}

/// How a drawing is shown, beside its pixels.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DrawnAs {
    /// Where it stands in a message, of which the pixels are the part that is
    /// shown. `None` for one that is shown whole: a sticker's, and one in the
    /// viewer.
    pub place: Option<DrawingPlace>,
    /// Whether it goes on below what the pixels show.
    pub cut: bool,
    /// Whether it uses the colours of the theme (D933).
    pub follows_theme: bool,
    /// Whether some of its text may be missing.
    pub missing_text: bool,
    /// The theme's colours it was drawn in, which need not be those of the
    /// last ask: one that comes while an earlier is on its way is not made.
    pub palette: Palette,
}

impl std::fmt::Debug for DrawnAs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DrawnAs")
            .field("whole", &self.place.is_none())
            .field("cut", &self.cut)
            .field("follows_theme", &self.follows_theme)
            .field("missing_text", &self.missing_text)
            .finish_non_exhaustive()
    }
}

/// What a drawing is wanted for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DrawnFor {
    /// A message in the timeline. `declared` is the longer side its event
    /// names, over which it is never shown (D931).
    Message {
        /// In logical pixels.
        declared: Option<u32>,
    },
    /// A sticker.
    Sticker,
    /// The viewer.
    Viewer,
}

impl DrawnFor {
    /// The longer side it is drawn at.
    pub(super) const fn side(self) -> u32 {
        match self {
            Self::Message { .. } | Self::Viewer => DRAWN_SIDE,
            Self::Sticker => STICKER_SIDE,
        }
    }

    /// The part of `drawing` that is shown, at no more pixels than a display
    /// scaled to 200 % has for it, and how. It was drawn in `palette`.
    pub(super) fn shown(self, drawing: Drawing, palette: Palette) -> (RgbaImage, DrawnAs) {
        let Drawing { image, says } = drawing;
        let mut shown = DrawnAs {
            place: None,
            cut: false,
            follows_theme: says.follows_theme,
            missing_text: says.missing_text,
            palette,
        };
        let Self::Message { declared } = self else {
            return (image, shown);
        };
        let own = declared.map_or(says.own_side, |most| most.min(says.own_side));
        let place = drawing_place(image.dimensions(), own);
        shown.place = Some(place);
        shown.cut = place.rows < image.height();
        let part = if shown.cut {
            image::imageops::crop_imm(&image, 0, 0, image.width(), place.rows).to_image()
        } else {
            image
        };
        let (width, height) = (place.width * 2, place.height * 2);
        let smaller = part.width() > width && part.height() > height;
        let part = if smaller {
            kyubi_media::sized::cover(&part, width, height)
        } else {
            part
        };
        (part, shown)
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};
    use kyubi_core::decoding::code_block::DrawingPlace;
    use kyubi_decoder::{Drawing, Palette, Says};

    use super::{DrawnAs, DrawnFor};
    use crate::account::previews::PreviewKey;

    fn drawing(width: u32, height: u32, own_side: u32) -> Drawing {
        // The top and the bottom half told apart.
        let image = RgbaImage::from_fn(width, height, |_, y| {
            Rgba(if y < height / 2 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            })
        });
        Drawing {
            image,
            says: Says {
                own_side,
                follows_theme: true,
                missing_text: false,
            },
        }
    }

    /// Of a tall one the upper part is shown, sharp enough for a display at
    /// 200 % or as sharp as it was drawn, and a small one stays small.
    #[test]
    fn what_a_message_shows_of_a_drawing() {
        let place = |width, height, rows| DrawingPlace {
            width,
            height,
            rows,
        };
        for (pixels, own, declared, pixels_shown, there, cut) in [
            (
                (2560, 1280),
                300,
                None,
                (600, 300),
                place(300, 150, 1280),
                false,
            ),
            (
                (2560, 1280),
                2000,
                None,
                (1200, 600),
                place(600, 300, 1280),
                false,
            ),
            ((2560, 2560), 24, None, (48, 48), place(24, 24, 2560), false),
            // Never larger than its event says, nor than it says itself.
            (
                (2560, 2560),
                512,
                Some(24),
                (48, 48),
                place(24, 24, 2560),
                false,
            ),
            (
                (2560, 2560),
                24,
                Some(512),
                (48, 48),
                place(24, 24, 2560),
                false,
            ),
            // The upper 600 of 3000, at two thirds.
            (
                (512, 2560),
                3000,
                None,
                (512, 512),
                place(400, 400, 512),
                true,
            ),
        ] {
            let (image, shown) = DrawnFor::Message { declared }
                .shown(drawing(pixels.0, pixels.1, own), Palette::PAPER);
            assert_eq!(image.dimensions(), pixels_shown, "{pixels:?}");
            let wanted = DrawnAs {
                place: Some(there),
                cut,
                follows_theme: true,
                missing_text: false,
                palette: Palette::PAPER,
            };
            assert_eq!(shown, wanted, "{pixels:?}");
            let last = image.get_pixel(0, image.height() - 1).0;
            assert_eq!(last[0] > 200, cut, "the upper part and no more");
        }
        for whole in [DrawnFor::Viewer, DrawnFor::Sticker] {
            let (image, shown) = whole.shown(drawing(512, 2560, 3000), Palette::PAPER);
            assert_eq!(image.dimensions(), (512, 2560));
            assert_eq!((shown.place, shown.cut), (None, false));
        }
    }

    #[test]
    fn a_code_block_has_a_key_of_its_own() {
        let key = PreviewKey::of_code("<svg/>");
        assert_eq!(key, PreviewKey::of_code("<svg/>"));
        assert_ne!(key, PreviewKey::of_code("<svg />"));
        assert!(key.is_code());
        assert!(!PreviewKey(7).is_code());
    }
}
