// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the people beside a room's rows: the avatars of those who
//! have read up to a row (D185, `row_readers.rs`), at its end, and the line
//! of those who type (D186, `typing.rs`), above the composer. Neither moves
//! anything else when it changes, and no label, snapshot or status line holds
//! a user ID.

use std::sync::Arc;

use eyeball_im::VectorDiff;
use gpui::{Bounds, Entity, Pixels, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountEvent, AccountState};
use kyubi_matrix::account::rows::{
    Divider, Person, Reaction, RoomKey, RowContent, RowKey, RowReader, SentAs, TimelineRow, UserKey,
};
use kyubi_matrix::account::threads::{ThreadEvent, ThreadKey};
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::super::people::tests::person;
use super::rich::Quiet;
use super::source::{reset, shown, status};
use super::{message_row, workspace};
use crate::accounts::ShowRowNotes;
use crate::snapshot::ModelSnap;

/// How far two drawn edges may stand apart: layout rounds each edge of a
/// box to a whole pixel.
const SNAP: f32 = 1.;

/// Reader `n`, who read at minute `n`. The first has no display name.
pub(super) fn reader(n: u64) -> RowReader {
    let name = (n != 1).then(|| format!("P{n}"));
    RowReader {
        person: person(n, name.as_deref(), &format!("@p{n}:example.org")),
        at: Some(1_766_000_000_000 + n * 60_000),
    }
}

/// Message `key`, with a time, read by `readers`.
fn row(key: u64, readers: &[u64]) -> TimelineRow {
    let mut row = message_row(key, false);
    row.time = Some(1_766_000_000_000);
    // Each by another person, so each has its head and its time (D264).
    row.sender = Some(UserKey(1000 + key));
    row.readers = readers.iter().map(|n| reader(*n)).collect();
    row
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

/// Where the last frame drew `selector`.
fn bounds(cx: &mut VisualTestContext, selector: String) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(selector.leak())
}

fn part(cx: &mut VisualTestContext, panel: u64, key: u64, what: &str) -> Option<Bounds<Pixels>> {
    bounds(cx, format!("row-{panel}-{key}-{what}"))
}

fn near(a: Pixels, b: Pixels) -> bool {
    (f32::from(a) - f32::from(b)).abs() <= SNAP
}

/// Hands room 1's timeline `rows` and draws them.
fn put(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, rows: Vec<TimelineRow>) {
    reset(workspace, cx, rows);
    workspace.update(cx, |_, cx| cx.notify());
    draw(cx);
}

/// D185, D1400: a row's readers stand at its end, under its time, the newest
/// flush with the time's right edge and each older one to its left, clear of
/// the text; up to three are avatars, and of more two are, after a count.
#[gpui::test]
fn the_readers_stand_at_the_right_edge(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, Vec::new());
    let rows = vec![row(1, &[]), row(2, &[2]), row(3, &[2, 4, 3]), {
        let mut long = row(4, &[2, 3, 4, 5, 6]);
        long.content = RowContent::Message {
            body: "a long message ".repeat(60),
            sent_as: SentAs::Text,
        };
        long
    }];
    for width in [1600., 560.] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(1400.)));
        put(&workspace, cx, rows.clone());
        for (key, faces, counted) in [(1, 0, false), (2, 1, false), (3, 3, false), (4, 2, true)] {
            let case = format!("{width} px wide, row {key}");
            let time = part(cx, panel, key, "time").expect("a time");
            let column = part(cx, panel, key, "readers-column").expect("a column on every row");
            assert!(near(column.right(), time.right()), "{case}: {column:?}");
            assert!(column.top() >= time.bottom(), "{case}: under the time");
            let mut right = time.right();
            for n in 0..faces {
                let face = part(cx, panel, key, &format!("reader-{n}")).expect("an avatar");
                if n == 0 {
                    assert!(near(face.right(), right), "{case}: flush right: {face:?}");
                } else {
                    assert!(face.right() < right, "{case}: avatar {n} is to the left");
                }
                assert!(near(face.size.width, face.size.height), "{case}: round");
                assert!(face.left() >= column.left(), "{case}: in the column");
                right = face.right();
            }
            assert_eq!(part(cx, panel, key, &format!("reader-{faces}")), None);
            let count = part(cx, panel, key, "readers-count");
            assert_eq!(count.is_some(), counted, "{case}: a count of the rest");
            if let Some(count) = count {
                assert!(count.left() >= column.left() - gpui::px(SNAP), "{case}");
            }
        }
    }
}

/// D1400, D1431: the readers of a message stand in the middle of the last
/// line of what it shows, its text's or its reactions', whatever lies above
/// it. The text has the whole width, and where its last line has no room for
/// them they stand under it, so they never lie over it. The same message
/// without readers is as high.
#[gpui::test]
fn the_readers_stand_on_the_last_line(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, Vec::new());
    let said = |key: u64, words: usize, readers: &[u64]| {
        let mut row = row(key, readers);
        row.content = RowContent::Message {
            body: "word ".repeat(words).trim_end().to_owned(),
            sent_as: SentAs::Text,
        };
        // Its mark follows the last word, and so shows where the text ends.
        row.edited = true;
        row
    };
    // From one line to several, and every length of a last line.
    let counts: Vec<usize> = [1, 9].into_iter().chain(60..84).collect();
    let with = |readers: &[u64]| -> Vec<TimelineRow> {
        let rows = (1..).zip(&counts);
        let mut rows: Vec<TimelineRow> = rows
            .map(|(key, words)| said(key, *words, readers))
            .collect();
        let mut reacted = said(90, 70, readers);
        reacted.reactions = vec![Reaction {
            key: "\u{1f44d}".to_owned(),
            count: 1,
            own: false,
            image: None,
            people: Vec::new(),
        }];
        rows.push(reacted);
        rows
    };
    let keys: Vec<u64> = (1..).take(counts.len()).chain([90]).collect();
    for width in [1000., 560.] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(6000.)));
        let frames = |cx: &mut VisualTestContext| -> Vec<Bounds<Pixels>> {
            let frames = keys.iter().map(|key| part(cx, panel, *key, "frame"));
            frames.map(|f| f.expect("the row is drawn")).collect()
        };
        put(&workspace, cx, with(&[]));
        let without = frames(cx);
        put(&workspace, cx, with(&[2, 3, 4, 5]));
        assert_eq!(frames(cx), without, "{width}: readers move nothing");
        let mut lines = std::collections::BTreeSet::new();
        let (mut beside, mut under) = (0, 0);
        for (key, frame) in keys.iter().zip(&without) {
            let case = format!("{width} px wide, row {key}");
            let column = part(cx, panel, *key, "readers-column").expect("the column");
            let readers = part(cx, panel, *key, "readers").expect("the readers");
            let edited = part(cx, panel, *key, "edited").expect("the mark");
            let last = if *key == 90 {
                part(cx, panel, 90, "reaction-0").expect("the reaction")
            } else {
                edited
            };
            if near(readers.center().y, last.center().y) {
                assert!(last.right() <= column.left(), "{case}: {last:?}");
                beside += 1;
            } else {
                let down = readers.center().y - last.center().y;
                assert!(near(down, column.size.height), "{case}: a line under");
                assert!(last.right() > column.left(), "{case}: for want of room");
                under += 1;
            }
            lines.insert(f32::from(frame.size.height).round().to_string());
        }
        assert!(lines.len() > 2, "of several heights: {lines:?}");
        assert!(beside > 9 && under > 0, "{width}: {beside}, {under}");
    }
}

/// D185: a receipt that moves changes no row's height or place, and the
/// readers of a row nothing draws stand at the drawn row before it.
#[gpui::test]
fn a_receipt_that_moves_moves_no_row(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, Vec::new());
    let undrawn = |readers: &[u64]| {
        let mut row = row(3, readers);
        row.content = RowContent::Other;
        row
    };
    let frames = |cx: &mut VisualTestContext| {
        [1, 2, 4].map(|key| part(cx, panel, key, "frame").map(|b| (b.origin, b.size)))
    };
    put(
        &workspace,
        cx,
        vec![row(1, &[2, 3]), row(2, &[]), undrawn(&[]), row(4, &[])],
    );
    let before = frames(cx);
    assert!(before.iter().all(Option::is_some), "the rows are drawn");
    assert!(part(cx, panel, 1, "reader-1").is_some());
    put(
        &workspace,
        cx,
        vec![row(1, &[2]), row(2, &[]), undrawn(&[3]), row(4, &[])],
    );
    assert_eq!(frames(cx), before);
    assert_eq!(part(cx, panel, 1, "reader-1"), None);
    assert!(
        part(cx, panel, 2, "reader-0").is_some(),
        "the reader of the undrawn row stands at the one before it"
    );
}

/// D185: the account's read marker, which follows another client, is drawn
/// as nothing: the rows stand as they would without it.
#[gpui::test]
fn a_read_marker_takes_no_room(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, Vec::new());
    let mut marker = message_row(9, false);
    marker.content = RowContent::Virtual(Divider::ReadMarker);
    let gap = |cx: &mut VisualTestContext| {
        let first = part(cx, panel, 1, "frame").expect("the first row");
        let second = part(cx, panel, 2, "frame").expect("the second row");
        second.top() - first.bottom()
    };
    put(&workspace, cx, vec![row(1, &[]), row(2, &[])]);
    let without = gap(cx);
    put(&workspace, cx, vec![row(1, &[]), marker, row(2, &[])]);
    assert_eq!(gap(cx), without);
}

/// D25, D92: the snapshot has the readers' number at the row they are
/// drawn at, `timeline::ShowRowNotes` names them in the status line, and
/// neither holds a user ID.
#[gpui::test]
fn the_readers_are_said_without_a_user_id(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, Vec::new());
    put(&workspace, cx, vec![row(1, &[1, 2]), row(2, &[])]);
    let (snapshot, model) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        (
            format!("{:?}", ws.snapshot(cx)),
            ws.panel_model(ws.layout.focused_panel(), cx),
        )
    });
    assert!(!snapshot.contains("example.org"), "{snapshot}");
    let Some(ModelSnap::Timeline { rows, .. }) = model else {
        panic!("the timeline has a model");
    };
    assert_eq!(rows.iter().map(|r| r.readers).collect::<Vec<_>>(), [2, 0]);
    for (key, said) in [
        (1, ". Read by P2 and someone without a display name"),
        (2, ""),
    ] {
        workspace.update(cx, |ws, _| {
            ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(key));
        });
        cx.dispatch_action(ShowRowNotes);
        // D702: after when it was sent.
        let sent = super::super::whole_time::said("Sent", 1_766_000_000_000);
        let line = format!("{}{said}", sent.expect("a time"));
        assert_eq!(status(&workspace, cx), Some(line));
    }
}

/// Rests the pointer on the readers of row `key` until their tooltip opens,
/// and says what was drawn since.
fn rest_on_readers(
    cx: &mut VisualTestContext,
    panel: u64,
    key: u64,
) -> std::collections::BTreeSet<String> {
    let at = part(cx, panel, key, "readers").expect("the readers");
    cx.simulate_mouse_move(at.center(), None, gpui::Modifiers::default());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    let _before = crate::emoji::drawn::take();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    draw(cx);
    crate::emoji::drawn::take()
}

/// D704: pointing at a message's readers lists them, the newest first, each
/// by name and user ID with the time they read it, and counts those after
/// the tenth. Each has their name's line for themselves.
#[gpui::test]
fn the_readers_tooltip_is_a_list(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, Vec::new());
    let many: Vec<u64> = (1..=13).collect();
    put(&workspace, cx, vec![row(1, &many), row(2, &[1])]);
    let drawn = rest_on_readers(cx, panel, 1);
    assert!(bounds(cx, "readers-tip".to_owned()).is_some());
    for text in ["P13", "@p13", "P4", "and 3 more"] {
        assert!(drawn.contains(text), "{text:?} in {drawn:?}");
    }
    assert!(!drawn.contains("P3"), "the older ones are counted");
    // The last line's time: P4 read it at minute 4.
    let when = super::super::head_line::probes::text("person-when");
    let at = super::super::labels::today_or_moment(1_766_000_000_000 + 4 * 60_000);
    assert!(when.is_some() && when == at, "{when:?}, not {at:?}");
    // One without a display name has the user ID in its place, once.
    let drawn = rest_on_readers(cx, panel, 2);
    assert!(drawn.contains("@p1") && !drawn.contains("and"), "{drawn:?}");
}

/// D704, D200: a press on the readers opens the list of them all, as `g v`
/// does for the selected message; the list follows the selection, and
/// `escape` closes it.
#[gpui::test]
fn a_press_or_a_key_lists_every_reader(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, Vec::new());
    let many: Vec<u64> = (1..=13).collect();
    put(
        &workspace,
        cx,
        vec![row(1, &many), row(2, &[2]), row(3, &[])],
    );
    let card = format!("kyubi.panel.timeline.{panel}.readers");
    let listed = |cx: &mut VisualTestContext| {
        (0..20)
            .filter(|i| bounds(cx, format!("read-{panel}-{i}")).is_some())
            .count()
    };
    let selected = |cx: &mut VisualTestContext| {
        workspace.update(cx, |ws, _| {
            ws.timeline_ui.get(&panel).and_then(|ui| ui.selected)
        })
    };
    let at = part(cx, panel, 1, "readers").expect("the readers");
    cx.simulate_click(at.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    draw(cx);
    assert_eq!(selected(cx), Some(RowKey(1)));
    assert!(bounds(cx, card.clone()).is_some(), "the card opens");
    assert_eq!(listed(cx), 13, "all of them");
    cx.simulate_keystrokes("j");
    draw(cx);
    assert_eq!((selected(cx), listed(cx)), (Some(RowKey(2)), 1));
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(bounds(cx, card.clone()).is_none(), "escape closes it");
    cx.simulate_keystrokes("g v");
    draw(cx);
    assert!(bounds(cx, card.clone()).is_some(), "the keys open it");
    cx.simulate_keystrokes("g v");
    draw(cx);
    assert!(bounds(cx, card).is_none(), "and close it");
}

/// D185: a thread panel draws its rows' readers as a timeline does, a press
/// on them or `g v` lists them (D1436), and its snapshot counts them.
#[gpui::test]
fn a_thread_panel_draws_its_rows_readers(cx: &mut TestAppContext) {
    let acct = AcctId::new_random();
    let (workspace, cx) = workspace(cx, Arc::new(Quiet { acct }));
    let panel = workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(7), window, cx);
        let diffs = vec![VectorDiff::Reset {
            values: [row(1, &[2]), row(2, &[3, 4])].into_iter().collect(),
        }];
        ws.threads.apply(
            0,
            ThreadEvent::Timeline {
                room: RoomKey(1),
                thread: ThreadKey(7),
                diffs,
            },
        );
        ws.data_revision += 1;
        cx.notify();
        ws.layout.focused_panel()
    });
    cx.run_until_parked();
    draw(cx);
    let time = part(cx, panel.raw(), 2, "time").expect("a time");
    let face = part(cx, panel.raw(), 2, "reader-0").expect("an avatar");
    assert!(near(face.right(), time.right()) && face.top() >= time.bottom());
    assert!(part(cx, panel.raw(), 2, "reader-1").is_some());
    let model = cx.update(|_, cx| workspace.read(cx).panel_model(panel, cx));
    let Some(ModelSnap::Thread { rows, .. }) = model else {
        panic!("the thread has a model");
    };
    assert_eq!(rows.iter().map(|r| r.readers).collect::<Vec<_>>(), [1, 2]);
    let p = panel.raw();
    let listed = |cx: &mut VisualTestContext| {
        draw(cx);
        let card = bounds(cx, format!("kyubi.panel.thread.{p}.readers"));
        let lines = (0..5).filter(|i| bounds(cx, format!("read-{p}-{i}")).is_some());
        card.map(|_| lines.count())
    };
    let at = part(cx, p, 2, "readers").expect("the readers");
    cx.simulate_click(at.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(listed(cx), Some(2));
    cx.dispatch_action(super::super::threads::actions::SelectRow { row: 1 });
    assert_eq!(listed(cx), Some(1), "it follows the selection");
    cx.simulate_keystrokes("escape");
    assert_eq!(listed(cx), None);
    cx.simulate_keystrokes("g v");
    assert_eq!(listed(cx), Some(1), "the keys open it");
}

/// Hands the workspace an event of account 0, as its drain does.
fn event(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, event: AccountEvent) {
    workspace.update(cx, |ws, cx| ws.account_event(0, event, cx));
    cx.run_until_parked();
    draw(cx);
}

/// D186: the line of the people typing is as tall with nobody in it, so
/// neither the rows nor the composer move; it is this room's alone, the
/// snapshot counts it, and it empties when the sync stops, since nobody
/// says then when somebody stops.
#[gpui::test]
fn the_typing_line_moves_nothing_and_ends_with_the_sync(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, Vec::new());
    event(&workspace, cx, AccountEvent::State(AccountState::Syncing));
    put(&workspace, cx, vec![row(1, &[]), row(2, &[])]);
    let typing = |room: u64, people: Vec<Person>| AccountEvent::Typing {
        room: RoomKey(room),
        people,
    };
    let places = |cx: &mut VisualTestContext| {
        (
            part(cx, panel, 2, "frame"),
            bounds(cx, format!("typing-line-{panel}")),
            bounds(cx, format!("composer-input-{panel}")),
        )
    };
    let count = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Timeline { typing, .. }) => Some(typing),
                _ => None,
            }
        })
    };
    let line = |cx: &mut VisualTestContext| bounds(cx, format!("typing-{panel}")).is_some();
    let still = places(cx);
    assert!(still.0.is_some() && still.1.is_some() && still.2.is_some());
    let bob = || person(5, Some("Bob"), "@bob:example.org");
    event(&workspace, cx, typing(2, vec![bob()]));
    assert!(!line(cx), "somebody typing in another room is not here");
    event(&workspace, cx, typing(1, vec![bob(), reader(1).person]));
    assert!(line(cx));
    assert_eq!(count(cx), Some(2));
    assert_eq!(places(cx), still);
    let snapshot = cx.update(|_, cx| format!("{:?}", workspace.read(cx).snapshot(cx)));
    assert!(!snapshot.contains("example.org"), "{snapshot}");
    event(&workspace, cx, typing(1, Vec::new()));
    assert!(!line(cx));
    event(&workspace, cx, typing(1, vec![bob()]));
    assert!(line(cx));
    event(&workspace, cx, AccountEvent::State(AccountState::Offline));
    assert!(!line(cx), "nobody is left typing without a sync");
    event(&workspace, cx, typing(1, vec![bob()]));
    assert!(!line(cx), "a list on its way when the sync stopped");
    assert_eq!(places(cx), still);
}
