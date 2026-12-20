// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where a window restored from its profile's saved layout opens (D121;
//! [ui-and-keyboard.md, Persistence](../../../../docs/ui-and-keyboard.md#persistence)):
//! at its saved bounds while a current display shows enough of its window
//! bar to grab, and otherwise centred on the main display, at its saved
//! size shrunk to fit that display.
//!
//! One function over plain numbers, [`place`]: rectangles in whole logical
//! pixels, the displays' visible areas in the same coordinates. It uses no
//! other crate, so that the `session_file` fuzz target includes it as it
//! includes the file form, and so that it can move into `kyubi-core`
//! under `verus!` (D15; TODO.md, "Saved window layouts: the shell's
//! decisions into `kyubi-core`"). Its Kani harnesses (D109) are below;
//! Kani builds them in `kyubi-media`, which includes this file under
//! `cfg(kani)`, since Kani cannot build GPUI.

/// A rectangle in whole logical pixels: its top-left corner and its size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Rect {
    /// The left edge.
    pub(crate) x: i32,
    /// The top edge.
    pub(crate) y: i32,
    /// The width.
    pub(crate) width: u32,
    /// The height.
    pub(crate) height: u32,
}

impl Rect {
    fn left(self) -> i64 {
        i64::from(self.x)
    }

    fn top(self) -> i64 {
        i64::from(self.y)
    }

    fn right(self) -> i64 {
        i64::from(self.x) + i64::from(self.width)
    }

    fn bottom(self) -> i64 {
        i64::from(self.y) + i64::from(self.height)
    }

    /// Whether `inner` lies wholly within this rectangle: what the tests
    /// and the harnesses check of a moved window.
    #[cfg(any(test, kani))]
    pub(crate) fn holds(self, inner: Self) -> bool {
        inner.left() >= self.left()
            && inner.top() >= self.top()
            && inner.right() <= self.right()
            && inner.bottom() <= self.bottom()
    }

    /// Whether the point (`x`, `y`) lies within this rectangle, its right
    /// and bottom edges excluded.
    fn contains(self, x: i64, y: i64) -> bool {
        x >= self.left() && x < self.right() && y >= self.top() && y < self.bottom()
    }
}

/// How much of the window bar a display must show for the window to be
/// grabbed there: a strip this wide and this high, from the window's top
/// edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Grab {
    /// The least width shown.
    pub(crate) width: u32,
    /// The bar's height, all of which must be shown.
    pub(crate) height: u32,
}

/// Where the window opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Placed {
    /// Its bounds.
    pub(crate) rect: Rect,
    /// The display it opens on, by its place in the list given.
    pub(crate) display: usize,
    /// Whether it was moved: no display showed enough of its bar.
    pub(crate) moved: bool,
}

/// The width and height of what `display` shows of the window bar of
/// `window`, the top `grab_height` pixels of it.
fn bar_shown(window: Rect, display: Rect, grab_height: u32) -> (u64, u64) {
    let bar_bottom = window.top() + i64::from(window.height.min(grab_height));
    let width = window.right().min(display.right()) - window.left().max(display.left());
    let height = bar_bottom.min(display.bottom()) - window.top().max(display.top());
    (
        u64::try_from(width).unwrap_or(0),
        u64::try_from(height).unwrap_or(0),
    )
}

/// Whether `display` shows enough of the window bar of `window` to grab.
fn shows(window: Rect, display: Rect, grab: Grab) -> bool {
    let (width, height) = bar_shown(window, display, grab.height);
    width > 0 && height >= u64::from(grab.height) && width >= u64::from(grab.width)
}

/// Where a window saved at `saved` opens among `displays`, the visible
/// areas of the current displays, `main` being the main display's place
/// among them and `named` the place of the display the save named, if it
/// is there.
///
/// The saved bounds are kept when a display shows at least `grab` of the
/// window bar: the named display if it does, else the first that holds the
/// window's centre and does, else the one that shows the most of the bar.
/// Otherwise the window is centred on the main display (the first, if
/// `main` names none), at the saved size shrunk to fit it. `None` when
/// there is no display, or the saved size is smaller than `grab`, so that
/// the window opens at the default.
pub(crate) fn place(
    saved: Rect,
    displays: &[Rect],
    main: usize,
    named: Option<usize>,
    grab: Grab,
) -> Option<Placed> {
    if displays.is_empty() || saved.width < grab.width || saved.height < grab.height {
        return None;
    }
    let kept = |display| {
        Some(Placed {
            rect: saved,
            display,
            moved: false,
        })
    };
    if let Some(at) = named
        && displays.get(at).is_some_and(|d| shows(saved, *d, grab))
    {
        return kept(at);
    }
    let centre_x = saved.left() + i64::from(saved.width / 2);
    let centre_y = saved.top() + i64::from(saved.height / 2);
    if let Some(at) = displays
        .iter()
        .position(|d| d.contains(centre_x, centre_y) && shows(saved, *d, grab))
    {
        return kept(at);
    }
    let mut best: Option<(usize, u128)> = None;
    for (at, d) in displays.iter().enumerate() {
        if !shows(saved, *d, grab) {
            continue;
        }
        let (width, height) = bar_shown(saved, *d, grab.height);
        let area = u128::from(width) * u128::from(height);
        if best.is_none_or(|(_, most)| area > most) {
            best = Some((at, area));
        }
    }
    if let Some((at, _)) = best {
        return kept(at);
    }
    let main = if main < displays.len() { main } else { 0 };
    let on = *displays.get(main)?;
    let width = saved.width.min(on.width);
    let height = saved.height.min(on.height);
    // Within the display whatever its place: an origin past what an `i32`
    // holds is the display's own, which the shrunk size still fits.
    let x = i32::try_from(on.left() + i64::from((on.width - width) / 2)).unwrap_or(on.x);
    let y = i32::try_from(on.top() + i64::from((on.height - height) / 2)).unwrap_or(on.y);
    Some(Placed {
        rect: Rect {
            x,
            y,
            width,
            height,
        },
        display: main,
        moved: true,
    })
}

#[cfg(test)]
mod tests {
    use super::{Grab, Placed, Rect, place};

    const GRAB: Grab = Grab {
        width: 64,
        height: 36,
    };

    fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    /// Two synthetic displays side by side, the left one the main.
    fn two() -> [Rect; 2] {
        [rect(0, 0, 1600, 900), rect(1600, 0, 1280, 1000)]
    }

    #[test]
    fn bounds_a_display_shows_are_kept() {
        let saved = rect(100, 80, 1000, 700);
        assert_eq!(
            place(saved, &two(), 0, None, GRAB),
            Some(Placed {
                rect: saved,
                display: 0,
                moved: false,
            })
        );
        // On the second display, by its centre.
        let saved = rect(1700, 50, 900, 600);
        assert_eq!(
            place(saved, &two(), 0, None, GRAB).map(|p| p.display),
            Some(1)
        );
        // The display the save named wins while it shows the bar.
        let across = rect(1200, 10, 800, 400);
        assert_eq!(
            place(across, &two(), 0, Some(0), GRAB).map(|p| (p.display, p.moved)),
            Some((0, false))
        );
        assert_eq!(
            place(across, &two(), 0, None, GRAB).map(|p| (p.display, p.moved)),
            Some((1, false)),
            "the display that holds the centre"
        );
    }

    #[test]
    fn a_bar_hanging_off_is_still_grabbed_if_enough_shows() {
        // Most of the window below the display's bottom, the bar shown.
        let saved = rect(200, 870, 900, 600);
        assert_eq!(
            place(saved, &two(), 0, None, GRAB).map(|p| p.moved),
            Some(true),
            "30 pixels of a 36-pixel bar are not enough"
        );
        let saved = rect(200, 850, 900, 600);
        assert_eq!(
            place(saved, &two(), 0, None, GRAB),
            Some(Placed {
                rect: saved,
                display: 0,
                moved: false,
            })
        );
        // Only 40 pixels of the bar on the left display's left edge.
        let saved = rect(-860, 100, 900, 600);
        assert_eq!(
            place(saved, &two(), 0, None, GRAB).map(|p| p.moved),
            Some(true)
        );
    }

    #[test]
    fn bounds_no_display_shows_are_centred_on_the_main_display_and_shrunk() {
        // A display that is gone: the window was on a third display.
        let saved = rect(4000, 100, 2000, 600);
        let placed = place(saved, &two(), 1, None, GRAB).expect("placed");
        assert_eq!(
            placed,
            Placed {
                rect: rect(1600, 200, 1280, 600),
                display: 1,
                moved: true,
            }
        );
        assert!(two()[1].holds(placed.rect));
        // A main display that is not in the list: the first.
        let placed = place(saved, &two(), 7, None, GRAB).expect("placed");
        assert_eq!(placed.display, 0);
        assert!(two()[0].holds(placed.rect));
    }

    #[test]
    fn nothing_to_place_opens_at_the_default() {
        assert_eq!(place(rect(0, 0, 800, 600), &[], 0, None, GRAB), None);
        assert_eq!(place(rect(0, 0, 10, 600), &two(), 0, None, GRAB), None);
        assert_eq!(place(rect(0, 0, 800, 20), &two(), 0, None, GRAB), None);
    }

    #[test]
    fn the_extremes_neither_overflow_nor_leave_the_display() {
        let far = rect(i32::MAX, i32::MAX, u32::MAX, u32::MAX);
        let edge = [rect(i32::MAX - 10, i32::MIN, u32::MAX, u32::MAX)];
        let placed = place(far, &edge, 0, None, GRAB).expect("placed");
        assert!(edge[0].holds(placed.rect) || !placed.moved);
        let placed =
            place(rect(i32::MIN, i32::MIN, 100, 100), &edge, 0, None, GRAB).expect("placed");
        assert!(placed.moved && edge[0].holds(placed.rect));
    }
}

/// Kani's harnesses (D109; testing-and-automation.md §9): for every saved
/// rectangle, display rectangles, main and named display and grab, up to
/// two displays, `place` answers a display in the list, and either keeps
/// the saved bounds on a display that shows at least the grab of the bar,
/// or moves them to lie within the main display and be no larger than it.
#[cfg(kani)]
mod model_check {
    use super::{Grab, Rect, place, shows};

    fn any_rect() -> Rect {
        Rect {
            x: kani::any(),
            y: kani::any(),
            width: kani::any(),
            height: kani::any(),
        }
    }

    fn check(displays: &[Rect]) {
        let saved = any_rect();
        let main: usize = kani::any();
        let named: Option<usize> = kani::any();
        let grab = Grab {
            width: kani::any(),
            height: kani::any(),
        };
        let Some(placed) = place(saved, displays, main, named, grab) else {
            assert!(displays.is_empty() || saved.width < grab.width || saved.height < grab.height);
            return;
        };
        let on = displays[placed.display];
        if placed.moved {
            assert!(placed.display == main || main >= displays.len());
            assert!(on.holds(placed.rect));
            assert!(placed.rect.width <= on.width && placed.rect.height <= on.height);
            assert!(placed.rect.width <= saved.width && placed.rect.height <= saved.height);
        } else {
            assert!(placed.rect == saved);
            assert!(shows(saved, on, grab));
        }
    }

    /// One display: the result lies on it, or keeps a grabbable bar there.
    #[kani::proof]
    fn one_display_places_within_it() {
        check(&[any_rect()]);
    }

    /// Two displays, the main either of them or neither.
    #[kani::proof]
    fn two_displays_place_within_one() {
        check(&[any_rect(), any_rect()]);
    }
}
