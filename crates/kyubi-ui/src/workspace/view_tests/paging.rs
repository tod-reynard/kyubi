// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the rows on screen as a timeline panel's list drew them in
//! its latest layout, and of when the panels step the paging watch
//! (`timeline_list.rs`; verification.md §36, readings 38 and 40 to 44):
//! after a layout that drew other rows on screen, for every panel of the
//! timeline after a loaded page, the requests of one frame for several
//! accounts one after another, `j` and the paging keys after a batch, how
//! far a paging key goes, and a focused row the list draws off screen. The expected answers come from the design's text
//! ("within 10 items of the oldest loaded item", TL-11, TL-18, TL-19 and
//! D11), not from the core's specification functions.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eyeball_im::VectorDiff;
use gpui::{Entity, ListOffset, TestAppContext, VisualTestContext, px};
use kyubi_core::layout::{Axis, OpenKind, Side};
use kyubi_core::timeline_list::{Move, PageMove};
use kyubi_matrix::account::actor::{AccountHandle, PageAnswer};
use kyubi_matrix::account::rows::{RoomKey, RowKey, TimelineRow};
use kyubi_matrix::storage::AcctId;

use super::super::{PanelKind, Workspace};
use super::{PageHolding, Pages, message_row, paging_timeline, selected_and_items, workspace_of};
use crate::actions;

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

/// How many requests for older rows wait unanswered.
fn asked(pages: &Pages) -> usize {
    pages.lock().map_or(0, |p| p.len())
}

/// Answers the latest request for older rows with `outcome`.
fn answer(cx: &mut VisualTestContext, pages: &Pages, outcome: PageAnswer) {
    let pending = pages.lock().ok().and_then(|mut p| p.pop());
    let (_room, reply) = pending.expect("a request waits");
    reply(outcome);
    cx.run_until_parked();
}

/// The rows on screen of timeline panel `panel`, `first..end`.
fn screen(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, panel: u64) -> (usize, usize) {
    cx.update(|_, cx| workspace.read(cx).lists.screen_of(panel))
        .expect("the panel's list was laid out with its rows")
}

/// Scrolls `panel`'s list so that row `item_ix` stands at the top of its
/// view, with no scroll event, and draws.
fn scroll_to(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    panel: u64,
    item_ix: usize,
) {
    workspace.update(cx, |ws, cx| {
        if let Some(list) = ws.lists.list(panel) {
            list.scroll_to(ListOffset {
                item_ix,
                offset_in_item: px(0.),
            });
        }
        cx.notify();
    });
    draw(cx);
}

/// Sends `diffs` of room 1's timeline through account `account`'s mirror
/// and the lists of the panels that show it, as one batch from the actor.
fn feed_of(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    account: usize,
    diffs: Vec<VectorDiff<TimelineRow>>,
) {
    workspace.update(cx, |ws, cx| {
        let batch = ws
            .accounts
            .get_mut(account)
            .map(|m| m.apply_timeline(RoomKey(1), diffs, &[]));
        if let Some(batch) = batch {
            ws.timeline_batch(account, RoomKey(1), &batch, cx);
        }
    });
    cx.run_until_parked();
}

fn messages(keys: impl Iterator<Item = u64>) -> VectorDiff<TimelineRow> {
    VectorDiff::Reset {
        values: keys.map(|k| message_row(k, false)).collect(),
    }
}

/// The focused panel, by raw ID, and what it shows.
fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (u64, PanelKind) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        (panel.raw(), ws.panel_kind(panel))
    })
}

/// A second panel on room 1's timeline, in a new group below the first
/// (D105, D112): the split shows a new-tab panel whose first entry is the
/// room. Gives the second panel.
fn second_panel(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, first: u64) -> u64 {
    cx.dispatch_action(actions::SplitDown);
    draw(cx);
    cx.dispatch_action(actions::palette::Confirm);
    draw(cx);
    let (second, kind) = focused(workspace, cx);
    assert_eq!(kind, PanelKind::Timeline(0, RoomKey(1)), "a second view");
    assert_ne!(second, first);
    second
}

/// Reading 39: twelve messages that fit the screen ask for older rows
/// after their first layout, with nothing selected and no scroll: the
/// first row on screen is the oldest loaded row. A frame that changes
/// nothing asks nothing more.
#[gpui::test]
fn twelve_messages_that_fit_ask_after_their_first_layout(cx: &mut TestAppContext) {
    let (workspace, cx, panel, pages, _opened) = paging_timeline(cx, 1..=12);
    assert_eq!(
        screen(&workspace, cx, panel),
        (0, 12),
        "all twelve on screen"
    );
    assert_eq!(selected_and_items(&workspace, cx, panel).0, None);
    assert_eq!(asked(&pages), 1, "asked after the first layout");
    draw(cx);
    assert_eq!(
        asked(&pages),
        1,
        "a frame that changes nothing asks nothing"
    );
}

/// Reading 41 (the re-audit's A-1): a second panel on a timeline that is
/// laid out taller than the first, with six messages above its screen,
/// asks once, with no scroll event and no batch. The rows each height
/// shows are read from the panels first, so that the timeline can be made
/// as long as the taller screen and six messages more. The second panel is
/// made taller with `Taller` (`ctrl-w +`): the shell draws no zoom yet
/// (`TODO.md`, L2-6).
#[gpui::test]
fn a_second_taller_panel_with_six_messages_above_its_screen_asks_once(cx: &mut TestAppContext) {
    let (workspace, cx, first, pages, _opened) = paging_timeline(cx, 1..=100);
    let second = second_panel(&workspace, cx, first);
    let height = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let of = |panel| {
                ws.lists
                    .list(panel)
                    .map(|l| l.viewport_bounds().size.height)
            };
            (of(first), of(second))
        })
    };
    let taller = |cx: &mut VisualTestContext| {
        for _ in 0..TALLER_STEPS {
            cx.dispatch_action(actions::Taller);
        }
        draw(cx);
    };
    let (top, end) = screen(&workspace, cx, second);
    let half = end - top;
    let halves = height(cx);
    taller(cx);
    let (top, end) = screen(&workspace, cx, second);
    let full = end - top;
    let tall = height(cx);
    cx.dispatch_action(actions::Equalize);
    draw(cx);
    let (top, end) = screen(&workspace, cx, second);
    assert_eq!(end - top, half, "equal halves again");
    assert!(
        full >= half + 4,
        "the taller panel shows more rows: {half} and {full}; heights {halves:?} and {tall:?}"
    );
    assert_eq!(asked(&pages), 0, "a hundred messages: far from the start");

    // As many messages as the tall screen shows, and six more.
    let count = u64::try_from(full + 6).expect("a small count");
    feed_of(&workspace, cx, 0, vec![messages(1001..=1000 + count)]);
    draw(cx);
    for panel in [first, second] {
        assert!(
            screen(&workspace, cx, panel).0 >= 10,
            "at half height ten or more messages stand above the screen"
        );
    }
    assert_eq!(asked(&pages), 0);

    taller(cx);
    assert_eq!(
        screen(&workspace, cx, second).0,
        6,
        "six messages above the taller screen"
    );
    assert_eq!(asked(&pages), 1, "the taller panel asks");
    draw(cx);
    assert_eq!(asked(&pages), 1, "once");
}

/// How many `Taller` steps of 5 % make the second of two halves the taller
/// panel: 85 % of the split, short of the 5 % minimum of the other.
const TALLER_STEPS: usize = 7;

/// TL-19 and reading 40 (the audit's C-2 and finding 3): two panels on one
/// timeline, the first scrolled to the oldest loaded row, which asks. The
/// page's six messages arrive before its answer and put the first panel's
/// screen at place 6; the answer then steps both panels, and the panel at
/// the top asks for the next page, though the other panel has the focus
/// and nothing is selected.
#[gpui::test]
fn with_two_panels_rows_then_answer_the_panel_at_the_top_asks_again(cx: &mut TestAppContext) {
    let (workspace, cx, first, pages, _opened) = paging_timeline(cx, 1..=100);
    let second = second_panel(&workspace, cx, first);
    assert_eq!(asked(&pages), 0);
    scroll_to(&workspace, cx, first, 0);
    assert_eq!(screen(&workspace, cx, first).0, 0);
    assert_eq!(asked(&pages), 1, "the screen at the start asks");

    feed_of(
        &workspace,
        cx,
        0,
        (1001..=1006)
            .rev()
            .map(|k| VectorDiff::PushFront {
                value: message_row(k, false),
            })
            .collect(),
    );
    draw(cx);
    assert_eq!(
        screen(&workspace, cx, first).0,
        6,
        "the page's rows stand above the screen"
    );
    assert_eq!(asked(&pages), 1, "one request at a time");
    assert_eq!(focused(&workspace, cx).0, second);
    assert_eq!(selected_and_items(&workspace, cx, first).0, None);

    answer(
        cx,
        &pages,
        PageAnswer::Loaded {
            reached_start: false,
        },
    );
    assert_eq!(asked(&pages), 1, "the panel at the top asks again");
}

/// D11 and reading 42: two accounts' timeline panels, hidden while their
/// rows arrive, are drawn again in one frame, and both stand at the start
/// of their rows in it. Their requests go out one after the other, each
/// after a gap: none at once, none at the same moment, and both within the
/// fan-out's bounds. The groups are strips here, restored in one edit.
#[gpui::test]
fn two_accounts_drawn_again_in_one_frame_ask_one_after_the_other(cx: &mut TestAppContext) {
    drawn_again_in_one_frame(cx, false);
}

/// The same with the design's own example: the panels are behind a zoom,
/// which is undone.
#[gpui::test]
fn two_accounts_out_of_a_zoom_ask_one_after_the_other(cx: &mut TestAppContext) {
    drawn_again_in_one_frame(cx, true);
}

fn drawn_again_in_one_frame(cx: &mut TestAppContext, zoom: bool) {
    let pages = [Pages::default(), Pages::default()];
    let handles: Vec<Arc<dyn AccountHandle>> = pages
        .iter()
        .map(|p| {
            let handle: Arc<dyn AccountHandle> = Arc::new(PageHolding {
                acct: AcctId::new_random(),
                pages: Arc::clone(p),
                opened: Arc::new(Mutex::new(0)),
            });
            handle
        })
        .collect();
    let (workspace, cx) = workspace_of(cx, handles);
    let shown = workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        let one = (ws.layout.focus(), ws.layout.focused_panel().raw());
        let beside = OpenKind::Beside(Axis::Horizontal, Side::After);
        ws.open_room(1, RoomKey(1), beside, window, cx);
        let two = (ws.layout.focus(), ws.layout.focused_panel().raw());
        [one, two]
    });
    cx.run_until_parked();
    assert_ne!(shown[0].0, shown[1].0, "two groups");
    // A third group below the second keeps the centre expanded while the
    // two timelines' groups are strips, or is the one zoomed.
    cx.dispatch_action(actions::SplitDown);
    draw(cx);
    if zoom {
        cx.dispatch_action(actions::ToggleZoom);
    } else {
        workspace.update_in(cx, |ws, window, cx| {
            for (group, _) in shown {
                ws.edit(window, cx, |l| l.collapse(group));
            }
        });
    }
    draw(cx);
    for account in 0..2 {
        feed_of(&workspace, cx, account, vec![messages(1..=5)]);
    }
    draw(cx);
    cx.executor().advance_clock(Duration::from_secs(10));
    cx.run_until_parked();
    for (_, panel) in shown {
        let on = cx.update(|_, cx| workspace.read(cx).lists.screen_of(panel));
        assert_eq!(on, None, "a hidden group draws no rows");
    }
    assert_eq!(
        pages.iter().map(asked).sum::<usize>(),
        0,
        "nothing drawn, nothing asked"
    );

    if zoom {
        cx.dispatch_action(actions::ToggleZoom);
    } else {
        workspace.update_in(cx, |ws, window, cx| {
            for (group, _) in shown {
                ws.edit(window, cx, |l| l.restore(group));
            }
        });
    }
    draw(cx);
    for (_, panel) in shown {
        assert_eq!(screen(&workspace, cx, panel), (0, 5), "drawn again");
    }
    assert_eq!(
        pages.iter().map(asked).sum::<usize>(),
        0,
        "the first account waits its own gap too"
    );
    let mut went: [Option<u64>; 2] = [None, None];
    for ms in 1..=10_001_u64 {
        cx.executor().advance_clock(Duration::from_millis(1));
        cx.run_until_parked();
        for (at, p) in went.iter_mut().zip(&pages) {
            if at.is_none() && asked(p) == 1 {
                *at = Some(ms);
            }
        }
        if went.iter().all(Option::is_some) {
            break;
        }
    }
    let [Some(a), Some(b)] = went else {
        panic!("both accounts asked within ten seconds: {went:?}");
    };
    assert_ne!(a, b, "never at the same moment");
    let (early, late) = (a.min(b), a.max(b));
    assert!((1..=5_000).contains(&early), "the first gap: {early} ms");
    // D11: one to five seconds between the two accounts' requests.
    assert!(
        (1_000..=5_000).contains(&(late - early)),
        "the second gap: {} ms",
        late - early
    );
    assert_eq!(
        pages.iter().map(asked).sum::<usize>(),
        2,
        "one request each"
    );
}

/// TL-18 and reading 44 (the re-audit's A-4): `j` pressed in the frame
/// after a batch, before the list is laid out with the batch's rows, waits
/// for that layout and selects the oldest row on screen, the row that
/// stood at the top of the view before three rows were put in front of
/// it; not the newest row, and not the row now at the old place.
#[gpui::test]
fn j_in_the_frame_after_a_batch_selects_the_oldest_row_on_screen(cx: &mut TestAppContext) {
    let (workspace, cx, panel, _pages, _opened) = paging_timeline(cx, 1..=100);
    scroll_to(&workspace, cx, panel, 40);
    assert_eq!(screen(&workspace, cx, panel).0, 40, "message 41 at the top");

    workspace.update(cx, |ws, cx| {
        let diffs = (1001..=1003)
            .map(|k| VectorDiff::PushFront {
                value: message_row(k, false),
            })
            .collect();
        let batch = ws
            .accounts
            .get_mut(0)
            .map(|m| m.apply_timeline(RoomKey(1), diffs, &[]));
        if let Some(batch) = batch {
            ws.timeline_batch(0, RoomKey(1), &batch, cx);
        }
        ws.move_row(Move::Next, cx);
        let selected = ws.timeline_ui.get(&panel).and_then(|u| u.selected);
        assert_eq!(selected, None, "j waits for the layout");
    });
    cx.run_until_parked();
    assert_eq!(screen(&workspace, cx, panel).0, 43);
    assert_eq!(
        selected_and_items(&workspace, cx, panel).0,
        Some(41),
        "the oldest row on screen"
    );
}

/// Reading 43 (the re-audit's A-3): a row that holds focus is drawn by the
/// list though it stands off screen, and is not one of the rows on screen.
/// A move that steps the watch then reads the screen at the list's end,
/// far from the start, and asks nothing; counted, the focused oldest row
/// would have asked.
#[gpui::test]
fn a_focused_row_scrolled_off_screen_is_not_counted(cx: &mut TestAppContext) {
    let (workspace, cx, panel, pages, _opened) = paging_timeline(cx, 1..=100);
    let (top, end) = screen(&workspace, cx, panel);
    assert!(top >= 10, "the list's end is far from the start: {top}");
    let list = cx.update(|_, cx| workspace.read(cx).lists.list(panel).cloned());
    let list = list.expect("the panel's list");
    cx.update(|window, cx| {
        let handle = cx.focus_handle();
        list.splice_focusable(0..1, [Some(handle.clone())]);
        window.focus(&handle, cx);
    });
    draw(cx);
    let prepainted = cx.update(|_, cx| workspace.read(cx).lists.prepainted(panel));
    assert!(
        prepainted.contains(&0),
        "the list draws the focused oldest row: {prepainted:?}"
    );
    assert_eq!(
        screen(&workspace, cx, panel),
        (top, end),
        "but not on screen"
    );

    workspace.update(cx, |ws, cx| ws.move_row(Move::Newest, cx));
    cx.run_until_parked();
    assert_eq!(asked(&pages), 0, "the move reads the screen at the end");
}

/// The paging keys (TL-15 to TL-17): with nothing selected the first press
/// selects on screen, as `j` and `k` do; then `ctrl-d` and `ctrl-u` move
/// half as many rows as stand on screen, `pagedown` and `pageup` all of
/// them, and none wraps.
#[gpui::test]
fn the_paging_keys_move_by_what_is_on_screen(cx: &mut TestAppContext) {
    let (workspace, cx, panel, _pages, _opened) = paging_timeline(cx, 1..=200);
    cx.simulate_keystrokes("escape");
    // Presses `key` with row `from` in the middle of the screen, and gives
    // how many rows the selection moved, with the rows on screen.
    let mut moved = |key: &str, from: u64| {
        let key_row = usize::try_from(from).expect("small") - 1;
        workspace.update(cx, |ws, cx| {
            let at = ws.layout.focused_panel();
            assert!(ws.select_key(at, RowKey(from), cx));
        });
        scroll_to(&workspace, cx, panel, key_row - 2);
        let (first, end) = screen(&workspace, cx, panel);
        assert!((first..end).contains(&key_row));
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        let to = selected_and_items(&workspace, cx, panel).0.expect("a row");
        (to.cast_signed() - from.cast_signed(), end - first)
    };
    for (key, whole, sign) in [
        ("ctrl-d", false, 1),
        ("ctrl-u", false, -1),
        ("pagedown", true, 1),
        ("pageup", true, -1),
    ] {
        let (by, on_screen) = moved(key, 100);
        let rows = if whole { on_screen } else { on_screen / 2 };
        assert!(rows > 1, "the screen holds a few rows: {on_screen}");
        assert_eq!(by, sign * i64::try_from(rows).expect("small"), "{key}");
    }
    assert_eq!(moved("pageup", 3).0, -2, "stops at the oldest");
    assert_eq!(moved("pagedown", 199).0, 1, "stops at the newest");
}

/// A paging key pressed before the list was laid out with new rows waits
/// for that layout, as `j` does (reading 44), and a key after it waits
/// behind it.
#[gpui::test]
fn a_paging_key_waits_for_the_layout(cx: &mut TestAppContext) {
    let (workspace, cx, panel, _pages, _opened) = paging_timeline(cx, 1..=100);
    scroll_to(&workspace, cx, panel, 40);
    workspace.update(cx, |ws, cx| {
        let batch = ws.accounts.get_mut(0).map(|m| {
            let value = message_row(1001, false);
            m.apply_timeline(RoomKey(1), vec![VectorDiff::PushFront { value }], &[])
        });
        if let Some(batch) = batch {
            ws.timeline_batch(0, RoomKey(1), &batch, cx);
        }
        ws.move_row(PageMove::Down, cx);
        ws.move_row(Move::Next, cx);
        let selected = ws.timeline_ui.get(&panel).and_then(|u| u.selected);
        assert_eq!(selected, None, "both wait");
    });
    cx.run_until_parked();
    assert_eq!(
        selected_and_items(&workspace, cx, panel).0,
        Some(42),
        "the oldest row on screen, then the one after it"
    );
}
