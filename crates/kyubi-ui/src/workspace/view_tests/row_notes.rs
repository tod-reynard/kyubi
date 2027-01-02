// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of a timeline row's notes (D138, `row_notes.rs`): the time
//! comes last in every row kind's head, in one column at the right edge;
//! each note is drawn as its icon before the time, its tooltip gives its
//! whole text with an identifier in it escaped (D124, D130); and neither
//! the snapshot nor the status line `timeline::ShowRowNotes` fills holds
//! an identifier.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui::{Bounds, Entity, Pixels, TestAppContext, VisualTestContext};
use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::rows::{
    RoomKey, RowContent, RowKey, RowPool, RowSource, SendFailure, SendState, SentAs, Shield,
    TimelineRow,
};
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::super::message_ticks::actions::MarkMessage;
use super::super::row_notes::{Kind, placed};
use super::super::whole_time;
use super::message_row;
use super::source::{shown, status, unknown};
use crate::accounts::{Reader, ShowRowNotes};
use crate::assets::Icon;

/// A note as the test expects it: its name, its icon and its tooltip's
/// text.
type Expected = (&'static str, Icon, &'static str);

/// The time every row is sent at.
const TIME: u64 = 1_766_000_000_000;

/// How far two drawn edges may stand apart: layout rounds each edge of a
/// box to a whole pixel.
const SNAP: f32 = 1.;

/// The user ID account 1 is given: synthetic, with a Cyrillic `а`, which
/// the tooltip draws escaped and names.
const LOOK_ALIKE: &str = "@ad\u{430}:example.org";

/// Every note's name in its debug selector.
const NAMES: [&str; 5] = ["shield", "edited", "pinned", "badge", "send"];

/// `row` sent at [`TIME`].
fn timed(mut row: TimelineRow) -> TimelineRow {
    row.time = Some(TIME);
    row
}

/// A source with `shield`, for a row the account decrypted itself.
pub(in crate::workspace) fn shielded(shield: Shield) -> Arc<RowSource> {
    Arc::new(RowSource {
        original: Some(Arc::from(r#"{"type":"m.room.message"}"#)),
        latest_edit: None,
        encrypted: true,
        shield,
        shared: None,
        html: None,
        caption_html: None,
        addressed: None,
        image: None,
        file: None,
        utd: None,
        replaces: kyubi_matrix::account::edits::Replaces::Nothing,
        unsent: None,
        emoji: Arc::default(),
    })
}

/// One row of each kind a timeline panel draws, and of each note, all
/// sent at [`TIME`], keyed 1 to 9:
///
/// 1. a message without notes;
/// 2. an edited, pinned message;
/// 3. a message account 1 decrypted with its keys (the key pool's note);
/// 4. an own message being sent;
/// 5. an own message not sent;
/// 6. a message with the SDK's red shield;
/// 7. an event the account could not decrypt;
/// 8. one the key pool could decrypt but the trust setting hides;
/// 9. an event the generic fallback draws.
fn rows(by: AcctId) -> Vec<TimelineRow> {
    let mut edited = message_row(2, true);
    edited.edited = true;
    let mut pooled = message_row(3, false);
    pooled.pool = Some(RowPool::Shown {
        by,
        room: RoomKey(1),
        shield: Shield::None,
    });
    let mut sending = message_row(4, false);
    sending.own = true;
    sending.send_state = SendState::Sending;
    let mut failed = message_row(5, false);
    failed.own = true;
    failed.send_state = SendState::Failed(SendFailure::Other);
    let mut red = message_row(6, false);
    red.source = Some(shielded(Shield::Red("unsigned device")));
    let mut undecryptable = message_row(7, false);
    undecryptable.content = RowContent::Undecryptable;
    let mut hidden = message_row(8, false);
    hidden.content = RowContent::Undecryptable;
    hidden.pool = Some(RowPool::Hidden { by });
    [
        message_row(1, false),
        edited,
        pooled,
        sending,
        failed,
        red,
        undecryptable,
        hidden,
        unknown(9),
    ]
    .into_iter()
    .map(timed)
    .collect()
}

/// Room 1 of account 1, whose user ID is [`LOOK_ALIKE`], open in a
/// timeline panel holding [`rows`], drawn.
fn drawn_rows(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext, u64) {
    let (workspace, cx, panel) = shown(cx, Vec::new());
    let by = workspace.update(cx, |ws, _| {
        ws.features.set_account_resolutions(
            0,
            kyubi_matrix::account::facts::ServerFactsData::none(
                kyubi_core::egress::NetworkPolicy::Direct,
            ),
            vec![(kyubi_feature_api::ModuleId::new("pins"), super::active())],
        );
        let account = ws
            .accounts
            .first_mut()
            .expect("the workspace has an account");
        account.user_id = Some(LOOK_ALIKE.to_owned());
        account.acct
    });
    super::source::reset(&workspace, cx, rows(by));
    draw(cx);
    (workspace, cx, panel)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

/// Where the last frame drew `what` of row `key` in timeline panel `panel`.
fn part(cx: &mut VisualTestContext, panel: u64, key: u64, what: &str) -> Option<Bounds<Pixels>> {
    let selector: &'static str = format!("row-{panel}-{key}-{what}").leak();
    cx.debug_bounds(selector)
}

/// D703: in every row kind the time ends in one column, and beside it the
/// note of the encryption has a column of its own, there on a row without
/// one too. The notes of the message itself follow its text, and how far its
/// sending is stands at its end, where its readers will. Checked in a
/// wide panel and a narrow one.
#[gpui::test]
fn every_note_has_its_place_in_every_row_kind(cx: &mut TestAppContext) {
    let (_workspace, cx, panel) = drawn_rows(cx);
    let near = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() <= SNAP;
    for width in [1600., 560.] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(1400.)));
        draw(cx);
        let mut columns: Option<(Pixels, Pixels)> = None;
        for key in 1..=9 {
            let case = format!("{width} px wide, row {key}");
            let time = part(cx, panel, key, "time").unwrap_or_else(|| panic!("{case}: no time"));
            let head = part(cx, panel, key, "head").expect("the head is drawn");
            let lock = part(cx, panel, key, "lock").expect("the column is there");
            assert!(
                near(time.right(), head.right()),
                "{case}: the time {time:?} ends the head {head:?}"
            );
            assert!(
                near(lock.left(), time.right()),
                "{case}: {lock:?} after {time:?}"
            );
            let (ends, starts) = *columns.get_or_insert((time.right(), lock.left()));
            assert!(near(time.right(), ends), "{case}: the time's column");
            assert!(near(lock.left(), starts), "{case}: the lock's column");
            for name in NAMES {
                let Some(note) = part(cx, panel, key, name) else {
                    continue;
                };
                let case = format!("{case}, {name} at {note:?}");
                match name {
                    "shield" | "badge" => {
                        let (note_at, side) = (note.center().x, lock.center().x);
                        assert!(near(note_at, side), "{case}: in the middle of {lock:?}");
                        assert!(
                            note.top() < time.bottom() && time.top() < note.bottom(),
                            "{case}: on the time's line {time:?}"
                        );
                    }
                    "send" => {
                        assert!(near(note.right(), time.right()), "{case}: under {time:?}");
                        assert!(note.top() >= time.bottom(), "{case}: under {time:?}");
                    }
                    _ => {
                        assert!(note.top() >= head.bottom(), "{case}: under {head:?}");
                        assert!(note.right() < time.left(), "{case}: before {time:?}");
                    }
                }
            }
        }
    }
}

/// D1430: both sides of a message are as wide, whatever stands in them: its
/// box for ticking it in the middle of the left one, the mark of its
/// encryption in the middle of the right one. Ticking it moves nothing.
#[gpui::test]
fn a_message_has_equal_sides(cx: &mut TestAppContext) {
    use super::super::stage_tests::Config;
    use crate::settings::SettingsGlobal;

    for look in [
        "",
        r#""appearance.shape.message_cards": true, "appearance.shape.card_padding": 4"#,
        r#""appearance.shape.message_cards": true, "appearance.shape.card_padding": 20"#,
    ] {
        let config = Config::new(&[]);
        config.write("settings.jsonc", &format!("{{ {look} }}"));
        let settings = config.load();
        cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
        let (workspace, cx, panel) = drawn_rows(cx);
        workspace.update_in(cx, Workspace::apply_appearance);
        let by = workspace.update(cx, |ws, _| ws.accounts.first().map(|a| a.acct));
        let pooled = {
            let mut row = timed(message_row(2, false));
            row.pool = Some(RowPool::Shown {
                by: by.expect("an account"),
                room: RoomKey(1),
                shield: Shield::Grey("unverified device"),
            });
            row
        };
        super::source::reset(&workspace, cx, vec![timed(message_row(1, false)), pooled]);
        for width in [1000., 560.] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(900.)));
            draw(cx);
            let mut before = None;
            for ticked in [false, true] {
                if ticked {
                    workspace.update_in(cx, |_, window, cx| {
                        window.dispatch_action(Box::new(MarkMessage { row: 2 }), cx);
                    });
                    draw(cx);
                }
                let case = format!("{look}, {width} px wide, ticked: {ticked}");
                let tick = cx
                    .debug_bounds(format!("kyubi.panel.timeline.{panel}.row.2.tick.box").leak())
                    .expect("the box");
                let frame = part(cx, panel, 2, "frame").expect("the row");
                let avatar = part(cx, panel, 2, "avatar").expect("the avatar");
                let time = part(cx, panel, 2, "time").expect("the time");
                let mark = part(cx, panel, 2, "shield").expect("the mark");
                let near = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() <= SNAP;
                let left = avatar.left() - frame.left();
                let right = frame.right() - time.right();
                assert!(near(left, right), "{case}: {left:?}, {right:?}");
                let box_at = tick.center().x - frame.left();
                assert!(near(box_at, left / 2.), "{case}: {tick:?}");
                let mark_at = frame.right() - mark.center().x;
                assert!(near(mark_at, right / 2.), "{case}: {mark:?}");
                let words = part(cx, panel, 2, "words").expect("the text");
                assert_eq!(
                    *before.get_or_insert((frame, words)),
                    (frame, words),
                    "{case}"
                );
            }
            workspace.update_in(cx, |_, window, cx| {
                window.dispatch_action(Box::new(MarkMessage { row: 2 }), cx);
            });
        }
    }
}

/// D703: the notes of a message follow the last word of its text, on that
/// word's line, whether it is one line or several, and never leave the
/// text's width, which is the message's (D1431).
#[gpui::test]
fn a_message_s_own_notes_follow_its_last_word(cx: &mut TestAppContext) {
    let said = |key: u64, words: usize| {
        let mut row = timed(message_row(key, false));
        row.content = RowContent::Message {
            body: "word ".repeat(words).trim_end().to_owned(),
            sent_as: SentAs::Text,
        };
        (row.edited, row.pinned) = (true, true);
        row
    };
    let counts = [1, 2, 9, 40, 41, 42, 43, 44, 45];
    let rows = (1..).zip(counts).map(|(key, words)| said(key, words));
    let rows = rows.collect();
    let (workspace, cx, panel) = drawn_rows(cx);
    super::source::reset(&workspace, cx, rows);
    for width in [1000., 560.] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(2400.)));
        draw(cx);
        let mut lefts = BTreeSet::new();
        for key in (1..).take(counts.len()) {
            let case = format!("{width} px wide, row {key}");
            let frame = part(cx, panel, key, "frame").expect("the row is drawn");
            let column = part(cx, panel, key, "readers-column").expect("the column");
            let edited = part(cx, panel, key, "edited").expect("edited");
            let pinned = part(cx, panel, key, "pinned").expect("pinned");
            assert!(pinned.left() > edited.right(), "{case}");
            assert!(pinned.right() <= column.right(), "{case}: {pinned:?}");
            assert!(pinned.top() < edited.bottom() && edited.top() < pinned.bottom());
            // On the last line, less than a line above the row's end, or the
            // one before it where the readers have no room beside them.
            let line = if pinned.right() + gpui::px(8.) > column.left() {
                column.size.height
            } else {
                gpui::px(0.)
            };
            let under = frame.bottom() - edited.bottom() - line;
            assert!(
                under >= gpui::px(0.) && under < edited.size.height,
                "{case}"
            );
            lefts.insert(f32::from(edited.left()).round().to_string());
        }
        assert!(lefts.len() > 4, "each after its own text: {lefts:?}");
    }
}

/// D703: a message another account decrypted (D46) that has a shield too has
/// one icon for both, the shield, whose words and tooltip say both.
#[gpui::test]
fn a_shield_and_a_shared_key_have_one_place(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = drawn_rows(cx);
    let by = workspace.update(cx, |ws, _| ws.accounts.first().map(|a| a.acct));
    let mut row = timed(message_row(1, false));
    row.pool = Some(RowPool::Shown {
        by: by.expect("an account"),
        room: RoomKey(1),
        shield: Shield::Red("unsigned device"),
    });
    let lock = workspace.update(cx, |ws, _| {
        placed(ws.row_notes(panel, Reader::Eye, &row, false)).lock
    });
    let lock = lock.expect("a note");
    assert_eq!(lock.kind.name(), "shield");
    let tip = lock.tip().text;
    for said in [
        "has not verified",
        "\nDecrypted with keys from your account",
    ] {
        assert!(tip.contains(said), "{said:?} in {tip:?}");
    }
    super::source::reset(&workspace, cx, vec![row]);
    draw(cx);
    assert!(part(cx, panel, 1, "shield").is_some());
    assert_eq!(part(cx, panel, 1, "badge"), None, "one icon");
    assert!(
        cx.debug_bounds("shield-and-key").is_some(),
        "the shield has a key at its corner (D1430)"
    );
}

/// D138: each note kind is drawn as its icon, and its tooltip gives its
/// whole text; the key pool's names the decrypting account by its user
/// ID, escaped and named (D124, D130), and the status line's names it by
/// its label. A row without notes draws none.
#[gpui::test]
fn each_note_draws_its_icon_with_its_tooltip_text(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = drawn_rows(cx);
    let pool_tip = "Decrypted with keys from your account @adU+0430:example.org\n\
                    U+0430 CYRILLIC SMALL LETTER A";
    let expected: [(u64, &[Expected]); 6] = [
        (1, &[]),
        (
            2,
            &[
                ("edited", Icon::Pencil, "Edited"),
                ("pinned", Icon::Pin, "Pinned in this room"),
            ],
        ),
        (3, &[("badge", Icon::Key, pool_tip)]),
        (4, &[("send", Icon::Clock, "Sending")]),
        (
            5,
            &[(
                "send",
                Icon::Warning,
                "Not sent: the server or the connection refused it",
            )],
        ),
        (
            6,
            &[(
                "shield",
                Icon::ShieldWarning,
                "Sent from a device its owner has not verified",
            )],
        ),
    ];
    for (key, notes) in expected {
        let drawn: Vec<(&'static str, Icon, String, Vec<String>)> = cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let row = ws
                .accounts
                .first()
                .and_then(|a| a.timelines.get(&RoomKey(1)))
                .and_then(|rows| rows.iter().find(|r| r.key == RowKey(key)))
                .expect("the row is held");
            ws.row_notes(panel, Reader::Eye, row, false)
                .iter()
                .map(|note| {
                    let tip = note.tip();
                    let mono = tip
                        .ids
                        .iter()
                        .filter_map(|r| tip.text.get(r.clone()).map(str::to_owned))
                        .collect();
                    (note.kind.name(), note.kind.icon(), tip.text, mono)
                })
                .collect()
        });
        let got: Vec<(&str, Icon, &str)> = drawn
            .iter()
            .map(|(name, icon, text, _)| (*name, *icon, text.as_str()))
            .collect();
        assert_eq!(got, notes.to_vec(), "row {key}");
        for name in NAMES {
            let has = notes.iter().any(|(n, ..)| *n == name);
            assert_eq!(
                part(cx, panel, key, name).is_some(),
                has,
                "row {key}: the {name} icon is drawn exactly when it has the note"
            );
        }
        if key == 3 {
            let (_, _, _, mono) = &drawn[0];
            assert_eq!(
                mono,
                &["@adU+0430:example.org".to_owned(), "U+0430".to_owned()],
                "the user ID and the escape it names are in the monospace face"
            );
        }
    }
    let kinds = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let rows = ws
            .accounts
            .first()
            .and_then(|a| a.timelines.get(&RoomKey(1)));
        rows.map_or_default(|rows| {
            rows.iter()
                .flat_map(|r| ws.row_notes(panel, Reader::Eye, r, false))
                .map(|n| n.kind)
                .collect::<Vec<_>>()
        })
    });
    assert!(
        kinds.contains(&Kind::Pool),
        "the key pool's note is among them"
    );
}

/// D138, D25: the panel's snapshot holds no identifier of the decrypting
/// account, and `timeline::ShowRowNotes` says the selected row's notes in
/// the status line, which the accessibility tree reads, naming that
/// account by its label; with nothing selected it is refused.
#[gpui::test]
fn the_notes_reach_the_status_line_and_the_snapshot_holds_no_identifier(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = drawn_rows(cx);
    let snapshot = cx.update(|_, cx| format!("{:?}", workspace.read(cx).snapshot(cx)));
    for id in ["@ad", "\u{430}", "example.org", "U+0430"] {
        assert!(!snapshot.contains(id), "{id:?} in {snapshot}");
    }
    cx.dispatch_action(ShowRowNotes);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: select a message first")
    );
    for (key, said) in [
        (1, ""),
        (2, "Notes: Edited; Pinned in this room"),
        (3, "Notes: Decrypted with keys from your account Account 1"),
        (
            5,
            "Notes: Not sent: the server or the connection refused it",
        ),
    ] {
        workspace.update(cx, |ws, _| {
            ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(key));
        });
        cx.dispatch_action(ShowRowNotes);
        // D702: when it was sent comes first, whole.
        let sent = whole_time::said(whole_time::SENT, TIME).expect("a time");
        assert!(sent.starts_with("Sent Wednesday 2025-12-17 "), "{sent}");
        let line = [sent.as_str(), said];
        let line: Vec<&str> = line.into_iter().filter(|s| !s.is_empty()).collect();
        let line = line.join(". ");
        assert_eq!(status(&workspace, cx), Some(line), "row {key}");
    }
}

/// D702: pointing at a message's time shows all of it, for a message with a
/// head and for one under another's name (D264), whose time shows only
/// while it is pointed at.
#[gpui::test]
fn a_time_pointed_at_is_shown_whole(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = drawn_rows(cx);
    let said = |key: u64, second: u64| {
        let mut row = message_row(key, false);
        row.sender = Some(kyubi_matrix::account::rows::UserKey(1));
        row.time = Some(TIME + second * 1000);
        row
    };
    super::source::reset(&workspace, cx, vec![said(1, 1), said(2, 2)]);
    draw(cx);
    assert!(part(cx, panel, 2, "head").is_none(), "it goes on from 1");
    for (key, second) in [(1, 1), (2, 2)] {
        let whole = whole_time::said("Sent", TIME + second * 1000).expect("a time");
        let drawn = pointed(cx, panel, key, "time");
        assert!(drawn.contains(&whole), "{whole:?} in {drawn:?}");
    }
}

/// D701: a message that arrived a day late has a clock and its date before
/// its time, ends at the same edge as the others, says so to a screen reader
/// and by `g n`, and no rule stands around it.
#[gpui::test]
fn a_late_message_says_so(cx: &mut TestAppContext) {
    const DAY: u64 = 24 * 60 * 60 * 1000;
    let (workspace, cx, panel) = drawn_rows(cx);
    let said = |key: u64, at: u64| {
        let mut row = message_row(key, false);
        row.sender = Some(kyubi_matrix::account::rows::UserKey(1));
        row.time = Some(at);
        row
    };
    let day = |key: u64, at: u64| {
        let mut row = message_row(key, false);
        row.content = RowContent::Virtual(kyubi_matrix::account::rows::Divider::Day(at));
        row
    };
    let rows = vec![
        day(6, TIME),
        said(1, TIME),
        day(2, TIME - 2 * DAY),
        said(3, TIME - 2 * DAY),
        day(4, TIME),
        said(5, TIME + 1),
    ];
    super::source::reset(&workspace, cx, rows);
    draw(cx);
    let of = |cx: &mut VisualTestContext, key, name| part(cx, panel, key, name);
    let time = |cx: &mut VisualTestContext, key| of(cx, key, "time").expect("the time");
    let (whole, short) = (time(cx, 3), time(cx, 1));
    assert!(
        whole.size.width > short.size.width * 2.,
        "the date is there"
    );
    assert!((whole.right() - short.right()).abs() <= gpui::px(SNAP));
    let mark = of(cx, 3, "late").expect("the mark");
    assert!(mark.right() < whole.left());
    assert!(of(cx, 1, "late").is_none() && of(cx, 5, "late").is_none());
    // Nothing stands between the three.
    let frame = |cx: &mut VisualTestContext, key| of(cx, key, "frame").expect("the row");
    for (above, below) in [(1, 3), (3, 5)] {
        let apart = frame(cx, below).top() - frame(cx, above).bottom();
        assert!(apart <= gpui::px(3.), "{above} and {below}: {apart:?}");
    }
    workspace.update(cx, |ws, cx| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(3));
        cx.notify();
    });
    cx.dispatch_action(ShowRowNotes);
    let line = status(&workspace, cx).expect("a status");
    assert!(line.contains("Notes: Arrived late"), "{line}");
}

/// D709: where the account knows when a message came in, and it is another
/// time than it was sent, the tooltip of its time says both, a line each,
/// `g n` says both, and a message that is late by it says when it came. The
/// snapshot says nothing of it. An emptied account slot forgets it.
#[gpui::test]
fn a_time_says_when_the_message_came_in(cx: &mut TestAppContext) {
    const HOUR: u64 = 60 * 60 * 1000;
    let (workspace, cx, panel) = drawn_rows(cx);
    let said = |key: u64, at: u64| {
        let mut row = message_row(key, false);
        row.sender = Some(kyubi_matrix::account::rows::UserKey(1));
        row.time = Some(at);
        row
    };
    let rows = vec![
        said(1, TIME),
        said(2, TIME + 1),
        said(3, TIME + 2),
        said(4, TIME + 3),
    ];
    super::source::reset(&workspace, cx, rows);
    draw(cx);
    // All but how often the account's data changed.
    let snapshot = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let mut snap = workspace.read(cx).snapshot(cx);
            snap.data_revision = 0;
            format!("{snap:?}")
        })
    };
    let before = snapshot(cx);
    let account = workspace.read_with(cx, |ws, _| {
        let focused = ws.layout.focused_panel();
        ws.message_panel(focused).expect("a panel").account
    });
    // The second came in with the server's next answer, the third while
    // Kyubi was off and the fourth an hour after it was sent.
    let came = TIME + HOUR;
    let times = [(2, TIME + 900, true), (3, came, false), (4, came, true)];
    let times = times.map(|(row, at, live)| {
        let came = kyubi_core::message_arrivals::Came { at, live };
        (RowKey(row), came)
    });
    workspace.update(cx, |ws, cx| {
        ws.account_event(account, AccountEvent::Arrived(times.to_vec()), cx);
    });
    draw(cx);
    let whole = |did: &str, at: u64| whole_time::said(did, at).expect("a time");
    let received = whole("Received", came);
    let expected = [
        (1, whole("Sent", TIME), ""),
        (2, whole("Sent", TIME + 1), ""),
        (3, format!("{}\n{received}", whole("Sent", TIME + 2)), ""),
        (
            4,
            format!("{}\n{received}", whole("Sent", TIME + 3)),
            ". Notes: Arrived late",
        ),
    ];
    for (key, tooltip, notes) in &expected {
        let drawn = pointed(cx, panel, *key, "time");
        assert!(drawn.contains(tooltip), "{tooltip:?} in {drawn:?}");
        workspace.update(cx, |ws, cx| {
            ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(*key));
            cx.notify();
        });
        cx.dispatch_action(ShowRowNotes);
        let line = format!("{}{notes}", tooltip.replace('\n', ". "));
        assert_eq!(status(&workspace, cx), Some(line), "row {key}");
    }
    let drawn = pointed(cx, panel, 4, "late");
    let late = format!("Arrived late. {received}");
    assert!(drawn.contains(&late), "{late:?} in {drawn:?}");
    assert!(part(cx, panel, 3, "late").is_none(), "Kyubi was off");
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = None;
    });
    assert!(before == snapshot(cx), "the snapshot says nothing of it");
    workspace.update(cx, |ws, cx| {
        ws.empty_slot(account, cx);
        assert_eq!(ws.arrived.reached(account, RowKey(4)), None);
    });
}

/// Account 0 says that the message of row `key` came in an hour after
/// `sent`, which was no wait of its own, and the window is drawn.
pub(super) fn an_hour_late(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    key: u64,
    sent: u64,
) {
    let came = kyubi_core::message_arrivals::Came {
        at: sent + 60 * 60 * 1000,
        live: true,
    };
    workspace.update(cx, |ws, cx| {
        ws.account_event(0, AccountEvent::Arrived(vec![(RowKey(key), came)]), cx);
    });
    draw(cx);
}

/// The texts drawn once the pointer has rested on part `name` of row `key`.
fn pointed(cx: &mut VisualTestContext, panel: u64, key: u64, name: &str) -> BTreeSet<String> {
    let at = part(cx, panel, key, name).expect("the part");
    // The first move shows a time that was hidden, the next is on it.
    for right in [0., 1.] {
        let at = at.center() + gpui::point(gpui::px(right), gpui::px(0.));
        cx.simulate_mouse_move(at, None, gpui::Modifiers::default());
        draw(cx);
    }
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    let _before = crate::emoji::drawn::take();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    draw(cx);
    crate::emoji::drawn::take()
}
