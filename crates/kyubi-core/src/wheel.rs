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
use vstd::arithmetic::div_mod::lemma_fundamental_div_mod;
#[cfg(verus_only)]
use vstd::math::abs;
use vstd::prelude::*;

verus! {

/// The least `controls.mouse.wheel_speed`, in percent.
pub const SPEED_MIN: u32 = 10;

/// The greatest `controls.mouse.wheel_speed`, in percent.
pub const SPEED_MAX: u32 = 1000;

/// The `controls.mouse.wheel_speed` where nothing sets one, in percent.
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
    Way {
        across: way_in_lines(said.across, view, zoom, speed),
        down: way_in_lines(said.down, view, zoom, speed),
    }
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
    proof {
        lemma_pixels(lines.across as int, zoom as int, speed as int);
        lemma_pixels(lines.down as int, zoom as int, speed as int);
    }
    Way {
        across: way_in_pixels(lines.across, zoom, speed),
        down: way_in_pixels(lines.down, zoom, speed),
    }
}

/// How long a way is.
#[expect(clippy::cast_sign_loss, reason = "what is cast is not below 0")]
fn length(way: i64) -> (far: u128)
    ensures
        far == abs(way as int),
{
    if way < 0 {
        (-i128::from(way)) as u128
    } else {
        way as u128
    }
}

/// A way of `far` units, up or down, or the longest that an `i64` holds.
#[expect(clippy::cast_possible_truncation, reason = "`far` is within an i64 where it is cast")]
fn held_way(up: bool, far: u128) -> (held: i64)
    ensures
        held == spec_held(
            if up {
                -far
            } else {
                far as int
            },
        ),
{
    if up {
        if far >= 0x8000_0000_0000_0000 {
            i64::MIN
        } else {
            -(far as i64)
        }
    } else if far > 0x7FFF_FFFF_FFFF_FFFF {
        i64::MAX
    } else {
        far as i64
    }
}

/// One of the two ways of [`in_lines`].
fn way_in_lines(said: i64, view: i64, zoom: u32, speed: u32) -> (lines: i64)
    ensures
        lines == spec_lines(said as int, view as int, zoom as int, speed as int),
        abs(said as int) < PAGES_FROM ==> lines == said,
        said >= 0 ==> lines >= 0,
        said <= 0 ==> lines <= 0,
        (view <= 0 || zoom == 0 || speed == 0) && abs(said as int) >= PAGES_FROM ==> lines == 0,
{
    if -PAGES_FROM < said && said < PAGES_FROM {
        return said;
    }
    proof {
        lemma_scale(zoom, speed);
    }
    let scale = u128::from(zoom) * u128::from(speed);
    if view <= 0 || scale == 0 {
        return 0;
    }
    let far = length(said);
    proof {
        assert(far * (3 * view) <= 0x8000_0000_0000_0000 * (3 * 0x7FFF_FFFF_FFFF_FFFF))
            by (nonlinear_arith)
            requires
                0 <= far <= 0x8000_0000_0000_0000,
                0 <= view <= 0x7FFF_FFFF_FFFF_FFFF,
        ;
        assert((-far) * (3 * view) == -(far * (3 * view))) by (nonlinear_arith);
        lemma_cut(said * (3 * view), 4 * SCREEN);
    }
    let page = far * (3 * length(view)) / (4 * SCREEN as u128);
    held_way(said < 0, page * 300 / scale)
}

/// One of the two ways of [`in_pixels`].
fn way_in_pixels(lines: i64, zoom: u32, speed: u32) -> (pixels: i64)
    ensures
        pixels == spec_held(spec_pixels(lines as int, zoom as int, speed as int)),
{
    let far = length(lines);
    proof {
        lemma_scale(zoom, speed);
        assert(far * (zoom * speed) <= 0x8000_0000_0000_0000 * 0xFFFF_FFFE_0000_0001)
            by (nonlinear_arith)
            requires
                0 <= far <= 0x8000_0000_0000_0000,
                0 <= zoom * speed <= 0xFFFF_FFFE_0000_0001,
        ;
        assert((-far) * (zoom * speed) == -(far * (zoom * speed))) by (nonlinear_arith);
    }
    held_way(lines < 0, far * (u128::from(zoom) * u128::from(speed)) / 300)
}

/// How great a zoom and a speed are together.
proof fn lemma_scale(zoom: u32, speed: u32)
    ensures
        0 <= zoom * speed <= 0xFFFF_FFFE_0000_0001,
        zoom * speed == 0 <==> zoom == 0 || speed == 0,
{
    assert(0 <= zoom * speed <= 0xFFFF_FFFF * 0xFFFF_FFFF) by (nonlinear_arith)
        requires
            0 <= zoom <= 0xFFFF_FFFF,
            0 <= speed <= 0xFFFF_FFFF,
    ;
    assert(zoom * speed == 0 <==> zoom == 0 || speed == 0) by (nonlinear_arith);
}

/// What [`spec_cut`] gives, without a division.
proof fn lemma_cut(way: int, by: int)
    requires
        by > 0,
    ensures
        by * abs(spec_cut(way, by)) <= abs(way) < by * (abs(spec_cut(way, by)) + 1),
        abs(spec_cut(way, by)) == (abs(way) as int) / by,
        spec_cut(-way, by) == -spec_cut(way, by),
        way >= 0 ==> spec_cut(way, by) >= 0,
        way <= 0 ==> spec_cut(way, by) <= 0,
{
    let far = abs(way) as int;
    lemma_fundamental_div_mod(far, by);
    assert(by * (far / by + 1) == by * (far / by) + by) by (nonlinear_arith);
}

/// What is cut of a way the other way round is as long.
proof fn lemma_cut_turned(way: int, times: int, by: int)
    requires
        by > 0,
    ensures
        spec_cut((-way) * times, by) == -spec_cut(way * times, by),
{
    assert((-way) * times == -(way * times)) by (nonlinear_arith);
}

/// What [`spec_pixels`] gives, without a division.
proof fn lemma_pixels(lines: int, zoom: int, speed: int)
    requires
        zoom >= 0,
        speed >= 0,
    ensures
        300 * abs(spec_pixels(lines, zoom, speed)) <= abs(lines) * (zoom * speed) < 300 * (abs(
            spec_pixels(lines, zoom, speed),
        ) + 1),
        lines >= 0 ==> lines * (zoom * speed) >= 0 && spec_pixels(lines, zoom, speed) >= 0,
        lines <= 0 ==> lines * (zoom * speed) <= 0 && spec_pixels(lines, zoom, speed) <= 0,
{
    let scale = zoom * speed;
    assert((-lines) * scale == -(lines * scale)) by (nonlinear_arith);
}

/// How far a turn of pages goes, against the page before it is made into lines:
/// never further, and less by under 1001 units.
proof fn lemma_page(said: i64, view: i64, zoom: u32, speed: u32)
    requires
        abs(said as int) >= PAGES_FROM,
        0 <= view <= 0x100_0000_0000,
        spec_set(zoom as int, speed as int),
    ensures
        ({
            let way = spec_scrolled(said as int, view as int, zoom as int, speed as int);
            let page = spec_page(said as int, view as int);
            &&& 4 * SCREEN * abs(page) <= 3 * abs(said as int) * view < 4 * SCREEN * (abs(page) + 1)
            &&& abs(way) <= abs(page)
            &&& 300 * (abs(page) - abs(way)) < zoom * speed + 300
            &&& 500 <= zoom * speed <= 300_000
            &&& said > 0 ==> way >= 0 && page >= 0
            &&& said < 0 ==> way <= 0 && page <= 0
        }),
{
    let far = abs(said as int);
    let scale = zoom * speed;
    let page = spec_page(said as int, view as int);
    let lines = spec_page_lines(page, zoom as int, speed as int);
    assert(500 <= scale <= 300_000) by (nonlinear_arith)
        requires
            50 <= zoom <= 300,
            10 <= speed <= 1000,
            scale == zoom * speed,
    ;
    assert(far * (3 * view) == 3 * far * view) by (nonlinear_arith);
    assert((-far) * (3 * view) == -(far * (3 * view))) by (nonlinear_arith);
    assert(0 <= far * (3 * view) <= 0x8000_0000_0000_0000 * 0x300_0000_0000) by (nonlinear_arith)
        requires
            0 <= far <= 0x8000_0000_0000_0000,
            0 <= view <= 0x100_0000_0000,
    ;
    lemma_cut(said * (3 * view), 4 * SCREEN);
    lemma_cut(page * 300, scale);
    lemma_pixels(lines, zoom as int, speed as int);
    // So the lines are held as they are: no more than 300/500 of a page.
    assert(500 * abs(lines) <= scale * abs(lines)) by (nonlinear_arith)
        requires
            500 <= scale,
            0 <= abs(lines),
    ;
    assert(scale * (abs(lines) + 1) == abs(lines) * scale + scale) by (nonlinear_arith);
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
    lemma_page(said, view, zoom, speed);
    let way = abs(spec_scrolled(said as int, view as int, zoom as int, speed as int)) as int;
    let page = abs(spec_page(said as int, view as int)) as int;
    let asked = 3 * abs(said as int) * view;
    let screen = 4 * (0xFFFF_FFFF * 1024);
    assert(screen * way <= asked < screen * (way + 1024) && 300 * (asked - screen * way) < screen
        * (zoom * speed + 600)) by (nonlinear_arith)
        requires
            0 < screen,
            screen * page <= asked < screen * (page + 1),
            way <= page,
            page + 1 <= way + 1024,
            300 * (page + 1 - way) < zoom * speed + 600,
    ;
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
    lemma_page(said, view, zoom, speed);
    lemma_page(said, view, other_zoom, other_speed);
}

/// WD-4. Up is as far as down: of lines in pixels, of pages, and of pages in
/// lines.
pub proof fn lemma_wd4_up_is_as_far_as_down(way: int, view: int, zoom: int, speed: int)
    ensures
        spec_pixels(-way, zoom, speed) == -spec_pixels(way, zoom, speed),
        spec_page(-way, view) == -spec_page(way, view),
        spec_page_lines(-way, zoom, speed) == -spec_page_lines(way, zoom, speed),
{
    lemma_cut_turned(way, zoom * speed, 300);
    lemma_cut_turned(way, 3 * view, 4 * SCREEN);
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
    hide(spec_pixels);
    lemma_pixels(0, zoom as int, speed as int);
    if parts.len() > 0 {
        let before = parts.drop_last();
        lemma_wd5_parts_are_the_whole(before, zoom, speed);
        lemma_together_keeps_the_way(before, zoom as int, speed as int);
        lemma_pixels(spec_together(before), zoom as int, speed as int);
        lemma_pixels(parts.last(), zoom as int, speed as int);
        lemma_two_parts(spec_together(before), parts.last(), zoom as int, speed as int);
    }
}

/// Two parts that go one way, against both at once.
proof fn lemma_two_parts(first: int, last: int, zoom: int, speed: int)
    requires
        zoom >= 0,
        speed >= 0,
        (first >= 0 && last >= 0) || (first <= 0 && last <= 0),
    ensures
        ({
            let whole = spec_pixels(first + last, zoom, speed);
            let sent = spec_pixels(first, zoom, speed) + spec_pixels(last, zoom, speed);
            &&& abs(sent) <= abs(whole) <= abs(sent) + 1
            &&& first == 0 ==> whole == sent
            &&& first + last >= 0 ==> sent >= 0 && whole >= 0
            &&& first + last <= 0 ==> sent <= 0 && whole <= 0
        }),
{
    let scale = zoom * speed;
    lemma_pixels(first, zoom, speed);
    lemma_pixels(last, zoom, speed);
    lemma_pixels(first + last, zoom, speed);
    assert((abs(first) + abs(last)) * scale == abs(first) * scale + abs(last) * scale)
        by (nonlinear_arith);
}

/// Parts that all go one way go that way together, in lines and in pixels.
proof fn lemma_together_keeps_the_way(parts: Seq<int>, zoom: int, speed: int)
    requires
        zoom >= 0,
        speed >= 0,
    ensures
        (forall|i: int| 0 <= i < parts.len() ==> #[trigger] parts[i] >= 0) ==> spec_together(parts)
            >= 0 && spec_together_pixels(parts, zoom, speed) >= 0,
        (forall|i: int| 0 <= i < parts.len() ==> #[trigger] parts[i] <= 0) ==> spec_together(parts)
            <= 0 && spec_together_pixels(parts, zoom, speed) <= 0,
    decreases parts.len(),
{
    hide(spec_pixels);
    if parts.len() > 0 {
        let before = parts.drop_last();
        lemma_together_keeps_the_way(before, zoom, speed);
        lemma_pixels(parts.last(), zoom, speed);
    }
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
    let scale = zoom * speed;
    let greater = greater_zoom * greater_speed;
    assert(0 <= scale <= greater) by (nonlinear_arith)
        requires
            0 <= zoom <= greater_zoom,
            0 <= speed <= greater_speed,
            scale == zoom * speed,
            greater == greater_zoom * greater_speed,
    ;
    assert(fewer * scale <= more * scale) by (nonlinear_arith)
        requires
            fewer <= more,
            0 <= scale,
    ;
    assert(abs(more as int) * scale <= abs(more as int) * greater) by (nonlinear_arith)
        requires
            0 <= abs(more as int),
            scale <= greater,
    ;
    lemma_pixels(more as int, zoom as int, speed as int);
    lemma_pixels(more as int, greater_zoom as int, greater_speed as int);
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
    assert(spec_scrolled(0x400_0000_0000, 819_200, 200, 100) == 600 * 1024) by (compute);
    assert(spec_scrolled(0x400_0000_0000, 819_200, 50, 10) == 600 * 1024) by (compute);
    assert(spec_scrolled(0x400_0000_0000, 819_200, 300, 1000) == 614_000) by (compute);
}

} // verus!
