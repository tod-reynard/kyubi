// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of a thread panel that asks for its thread's older messages
//! (`thread_paging.rs`, B616). The expected answers come from the design's
//! text ("within 10 items of the oldest loaded item", TL-11 to TL-13).

use std::sync::{Arc, Mutex};

use eyeball_im::VectorDiff;
use gpui::{Entity, ListOffset, TestAppContext, VisualTestContext, px};
use kyubi_core::layout::OpenKind;
use kyubi_feature_api::host::HostRequest;
use kyubi_matrix::account::actor::{AccountHandle, PageAnswer};
use kyubi_matrix::account::rows::{RoomKey, TimelineRow};
use kyubi_matrix::account::threads::{ThreadEvent, ThreadKey};
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::{PageHolding, Pages, message_row, workspace};

const LOADED: PageAnswer = PageAnswer::Loaded {
    reached_start: false,
};
const START: PageAnswer = PageAnswer::Loaded {
    reached_start: true,
};

/// Hands thread 7 of room 1 `diffs`, as the window's drain does, and draws.
fn feed(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    diffs: Vec<VectorDiff<TimelineRow>>,
) {
    workspace.update(cx, |ws, cx| {
        let event = ThreadEvent::Timeline {
            room: RoomKey(1),
            thread: ThreadKey(7),
            diffs,
        };
        ws.threads.apply(0, event);
        ws.data_revision += 1;
        cx.notify();
    });
    cx.run_until_parked();
}

/// A page of older rows, `keys` in their order, as the SDK sends one: each
/// put in at the front.
fn older(keys: std::ops::Range<u64>) -> Vec<VectorDiff<TimelineRow>> {
    keys.rev()
        .map(|k| VectorDiff::PushFront {
            value: message_row(k, false),
        })
        .collect()
}

/// A workspace whose focused panel shows thread 7 of room 1 with the
/// messages `keys`; gives the panel's number and the requests for pages.
fn thread_of(
    cx: &mut TestAppContext,
    keys: std::ops::Range<u64>,
) -> (Entity<Workspace>, &mut VisualTestContext, u64, Pages) {
    let pages = Pages::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(PageHolding {
        acct: AcctId::new_random(),
        pages: Arc::clone(&pages),
        opened: Arc::new(Mutex::new(0)),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    let values = keys.map(|k| message_row(k, false)).collect();
    feed(&workspace, cx, vec![VectorDiff::Reset { values }]);
    (workspace, cx, panel, pages)
}

/// How many requests for older messages wait unanswered.
fn asked(pages: &Pages) -> usize {
    pages.lock().map_or(0, |p| p.len())
}

/// Answers the latest request for older messages with `outcome`.
fn answer(cx: &mut VisualTestContext, pages: &Pages, outcome: PageAnswer) {
    let pending = pages.lock().ok().and_then(|mut p| p.pop());
    let (room, reply) = pending.expect("a request waits");
    assert_eq!(room, RoomKey(1));
    reply(outcome);
    cx.run_until_parked();
}

/// Scrolls the panel's list so that row `item_ix` stands at the top.
fn scroll_to(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    panel: u64,
    item_ix: usize,
) {
    workspace.update(cx, |ws, cx| {
        if let Some(list) = ws.threads.list_of(panel) {
            list.scroll_to(ListOffset {
                item_ix,
                offset_in_item: px(0.),
            });
        }
        cx.notify();
    });
    cx.run_until_parked();
}

/// The key of the message at the top of the panel's list.
fn top(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, panel: u64) -> Option<u64> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let at = ws.threads.list_of(panel)?.logical_scroll_top().item_ix;
        let rows = ws.threads.rows(0, RoomKey(1), ThreadKey(7))?;
        rows.get(at).map(|row| row.key.0)
    })
}

/// A long thread asks for nothing at its newest message, and for one page
/// once it is scrolled near its oldest loaded one. The page's messages come
/// in above what the panel shows, which stays; near the new start it asks
/// again, and never once the thread's start is reached.
#[gpui::test]
fn a_thread_scrolled_to_its_start_loads_older_messages(cx: &mut TestAppContext) {
    let (workspace, cx, panel, pages) = thread_of(cx, 201..301);
    assert_eq!(asked(&pages), 0, "a hundred messages: far from the start");

    scroll_to(&workspace, cx, panel, 3);
    assert_eq!(asked(&pages), 1, "three messages above the first shown");
    scroll_to(&workspace, cx, panel, 2);
    assert_eq!(asked(&pages), 1, "one request at a time");

    feed(&workspace, cx, older(181..201));
    answer(cx, &pages, LOADED);
    assert_eq!(top(&workspace, cx, panel), Some(203), "the view stays");
    assert_eq!(asked(&pages), 0, "twenty more messages above it");

    scroll_to(&workspace, cx, panel, 0);
    assert_eq!(asked(&pages), 1, "near the new start");
    feed(&workspace, cx, older(180..181));
    answer(cx, &pages, START);
    scroll_to(&workspace, cx, panel, 0);
    assert_eq!(top(&workspace, cx, panel), Some(180));
    assert_eq!(asked(&pages), 0, "nothing older than the start");
}

/// A request that failed is not asked again by itself, and a press that
/// moves the selection near the start asks again at once (TL-12).
#[gpui::test]
fn a_press_near_the_start_asks_again_after_a_failure(cx: &mut TestAppContext) {
    let (workspace, cx, panel, pages) = thread_of(cx, 1..4);
    assert_eq!(asked(&pages), 1, "three messages that fit the panel");
    answer(cx, &pages, PageAnswer::Failed);
    workspace.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(asked(&pages), 0, "a failure asks for nothing by itself");

    workspace
        .update_in(cx, |ws, window, cx| {
            ws.host_request(HostRequest::SelectPrevThread, panel, window, cx)
        })
        .expect("a message is selected");
    assert_eq!(asked(&pages), 1, "the press asks");
}

/// A page that brought nothing is followed by the next one, as long as the
/// thread's start is not reached (TL-19).
#[gpui::test]
fn a_page_without_messages_is_followed_by_the_next(cx: &mut TestAppContext) {
    let (_workspace, cx, _panel, pages) = thread_of(cx, 1..4);
    for _ in 0..3 {
        assert_eq!(asked(&pages), 1);
        answer(cx, &pages, LOADED);
    }
    answer(cx, &pages, START);
    assert_eq!(asked(&pages), 0);
}

/// The answer to a request of a thread that was closed meanwhile reaches
/// nothing: opened again, the thread asks for itself.
#[gpui::test]
fn a_late_answer_does_not_reach_the_thread_opened_again(cx: &mut TestAppContext) {
    let (workspace, cx, panel, pages) = thread_of(cx, 1..4);
    let late = pages.lock().ok().and_then(|mut p| p.pop());
    let (_room, late) = late.expect("a request waits");
    workspace.update_in(cx, |ws, window, cx| {
        let shown = ws.layout.panels().into_iter().find(|p| p.raw() == panel);
        let shown = shown.expect("the thread's panel");
        ws.edit(window, cx, |layout| layout.close(shown));
    });
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    cx.run_until_parked();
    let values = (1..4).map(|k| message_row(k, false)).collect();
    feed(&workspace, cx, vec![VectorDiff::Reset { values }]);
    assert_eq!(asked(&pages), 1, "it asks for itself");
    late(START);
    cx.run_until_parked();
    answer(cx, &pages, LOADED);
    assert_eq!(asked(&pages), 1, "the late answer did not end its paging");
}

/// The start reached by a request made before the thread's messages were
/// replaced is not the start of the new ones (TL-13).
#[gpui::test]
fn an_answer_from_before_a_replacement_does_not_end_the_paging(cx: &mut TestAppContext) {
    let (workspace, cx, _panel, pages) = thread_of(cx, 1..4);
    assert_eq!(asked(&pages), 1);
    let values = (5..8).map(|k| message_row(k, false)).collect();
    feed(&workspace, cx, vec![VectorDiff::Reset { values }]);
    answer(cx, &pages, START);
    workspace.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(asked(&pages), 1, "asked again for the new messages");
}

/// Messages taken out and put in again around older ones leave the panel
/// where it was: the SDK does so when a page overlaps what it holds.
#[gpui::test]
fn a_page_that_overlaps_keeps_the_place(cx: &mut TestAppContext) {
    let (workspace, cx, panel, _pages) = thread_of(cx, 51..101);
    scroll_to(&workspace, cx, panel, 20);
    let mut diffs = Vec::new();
    diffs.extend((0..50).map(|_| VectorDiff::Remove { index: 0 }));
    diffs.extend((0..).zip(1..101).map(|(index, key)| VectorDiff::Insert {
        index,
        value: message_row(key, false),
    }));
    feed(&workspace, cx, diffs);
    assert_eq!(top(&workspace, cx, panel), Some(71));
}

/// Messages replaced as a whole, as when a thread is opened again, leave a
/// panel that was scrolled up at the message it showed, where that is still
/// loaded. It asks for older ones again although the start had been reached
/// before.
#[gpui::test]
fn replaced_messages_keep_the_place_and_page_again(cx: &mut TestAppContext) {
    let (workspace, cx, panel, pages) = thread_of(cx, 1..101);
    scroll_to(&workspace, cx, panel, 0);
    answer(cx, &pages, START);
    scroll_to(&workspace, cx, panel, 40);
    assert_eq!(asked(&pages), 0);

    let values = (36..102).map(|k| message_row(k, false)).collect();
    feed(
        &workspace,
        cx,
        vec![VectorDiff::Clear, VectorDiff::Append { values }],
    );
    assert_eq!(top(&workspace, cx, panel), Some(41), "the view stays");
    assert_eq!(asked(&pages), 1, "five messages above it now");
}
