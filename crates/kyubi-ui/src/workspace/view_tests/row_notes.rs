// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of a timeline row's notes (D138, `row_notes.rs`): the time
//! comes last in every row kind's head, in one column at the right edge;
//! each note is drawn as its icon before the time, its tooltip gives its
//! whole text with an identifier in it escaped (D124, D130); and neither
//! the snapshot nor the status line `timeline::ShowRowNotes` fills holds
//! an identifier.

use std::sync::Arc;

use gpui::{Bounds, Entity, Pixels, TestAppContext, VisualTestContext};
use kyubi_matrix::account::rows::{
    RoomKey, RowContent, RowKey, RowPool, RowSource, SendFailure, SendState, Shield, TimelineRow,
};
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::super::row_notes::Kind;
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

/// Every note's name in its debug selector, in the head's order.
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

/// D138: in every row kind the time is the head's last part, ending at
/// the head's right edge, and every row's time ends in one column; each
/// note stands before the time. Checked in a wide panel and a narrow one.
#[gpui::test]
fn the_time_is_last_in_every_row_kind_and_in_one_column(cx: &mut TestAppContext) {
    let (_workspace, cx, panel) = drawn_rows(cx);
    for width in [1600., 560.] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(1400.)));
        draw(cx);
        let mut column: Option<f32> = None;
        for key in 1..=9 {
            let case = format!("{width} px wide, row {key}");
            let time = part(cx, panel, key, "time").unwrap_or_else(|| panic!("{case}: no time"));
            let marks = part(cx, panel, key, "marks").expect("the marks are drawn");
            let head = part(cx, panel, key, "head").expect("the head is drawn");
            assert!(
                (f32::from(time.right()) - f32::from(marks.right())).abs() <= SNAP,
                "{case}: the time {time:?} ends the marks {marks:?}"
            );
            assert!(
                (f32::from(marks.right()) - f32::from(head.right())).abs() <= SNAP,
                "{case}: the marks {marks:?} end at the head's edge {head:?}"
            );
            let right = f32::from(time.right());
            let first = *column.get_or_insert(right);
            assert!(
                (right - first).abs() <= SNAP,
                "{case}: the time ends at {right}, not in the column at {first}"
            );
            for name in NAMES {
                if let Some(note) = part(cx, panel, key, name) {
                    assert!(
                        note.right() <= time.left(),
                        "{case}: the {name} note {note:?} stands before the time {time:?}"
                    );
                    assert!(
                        note.top() < time.bottom() && time.top() < note.bottom(),
                        "{case}: the {name} note {note:?} is on the time's line {time:?}"
                    );
                }
            }
        }
    }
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
            ws.row_notes(Reader::Eye, (0, RoomKey(1)), row)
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
                .flat_map(|r| ws.row_notes(Reader::Eye, (0, RoomKey(1)), r))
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
        Some("Refused: no message selected")
    );
    for (key, said) in [
        (1, "The selected row has no notes"),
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
        assert_eq!(status(&workspace, cx).as_deref(), Some(said), "row {key}");
    }
}
