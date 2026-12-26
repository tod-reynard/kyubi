// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A colour as a theme file writes it: `#rrggbb`, `#rgb` or
//! `oklch(L C H)`, always opaque.

use std::fmt;
use std::str::FromStr;

use kyubi_core::rich_text::Rgb;

/// An opaque sRGB colour.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Colour(pub [u8; 3]);

impl From<Colour> for Rgb {
    fn from(Colour([red, green, blue]): Colour) -> Self {
        Self { red, green, blue }
    }
}

impl From<Rgb> for Colour {
    fn from(c: Rgb) -> Self {
        Self([c.red, c.green, c.blue])
    }
}

impl Colour {
    /// The colour of a lightness from 0 to 1, a chroma and a hue in degrees,
    /// with as much of the chroma as sRGB has there.
    #[must_use]
    pub fn from_oklch([lightness, chroma, hue]: [f64; 3]) -> Self {
        Self(oklch(lightness, chroma, hue))
    }

    /// Its lightness, chroma and hue in degrees, from 0 up to 360. A grey has
    /// hue 0.
    #[must_use]
    pub fn oklch(self) -> [f64; 3] {
        let [r, g, b] = self.0.map(|channel| {
            let c = f64::from(channel) / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        });
        let mix = |[x, y, z]: [f64; 3], [r, g, b]: [f64; 3]| z.mul_add(b, x.mul_add(r, y * g));
        // The matrices of `linear_srgb`'s source, the other way.
        let cones = [
            [0.412_221_470_8, 0.536_332_536_3, 0.051_445_992_9],
            [0.211_903_498_2, 0.680_699_545_1, 0.107_396_956_6],
            [0.088_302_461_9, 0.281_718_837_6, 0.629_978_700_5],
        ]
        .map(|row| mix(row, [r, g, b]).cbrt());
        let lightness = mix([0.210_454_255_3, 0.793_617_785, -0.004_072_046_8], cones);
        let a = mix([1.977_998_495_1, -2.428_592_205, 0.450_593_709_9], cones);
        let b = mix([0.025_904_037_1, 0.782_771_766_2, -0.808_675_766], cones);
        let chroma = a.hypot(b);
        // What is left of a grey's chroma after rounding has no hue.
        if chroma < 1e-4 {
            return [lightness, 0., 0.];
        }
        [lightness, chroma, b.atan2(a).to_degrees().rem_euclid(360.)]
    }
}

impl fmt::Display for Colour {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [r, g, b] = self.0;
        write!(f, "#{r:02x}{g:02x}{b:02x}")
    }
}

impl fmt::Debug for Colour {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Why a text is no colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ColourError {
    /// It starts like none.
    #[error("a colour is written \"#rrggbb\", \"#rgb\" or \"oklch(0.7 0.1 200)\"")]
    NotAColour,
    /// `#` and something other than three or six hexadecimal digits.
    #[error("after # come three or six of 0 to 9 and a to f; a colour cannot be see-through")]
    Hex,
    /// `oklch(…)` without its three numbers.
    #[error(
        "oklch wants a lightness from 0 to 1, a chroma from 0 to 0.5 and a hue in degrees, \
         with spaces between them"
    )]
    Oklch,
}

impl FromStr for Colour {
    type Err = ColourError;

    fn from_str(text: &str) -> Result<Self, ColourError> {
        let text = text.trim();
        if let Some(digits) = text.strip_prefix('#') {
            return hex(digits).ok_or(ColourError::Hex);
        }
        let inside = text
            .strip_prefix("oklch(")
            .ok_or(ColourError::NotAColour)?
            .strip_suffix(')')
            .ok_or(ColourError::Oklch)?;
        let numbers: Vec<f64> = inside
            .split_whitespace()
            .map(number)
            .collect::<Option<_>>()
            .ok_or(ColourError::Oklch)?;
        match *numbers.as_slice() {
            [l, c, h]
                if (0.0..=1.0).contains(&l)
                    && (0.0..=0.5).contains(&c)
                    && (-360.0..=360.0).contains(&h) =>
            {
                Ok(Self(oklch(l, c, h)))
            }
            _ => Err(ColourError::Oklch),
        }
    }
}

/// `0.7`, `70%` or `200deg`.
fn number(text: &str) -> Option<f64> {
    if let Some(percent) = text.strip_suffix('%') {
        return percent.parse::<f64>().ok().map(|p| p / 100.);
    }
    text.strip_suffix("deg").unwrap_or(text).parse().ok()
}

fn hex(digits: &str) -> Option<Colour> {
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => {
            let [_, r, g, b] = value.to_be_bytes();
            Some(Colour([r, g, b]))
        }
        3 => {
            let nibble = |shift: u32| u8::try_from((value >> shift) & 0xf).unwrap_or(0) * 17;
            Some(Colour([nibble(8), nibble(4), nibble(0)]))
        }
        _ => None,
    }
}

/// The sRGB colour of an Oklch one. Where sRGB has no such colour, the most
/// chroma it has at that lightness and hue, as CSS keeps both too
/// ([CSS Color 4, gamut mapping](https://www.w3.org/TR/css-color-4/#gamut-mapping)).
fn oklch(l: f64, c: f64, h: f64) -> [u8; 3] {
    let inside = |rgb: &[f64; 3]| rgb.iter().all(|x| (-1e-4..=1.0 + 1e-4).contains(x));
    let at = |c: f64| linear_srgb(l, c * h.to_radians().cos(), c * h.to_radians().sin());
    let mut rgb = at(c);
    if !inside(&rgb) {
        let (mut low, mut high) = (0., c);
        for _ in 0..24 {
            let middle = f64::midpoint(low, high);
            if inside(&at(middle)) {
                low = middle;
            } else {
                high = middle;
            }
        }
        rgb = at(low);
    }
    rgb.map(encoded)
}

/// Oklab to linear sRGB, with the matrices of its author
/// (<https://bottosson.github.io/posts/oklab/>, read 2026-12-25).
fn linear_srgb(l: f64, a: f64, b: f64) -> [f64; 3] {
    let long = (0.215_803_757_3_f64.mul_add(b, 0.396_337_777_4_f64.mul_add(a, l))).powi(3);
    let medium = ((-0.063_854_172_8_f64).mul_add(b, (-0.105_561_345_8_f64).mul_add(a, l))).powi(3);
    let short = ((-1.291_485_548_f64).mul_add(b, (-0.089_484_177_5_f64).mul_add(a, l))).powi(3);
    let mix = |x: f64, y: f64, z: f64| x.mul_add(long, y.mul_add(medium, z * short));
    [
        mix(4.076_741_662_1, -3.307_711_591_3, 0.230_969_929_2),
        mix(-1.268_438_004_6, 2.609_757_401_1, -0.341_319_396_5),
        mix(-0.004_196_086_3, -0.703_418_614_7, 1.707_614_701),
    ]
}

/// A linear channel as an sRGB byte.
fn encoded(linear: f64) -> u8 {
    let c = if linear <= 0.003_130_8 {
        linear * 12.92
    } else {
        1.055f64.mul_add(linear.powf(1. / 2.4), -0.055)
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the value is clamped to 0..=255 before the cast"
    )]
    let byte = (c * 255.).round().clamp(0., 255.) as u8;
    byte
}
