// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The picture behind the window (D1004): reading it, having the locked-down
//! process decode it, and drawing it below everything else.
//!
//! What covers it is the core's to say (`kyubi_core::see_through`), from the
//! darkest and the lightest shade the picture has. So nothing here may draw
//! a shade outside those: a picture is made smaller with a filter that only
//! mixes neighbours, never with one that sharpens edges.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, App, AsyncWindowContext, Bounds, Context, Corners, IntoElement as _, Pixels,
    RenderImage, Styled as _, Task, Window, canvas, point, px, size,
};
use image::{Frame, RgbaImage, imageops};
use kyubi_core::rich_text::Rgb;
use kyubi_core::see_through::Behind;
use kyubi_decoder::{Kind, NotDecoded};
use kyubi_settings::groups::{AppearanceWindow, PictureFit};
use kyubi_settings::theme::{NO_PICTURE, read_picture};

use super::live::config_dir;

/// The longer side a picture is decoded to at most.
const SIDE: u32 = 2560;

/// The shorter side a tile has at least, made of several of the picture where
/// that is smaller, so that few of them cover a window.
const TILE: u32 = 256;

/// The longer side a tile is enlarged to at most for a screen that is scaled.
const TILE_MOST: u32 = 4096;

/// How long to wait each time no decoding process starts.
pub(super) const UNTIL_AGAIN: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(5),
    Duration::from_secs(30),
];

thread_local! {
    /// How often pictures were to be read again.
    static READINGS: Cell<u64> = const { Cell::new(0) };
}

/// Has every window read the file of its picture again when it asks for it
/// next. What it shows stays until the file is decoded.
pub(crate) fn read_again() {
    READINGS.set(READINGS.get().wrapping_add(1));
}

/// What the settings ask for.
#[derive(Clone, PartialEq)]
struct Asked {
    file: PathBuf,
    /// The value of [`READINGS`], so that another one asks anew.
    reading: u64,
    fit: PictureFit,
    /// What lies under see-through pixels.
    ground: Rgb,
}

/// The picture behind one window, or what became of it.
#[derive(Default)]
pub(crate) struct BehindWindow {
    asked: Option<Asked>,
    shown: Option<Rc<Shown>>,
    /// The file's pixels, for another ground or fit.
    decoded: Option<(PathBuf, Arc<RgbaImage>)>,
    why_not: Option<&'static str>,
    /// Dropped with the question it answers.
    making: Option<Task<()>>,
}

/// A picture as it is drawn.
struct Shown {
    /// Its pixels, without a see-through one.
    pixels: Arc<RgbaImage>,
    shades: Behind,
    fit: PictureFit,
    /// The size made last, in BGRA as GPUI draws it.
    made: RefCell<Option<Made>>,
    /// Whether another size is being made.
    making: Cell<bool>,
}

/// A picture made for a size of the window or, as a tile, for a scale.
struct Made {
    of: (u32, u32),
    image: Arc<RenderImage>,
}

impl Shown {
    /// The size it is drawn at, once one is made.
    fn size(&self) -> Option<(u32, u32)> {
        self.made.borrow().as_ref().map(|made| made.of)
    }
}

impl BehindWindow {
    /// Has the picture that `wanted` names read and decoded, unless that is
    /// done or under way. `then` hears of it when it is ready, or cannot be
    /// shown.
    pub(crate) fn ask<V: 'static>(
        &mut self,
        wanted: Option<(&AppearanceWindow, Rgb)>,
        of: fn(&mut V) -> &mut Self,
        then: fn(&mut V, &mut Window, &mut Context<'_, V>),
        window: &mut Window,
        cx: &mut Context<'_, V>,
    ) {
        let asked = wanted
            .filter(|(wanted, _)| !wanted.picture.is_empty() && wanted.picture != NO_PICTURE)
            .map(|(wanted, ground)| Asked {
                file: PathBuf::from(&wanted.picture),
                reading: READINGS.get(),
                fit: wanted.picture_fit,
                ground,
            });
        if asked == self.asked {
            return;
        }
        let before = self.asked.as_ref().zip(asked.as_ref());
        let same_file = before.is_some_and(|(before, asked)| before.file == asked.file);
        let same_reading = before.is_some_and(|(before, asked)| before.reading == asked.reading);
        self.asked.clone_from(&asked);
        if !same_file {
            // Until another picture is ready the window is as without one.
            self.show(None, window, cx);
        }
        if !(same_file && same_reading) {
            self.decoded = None;
        }
        self.why_not = None;
        self.making = asked.map(|asked| {
            let decoded = self.decoded.as_ref().map(|(_, pixels)| Arc::clone(pixels));
            let drawn = self.shown.as_ref().and_then(|shown| shown.size());
            cx.spawn_in(window, async move |this, cx| {
                let made = make(&asked, decoded, drawn, cx).await;
                // The window may have closed since.
                let _gone = this.update_in(cx, |view, window, cx| {
                    let behind = of(view);
                    match made {
                        Ok((pixels, shown)) => {
                            behind.decoded = Some((asked.file, pixels));
                            behind.show(Some(shown), window, cx);
                        }
                        // A file that was saved with a mistake leaves what
                        // it held before.
                        Err(why) => behind.why_not = Some(why),
                    }
                    then(view, window, cx);
                });
            })
        });
    }

    /// Has `shown` drawn from now on, and frees what the one before it took
    /// on the graphics card.
    fn show(&mut self, shown: Option<Shown>, window: &mut Window, cx: &mut App) {
        let old = std::mem::replace(&mut self.shown, shown.map(Rc::new));
        if let Some(made) = old.and_then(|old| old.made.take()) {
            cx.drop_image(made.image, Some(window));
        }
    }

    /// The shades of the picture, once it is ready.
    pub(crate) fn shades(&self) -> Option<Behind> {
        self.shown.as_ref().map(|shown| shown.shades)
    }

    /// Why the picture asked for cannot be shown, where it can't be.
    pub(crate) const fn why_not(&self) -> Option<&'static str> {
        self.why_not
    }

    /// The picture, to be laid below everything else in the window.
    pub(crate) fn picture(&self) -> Option<AnyElement> {
        let shown = Rc::clone(self.shown.as_ref()?);
        Some(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| paint(&shown, bounds, window, cx),
            )
            .absolute()
            .inset_0()
            .into_any_element(),
        )
    }
}

/// The picture `asked` for and the pixels of its file, which `decoded` are
/// where they are known. It is made in the size `drawn` of the one before it,
/// so that the window is never bare between the two.
async fn make(
    asked: &Asked,
    decoded: Option<Arc<RgbaImage>>,
    drawn: Option<(u32, u32)>,
    cx: &mut AsyncWindowContext,
) -> Result<(Arc<RgbaImage>, Shown), &'static str> {
    let pixels = match decoded {
        Some(pixels) => pixels,
        None => Arc::new(read(asked.file.clone(), cx).await?),
    };
    let (own, fit, ground) = (Arc::clone(&pixels), asked.fit, asked.ground);
    let shown = cx
        .background_executor()
        .spawn(async move {
            let mut pixels = laid_on(&own, ground);
            let shades = shades(&pixels);
            if fit == PictureFit::Tile {
                pixels = repeated(&pixels);
            }
            let made = drawn.map(|of| Made {
                of,
                image: sized(&pixels, of),
            });
            Shown {
                pixels: Arc::new(pixels),
                shades,
                fit,
                made: RefCell::new(made),
                making: Cell::new(false),
            }
        })
        .await;
    Ok((pixels, shown))
}

/// The pixels of the picture in `file`, which may be anybody's (D841).
async fn read(file: PathBuf, cx: &mut AsyncWindowContext) -> Result<RgbaImage, &'static str> {
    let config = cx
        .update(|_, cx| config_dir(cx))
        .map_err(|_closed| "the window is closed")?
        .unwrap_or_default();
    let read = async move { read_picture(&file, &config) };
    let bytes: Arc<[u8]> = cx.background_executor().spawn(read).await?.into();
    let mut waits = UNTIL_AGAIN.into_iter();
    loop {
        let decoder = cx
            .update(|_, cx| crate::picture::decoder(cx))
            .map_err(|_closed| "the window is closed")?;
        let bytes = Arc::clone(&bytes);
        let decoding = cx.background_executor().spawn(async move {
            let decoded = decoder.picture(Kind::Preview, SIDE, &bytes)?;
            Ok(decoded.image)
        });
        match decoding.await {
            Ok(pixels) if pixels.width() > 0 && pixels.height() > 0 => return Ok(pixels),
            Ok(_) | Err(NotDecoded::Refused) => return Err("the file is no picture Kyubi shows"),
            Err(NotDecoded::Unavailable) => match waits.next() {
                Some(wait) => cx.background_executor().timer(wait).await,
                None => return Err("the process that decodes pictures doesn't start"),
            },
        }
    }
}

/// `pixels` laid on `ground`, so that none is see-through.
fn laid_on(pixels: &RgbaImage, ground: Rgb) -> RgbaImage {
    let under = [ground.red, ground.green, ground.blue];
    let mut laid = pixels.clone();
    for image::Rgba([red, green, blue, alpha]) in laid.pixels_mut() {
        let over = u32::from(*alpha);
        for (channel, under) in [red, green, blue].into_iter().zip(under) {
            let mixed = u32::from(*channel) * over + u32::from(under) * (255 - over);
            // At most 255 * 255, so at most 255 after the division.
            *channel = u8::try_from((mixed + 127) / 255).unwrap_or(u8::MAX);
        }
        *alpha = 255;
    }
    laid
}

/// The least and the greatest value of each channel in `pixels`.
fn shades(pixels: &RgbaImage) -> Behind {
    let (mut least, mut most) = ([255_u8; 3], [0_u8; 3]);
    for image::Rgba([red, green, blue, _]) in pixels.pixels() {
        for (at, value) in [red, green, blue].into_iter().enumerate() {
            least[at] = least[at].min(*value);
            most[at] = most[at].max(*value);
        }
    }
    let colour = |[red, green, blue]: [u8; 3]| Rgb { red, green, blue };
    Behind {
        darkest: colour(least),
        lightest: colour(most),
    }
}

/// `pixels` side by side until they are [`TILE`] wide and high.
fn repeated(pixels: &RgbaImage) -> RgbaImage {
    let (width, height) = pixels.dimensions();
    let sides = |side: u32| side * TILE.div_ceil(side.max(1)).max(1);
    RgbaImage::from_fn(sides(width), sides(height), |x, y| {
        *pixels.get_pixel(x % width, y % height)
    })
}

/// `pixels` at `size`, cut to its proportions, in BGRA as GPUI draws it.
/// The filter only mixes neighbours, so no shade is new.
fn sized(pixels: &RgbaImage, (width, height): (u32, u32)) -> Arc<RenderImage> {
    let (own_width, own_height) = (u64::from(pixels.width()), u64::from(pixels.height()));
    let (to_width, to_height) = (u64::from(width), u64::from(height));
    // Each is at most the picture's own side.
    let side = |of: u64, by: u64, most: u64| {
        let side = of.checked_div(by).unwrap_or(most).clamp(1, most);
        u32::try_from(side).unwrap_or(u32::MAX)
    };
    let kept_width = side(own_height * to_width, to_height, own_width);
    let kept_height = side(own_width * to_height, to_width, own_height);
    let left = (pixels.width() - kept_width) / 2;
    let top = (pixels.height() - kept_height) / 2;
    let kept = imageops::crop_imm(pixels, left, top, kept_width, kept_height);
    let mut made = if (kept_width, kept_height) == (width, height) {
        kept.to_image()
    } else {
        imageops::resize(&*kept, width, height, imageops::FilterType::Triangle)
    };
    for pixel in made.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![Frame::new(made)]))
}

/// How many device pixels `length` is, at least one.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a window is at most some thousands of pixels wide and high"
)]
fn device(length: f32) -> u32 {
    (length.round() as u32).max(1)
}

/// The size a tile of `pixels` is drawn at: a pixel of its own is one of the
/// design's, unless that makes it too large.
fn tile_size(pixels: &RgbaImage, scale: f32) -> (u32, u32) {
    let (width, height) = pixels.dimensions();
    let side = |side: u32| device(f32::from(u16::try_from(side).unwrap_or(u16::MAX)) * scale);
    let scaled = (side(width), side(height));
    if scaled.0.max(scaled.1) > TILE_MOST {
        (width, height)
    } else {
        scaled
    }
}

/// Paints the picture over `bounds`, in the size made last while the one it
/// needs is being made.
fn paint(shown: &Rc<Shown>, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let scale = window.scale_factor();
    let wanted = match shown.fit {
        PictureFit::Fill => (
            device(f32::from(bounds.size.width) * scale),
            device(f32::from(bounds.size.height) * scale),
        ),
        PictureFit::Tile => tile_size(&shown.pixels, scale),
    };
    if shown.size() != Some(wanted) && !shown.making.replace(true) {
        make_size(shown, wanted, window, cx);
    }
    let made = shown.made.borrow();
    let Some(Made { of, image }) = made.as_ref() else {
        return;
    };
    let square = Corners::default();
    let mut lay = |at: Bounds<Pixels>| {
        window
            .paint_image(bounds, at, square, Arc::clone(image), 0, false)
            .is_ok()
    };
    match shown.fit {
        PictureFit::Fill => {
            // One that cannot be painted leaves the ground below it.
            let _painted = lay(bounds);
        }
        PictureFit::Tile => {
            let side = |side: u32| f32::from(u16::try_from(side).unwrap_or(u16::MAX)) / scale;
            let (width, height) = (side(of.0), side(of.1));
            let mut y = f32::from(bounds.top());
            while y < f32::from(bounds.bottom()) {
                let mut x = f32::from(bounds.left());
                while x < f32::from(bounds.right()) {
                    let tile = Bounds::new(point(px(x), px(y)), size(px(width), px(height)));
                    if !lay(tile) {
                        return;
                    }
                    x += width;
                }
                y += height;
            }
        }
    }
}

/// Makes the picture at `size` off the main thread, and draws the window
/// again once it is made.
fn make_size(shown: &Rc<Shown>, size: (u32, u32), window: &Window, cx: &App) {
    let pixels = Arc::clone(&shown.pixels);
    let making = cx
        .background_executor()
        .spawn(async move { sized(&pixels, size) });
    let shown = Rc::clone(shown);
    window
        .spawn(cx, async move |cx| {
            let image = making.await;
            let old = shown.made.replace(Some(Made { of: size, image }));
            shown.making.set(false);
            // The window may have closed since; then nothing is drawn.
            let _closed = cx.update(|window, cx| {
                if let Some(old) = old {
                    cx.drop_image(old.image, Some(window));
                }
                window.refresh();
            });
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::{Behind, Rgb, RgbaImage, laid_on, repeated, shades, sized, tile_size};

    /// A picture whose shades run from side to side, and see-through ones.
    fn picture(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, y| {
            let at = |part: u32, of: u32| u8::try_from(part * 255 / of).expect("a shade");
            image::Rgba([at(x, width), at(y, height), 40, at(x + y, width + height)])
        })
    }

    const fn rgb(red: u8, green: u8, blue: u8) -> Rgb {
        Rgb { red, green, blue }
    }

    /// Whether `behind` has room for every pixel, whichever way its colours
    /// are ordered.
    fn within(behind: Behind, pixels: &[u8], [red, green, blue]: [usize; 3]) -> bool {
        let (least, most) = (behind.darkest, behind.lightest);
        pixels.chunks(4).all(|pixel| {
            (least.red..=most.red).contains(&pixel[red])
                && (least.green..=most.green).contains(&pixel[green])
                && (least.blue..=most.blue).contains(&pixel[blue])
        })
    }

    /// See-through pixels take the ground's colour, all others stay.
    #[test]
    fn what_is_see_through_shows_the_ground() {
        let of = |alpha| {
            let one = RgbaImage::from_pixel(1, 1, image::Rgba([200, 100, 0, alpha]));
            laid_on(&one, rgb(0, 100, 50)).get_pixel(0, 0).0
        };
        assert_eq!(of(0), [0, 100, 50, 255]);
        assert_eq!(of(255), [200, 100, 0, 255]);
        assert_eq!(of(128), [100, 100, 25, 255]);
    }

    /// The core decides from the shades how much covers the picture, so no
    /// size it is drawn at may have another: larger, smaller, cut or tiled.
    #[test]
    fn no_size_has_a_shade_of_its_own() {
        let laid = laid_on(&picture(90, 60), rgb(20, 30, 40));
        let shades = shades(&laid);
        assert!(within(shades, laid.as_raw(), [0, 1, 2]));
        for size in [(90, 60), (200, 40), (13, 200), (1, 1), (45, 30)] {
            let made = sized(&laid, size);
            let drawn = made.as_bytes(0).expect("a picture");
            assert_eq!(drawn.len(), size.0 as usize * size.1 as usize * 4);
            assert!(within(shades, drawn, [2, 1, 0]), "{size:?}");
            assert!(drawn.chunks(4).all(|pixel| pixel[3] == 255));
        }
    }

    /// A small tile is repeated without a seam, and one that is large
    /// enough is left alone.
    #[test]
    fn a_small_tile_is_repeated() {
        let small = picture(100, 300);
        let tile = repeated(&small);
        assert_eq!(tile.dimensions(), (300, 300));
        assert_eq!(tile.get_pixel(250, 7), small.get_pixel(50, 7));
        assert_eq!(tile_size(&tile, 1.5), (450, 450));
        assert_eq!(tile_size(&picture(2560, 10), 2.), (2560, 10));
    }
}
