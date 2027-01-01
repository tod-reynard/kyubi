// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which tabs of a group are out of view, where there are more than fit, and
//! whether the row then has its button that lists them all (D962).
//!
//! Component 169 of [verification.md](../../../docs/verification.md),
//! properties TO-1 to TO-3. The tabs may stand in one row that scrolls or in
//! several (`interface.tabs.overflow`), so each is a rectangle. The shell gives them
//! and what shows them in whole pixels, from the last frame.
use vstd::prelude::*;

verus! {

/// How far a tab may stand out of its row, in pixels, and still count as in
/// view: the shell's rounding, and the line between two tabs.
pub const SLACK: u32 = 1;

/// From one pixel to another along one axis.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// Where it begins.
    pub from: i32,
    /// Where it ends.
    pub to: i32,
}

/// A rectangle, by its extent along each axis.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// Its extent from left to right.
    pub across: Span,
    /// Its extent from top to bottom.
    pub down: Span,
}

/// Whether `inner` lies in `outer`, give or take [`SLACK`] at each end.
pub open spec fn spec_within(inner: Span, outer: Span) -> bool {
    &&& outer.from - SLACK <= inner.from
    &&& inner.to <= outer.to + SLACK
}

/// TO-1. Whether the whole of `tab` is in view.
pub open spec fn spec_in_view(tab: Place, view: Place) -> bool {
    spec_within(tab.across, view.across) && spec_within(tab.down, view.down)
}

/// TO-2. Whether all tabs fit at once once the button is gone, which takes
/// `button` pixels of the row's width while it is drawn: they are no longer
/// from the first one's beginning to the last one's end than what shows them.
pub open spec fn spec_all_fit(tabs: Seq<Place>, view: Place, button: int) -> bool {
    tabs.len() == 0 || {
        &&& tabs.last().across.to - tabs.first().across.from <= view.across.to - view.across.from
            + button + 2 * SLACK
        &&& tabs.last().down.to - tabs.first().down.from <= view.down.to - view.down.from + 2
            * SLACK
    }
}

/// TO-3. Whether tab `i` counts as hidden: some of it is out of view, and it
/// is not the one whose panel is shown, which is before the user's eyes.
pub open spec fn spec_hidden(tabs: Seq<Place>, view: Place, shown: Option<usize>, i: int) -> bool {
    0 <= i < tabs.len() && !(shown is Some && i == shown->0) && !spec_in_view(tabs[i], view)
}

/// TO-2. Whether the only tab is the one shown: a button would have nothing
/// to say, however little of the tab is in view.
pub open spec fn spec_alone(tabs: Seq<Place>, shown: Option<usize>) -> bool {
    tabs.len() == 1 && shown == Some(0usize)
}

fn within(inner: Span, outer: Span) -> (r: bool)
    ensures
        r == spec_within(inner, outer),
{
    i64::from(outer.from) - i64::from(SLACK) <= i64::from(inner.from) && i64::from(inner.to)
        <= i64::from(outer.to) + i64::from(SLACK)
}

/// How long `along` is, if it is as long as from `first`'s beginning to
/// `last`'s end, give or take [`SLACK`] at each end, once it has `more`.
fn holds(along: Span, first: Span, last: Span, more: u32) -> (r: bool)
    ensures
        r == (last.to - first.from <= along.to - along.from + more + 2 * SLACK),
{
    i64::from(last.to) - i64::from(first.from) <= i64::from(along.to) - i64::from(along.from)
        + i64::from(more) + 2 * i64::from(SLACK)
}

/// TO-2, TO-3. The places of the hidden tabs, in their order, while the row
/// needs its button, and `None` where it needs none. `view` is what shows the
/// tabs, `button` how much of its width the button has now, 0 where it is not
/// drawn, and `shown` the place of the tab whose panel is shown, or `None`
/// where these are a part of the group's tabs that it is not in. The answer's
/// places are places in `tabs`.
pub fn hidden_tabs(tabs: &[Place], view: Place, button: u32, shown: Option<usize>) -> (r: Option<
    Vec<usize>,
>)
    ensures
        r is None <==> spec_all_fit(tabs@, view, button as int) || spec_alone(tabs@, shown),
        r is Some ==> {
            &&& forall|j: int, k: int| 0 <= j < k < r->0@.len() ==> r->0@[j] < r->0@[k]
            &&& forall|j: int|
                0 <= j < r->0@.len() ==> spec_hidden(tabs@, view, shown, #[trigger] r->0@[j] as int)
            &&& forall|i: int| #[trigger]
                spec_hidden(tabs@, view, shown, i) ==> r->0@.contains(i as usize)
        },
{
    let count = tabs.len();
    if count == 0 {
        return None;
    }
    let at = match shown {
        Some(at) => at,
        // Past every tab.
        None => count,
    };
    if count == 1 && at == 0 {
        return None;
    }
    let first = tabs[0];
    let last = tabs[count - 1];
    if holds(view.across, first.across, last.across, button) && holds(
        view.down,
        first.down,
        last.down,
        0,
    ) {
        return None;
    }
    let mut out: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    while i < count
        invariant
            i <= count,
            shown matches Some(x) ==> at == x,
            shown is None ==> at == count,
            count == tabs@.len(),
            forall|j: int| 0 <= j < out@.len() ==> out@[j] < i,
            forall|j: int, k: int| 0 <= j < k < out@.len() ==> out@[j] < out@[k],
            forall|j: int|
                0 <= j < out@.len() ==> spec_hidden(tabs@, view, shown, #[trigger] out@[j] as int),
            forall|x: int| #[trigger]
                spec_hidden(tabs@, view, shown, x) && x < i ==> out@.contains(x as usize),
        decreases count - i,
    {
        let tab = tabs[i];
        let ghost before = out@;
        if i != at && !(within(tab.across, view.across) && within(tab.down, view.down)) {
            out.push(i);
            assert(out@[before.len() as int] == i);
        }
        assert forall|x: int| #[trigger]
            spec_hidden(tabs@, view, shown, x) && x < i + 1 implies out@.contains(x as usize) by {
            if x < i {
                let j = choose|j: int| 0 <= j < before.len() && before[j] == x as usize;
                assert(out@[j] == x as usize);
            }
        }
        i += 1;
    }
    Some(out)
}

/// TO-2. The button never stands without a cause: where every tab is in view,
/// they fit, with the button drawn or not.
pub proof fn lemma_to2_all_in_view_needs_no_button(tabs: Seq<Place>, view: Place, button: int)
    requires
        0 <= button,
        forall|i: int| 0 <= i < tabs.len() ==> spec_in_view(#[trigger] tabs[i], view),
    ensures
        spec_all_fit(tabs, view, button),
{
    if tabs.len() > 0 {
        assert(spec_in_view(tabs[0], view));
        assert(spec_in_view(tabs[tabs.len() - 1], view));
    }
}

/// TO-2. The button does not come and go by itself: its own width decides
/// nothing. A row `width` wide needs it just as much while the button takes
/// `button` of that as while it is not drawn. That speaks of tabs which stand
/// where they stood. In rows that wrap, a narrower row moves them, so the
/// shell keeps the button's room free there whether or not it is drawn.
pub proof fn lemma_to2_the_button_does_not_decide(
    tabs: Seq<Place>,
    alone: Place,
    beside: Place,
    button: int,
)
    requires
        beside.down == alone.down,
        beside.across.from == alone.across.from,
        beside.across.to == alone.across.to - button,
    ensures
        spec_all_fit(tabs, beside, button) == spec_all_fit(tabs, alone, 0),
{
}

/// TO-3. Four tabs of 100 pixels in a row that shows 250 of them, scrolled by
/// 100: the first and the last are out of view, the third is cut and still
/// not counted, since its panel is the one shown.
pub proof fn lemma_to3_an_example(tabs: Seq<Place>, view: Place)
    requires
        tabs.len() == 4,
        forall|i: int|
            0 <= i < 4 ==> #[trigger] tabs[i] == (Place {
                across: Span { from: (100 * i - 100) as i32, to: (100 * i) as i32 },
                down: Span { from: 0, to: 30 },
            }),
        view == (Place { across: Span { from: 0, to: 150 }, down: Span { from: 0, to: 30 } }),
    ensures
        !spec_all_fit(tabs, view, 0),
        spec_hidden(tabs, view, Some(2usize), 0),
        !spec_hidden(tabs, view, Some(2usize), 1),
        !spec_hidden(tabs, view, Some(2usize), 2),
        spec_hidden(tabs, view, Some(2usize), 3),
        // Were another shown, the cut one would count.
        spec_hidden(tabs, view, Some(1usize), 2),
{
    assert(tabs[0].across.from == -100);
    assert(tabs[1].across.to == 100);
    assert(tabs[2].across.to == 200);
    assert(tabs[3].across.to == 300);
}

} // verus!
