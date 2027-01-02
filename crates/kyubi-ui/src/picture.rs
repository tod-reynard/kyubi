// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Raster images drawn one image pixel to one device pixel
//! ([D143](../../../docs/architecture.md#decision-records)).
//!
//! GPUI draws an `img()` by uploading the image at its own size and
//! sampling it once per screen pixel, bilinearly and without mipmaps
//! (gpui 0.3.0: `MipLevels: 1` in `gpui_renderer_d3d11`'s atlas,
//! `mip_level_count: 1` in `gpui_renderer_wgpu`'s). Drawn at less than half
//! its size, each screen pixel reads four of the many pixels under it, and
//! thin lines and edges break up into stairs (B92). So a [`Picture`] is
//! painted on a canvas that knows the device pixels it covers, and handed
//! to GPUI resized to exactly those by `kyubi-media` (`sized::cover`): GPUI
//! then samples each pixel once, at its centre.
//!
//! SVG icons and glyphs need none of this: GPUI rasterizes them at the
//! device size they are drawn at.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, AsyncApp, Bounds, Canvas, Corners, Pixels, Rems, RenderImage, Styled as _, Window, canvas,
    px,
};
use image::{Frame, RgbaImage};
use kyubi_decoder::{Decoder, Kind, NotDecoded};

use crate::device_px::{device_span, thumbnail_size};
use crate::theme::scaled;
use crate::theme::shape::Corner;
use crate::workspace::Scene;

/// How many sizes of one picture are kept: a window moved to a display of
/// another scale, a zoom, or a picture drawn at two sizes at once (the rail
/// and a row, or an image in panels of two widths), makes another.
const SIZES_KEPT: usize = 8;

/// How many sizes of a large picture are kept ([`Picture::large`]): the one
/// drawn, and the one before it, which stands in for a size being made.
const LARGE_KEPT: usize = 2;

/// The longest a module's thumbnail is drawn, in design pixels, as the
/// widget kit drew it before D143; it grows with the zoom (D170).
const THUMBNAIL_MOST: f32 = 240.;

/// The shorter side a module's thumbnail is kept at once decoded: its
/// largest drawn side on a display scaled to 300 %.
const THUMBNAIL_SIDE: u32 = 720;

/// How many modules' thumbnails are kept decoded.
const THUMBNAILS_KEPT: usize = 64;

/// The sizes made of a picture, the most recent last, each in BGRA as
/// GPUI draws it.
type Sizes = VecDeque<((u32, u32), Arc<RenderImage>)>;

/// An image decoded once, and the sizes it has been drawn at. It lives on
/// GPUI's main thread, where it is drawn.
pub(crate) struct Picture {
    /// The pixels, straight (not premultiplied) RGBA.
    pixels: Arc<RgbaImage>,
    /// The sizes made so far.
    sizes: RefCell<Sizes>,
    /// The sizes being made off the main thread ([`pictured_later`]).
    making: RefCell<HashSet<(u32, u32)>>,
    /// How many sizes are kept.
    most: usize,
    /// What it plays as, for a custom emoji that may move (D750).
    scene: Option<Scene>,
}

impl Picture {
    /// The picture of `pixels`.
    pub(crate) fn new(pixels: RgbaImage) -> Self {
        Self {
            pixels: Arc::new(pixels),
            sizes: RefCell::default(),
            making: RefCell::default(),
            most: SIZES_KEPT,
            scene: None,
        }
    }

    /// The picture, which may move as `scene` says wherever it is drawn as a
    /// custom emoji.
    pub(crate) fn with_scene(self, scene: Scene) -> Self {
        Self {
            scene: Some(scene),
            ..self
        }
    }

    /// What it plays as, if it may move.
    pub(crate) const fn scene(&self) -> Option<&Scene> {
        self.scene.as_ref()
    }

    /// The picture of `pixels`, which may be 64 MiB of them, of which few
    /// sizes are kept.
    pub(crate) fn large(pixels: RgbaImage) -> Self {
        Self {
            most: LARGE_KEPT,
            ..Self::new(pixels)
        }
    }

    /// [`Self::large`] of what [`large_made`] made, so that the first frame it
    /// is drawn in has something to draw.
    pub(crate) fn large_at((pixels, size, image): LargeMade) -> Self {
        let picture = Self::large(pixels);
        picture.keep(size, image);
        picture
    }

    /// Its width and height in pixels.
    pub(crate) fn dimensions(&self) -> (u32, u32) {
        self.pixels.dimensions()
    }

    /// The picture covering `width` by `height` device pixels, made once
    /// for each size and kept for the next frame.
    fn at(&self, width: u32, height: u32) -> Arc<RenderImage> {
        self.made(width, height).unwrap_or_else(|| {
            let image = rendered(&self.pixels, width, height);
            self.keep((width, height), Arc::clone(&image));
            image
        })
    }

    /// The picture at this size, if it was made and is still kept.
    fn made(&self, width: u32, height: u32) -> Option<Arc<RenderImage>> {
        let mut sizes = self.sizes.borrow_mut();
        let found = sizes
            .iter()
            .position(|(size, _)| *size == (width, height))?;
        let entry = sizes.remove(found)?;
        let image = Arc::clone(&entry.1);
        sizes.push_back(entry);
        Some(image)
    }

    /// Keeps the picture made at `size`, and drops the one used longest ago
    /// where there are too many.
    fn keep(&self, size: (u32, u32), image: Arc<RenderImage>) {
        let mut sizes = self.sizes.borrow_mut();
        if sizes.len() >= self.most {
            sizes.pop_front();
        }
        sizes.push_back((size, image));
    }

    /// The picture at the size used last.
    fn latest(&self) -> Option<Arc<RenderImage>> {
        let sizes = self.sizes.borrow();
        sizes.back().map(|(_, image)| Arc::clone(image))
    }
}

/// A large picture's pixels, and the picture made of them at one size.
pub(crate) type LargeMade = (RgbaImage, (u32, u32), Arc<RenderImage>);

/// `pixels` made at `size`, as [`viewed_size`] gives it. That takes long: call
/// it off the main thread.
pub(crate) fn large_made(pixels: RgbaImage, size: (u32, u32)) -> LargeMade {
    let image = rendered(&pixels, size.0, size.1);
    (pixels, size, image)
}

/// `pixels` covering `width` by `height` device pixels, in BGRA as GPUI
/// draws it.
fn rendered(pixels: &RgbaImage, width: u32, height: u32) -> Arc<RenderImage> {
    let mut sized = kyubi_media::sized::cover(pixels, width, height);
    for pixel in sized.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![Frame::new(sized)]))
}

/// Makes `picture` at `size` off the main thread, unless that is under way,
/// and draws the window again once it is made.
fn make_later(picture: &Rc<Picture>, size: (u32, u32), window: &Window, cx: &App) {
    if !picture.making.borrow_mut().insert(size) {
        return;
    }
    let pixels = Arc::clone(&picture.pixels);
    let making = cx
        .background_executor()
        .spawn(async move { rendered(&pixels, size.0, size.1) });
    let picture = Rc::clone(picture);
    window
        .spawn(cx, async move |cx| {
            let image = making.await;
            picture.keep(size, image);
            picture.making.borrow_mut().remove(&size);
            // The window may have closed since; then nothing is drawn.
            let _closed = cx.update(|window, _| window.refresh());
        })
        .detach();
}

/// How a picture's corners are cut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Cut {
    /// Square corners.
    Square,
    /// Corners rounded by this radius.
    Rounded(Corner),
    /// Round: corners of half the shorter side.
    Round,
}

/// A canvas that paints `picture` over its whole bounds, cut to `cut`, at
/// one picture pixel per device pixel. Size it as any element.
pub(crate) fn pictured(picture: Rc<Picture>, cut: Cut) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| paint_now(&picture, cut, bounds, window),
    )
}

/// [`pictured`] for a picture too large to resize while a frame waits: a
/// size that is not made yet is made off the main thread, and until it is
/// the size made last is drawn in its place, or nothing.
pub(crate) fn pictured_later(picture: Rc<Picture>, cut: Cut) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            if let Some(size) = covered(bounds, window) {
                paint_later(&picture, size, cut, bounds, window, cx);
            }
        },
    )
}

/// Paints `picture` over `bounds` made at `size`, or the size made last until
/// that one is made.
pub(crate) fn paint_later(
    picture: &Rc<Picture>,
    size: (u32, u32),
    cut: Cut,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &App,
) {
    let made = picture.made(size.0, size.1);
    if made.is_none() {
        make_later(picture, size, window, cx);
    }
    if let Some(image) = made.or_else(|| picture.latest()) {
        paint_made(image, cut, bounds, window);
    }
}

/// Paints `picture` over `bounds`, which may be many times its size, as the
/// media viewer draws it (D301): resized off the main thread where it is
/// drawn smaller than it is, and otherwise in its own pixels, which GPUI
/// enlarges.
pub(crate) fn paint_viewed(
    picture: &Rc<Picture>,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &App,
) {
    if let Some(size) = viewed_size(picture.dimensions(), bounds, window) {
        paint_later(picture, size, Cut::Square, bounds, window, cx);
    }
}

/// Paints a picture of a video, made for this place, over `bounds`.
pub(crate) fn paint_frame(image: Arc<RenderImage>, bounds: Bounds<Pixels>, window: &mut Window) {
    paint_made(image, Cut::Square, bounds, window);
}

/// Paints a small `picture` over `bounds`, as [`pictured`] does.
pub(crate) fn paint_whole(picture: &Picture, bounds: Bounds<Pixels>, window: &mut Window) {
    paint_now(picture, Cut::Square, bounds, window);
}

/// [`paint_viewed`] for a preview that stands in for the picture. It is small
/// enough to be resized while the frame waits, so it is sharp from its first
/// frame on, and there is none without it.
pub(crate) fn paint_standing(picture: &Picture, bounds: Bounds<Pixels>, window: &mut Window) {
    if let Some((width, height)) = viewed_size(picture.dimensions(), bounds, window) {
        paint_made(picture.at(width, height), Cut::Square, bounds, window);
    }
}

/// The size [`paint_viewed`] makes a picture of `own` pixels at to cover
/// `bounds`; none where they cover no device pixel.
pub(crate) fn viewed_size(
    own: (u32, u32),
    bounds: Bounds<Pixels>,
    window: &Window,
) -> Option<(u32, u32)> {
    let (width, height) = covered(bounds, window)?;
    Some(if width >= own.0 && height >= own.1 {
        own
    } else {
        (width, height)
    })
}

/// The device pixels `bounds` cover, or `None` where they cover none.
pub(crate) fn covered(bounds: Bounds<Pixels>, window: &Window) -> Option<(u32, u32)> {
    let scale = window.scale_factor();
    let width = device_span(bounds.origin.x.into(), bounds.size.width.into(), scale);
    let height = device_span(bounds.origin.y.into(), bounds.size.height.into(), scale);
    (width > 0 && height > 0).then_some((width, height))
}

/// Paints `picture` over `bounds`, made at its size while the frame waits.
pub(crate) fn paint_now(picture: &Picture, cut: Cut, bounds: Bounds<Pixels>, window: &mut Window) {
    if let Some((width, height)) = covered(bounds, window) {
        paint_made(picture.at(width, height), cut, bounds, window);
    }
}

/// Paints `image` over `bounds`, cut to `cut`.
pub(crate) fn paint_made(
    image: Arc<RenderImage>,
    cut: Cut,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    let radius = match cut {
        Cut::Square => px(0.),
        Cut::Rounded(radius) => radius.to_pixels(window.rem_size()),
        Cut::Round => bounds.size.width.min(bounds.size.height) / 2.,
    };
    #[cfg(test)]
    painted::note(bounds, &image);
    // An image too large for the atlas is not drawn; nothing else fails.
    let _not_drawn = window.paint_image(bounds, bounds, Corners::all(radius), image, 0, false);
}

/// What was painted, for tests: a test window has no pixels to look at, and
/// GPUI tells one nothing of its images.
#[cfg(test)]
pub(crate) mod painted {
    use std::cell::RefCell;

    use gpui::{Bounds, DevicePixels, Pixels, RenderImage, Size};

    type Painted = (Bounds<Pixels>, Size<DevicePixels>);

    thread_local! {
        static PAINTED: RefCell<Vec<Painted>> = const { RefCell::new(Vec::new()) };
    }

    pub(super) fn note(bounds: Bounds<Pixels>, image: &RenderImage) {
        PAINTED.with_borrow_mut(|painted| painted.push((bounds, image.size(0))));
    }

    /// Where images were painted since this was last asked, and how many
    /// pixels each had, in the order they were painted.
    pub(crate) fn take() -> Vec<Painted> {
        PAINTED.take()
    }
}

/// The window's decoded thumbnails, by the bytes a module gave.
#[derive(Default)]
struct Thumbnails {
    /// What decodes them in a test, where there is no application.
    decoder: Option<Decoder>,
    decoded: HashMap<Arc<[u8]>, Thumbnail>,
    /// The keys of `decoded`, the oldest first.
    order: VecDeque<Arc<[u8]>>,
    /// Those of them that wait to be decoded, and whether a task does it.
    waiting: VecDeque<Arc<[u8]>>,
    working: bool,
}

/// A thumbnail being decoded, or what came of it.
#[derive(Clone)]
enum Thumbnail {
    Decoding,
    Decoded(Rc<Picture>),
    Failed,
}

thread_local! {
    /// The thumbnails, on GPUI's main thread, where every row is drawn.
    static THUMBNAILS: RefCell<Thumbnails> = RefCell::default();
}

/// What a module's thumbnail is now.
pub(crate) enum Shown {
    /// Not decoded yet: the element that asks for it, to draw in its place.
    Waiting(Canvas<()>),
    /// Decoded: the picture and the logical size to draw it at.
    Ready(Canvas<()>, (Rems, Rems)),
    /// Not an image kyubi decodes.
    Refused,
}

/// The thumbnail of `bytes`. The first time, it is decoded off the main
/// thread when the element returned is first painted, and the window is
/// drawn again once it is.
pub(crate) fn thumbnail(bytes: &Arc<[u8]>) -> Shown {
    let known = THUMBNAILS.with(|thumbnails| thumbnails.borrow().decoded.get(bytes).cloned());
    match known {
        Some(Thumbnail::Decoded(picture)) => {
            let (width, height) = picture.dimensions();
            let (width, height) = thumbnail_size(width, height, THUMBNAIL_MOST);
            Shown::Ready(
                pictured(picture, Cut::Square),
                (scaled(width), scaled(height)),
            )
        }
        Some(Thumbnail::Failed) => Shown::Refused,
        Some(Thumbnail::Decoding) => {
            Shown::Waiting(nothing(canvas(|_, _, _| {}, |_, (), _, _| {})))
        }
        None => {
            let bytes = Arc::clone(bytes);
            Shown::Waiting(nothing(canvas(
                |_, _, _| {},
                move |_, (), _, cx| decode(bytes, cx),
            )))
        }
    }
}

/// `canvas` taking no room.
fn nothing(canvas: Canvas<()>) -> Canvas<()> {
    canvas.w(px(0.)).h(px(0.))
}

/// The application's decoder, or the one a test has set.
pub(crate) fn decoder(cx: &App) -> Decoder {
    THUMBNAILS
        .with(|thumbnails| thumbnails.borrow().decoder.clone())
        .or_else(|| {
            let accounts = cx.try_global::<crate::accounts::AccountsGlobal>()?;
            Some(accounts.0.decoder())
        })
        .unwrap_or_default()
}

/// Has this thread's test decode in its own process.
#[cfg(test)]
pub(crate) fn decode_in_process() {
    THUMBNAILS.with_borrow_mut(|thumbnails| {
        thumbnails.decoder = Some(Decoder::in_process());
    });
}

/// Has this thread's test decode with `decoder`.
#[cfg(test)]
pub(crate) fn decode_with(decoder: Decoder) {
    THUMBNAILS.with_borrow_mut(|thumbnails| thumbnails.decoder = Some(decoder));
}

/// Has this thread's test find a decoding program of another version.
#[cfg(test)]
pub(crate) fn decode_with_another_version() {
    THUMBNAILS.with_borrow_mut(|thumbnails| {
        thumbnails.decoder = Some(Decoder::of_another_version());
    });
}

/// Has `bytes` decoded unless it is or will be, and the windows drawn again
/// when it is done.
fn decode(bytes: Arc<[u8]>, cx: &App) {
    let starts = THUMBNAILS.with(|thumbnails| {
        let mut thumbnails = thumbnails.borrow_mut();
        if thumbnails.decoded.contains_key(&bytes) {
            return false;
        }
        if thumbnails.order.len() >= THUMBNAILS_KEPT
            && let Some(oldest) = thumbnails.order.pop_front()
        {
            thumbnails.decoded.remove(&oldest);
        }
        thumbnails.order.push_back(Arc::clone(&bytes));
        thumbnails
            .decoded
            .insert(Arc::clone(&bytes), Thumbnail::Decoding);
        thumbnails.waiting.push_back(bytes);
        !std::mem::replace(&mut thumbnails.working, true)
    });
    if starts {
        cx.spawn(async move |cx| decode_waiting(cx).await).detach();
    }
}

/// How long to wait each time no decoding process starts.
const UNTIL_AGAIN: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(5),
    Duration::from_secs(30),
];

/// Decodes the waiting thumbnails, one after another: each keeps one of the
/// few threads GPUI has for such work.
async fn decode_waiting(cx: &mut AsyncApp) {
    while let Some(bytes) = next_waiting() {
        // A module's thumbnail may be somebody else's file, so it goes the
        // way of every received picture (D850).
        let decoder = cx.update(|cx| decoder(cx));
        let outcome = decoded(&decoder, &bytes, cx).await;
        let known = outcome.is_some();
        THUMBNAILS.with(|thumbnails| {
            let mut thumbnails = thumbnails.borrow_mut();
            if let Some(outcome) = outcome {
                if let Some(entry) = thumbnails.decoded.get_mut(&bytes) {
                    *entry = outcome;
                }
            } else {
                // Nothing was learnt of the file: whoever draws it next asks
                // again.
                thumbnails.decoded.remove(&bytes);
                thumbnails.order.retain(|kept| *kept != bytes);
            }
        });
        if known {
            cx.update(App::refresh_windows);
        }
    }
}

/// The thumbnail to decode next. Without one the task that asks ends.
fn next_waiting() -> Option<Arc<[u8]>> {
    THUMBNAILS.with(|thumbnails| {
        let mut thumbnails = thumbnails.borrow_mut();
        let next = thumbnails.waiting.pop_front();
        thumbnails.working = next.is_some();
        next
    })
}

/// What comes of decoding `bytes`, or nothing where no process has started
/// for as long as this waits.
async fn decoded(decoder: &Decoder, bytes: &Arc<[u8]>, cx: &AsyncApp) -> Option<Thumbnail> {
    let mut waits = UNTIL_AGAIN.into_iter();
    loop {
        let (decoder, source) = (decoder.clone(), Arc::clone(bytes));
        let decoding = cx
            .background_executor()
            .spawn(async move { decoder.picture(Kind::Thumbnail, THUMBNAIL_SIDE, &source) });
        match decoding.await {
            Ok(made) => return Some(Thumbnail::Decoded(Rc::new(Picture::new(made.image)))),
            Err(NotDecoded::Refused) => return Some(Thumbnail::Failed),
            Err(NotDecoded::Unavailable) => {
                cx.background_executor().timer(waits.next()?).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{
        Context, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window, div,
    };
    use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

    use super::{Picture, Shown, thumbnail};
    use crate::theme::scaled;

    /// A PNG of `width` by `height` pixels of one colour.
    fn png(width: u32, height: u32) -> Arc<[u8]> {
        let mut out = std::io::Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(width, height, Rgba([9, 8, 7, 255])))
            .write_to(&mut out, ImageFormat::Png)
            .expect("a PNG encodes");
        Arc::from(out.into_inner())
    }

    /// A view drawing the thumbnails of `pictures`, as the widget kit does.
    struct Thumbnails {
        pictures: Vec<Arc<[u8]>>,
    }

    impl Render for Thumbnails {
        fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
            div().children(self.pictures.iter().map(|bytes| match thumbnail(bytes) {
                Shown::Ready(picture, (width, height)) => {
                    picture.w(width).h(height).into_any_element()
                }
                Shown::Waiting(asking) => asking.into_any_element(),
                Shown::Refused => div().into_any_element(),
            }))
        }
    }

    /// A thumbnail is decoded once it is first drawn, off the main thread,
    /// and is then drawn at its own size, shrunk to fit 240 design pixels;
    /// bytes that are no image kyubi decodes are refused.
    #[gpui::test]
    fn a_thumbnail_is_decoded_when_drawn(cx: &mut TestAppContext) {
        // GPUI runs every iteration of a test on one thread, and the cache
        // is the thread's: start each one with none decoded.
        super::THUMBNAILS.set(super::Thumbnails {
            decoder: Some(kyubi_decoder::Decoder::in_process()),
            ..super::Thumbnails::default()
        });
        let (large, small, junk) = (
            png(480, 120),
            png(30, 20),
            Arc::<[u8]>::from(&b"<svg/>"[..]),
        );
        for bytes in [&large, &small, &junk] {
            assert!(matches!(thumbnail(bytes), Shown::Waiting(_)), "nothing yet");
        }
        let pictures = vec![Arc::clone(&large), Arc::clone(&small), Arc::clone(&junk)];
        let (_view, cx) = cx.add_window_view(|_, _| Thumbnails { pictures });
        cx.run_until_parked();
        let Shown::Ready(_, size) = thumbnail(&large) else {
            panic!("the large thumbnail was decoded");
        };
        assert_eq!(size, (scaled(240.), scaled(60.)));
        let Shown::Ready(_, size) = thumbnail(&small) else {
            panic!("the small thumbnail was decoded");
        };
        assert_eq!(
            size,
            (scaled(30.), scaled(20.)),
            "nothing is drawn larger than it is"
        );
        assert!(matches!(thumbnail(&junk), Shown::Refused));
    }

    /// Where no decoding process starts, a thumbnail is no refused one: it is
    /// asked for again after a while, and shown once a process starts (B866).
    #[gpui::test]
    fn a_thumbnail_waits_for_a_decoder(cx: &mut TestAppContext) {
        super::THUMBNAILS.set(super::Thumbnails {
            decoder: Some(kyubi_decoder::Decoder::default()),
            ..super::Thumbnails::default()
        });
        let picture = png(30, 20);
        let pictures = vec![Arc::clone(&picture)];
        let (view, cx) = cx.add_window_view(|_, _| Thumbnails { pictures });
        cx.run_until_parked();
        assert!(matches!(thumbnail(&picture), Shown::Waiting(_)));
        super::THUMBNAILS.with_borrow_mut(|thumbnails| {
            thumbnails.decoder = Some(kyubi_decoder::Decoder::in_process());
        });
        for wait in super::UNTIL_AGAIN {
            cx.executor().advance_clock(wait);
            cx.run_until_parked();
        }
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert!(matches!(thumbnail(&picture), Shown::Ready(..)));
    }

    /// A picture is made once for each size it is drawn at, and only the
    /// last few sizes are kept.
    #[test]
    fn each_size_is_made_once() {
        let picture = Picture::new(RgbaImage::from_pixel(96, 96, Rgba([1, 2, 3, 255])));
        let first = picture.at(28, 28);
        assert!(Arc::ptr_eq(&first, &picture.at(28, 28)), "kept");
        assert_eq!(first.size(0), gpui::size(28.into(), 28.into()));
        for side in 29..40 {
            let _drawn = picture.at(side, side);
        }
        assert!(!Arc::ptr_eq(&first, &picture.at(28, 28)), "made again");
        assert!(picture.sizes.borrow().len() <= super::SIZES_KEPT);
    }

    /// GPUI draws BGRA: the picture's red and blue change places.
    #[test]
    fn a_picture_is_handed_to_gpui_in_bgra() {
        let picture = Picture::new(RgbaImage::from_pixel(4, 4, Rgba([200, 100, 50, 255])));
        let drawn = picture.at(2, 2);
        let bytes = drawn.as_bytes(0).expect("one frame");
        assert_eq!(bytes.get(..4), Some(&[50, 100, 200, 255][..]));
    }
}
