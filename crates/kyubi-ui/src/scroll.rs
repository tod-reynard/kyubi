// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Scroll bars ([D206](../../docs/architecture.md#decision-records)): each
//! list that scrolls has one down its right edge, which a press and a drag
//! move. The bar is gpui-base's: it shows as the system shows its own, lies
//! over the list and takes no room from it, and a list that does not
//! overflow has none.
//!
//! A bar is no hint target and has no action of its own: it does what
//! scrolling does, and each list's own keys scroll it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Bounds, Div, ElementId, InteractiveElement, IntoElement, ListState, ParentElement, Pixels,
    Point, RenderOnce, ScrollHandle, SharedString, Size, Stateful, StatefulInteractiveElement,
    Styled, Window, canvas, div, px,
};
use gpui_component::scroll::{Scrollbar, ScrollbarHandle};

use crate::theme::scaled;

/// The scroll bar of the list `handle` scrolls. It is a child of what holds
/// the list, which is `relative` and has an ID, since the bar keeps its
/// state by its place under that ID. It stands at that element's right edge,
/// which is the panel's, so that it is at the screen's edge where the panel
/// is (D812).
pub(crate) fn scroll_bar<H: ScrollbarHandle + Clone>(handle: &H) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .debug_selector(|| "scroll-bar".to_owned())
        .child(
            Scrollbar::vertical(handle)
                .id("scroll-bar")
                .viewport_from_layout(),
        )
}

/// The space a panel that does not run to its edges keeps at its sides: what
/// `p_3` is.
const PANEL_INSET: f32 = 12.;

/// `what`, which holds a list that scrolls, out to the right edge of a panel
/// that keeps a space there, with that space inside it: the list stays where
/// it was and its bar stands at the panel's edge.
pub(crate) fn past_inset<T: Styled>(what: T) -> T {
    what.mr(scaled(-PANEL_INSET)).pr(scaled(PANEL_INSET))
}

/// The scroll bar of a list whose rows have heights of their own.
///
/// Such a list knows only the heights of the rows it has drawn and counts
/// the rest as nothing (`gpui` 0.3.0, `list.rs`, `ListItem::Unmeasured`), so
/// its bar would reach no further than those. `about` is what a row not
/// drawn yet is taken to be tall: the bar spans the whole list, and each
/// row's own height replaces the guess once it is drawn. Asked before the
/// list is laid out, since a new row and a new width each forget heights.
///
/// The list forgets them again while it is laid out, when its width is a new
/// one, so the bar, laid out after it, asks once more (B470).
pub(crate) fn list_scroll_bar(list: &ListState, about: Pixels) -> Div {
    guessing(list, about, scroll_bar(list))
}

/// [`list_scroll_bar`], which sets `moved` when it moves the list. The
/// list's own scroll handler hears only the wheel (`gpui` 0.3.0, `list.rs`,
/// `set_offset_from_scrollbar`).
pub(crate) fn list_scroll_bar_telling(
    list: &ListState,
    about: Pixels,
    moved: &Rc<Cell<bool>>,
) -> Div {
    let handle = Telling {
        list: list.clone(),
        moved: Rc::clone(moved),
    };
    guessing(list, about, scroll_bar(&handle))
}

/// A list's handle for its scroll bar that says when the bar moved it.
#[derive(Clone)]
struct Telling {
    list: ListState,
    moved: Rc<Cell<bool>>,
}

impl ScrollbarHandle for Telling {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        ScrollbarHandle::viewport_bounds(&self.list)
    }

    fn offset(&self) -> Point<Pixels> {
        self.list.offset()
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.moved.set(true);
        self.list.set_offset(offset);
    }

    fn content_size(&self) -> Size<Pixels> {
        self.list.content_size()
    }

    fn start_drag(&self) {
        self.list.start_drag();
    }

    fn end_drag(&self) {
        self.list.end_drag();
    }
}

/// `bar` over `list`, whose rows not drawn yet are taken to be `about` tall.
fn guessing(list: &ListState, about: Pixels, bar: Div) -> Div {
    guess_heights(list, about);
    let forgot = list.clone();
    let again = canvas(
        move |_, _, _| guess_heights(&forgot, about),
        |_, (), _, _| {},
    );
    div()
        .absolute()
        .size_full()
        .top_0()
        .left_0()
        .child(again.absolute().size_0())
        .child(bar)
}

/// Takes each row of `list` whose height is not known to be `about` tall.
fn guess_heights(list: &ListState, about: Pixels) {
    // None while a height is unknown, and for a list that does not scroll,
    // which is short.
    if list.is_scrolled_to_end().is_none() {
        let _same_list = list.clone().with_uniform_item_height(about);
    }
}

/// A column that scrolls, with its scroll bar beside its children and not
/// among them, where it would scroll away with them.
#[derive(IntoElement)]
pub(crate) struct Scrolled {
    id: ElementId,
    frame: Div,
    area: Stateful<Div>,
    handle: Option<ScrollHandle>,
    follow: Option<usize>,
    lead: Option<usize>,
    turn: usize,
}

/// What a [`Scrolled`] keeps while it is drawn: its own scroll position,
/// and the child it last brought into view.
#[derive(Default)]
struct Kept {
    handle: ScrollHandle,
    followed: Option<usize>,
    turn: usize,
}

/// `area`, which scrolls, in `frame`, which has the place and the size the
/// two have together. Without [`Scrolled::track`] the scroll position is
/// kept under `id` for as long as it is drawn.
pub(crate) fn scrolled(id: impl Into<SharedString>, frame: Div, area: Stateful<Div>) -> Scrolled {
    Scrolled {
        id: ElementId::Name(id.into()),
        frame,
        area,
        handle: None,
        follow: None,
        lead: None,
        turn: 0,
    }
}

impl Scrolled {
    /// Scrolls by `handle`, which its owner scrolls by key.
    pub(crate) fn track(mut self, handle: &ScrollHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }

    /// Brings `area`'s child at `selected` into view when it is another
    /// than in the last frame, so a selection moved by key is never out of
    /// sight; a scroll away from it stays.
    pub(crate) fn follow(mut self, selected: Option<usize>) -> Self {
        self.follow = selected;
        self
    }

    /// For a panel that keeps a space at its edges: the bar stands at the
    /// panel's edge all the same ([`past_inset`]).
    pub(crate) fn past_inset(mut self) -> Self {
        self.frame = self.frame.w_auto().mr(scaled(-PANEL_INSET));
        self.area = self.area.pr(scaled(PANEL_INSET));
        self
    }

    /// With [`Self::follow`]: brings `area`'s child at `heading` to the top
    /// instead, for a selection that went to the start of a section.
    pub(crate) fn lead(mut self, heading: Option<usize>) -> Self {
        self.lead = heading;
        self
    }

    /// With [`Self::follow`]: brings the selection into view again whenever
    /// `turn` is another than in the last frame. For what makes the column
    /// shorter or its lines more, behind which the selection may then be.
    pub(crate) fn turn(mut self, turn: usize) -> Self {
        self.turn = turn;
        self
    }
}

impl RenderOnce for Scrolled {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let kept = window.use_keyed_state(self.id.clone(), cx, |_, _| Kept::default());
        let (follow, lead, turn) = (self.follow, self.lead, self.turn);
        let own = &self.handle;
        let handle = kept.update(cx, |kept, _| {
            let handle = own.as_ref().unwrap_or(&kept.handle).clone();
            let show = move |handle: &ScrollHandle| match (lead, follow) {
                (Some(heading), _) => handle.scroll_to_top_of_item(heading),
                (None, Some(at)) => handle.scroll_to_item(at),
                (None, None) => {}
            };
            if kept.followed != follow {
                kept.followed = follow;
                show(&handle);
            }
            if kept.turn != turn {
                kept.turn = turn;
                // The column has its new height only once this frame is
                // laid out.
                let handle = handle.clone();
                window.on_next_frame(move |window, _| {
                    show(&handle);
                    window.refresh();
                });
            }
            handle
        });
        self.frame
            .id(self.id)
            .relative()
            .flex()
            .flex_col()
            .child(
                // As tall as what it holds, up to the frame's height.
                self.area
                    .flex_auto()
                    .min_h(px(0.))
                    .w_full()
                    .overflow_y_scroll()
                    .track_scroll(&handle),
            )
            .child(scroll_bar(&handle))
    }
}

/// What a [`strip`] last brought into view, and for which strip.
#[derive(Clone, Copy, Default, PartialEq)]
struct Shown {
    what: u64,
    at: usize,
    of: usize,
    width: Pixels,
    window: Pixels,
    /// The width of the item, and how much wider the items are than the
    /// strip: a name that comes late makes its tab wider.
    item: Pixels,
    over: Pixels,
}

/// A row of items that scrolls sideways, such as a group's tabs.
#[derive(IntoElement)]
pub(crate) struct Strip {
    id: ElementId,
    area: Stateful<Div>,
    what: u64,
    at: usize,
    of: usize,
}

/// `area`, whose child `at` of `of`, called `what`, is the one shown: it is
/// brought into view when it is another than in the last frame, when an
/// item comes or goes, and when the strip, an item or the window has
/// another width.
/// A scroll away from it stays until then.
pub(crate) fn strip(
    id: impl Into<SharedString>,
    area: Stateful<Div>,
    what: u64,
    (at, of): (usize, usize),
) -> Strip {
    Strip {
        id: ElementId::Name(id.into()),
        area,
        what,
        at,
        of,
    }
}

impl RenderOnce for Strip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let kept =
            window.use_keyed_state(self.id, cx, |_, _| (ScrollHandle::new(), Shown::default()));
        let (handle, last) = kept.read(cx).clone();
        let (what, at, of) = (self.what, self.at, self.of);
        let measure = move |handle: &ScrollHandle, window: &Window| Shown {
            what,
            at,
            of,
            width: handle.bounds().size.width,
            window: window.viewport_size().width,
            item: handle
                .bounds_for_item(at)
                .map_or(Pixels::ZERO, |b| b.size.width),
            over: handle.max_offset().x,
        };
        let shown = measure(&handle, window);
        if shown != last {
            handle.scroll_to_item(self.at);
            kept.update(cx, |kept, _| kept.1 = shown);
        }
        // The widths are those of the frame before: once this one is laid
        // out, another is drawn if they changed.
        let drawn = handle.clone();
        window.defer(cx, move |window, cx| {
            if measure(&drawn, window) != shown {
                cx.notify(kept.entity_id());
            }
        });
        self.area.overflow_x_scroll().track_scroll(&handle)
    }
}
