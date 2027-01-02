// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How far the wheel scrolls (D1310): what the system says of a turn made into
//! lines, and lines made into pixels.
//!
//! Component 219 of [verification.md](../../../docs/verification.md),
//! properties WD-1 to WD-7. Ways are `glide`'s ([`Way`]), and so are its units
//! ([`UNIT`](crate::glide::UNIT)): a 1024th of a line, and of a pixel.
//!
//! - [`in_lines`]: a turn as the system says it, in lines. A wheel that Windows
//!   has scroll one screen at a time says a number of lines beyond all others;
//! - [`in_pixels`]: a way in lines, in pixels. The glide between the two
//!   ([`glide`](crate::glide)) gives its way in parts, and each comes here.
use crate::glide::Way;
#[cfg(verus_only)]
use crate::glide::{UNIT, spec_held};
#[cfg(verus_only)]
use vstd::math::abs;
use vstd::prelude::*;

verus! {

/// The least `mouse.wheel_speed`, in percent.
pub const SPEED_MIN: u32 = 10;

/// The greatest `mouse.wheel_speed`, in percent.
pub const SPEED_MAX: u32 = 1000;

/// The `mouse.wheel_speed` where nothing sets one, in percent.
pub const SPEED_DEFAULT: u32 = 100;

/// From how many units on a turn counts pages and not lines: a million lines.
pub const PAGES_FROM: i64 = 1_024_000_000;

/// How many units a wheel says for one notch at one screen at a time: as many
/// lines as a `u32` has numbers (`WHEEL_PAGESCROLL`).
pub const SCREEN: i64 = 4_398_046_510_080;

/// WD-3, WD-4. `way` divided by `by`, where what is left over is dropped, so
/// that the answer is never longer and up is as far as down.
pub closed spec fn spec_cut(way: int, by: int) -> int
    recommends
        by > 0,
{
    if way < 0 {
        -((-way) / by)
    } else {
        way / by
    }
}

/// WD-3. A way in lines as one in pixels: 100/3 pixels for a line, times the
/// zoom, times the speed, both in percent.
pub closed spec fn spec_pixels(lines: int, zoom: int, speed: int) -> int {
    spec_cut(lines * (zoom * speed), 300)
}

/// WD-2. How many units of a pixel a turn of `said` units scrolls at one
/// screen at a time: three quarters of the view for each [`SCREEN`].
pub closed spec fn spec_page(said: int, view: int) -> int {
    if view <= 0 {
        0
    } else {
        spec_cut(said * (3 * view), 4 * SCREEN)
    }
}

/// WD-2. The lines that are as long as `page`. None where a line has no length.
pub closed spec fn spec_page_lines(page: int, zoom: int, speed: int) -> int {
    if zoom * speed <= 0 {
        0
    } else {
        spec_cut(page * 300, zoom * speed)
    }
}

/// WD-1, WD-2. What the system says of one of the two ways, in lines.
pub closed spec fn spec_lines(said: int, view: int, zoom: int, speed: int) -> int {
    if abs(said) < PAGES_FROM {
        said
    } else {
        spec_held(spec_page_lines(spec_page(said, view), zoom, speed))
    }
}

/// WD-2. What comes of a turn in the end, one way: what [`in_pixels`] makes of
/// what [`in_lines`] makes of it.
pub open spec fn spec_scrolled(said: int, view: int, zoom: int, speed: int) -> int {
    spec_held(spec_pixels(spec_lines(said, view, zoom, speed), zoom, speed))
}

/// Whether a zoom and a speed are ones that the settings can have.
pub open spec fn spec_set(zoom: int, speed: int) -> bool {
    50 <= zoom <= 300 && 10 <= speed <= 1000
}

/// WD-5. Parts of a way put together.
pub open spec fn spec_together(parts: Seq<int>) -> int
    decreases parts.len(),
{
    if parts.len() == 0 {
        0
    } else {
        spec_together(parts.drop_last()) + parts.last()
    }
}

/// WD-5. What the parts scroll together, each made into pixels by itself.
pub open spec fn spec_together_pixels(parts: Seq<int>, zoom: int, speed: int) -> int
    decreases parts.len(),
{
    if parts.len() == 0 {
        0
    } else {
        spec_together_pixels(parts.drop_last(), zoom, speed) + spec_pixels(
            parts.last(),
            zoom,
            speed,
        )
    }
}

/// Decides how many lines a turn of the wheel scrolls, from what the system
/// says (`said`, in units of a line), how high the panel under the pointer is
/// (`view`, in units of a pixel), and the zoom and the speed in percent.
///
/// WD-1: a turn of less than a million lines is as the system says. WD-2: any
/// other is so many pages, one for each [`SCREEN`], a page being three
/// quarters of `view`; it comes out as the lines that [`in_pixels`] makes that
/// long with the same zoom and speed. WD-4: each of the two ways by itself,
/// and never the other way. WD-6: the function has no precondition and never
/// panics; a page of no view is no way, and so is one at a zoom or a speed of
/// 0, where no number of lines is a page.
pub fn in_lines(said: Way, view: i64, zoom: u32, speed: u32) -> (lines: Way)
    ensures
        lines.across == spec_lines(said.across as int, view as int, zoom as int, speed as int),
        lines.down == spec_lines(said.down as int, view as int, zoom as int, speed as int),
        // WD-1.
        -1_024_000_000 < said.across < 1_024_000_000 ==> lines.across == said.across,
        -1_024_000_000 < said.down < 1_024_000_000 ==> lines.down == said.down,
        // WD-4.
        said.across >= 0 ==> lines.across >= 0,
        said.across <= 0 ==> lines.across <= 0,
        said.down >= 0 ==> lines.down >= 0,
        said.down <= 0 ==> lines.down <= 0,
        // WD-6.
        (view <= 0 || zoom == 0 || speed == 0) && abs(said.across as int) >= 1_024_000_000
            ==> lines.across == 0,
        (view <= 0 || zoom == 0 || speed == 0) && abs(said.down as int) >= 1_024_000_000
            ==> lines.down == 0,
{
    let _ = (view, zoom, speed);
    said
}

/// Decides how many pixels a way in lines is, in units of both, at a zoom and
/// a speed in percent. Each part of a glide comes here by itself.
///
/// WD-3: 100/3 pixels for a line, times the zoom, times the speed, and what
/// does not fill a unit of a pixel is dropped. WD-4: each of the two ways by
/// itself, up as far as down, and never the other way. WD-5: the parts of a
/// glide scroll no more than the whole, and less than a unit less for each.
/// WD-6: the function has no precondition and never panics; a way that an
/// `i64` cannot hold is the longest that it can.
pub fn in_pixels(lines: Way, zoom: u32, speed: u32) -> (pixels: Way)
    ensures
        pixels.across == spec_held(spec_pixels(lines.across as int, zoom as int, speed as int)),
        pixels.down == spec_held(spec_pixels(lines.down as int, zoom as int, speed as int)),
        // WD-3, without a division: the most units that are no longer than the
        // way, where they can be held.
        abs(lines.across as int) * (zoom * speed) < 300 * 0x8000_0000_0000_0000 ==> 300 * abs(
            pixels.across as int,
        ) <= abs(lines.across as int) * (zoom * speed) < 300 * (abs(pixels.across as int) + 1),
        abs(lines.down as int) * (zoom * speed) < 300 * 0x8000_0000_0000_0000 ==> 300 * abs(
            pixels.down as int,
        ) <= abs(lines.down as int) * (zoom * speed) < 300 * (abs(pixels.down as int) + 1),
        // WD-4.
        lines.across >= 0 ==> pixels.across >= 0,
        lines.across <= 0 ==> pixels.across <= 0,
        lines.down >= 0 ==> pixels.down >= 0,
        lines.down <= 0 ==> pixels.down <= 0,
        // WD-6.
        lines.across * (zoom * speed) >= 300 * 0x8000_0000_0000_0000 ==> pixels.across == i64::MAX,
        lines.across * (zoom * speed) <= -300 * 0x8000_0000_0000_0000 ==> pixels.across == i64::MIN,
        lines.down * (zoom * speed) >= 300 * 0x8000_0000_0000_0000 ==> pixels.down == i64::MAX,
        lines.down * (zoom * speed) <= -300 * 0x8000_0000_0000_0000 ==> pixels.down == i64::MIN,
{
    let _ = (zoom, speed);
    lines
}

/// WD-2. At every zoom and speed that the settings can have, and in a view of
/// up to 2^30 pixels, a page is three quarters of the view for each
/// [`SCREEN`], never more, and less by under a pixel (by two units and as many
/// as a unit of a line has, to be exact).
pub proof fn lemma_wd2_a_page_is_a_page(said: i64, view: i64, zoom: u32, speed: u32)
    requires
        abs(said as int) >= 1_024_000_000,
        0 <= view <= 0x100_0000_0000,
        spec_set(zoom as int, speed as int),
    ensures
        ({
            let way = spec_scrolled(said as int, view as int, zoom as int, speed as int);
            let asked = 3 * abs(said as int) * view;
            let screen = 4 * (0xFFFF_FFFF * 1024);
            &&& screen * abs(way) <= asked < screen * (abs(way) + 1024)
            &&& 300 * (asked - screen * abs(way)) < screen * (zoom * speed + 600)
            &&& said > 0 ==> way >= 0
            &&& said < 0 ==> way <= 0
        }),
{
}

/// WD-2. Neither the zoom nor the speed changes a page, but by under a pixel.
pub proof fn lemma_wd2_zoom_and_speed_change_no_page(
    said: i64,
    view: i64,
    zoom: u32,
    speed: u32,
    other_zoom: u32,
    other_speed: u32,
)
    requires
        abs(said as int) >= 1_024_000_000,
        0 <= view <= 0x100_0000_0000,
        spec_set(zoom as int, speed as int),
        spec_set(other_zoom as int, other_speed as int),
    ensures
        abs(
            spec_scrolled(said as int, view as int, zoom as int, speed as int) - spec_scrolled(
                said as int,
                view as int,
                other_zoom as int,
                other_speed as int,
            ),
        ) < 1024,
{
}

/// WD-4. Up is as far as down: of lines in pixels, of pages, and of pages in
/// lines.
pub proof fn lemma_wd4_up_is_as_far_as_down(way: int, view: int, zoom: int, speed: int)
    ensures
        spec_pixels(-way, zoom, speed) == -spec_pixels(way, zoom, speed),
        spec_page(-way, view) == -spec_page(way, view),
        spec_page_lines(-way, zoom, speed) == -spec_page_lines(way, zoom, speed),
{
}

/// WD-5. Parts that all go one way scroll together no more than the whole at
/// once, and at least as much but for a unit for each part after the first.
pub proof fn lemma_wd5_parts_are_the_whole(parts: Seq<int>, zoom: u32, speed: u32)
    requires
        (forall|i: int| 0 <= i < parts.len() ==> #[trigger] parts[i] >= 0) || (forall|i: int|
            0 <= i < parts.len() ==> #[trigger] parts[i] <= 0),
    ensures
        ({
            let whole = spec_pixels(spec_together(parts), zoom as int, speed as int);
            let sent = spec_together_pixels(parts, zoom as int, speed as int);
            &&& abs(sent) <= abs(whole)
            &&& parts.len() > 0 ==> abs(whole) <= abs(sent) + parts.len() - 1
            &&& parts.len() == 0 ==> whole == 0 && sent == 0
        }),
    decreases parts.len(),
{
}

/// WD-5. More lines are never fewer pixels, and neither is the same number of
/// lines at a greater zoom or speed.
pub proof fn lemma_wd5_more_is_never_less(
    fewer: i64,
    more: i64,
    zoom: u32,
    speed: u32,
    greater_zoom: u32,
    greater_speed: u32,
)
    requires
        fewer <= more,
        zoom <= greater_zoom,
        speed <= greater_speed,
    ensures
        spec_held(spec_pixels(fewer as int, zoom as int, speed as int)) <= spec_held(
            spec_pixels(more as int, zoom as int, speed as int),
        ),
        abs(spec_pixels(more as int, zoom as int, speed as int)) <= abs(
            spec_pixels(more as int, greater_zoom as int, greater_speed as int),
        ),
{
}

/// WD-3 in values: three lines are 100 pixels, 200 at a zoom or a speed of 200
/// %, and 5 at the least of both. One line is 33 pixels and a third, and a
/// part of one unit is 33 units.
pub proof fn lemma_wd3_lines_in_values()
    ensures
        spec_pixels(3_072, 100, 100) == 100 * 1024,
        spec_pixels(-3_072, 100, 100) == -100 * 1024,
        spec_pixels(3_072, 200, 100) == 200 * 1024,
        spec_pixels(3_072, 100, 200) == 200 * 1024,
        spec_pixels(3_072, 50, 10) == 5 * 1024,
        spec_pixels(1024, 100, 100) == 34_133,
        spec_pixels(-1024, 100, 100) == -34_133,
        spec_pixels(1, 100, 100) == 33,
        spec_pixels(-1, 100, 100) == -33,
        spec_pixels(0, 100, 100) == 0,
        spec_pixels(3_072, 0, 100) == 0,
        spec_pixels(3_072, 100, 0) == 0,
{
}

/// WD-1, WD-2 in values, in a panel of 800 pixels: a notch at one screen at a
/// time, which GPUI gives as 2^32 lines, is 600 pixels at any zoom and speed,
/// half a notch back is 300 back, a 120th of a notch is under 5, and a notch
/// five times as long is 3,000. One line less than a million is lines. And
/// what the constants are.
pub proof fn lemma_wd2_pages_in_values()
    ensures
        spec_lines(0x400_0000_0000, 819_200, 100, 100) == 18 * 1024,
        spec_scrolled(0x400_0000_0000, 819_200, 100, 100) == 600 * 1024,
        spec_scrolled(0x400_0000_0000, 819_200, 200, 100) == 600 * 1024,
        spec_scrolled(0x400_0000_0000, 819_200, 100, 200) == 600 * 1024,
        spec_scrolled(0x400_0000_0000, 819_200, 50, 10) == 600 * 1024,
        spec_scrolled(0x400_0000_0000, 819_200, 300, 1000) == 614_000,
        spec_scrolled(-0x200_0000_0000, 819_200, 100, 100) == -300 * 1024,
        spec_scrolled(36_650_387_593, 819_200, 100, 100) == 5_100,
        spec_scrolled(0x1400_0000_0000, 819_200, 100, 100) == 3_000 * 1024,
        spec_lines(1_023_998_976, 819_200, 200, 300) == 1_023_998_976,
        spec_lines(-1_023_998_976, 819_200, 200, 300) == -1_023_998_976,
        spec_lines(0x400_0000_0000, 0, 100, 100) == 0,
        PAGES_FROM == 1_000_000 * UNIT,
        SCREEN == u32::MAX * UNIT,
        SPEED_MIN == 10 && SPEED_DEFAULT == 100 && SPEED_MAX == 1000,
{
}

} // verus!
