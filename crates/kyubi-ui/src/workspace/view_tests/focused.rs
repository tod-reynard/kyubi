// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the event panel (`focused.rs`, D68), with a fake actor
//! that records the focus commands it is sent and holds each request for
//! older rows: the "in thread" link to a root the timeline has not loaded
//! opens the panel; opening the same target again focuses the panel and
//! asks nothing unless it failed, and closing the panel closes the actor's
//! timeline; the rows carry the key pool's marks into the snapshot, go to
//! the panel's list through the core's calls, and older rows are asked for
//! when the core's `PageWatch` says so, one request at a time.

use std::sync::{Arc, Mutex};

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, PageAnswer};
use kyubi_matrix::account::changes::What;
use kyubi_matrix::account::focused::{FocusCommand, FocusEvent, FocusTarget};
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowKey, RowPool, RowThread, TimelineRow};
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::storage::AcctId;

use super::super::{PanelKind, Workspace};
use super::{change, feed, message_row, workspace};
use crate::snapshot::ModelSnap;

/// How a fake actor answers one request for older rows.
type Answer = Box<dyn FnOnce(PageAnswer) + Send>;

/// What a fake actor heard of focused timelines, written out: `open f`,
/// `close f`, `page f`; and the requests for older rows it holds.
#[derive(Default)]
struct Heard {
    said: Vec<String>,
    opened: Vec<(RoomKey, FocusTarget, u64)>,
    pages: Vec<Answer>,
}

/// An actor that records the focus commands it is sent and holds every
/// request for older rows for the test to answer.
struct Focusing {
    acct: AcctId,
    heard: Arc<Mutex<Heard>>,
}

impl AccountHandle for Focusing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let Command::Focus(command) = command else {
            return Ok(());
        };
        if let Ok(mut heard) = self.heard.lock() {
            match command {
                FocusCommand::Open {
                    room,
                    target,
                    focus,
                } => {
                    heard.said.push(format!("open {focus}"));
                    heard.opened.push((room, target, focus));
                }
                FocusCommand::Close { focus } => heard.said.push(format!("close {focus}")),
                FocusCommand::Paginate { focus, done } => {
                    heard.said.push(format!("page {focus}"));
                    heard.pages.push(Box::new(move |answer| {
                        let _answered = done.send(answer);
                    }));
                }
            }
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A workspace with one account of a [`Focusing`] actor and room 1's
/// timeline open and focused with message rows 6 and 7, and what its
/// actor hears.
fn setup(
    cx: &mut TestAppContext,
) -> (
    Entity<Workspace>,
    &mut VisualTestContext,
    Arc<Mutex<Heard>>,
    AcctId,
) {
    let heard = Arc::new(Mutex::new(Heard::default()));
    let acct = AcctId::new_random();
    let handle: Arc<dyn AccountHandle> = Arc::new(Focusing {
        acct,
        heard: Arc::clone(&heard),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    (workspace, cx, heard, acct)
}

/// What the actor heard, written out, since the last call.
fn said(heard: &Arc<Mutex<Heard>>) -> Vec<String> {
    heard
        .lock()
        .map_or_else(|_| Vec::new(), |mut h| std::mem::take(&mut h.said))
}

/// The focus number the actor was last asked to open.
fn last_focus(heard: &Arc<Mutex<Heard>>) -> Option<(RoomKey, FocusTarget, u64)> {
    heard.lock().ok().and_then(|h| h.opened.last().copied())
}

/// The focused panel's event panel model: where it was opened from, its
/// state, its row keys and its target.
fn event_model(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<(&'static str, &'static str, Vec<u64>, Option<u64>)> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Event {
                opened_from,
                state,
                rows,
                target,
                ..
            }) => Some((
                opened_from,
                state,
                rows.iter().map(|r| r.key).collect(),
                target,
            )),
            _ => None,
        }
    })
}

/// A day divider's row with `key`, which the panel's list holds but draws
/// without height, and the snapshot leaves out.
fn divider(key: u64) -> TimelineRow {
    let mut row = message_row(key, false);
    row.content = RowContent::Virtual(kyubi_matrix::account::rows::Divider::ReadMarker);
    row
}

/// The "in thread" link (`timeline::SelectThreadRoot`) of a reply whose
/// root the timeline has not loaded opens the root in an event panel from
/// the timeline (D68): the actor is asked for the focused timeline of the
/// thread, the event panel is focused, the timeline panel stays with its
/// selection, and the panel's model says it was opened from a thread.
#[gpui::test]
fn the_in_thread_link_opens_an_unloaded_root_in_an_event_panel(cx: &mut TestAppContext) {
    let (workspace, cx, heard, _) = setup(cx);
    let timeline = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    let mut reply = message_row(6, false);
    reply.thread = Some(RowThread::Reply {
        thread: ThreadKey(5),
    });
    feed(
        &workspace,
        cx,
        vec![VectorDiff::Reset {
            values: [reply, message_row(7, false)].into_iter().collect(),
        }],
    );
    let selected = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            workspace
                .read(cx)
                .timeline_ui
                .get(&timeline.raw())
                .and_then(|u| u.selected)
        })
    };
    cx.dispatch_action(crate::accounts::SelectRow { row: 7 });
    cx.run_until_parked();
    let before = selected(&workspace, cx);
    assert_eq!(before, Some(RowKey(7)), "row 7 selected in the timeline");
    said(&heard);

    cx.dispatch_action(crate::accounts::SelectThreadRoot { row: Some(6) });
    cx.run_until_parked();
    let (room, target, focus) = last_focus(&heard).expect("a focused timeline asked for");
    assert_eq!(
        (room, target),
        (RoomKey(1), FocusTarget::Thread(ThreadKey(5)))
    );
    assert_eq!(said(&heard), [format!("open {focus}")], "asked once");
    let opened = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        (
            ws.panel_kind(ws.layout.focused_panel()),
            ws.layout.panels().contains(&timeline),
        )
    });
    assert_eq!(
        opened,
        (PanelKind::Event(0, RoomKey(1), focus), true),
        "the event panel is focused and the timeline panel stays"
    );
    assert_eq!(
        selected(&workspace, cx),
        before,
        "the timeline keeps its selection"
    );

    workspace.update(cx, |ws, _| {
        ws.show_focused_rows(
            focus,
            0,
            vec![divider(49), message_row(50, false), message_row(51, false)],
            Some(RowKey(51)),
        );
    });
    assert_eq!(
        event_model(&workspace, cx),
        Some(("thread", "shown", vec![50, 51], Some(51))),
        "the root and its context, the divider left out"
    );

    // D709: a message that came in late is marked here too.
    let times = [50, 51].map(|key| {
        let mut row = message_row(key, false);
        row.time = Some(1_766_000_000_000 + key);
        row
    });
    workspace.update(cx, |ws, _| {
        ws.show_focused_rows(focus, 0, times.to_vec(), Some(RowKey(51)));
    });
    super::row_notes::an_hour_late(&workspace, cx, 51, 1_766_000_000_000);
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    let late = |cx: &mut VisualTestContext, key: u64| {
        let selector = format!("row-{}-{key}-late", panel.raw());
        cx.debug_bounds(selector.leak()).is_some()
    };
    assert!(late(cx, 51) && !late(cx, 50));
}

/// Opening a target an event panel shows already focuses that panel and
/// asks the actor nothing; once the actor answered that it failed, the
/// same open asks again, under the same number. Closing the panel has the
/// actor close the focused timeline.
#[gpui::test]
fn reopening_focuses_the_panel_and_asks_again_only_after_a_failure(cx: &mut TestAppContext) {
    let (workspace, cx, heard, _) = setup(cx);
    let timeline = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    let target = FocusTarget::Pinned(RowKey(901));
    let open = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_focused(timeline, 0, RoomKey(1), target, window, cx);
        });
        cx.run_until_parked();
    };
    let shown = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            (ws.layout.panels().len(), ws.layout.focused_panel())
        })
    };
    said(&heard);

    open(&workspace, cx);
    let (_, _, focus) = last_focus(&heard).expect("asked for");
    let first = shown(&workspace, cx);
    assert_eq!(said(&heard), [format!("open {focus}")]);

    // The same target opens again from the timeline panel.
    open(&workspace, cx);
    assert_eq!(said(&heard), Vec::<String>::new(), "nothing asked again");
    assert_eq!(
        shown(&workspace, cx),
        first,
        "the same panel, focused, and no other"
    );

    workspace.update(cx, |ws, _| {
        ws.focused.apply(0, FocusEvent::Failed { focus });
    });
    assert_eq!(event_model(&workspace, cx).map(|m| m.1), Some("failed"));
    open(&workspace, cx);
    assert_eq!(
        said(&heard),
        [format!("open {focus}")],
        "a failed one again"
    );
    assert_eq!(event_model(&workspace, cx).map(|m| m.1), Some("loading"));

    let event_panel = first.1;
    workspace.update_in(cx, |ws, window, cx| {
        ws.edit(window, cx, |l| l.close(event_panel));
    });
    cx.run_until_parked();
    assert_eq!(said(&heard), [format!("close {focus}")]);
}

/// The event panel's rows carry the key pool's marks (D46) into the
/// snapshot, go to its list through the core's calls, and older rows are
/// asked for when the watch says so (TL-11 to TL-13): the focused event
/// among the first rows asks once, a change while the request is out asks
/// nothing more, and once the answer says the start is reached nothing is
/// asked again. A diff that does not fit has the timeline asked for again.
#[gpui::test]
fn the_rows_carry_pool_marks_and_page_through_the_watch(cx: &mut TestAppContext) {
    let (workspace, cx, heard, acct) = setup(cx);
    let timeline = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_focused(
            timeline,
            0,
            RoomKey(1),
            FocusTarget::Pinned(RowKey(901)),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    let (_, _, focus) = last_focus(&heard).expect("asked for");
    said(&heard);

    let mut pooled = message_row(51, false);
    pooled.pool = Some(RowPool::Shown {
        by: acct,
        room: RoomKey(1),
        shield: kyubi_matrix::account::rows::Shield::None,
    });
    let mut hidden = message_row(52, false);
    hidden.content = RowContent::Undecryptable;
    hidden.pool = Some(RowPool::Hidden { by: acct });
    // Read before the panel is drawn: a list whose rows do not fill the
    // window moves its top up when laid out (gpui's `list.rs`).
    let top = workspace.update(cx, |ws, cx| {
        ws.show_focused_rows(
            focus,
            0,
            vec![message_row(50, false), pooled, hidden],
            Some(RowKey(51)),
        );
        cx.notify();
        ws.focused
            .list_of(focus)
            .map(|l| l.logical_scroll_top().item_ix)
    });
    assert_eq!(top, Some(1), "the panel opens at the event's row");
    cx.run_until_parked();
    let marks = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Event { rows, .. }) => rows
                .iter()
                .map(|r| (r.key, r.pool.as_ref().map(|p| p.state)))
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        }
    });
    assert_eq!(
        marks,
        [(50, None), (51, Some("shown")), (52, Some("hidden"))],
        "the pool's marks, as on a timeline panel"
    );
    let items = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            workspace
                .read(cx)
                .focused
                .list_of(focus)
                .map(gpui::ListState::item_count)
        })
    };
    assert_eq!(items(&workspace, cx), Some(3));
    assert_eq!(
        said(&heard),
        [format!("page {focus}")],
        "the event stands among the first rows: older rows asked for"
    );

    workspace.update(cx, |ws, cx| {
        ws.change_focused_rows(
            focus,
            0,
            vec![VectorDiff::PushFront {
                value: message_row(49, false),
            }],
        );
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(items(&workspace, cx), Some(4), "the older row, listed");
    assert_eq!(
        event_model(&workspace, cx).map(|m| m.2),
        Some(vec![49, 50, 51, 52])
    );
    assert_eq!(said(&heard), Vec::<String>::new(), "one request at a time");

    let answer = heard.lock().ok().and_then(|mut h| h.pages.pop());
    if let Some(answer) = answer {
        answer(PageAnswer::Loaded {
            reached_start: true,
        });
    }
    cx.run_until_parked();
    workspace.update(cx, |ws, cx| {
        ws.change_focused_rows(
            focus,
            0,
            vec![VectorDiff::PushFront {
                value: message_row(48, false),
            }],
        );
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(said(&heard), Vec::<String>::new(), "the start is reached");

    workspace.update(cx, |ws, cx| {
        ws.change_focused_rows(focus, 0, vec![VectorDiff::Remove { index: 40 }]);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(
        said(&heard),
        [format!("open {focus}")],
        "a diff that did not fit: the timeline asked for again"
    );
    assert_eq!(items(&workspace, cx), Some(5), "the list left as it was");
}

/// Older rows that come to rows that fit the panel go above what it shows:
/// it stays there and does not go on asking until the room's first row
/// (B521).
#[gpui::test]
fn older_rows_do_not_move_a_panel_its_rows_fit(cx: &mut TestAppContext) {
    let (workspace, cx, heard, _acct) = setup(cx);
    let timeline = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    workspace.update_in(cx, |ws, window, cx| {
        let target = FocusTarget::Link(3);
        ws.open_focused(timeline, 0, RoomKey(1), target, window, cx);
    });
    cx.run_until_parked();
    let (_, _, focus) = last_focus(&heard).expect("asked for");
    said(&heard);
    let rows = |keys: std::ops::Range<u64>| keys.map(|k| message_row(k, false));
    workspace.update(cx, |ws, cx| {
        let around = [divider(1)].into_iter().chain(rows(500..505)).collect();
        ws.show_focused_rows(focus, 0, around, Some(RowKey(502)));
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(said(&heard), [format!("page {focus}")]);

    workspace.update(cx, |ws, cx| {
        let page = rows(460..500).rev();
        let diffs = page.map(|value| VectorDiff::Insert { index: 1, value });
        ws.change_focused_rows(focus, 0, diffs.collect());
        cx.notify();
    });
    let answer = heard.lock().ok().and_then(|mut h| h.pages.pop());
    answer.expect("a request")(PageAnswer::Loaded {
        reached_start: false,
    });
    cx.run_until_parked();
    let shown = cx.update(|_, cx| {
        let list = workspace.read(cx).focused.list_of(focus);
        list.map(|list| list.logical_scroll_top().item_ix)
    });
    assert!(shown.is_some_and(|top| top > 0), "not at the oldest row");
    let bounds = cx.update(|_, cx| {
        let list = workspace.read(cx).focused.list_of(focus);
        list.is_some_and(|list| list.bounds_for_item(43).is_some())
    });
    assert!(bounds, "the message is still drawn");
    assert_eq!(said(&heard), Vec::<String>::new(), "nothing more is asked");
}

/// The event panel's selection moves as a timeline panel's does (D25):
/// `event::SelectPrevRow` and `SelectNextRow` step over a row that draws
/// nothing and over a membership row, and rest on a row the panel draws
/// as its stub, `SelectNewestRow` and `SelectOldestRow` go to the ends, and
/// the move to the oldest rows steps the core's watch with the selected
/// row's place, which asks for older rows as a scroll there does (TL-11).
#[gpui::test]
fn the_keys_move_the_selection_and_page_through_the_watch(cx: &mut TestAppContext) {
    use super::super::event_panel_actions as event;

    let (workspace, cx, heard, _acct) = setup(cx);
    let timeline = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_focused(
            timeline,
            0,
            RoomKey(1),
            FocusTarget::Pinned(RowKey(901)),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    let (_, _, focus) = last_focus(&heard).expect("asked for");
    // Thirty rows, the event at place 25, a day divider before it, a
    // deleted message and an unknown state event after it: far enough from
    // the start that the selection asks for nothing.
    let rows = (100..130)
        .map(|k| match k {
            124 => divider(k),
            127 => {
                let mut row = message_row(k, false);
                row.content = RowContent::Other;
                row
            }
            128 => {
                let mut row = message_row(k, false);
                row.content = change("org.example.state", What::Other);
                row
            }
            _ => message_row(k, false),
        })
        .collect();
    workspace.update(cx, |ws, cx| {
        ws.show_focused_rows(focus, 0, rows, Some(RowKey(125)));
        cx.notify();
    });
    cx.run_until_parked();
    // Whatever the first layout put on screen, the watch is left with no
    // request outstanding and the start not reached.
    said(&heard);
    let answers: Vec<Answer> = heard
        .lock()
        .map_or_else(|_| Vec::new(), |mut h| std::mem::take(&mut h.pages));
    for answer in answers {
        answer(PageAnswer::Loaded {
            reached_start: false,
        });
    }
    cx.run_until_parked();
    let selected = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Event { selected, .. }) => selected,
                _ => None,
            }
        })
    };
    assert_eq!(selected(&workspace, cx), Some(125), "the event, at first");

    cx.dispatch_action(event::SelectNextRow);
    assert_eq!(selected(&workspace, cx), Some(126));
    cx.dispatch_action(event::SelectPrevRow);
    cx.dispatch_action(event::SelectPrevRow);
    assert_eq!(
        selected(&workspace, cx),
        Some(123),
        "the divider draws nothing, so the selection does not rest on it"
    );
    cx.dispatch_action(event::SelectNewestRow);
    assert_eq!(selected(&workspace, cx), Some(129));
    cx.dispatch_action(event::SelectNextRow);
    assert_eq!(selected(&workspace, cx), Some(129), "no wrap at the newest");
    cx.dispatch_action(event::SelectPrevRow);
    assert_eq!(
        selected(&workspace, cx),
        Some(128),
        "the unknown state event, which is a line of its own"
    );
    cx.dispatch_action(event::SelectPrevRow);
    assert_eq!(
        selected(&workspace, cx),
        Some(126),
        "the deleted message is not selected, as on a timeline panel"
    );
    assert_eq!(said(&heard), Vec::<String>::new(), "nothing near the start");

    // The paging keys go by what is on screen, and none wraps (TL-16).
    cx.dispatch_action(event::PageDown);
    assert_eq!(selected(&workspace, cx), Some(129));
    cx.dispatch_action(event::HalfPageUp);
    let half = selected(&workspace, cx).expect("a row");
    assert!(half < 129, "up: {half}");
    cx.dispatch_action(event::HalfPageDown);
    assert_eq!(selected(&workspace, cx), Some(129));
    said(&heard);

    cx.dispatch_action(event::SelectOldestRow);
    assert_eq!(selected(&workspace, cx), Some(100));
    assert_eq!(
        said(&heard),
        [format!("page {focus}")],
        "the oldest row stands at the start: older rows asked for"
    );
    cx.dispatch_action(event::SelectPrevRow);
    assert_eq!(selected(&workspace, cx), Some(100), "no wrap at the oldest");
    assert_eq!(said(&heard), Vec::<String>::new(), "one request at a time");

    // With motion the list slides to where it goes without (D1040).
    let mut newest = |less: bool| {
        cx.update(|_, cx| crate::os_window::pretend_less_motion(true, cx));
        cx.dispatch_action(event::SelectOldestRow);
        cx.update(|_, cx| crate::os_window::pretend_less_motion(less, cx));
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.dispatch_action(event::SelectNewestRow);
        let slid = super::smooth::frames(&workspace, cx);
        assert_eq!(slid > 5, !less, "{slid}");
        let list = workspace.read_with(cx, |ws, _| ws.focused.list_of(focus).cloned());
        list.expect("the panel's list")
            .scroll_px_offset_for_scrollbar()
    };
    let plain = newest(true);
    assert!(plain.y < gpui::px(-1.), "{plain:?}");
    assert_eq!(newest(false), plain);
}

/// The selection of an event panel stays where it is as rows come and go,
/// and goes to the nearest row left once its own is gone or draws nothing:
/// the next one, else the one before (TL-8 to TL-10; B479). The focused
/// event, which is selected until the user moves, is no exception.
#[gpui::test]
fn the_selection_goes_to_the_nearest_row_left(cx: &mut TestAppContext) {
    use super::super::event_panel_actions as event;

    let (workspace, cx, heard, _acct) = setup(cx);
    let timeline = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    workspace.update_in(cx, |ws, window, cx| {
        let target = FocusTarget::Pinned(RowKey(901));
        ws.open_focused(timeline, 0, RoomKey(1), target, window, cx);
    });
    cx.run_until_parked();
    let (_, _, focus) = last_focus(&heard).expect("asked for");
    workspace.update(cx, |ws, cx| {
        let rows = (100..110).map(|k| message_row(k, false)).collect();
        ws.show_focused_rows(focus, 0, rows, Some(RowKey(105)));
        cx.notify();
    });
    cx.run_until_parked();
    let after = |cx: &mut VisualTestContext, diff: VectorDiff<TimelineRow>| {
        workspace.update(cx, |ws, cx| {
            ws.change_focused_rows(focus, 0, vec![diff]);
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|_, cx| workspace.read(cx).focused.selected(focus).map(|k| k.0))
    };
    let front = VectorDiff::PushFront {
        value: message_row(99, false),
    };
    assert_eq!(after(cx, front), Some(105), "older rows came");
    assert_eq!(
        after(cx, VectorDiff::Remove { index: 6 }),
        Some(106),
        "the focused event went"
    );
    let redacted = TimelineRow {
        content: RowContent::Other,
        ..message_row(106, false)
    };
    let index = 6;
    let value = redacted;
    assert_eq!(
        after(cx, VectorDiff::Set { index, value }),
        Some(107),
        "it draws nothing now"
    );
    assert_eq!(
        after(cx, VectorDiff::Truncate { length: 6 }),
        Some(104),
        "none is left after it"
    );
    cx.dispatch_action(event::SelectPrevRow);
    cx.run_until_parked();
    let at = cx.update(|_, cx| workspace.read(cx).focused.selected(focus));
    assert_eq!(at, Some(RowKey(103)), "k goes on from there");
}
