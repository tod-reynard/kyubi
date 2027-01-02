// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of a timeline built again (`timeline_list.rs`): the actor
//! sends the rebuilt rows under new keys, with the pairs of keys whose rows
//! stand for one event, and the panel keeps its selection, its reply target,
//! its waiting confirmation and send, its revealed spoilers and its scroll
//! position, and a source panel keeps its row; and of hint mode's alphabet
//! (`hints.rs`), read in the focused panel's profile.

use std::sync::Arc;

use eyeball_im::VectorDiff;
use gpui::{Entity, ListOffset, TestAppContext, VisualTestContext, px};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::rows::{
    RoomKey, RowContent, RowKey, RowSource, SendState, SentAs, Shield, TimelineRow,
};
use kyubi_matrix::account::send_as::Target;
use kyubi_matrix::storage::AcctId;

use super::super::drafts::ReplyTo;
use super::super::message_tasks::ReactAll;
use super::super::row_actions::{Act, Pending};
use super::super::send_as::PendingSend;
use super::super::{PanelKind, Workspace};
use super::rich::Quiet;
use super::workspace;
use crate::accounts::ViewSource;
use crate::snapshot::ModelSnap;

/// A message row with a source, so a source panel can show it.
fn message(key: u64) -> TimelineRow {
    TimelineRow {
        time: None,
        key: RowKey(key),
        sender: None,
        sender_name: "Carol".to_owned(),
        sender_id: None,
        own: false,
        send_state: SendState::Remote,
        content: RowContent::Message {
            body: format!("message {key}"),
            sent_as: SentAs::Text,
        },
        pool: None,
        source: Some(Arc::new(RowSource {
            original: Some(Arc::from(r#"{"type":"m.room.message"}"#)),
            latest_edit: None,
            encrypted: false,
            shield: Shield::None,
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
        })),
        pooled_html: None,
        fallback: None,
        poll: None,
        thread: None,
        pinned: false,
        face: kyubi_matrix::account::avatars::Face::default(),
        mention: false,
        everyone: false,
        edited: false,
        reply: None,
        reactions: Vec::new(),
        readers: Vec::new(),
    }
}

/// Rows of messages, one for each key.
fn messages(keys: impl IntoIterator<Item = u64>) -> Vec<TimelineRow> {
    keys.into_iter().map(message).collect()
}

/// Room 1 open in a timeline panel of account 0 holding `rows`, drawn.
fn shown(
    cx: &mut TestAppContext,
    rows: Vec<TimelineRow>,
) -> (Entity<Workspace>, &mut VisualTestContext, u64) {
    let (workspace, cx) = workspace(
        cx,
        Arc::new(Quiet {
            acct: AcctId::new_random(),
        }),
    );
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    reset(&workspace, cx, rows, &[]);
    (workspace, cx, panel)
}

/// Hands room 1's timeline `rows` as a reset, with the pairs of keys
/// (earlier, now) the actor sends for a rebuilt timeline, and draws.
fn reset(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    rows: Vec<TimelineRow>,
    carried: &[(u64, u64)],
) {
    let diffs = vec![VectorDiff::Reset {
        values: rows.into_iter().collect(),
    }];
    let carried: Vec<(RowKey, RowKey)> = carried
        .iter()
        .map(|(from, to)| (RowKey(*from), RowKey(*to)))
        .collect();
    workspace.update(cx, |ws, cx| {
        let batch = ws
            .accounts
            .get_mut(0)
            .map(|m| m.apply_timeline(RoomKey(1), diffs, &carried));
        if let Some(batch) = batch {
            ws.timeline_batch(0, RoomKey(1), &batch, cx);
        }
    });
    draw(cx);
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

/// The pairs a rebuild sends when every key `from` became `from + by`.
fn moved_by(from: impl IntoIterator<Item = u64>, by: u64) -> Vec<(u64, u64)> {
    from.into_iter().map(|k| (k, k + by)).collect()
}

/// After a rebuild that gives every row a new key, the panel's selection,
/// reply target, waiting confirmation and send and revealed spoilers name
/// the new rows of the same events, and the source panel opened on the
/// selected row shows its new row from the timeline again.
#[gpui::test]
fn a_rebuilt_timeline_s_rows_keep_what_the_panels_held(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, messages(1..=5));
    let acct = cx.update(|_, cx| workspace.read(cx).accounts[0].acct);
    let target = Target {
        acct,
        room: RoomKey(1),
    };
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(3));
    });
    // The source panel of the selected row.
    cx.dispatch_action(ViewSource);
    cx.run_until_parked();
    let source = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    workspace.update(cx, |ws, _| {
        let ui = ws.timeline_ui.entry(panel).or_default();
        ui.reply_to = Some(ReplyTo {
            notify: false,
            ..ReplyTo::of(2, target)
        });
        ui.confirm = Some(Pending {
            act: Act::Pin,
            row: RowKey(4),
            several: vec![RowKey(4), RowKey(5)],
            by: acct,
            by_room: RoomKey(1),
            others: Vec::new(),
        });
        ui.send_confirm = Some(PendingSend::React {
            row: RowKey(5),
            key: "👍".to_owned(),
            pooled: false,
            several: Some(ReactAll {
                rows: vec![RowKey(5), RowKey(4)],
                adds: true,
            }),
            target,
        });
        ui.spoilers.insert(RowKey(1));
        ui.codes.insert((RowKey(2), 1));
    });
    reset(&workspace, cx, messages(11..=15), &moved_by(1..=5, 10));
    workspace.update(cx, |ws, _| {
        let ui = ws.timeline_ui.entry(panel).or_default();
        assert_eq!(ui.selected, Some(RowKey(13)), "the selection");
        assert_eq!(
            ui.reply_to.as_ref().filter(|r| !r.notify).map(|r| r.row),
            Some(RowKey(12)),
            "the reply target"
        );
        assert_eq!(
            ui.confirm.as_ref().map(|p| p.row),
            Some(RowKey(14)),
            "the waiting confirmation"
        );
        assert_eq!(
            ui.confirm.as_ref().map(|p| p.several.as_slice()),
            Some([RowKey(14), RowKey(15)].as_slice()),
            "and the other messages it is about"
        );
        assert!(
            matches!(
                &ui.send_confirm,
                Some(PendingSend::React {
                    row: RowKey(15),
                    several: Some(all),
                    ..
                }) if all.rows == [RowKey(15), RowKey(14)]
            ),
            "the waiting send"
        );
        assert_eq!(
            ui.spoilers.iter().copied().collect::<Vec<_>>(),
            [RowKey(11)],
            "the revealed spoilers"
        );
        assert_eq!(
            ui.codes.iter().copied().collect::<Vec<_>>(),
            [(RowKey(12), 1)],
            "the drawing shown as code"
        );
    });
    let (kind, model) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        (ws.panel_kind(source), ws.panel_model(source, cx))
    });
    assert!(
        matches!(kind, PanelKind::Source(0, RoomKey(1), _)),
        "the source panel stays, not {kind:?}"
    );
    match model {
        Some(ModelSnap::Source { row, loaded, .. }) => {
            assert_eq!(row, 13, "the source panel names the new row");
            assert!(loaded, "and reads it from the timeline again");
        }
        other => panic!("a source panel's model, not {other:?}"),
    }
}

/// A selected row whose event the rebuilt timeline does not hold: the core
/// moves the selection as it does for a removed row (TL-9), to the nearest
/// row that stood after it, read through the pairs the actor sent. Without
/// them no row of the old list would be left, and nothing would be
/// selected (TL-10).
#[gpui::test]
fn a_rebuilt_timeline_moves_a_gone_selection_to_its_neighbour(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, messages(1..=5));
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(3));
    });
    reset(
        &workspace,
        cx,
        messages([11, 12, 14, 15]),
        &[(1, 11), (2, 12), (4, 14), (5, 15)],
    );
    let selected = cx.update(|_, cx| {
        workspace
            .read(cx)
            .timeline_ui
            .get(&panel)
            .and_then(|u| u.selected)
    });
    assert_eq!(selected, Some(RowKey(14)));
}

/// The list's place after a rebuild: one that follows its tail still does,
/// and one scrolled up stands at the row of the event that stood at the
/// top of its view, as far into it, though the rebuilt list holds a row
/// more before it.
#[gpui::test]
fn a_rebuilt_timeline_keeps_its_scroll_position(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, messages(1..=200));
    let list = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            workspace
                .read(cx)
                .lists
                .list(panel)
                .cloned()
                .expect("the panel's list")
        })
    };
    assert!(list(cx).is_following_tail(), "a new list follows its tail");
    reset(
        &workspace,
        cx,
        messages(1001..=1200),
        &moved_by(1..=200, 1000),
    );
    assert!(
        list(cx).is_following_tail(),
        "a rebuild keeps a list at its tail"
    );
    // Scrolled up to the 51st row, two pixels into it.
    list(cx).scroll_to(ListOffset {
        item_ix: 50,
        offset_in_item: px(2.),
    });
    draw(cx);
    assert!(!list(cx).is_following_tail());
    // Rebuilt again: a row the new claim set admits comes first.
    let mut rows = messages([5000]);
    rows.extend(messages(2001..=2200));
    reset(&workspace, cx, rows, &moved_by(1001..=1200, 1000));
    let top = list(cx).logical_scroll_top();
    assert_eq!(
        (top.item_ix, top.offset_in_item),
        (51, px(2.)),
        "the row of the 51st event, now the 52nd row"
    );
    assert!(!list(cx).is_following_tail(), "and it stays there");
}

/// Hint labels are drawn from `controls.keyboard.hint_alphabet` as the focused
/// panel's profile sets it: a timeline of an account in profile `work`,
/// whose alphabet is `qw`, gets labels of those letters only.
#[gpui::test]
fn hint_labels_use_the_focused_panel_s_profile(cx: &mut TestAppContext) {
    use kyubi_settings::schema::FileFormat;
    use kyubi_settings::store::{Options, Settings};

    use crate::settings::SettingsGlobal;

    let dir = std::env::temp_dir().join(format!("kyubi-hint-alphabet-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("profiles").join("work")).expect("the profile directory");
    std::fs::write(dir.join("settings.jsonc"), "{}").expect("the user file");
    std::fs::write(
        dir.join("profiles").join("work").join("settings.toml"),
        "[controls.keyboard]\nhint_alphabet = \"qw\"\n",
    )
    .expect("the profile file");
    let settings = Settings::load(Options {
        config: dir.clone(),
        machine_policy: None,
        env: kyubi_core::network::EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the settings load")
    .with_memory_accounts();
    cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
    let (workspace, cx, _panel) = shown(cx, messages(1..=5));
    workspace.update(cx, |ws, _| ws.accounts[0].profile = "work".to_owned());
    draw(cx);
    cx.dispatch_action(crate::workspace::hint_actions::Start);
    cx.run_until_parked();
    let labels: Vec<String> = cx.update(|_, cx| {
        workspace
            .read(cx)
            .hints
            .snap()
            .into_iter()
            .map(|h| h.label)
            .collect()
    });
    let _clean = std::fs::remove_dir_all(&dir);
    assert!(!labels.is_empty(), "the groups and rows are labelled");
    assert!(
        labels
            .iter()
            .all(|label| label.chars().all(|c| c == 'q' || c == 'w')),
        "every label is of the profile's letters: {labels:?}"
    );
}
