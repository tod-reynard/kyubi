// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A jump to a message is shown (D1040, D1041): the list slides to where it
//! goes, from the side it comes from.
//!
//! The jump is made first, by the calls that always made it. What the list
//! does with them is where it ends up, so nothing here decides on a place.
//! Then the list is put back by as much of the way as is shown and scrolls
//! that way in the frames that follow, by the same rule as the wheel
//! (`wheel.rs`, `kyubi_core::glide`), whose frames these are. The ways are
//! relative, so rows that load above during a slide move nothing.
//!
//! One jump is shown at a time. The next one, a press, and a turn of the
//! wheel end it: the list is where the jump led then. A list that is to
//! follow its newest row follows it once the slide is over.

use gpui::{App, Context, FollowMode, ListState, Pixels, px};
use kyubi_core::glide::{Glide, Jump, Turn, Way, arrival, step, turned};

use super::Workspace;
use super::wheel::{from_units, to_units};

/// The jump that is being shown, and when the last one was made.
#[derive(Default)]
pub(super) struct Slides {
    shown: Option<Slide>,
    last: Option<u64>,
    /// Whether a jump has begun and not ended.
    open: bool,
}

/// Where a list stood before a jump.
pub(super) struct Before {
    from: Pixels,
    /// The row at the top of its view.
    top: usize,
    /// Whether the heights of the rows from there down are known.
    below: bool,
}

struct Slide {
    list: ListState,
    glide: Glide,
    /// Whether the list follows its newest row from the end on.
    follows: bool,
}

impl Slides {
    /// Whether a jump is being shown.
    pub(super) const fn moving(&self) -> bool {
        self.shown.is_some()
    }
}

/// The way of a slide, which is up or down.
const fn way(down: i64) -> Way {
    Way { across: 0, down }
}

/// How far `list` is scrolled. At its end a list may stand behind its last
/// row, which is no further than the end.
fn scrolled(list: &ListState) -> Pixels {
    (-list.scroll_px_offset_for_scrollbar().y).min(list.max_offset_for_scrollbar().y)
}

/// Scrolls `list` by `by` from where it is drawn. `ListState::scroll_by`
/// counts from the list's anchor, which at the end of the list stands behind
/// the last row, a view further down than what is drawn (gpui 0.3.0,
/// `list.rs`).
fn scroll(list: &ListState, by: Pixels) {
    let view = list.viewport_bounds().size.height;
    let behind = if list.logical_scroll_top().item_ix >= list.item_count() {
        // Shorter than its view, the list has nothing to scroll.
        view
    } else {
        px(0.)
    };
    list.scroll_by(by - behind);
}

/// Whether `list` knows the height of each row from `first` to `last`, with
/// its view at `first` or above. GPUI tells no height above the view.
fn measured(list: &ListState, first: usize, last: usize) -> bool {
    (first..=last).all(|row| list.bounds_for_item(row).is_some())
}

impl Workspace {
    /// A jump of `list` begins: where it stands is noted, for
    /// [`Self::jump_ends`]. None within a jump that has begun already, whose
    /// end then shows the way of both.
    pub(super) fn jump_begins(&mut self, list: &ListState) -> Option<Before> {
        if self.slides.open {
            return None;
        }
        self.settle_slide();
        self.slides.open = true;
        let top = list.logical_scroll_top().item_ix;
        Some(Before {
            from: scrolled(list),
            top,
            below: measured(list, top, list.item_count().saturating_sub(1)),
        })
    }

    /// The jump of `list` that began with `before` is made: shows the way
    /// there. `follows` says that the list follows its newest row now.
    pub(super) fn jump_ends(
        &mut self,
        before: Option<Before>,
        list: &ListState,
        follows: bool,
        cx: &App,
    ) {
        let Some(before) = before else {
            return;
        };
        self.slides.open = false;
        let now = self.wheel.now(cx);
        let last = self.slides.last.replace(now);
        let (from, to) = (before.from, scrolled(list));
        // The heights on the way up are known from where the list is now.
        let measured = if to < from {
            let last_row = list.item_count().saturating_sub(1);
            let top = list.logical_scroll_top().item_ix;
            measured(list, top, before.top.min(last_row))
        } else {
            before.below
        };
        let (asked, less_motion) = self.smooth_scrolling(cx);
        let shown = arrival(Jump {
            now,
            last,
            from: to_units(from.into()),
            to: to_units(to.into()),
            view: to_units(list.viewport_bounds().size.height.into()),
            measured,
            asked,
            less_motion,
        });
        let answer = turned(
            Glide::still(),
            Turn {
                now,
                over: 0,
                by: way(shown),
                asked,
                less_motion,
            },
        );
        if answer.passes {
            return;
        }
        // One that follows would be back at its end in the next layout.
        list.pause_following_tail();
        scroll(list, px(-from_units(shown)));
        self.slides.shown = Some(Slide {
            list: list.clone(),
            glide: answer.glide,
            follows,
        });
    }

    /// One frame of the jump that is shown.
    pub(super) fn slide_step(&mut self, cx: &mut Context<'_, Self>) {
        let now = self.wheel.now(cx);
        let Some(slide) = &mut self.slides.shown else {
            return;
        };
        let answer = step(slide.glide, now, 0);
        slide.glide = answer.glide;
        if answer.glide.moving() {
            scroll(&slide.list, px(from_units(answer.way.down)));
        } else {
            self.finish(answer.way);
        }
        cx.notify();
    }

    /// Puts the list of the jump that is shown where the jump leads. Says
    /// whether one was shown.
    pub(super) fn end_slide(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let ended = self.settle_slide();
        if ended {
            cx.notify();
        }
        ended
    }

    fn settle_slide(&mut self) -> bool {
        let Some(slide) = &self.slides.shown else {
            return false;
        };
        // At the end of all time everything is scrolled.
        let rest = step(slide.glide, u64::MAX, 0).way;
        self.finish(rest);
        true
    }

    /// Scrolls the last part, `rest`, and has a list that follows follow.
    fn finish(&mut self, rest: Way) {
        let Some(slide) = self.slides.shown.take() else {
            return;
        };
        if slide.follows {
            slide.list.set_follow_mode(FollowMode::Tail);
        } else {
            scroll(&slide.list, px(from_units(rest.down)));
        }
    }
}
