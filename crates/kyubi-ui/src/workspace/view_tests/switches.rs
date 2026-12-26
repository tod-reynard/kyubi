// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of a feature module that is switched off (D650): nothing of
//! it is left to press, what was open of it closes, and what others sent
//! stays.

use std::sync::{Arc, Mutex};

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_core::layout::OpenKind;
use kyubi_feature_api::ModuleId;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::facts::ServerFactsData;
use kyubi_matrix::account::pins::PinCommand;
use kyubi_matrix::account::reporting::Subject;
use kyubi_matrix::account::rows::{RoomKey, RootSummary, RowThread};
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::{feed, message_row, workspace};
use crate::snapshot::ModelSnap;

const ROOM: RoomKey = RoomKey(1);

/// An actor that notes each pinned list it is told to close.
struct Closing {
    acct: AcctId,
    closed: Arc<Mutex<Vec<RoomKey>>>,
}

impl AccountHandle for Closing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::Pins(PinCommand::CloseList { room }) = command
            && let Ok(mut closed) = self.closed.lock()
        {
            closed.push(room);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn stopped_by(reason: GateReason) -> Resolution {
    Resolution {
        active: matches!(reason, GateReason::Active(_)),
        tier: ServerTier::Spec,
        reason,
    }
}

pub(super) const ON: GateReason = GateReason::Active(ServerTier::Spec);

/// Sets module `id`'s answer for account 0 as a whole.
pub(super) fn account(ws: &mut Workspace, id: &'static str, reason: GateReason) {
    ws.features.set_account_resolutions(
        0,
        ServerFactsData::none(NetworkPolicy::Direct),
        vec![(ModuleId::new(id), stopped_by(reason))],
    );
}

/// A window whose focused panel is the timeline of [`ROOM`], with the ID of
/// that panel and the pinned lists closed since.
fn timeline(
    cx: &mut TestAppContext,
) -> (
    Entity<Workspace>,
    &mut VisualTestContext,
    u64,
    Arc<Mutex<Vec<RoomKey>>>,
) {
    let closed = Arc::new(Mutex::new(Vec::new()));
    let (ws, cx) = workspace(
        cx,
        Arc::new(Closing {
            acct: AcctId::new_random(),
            closed: Arc::clone(&closed),
        }),
    );
    ws.update_in(cx, |ws, window, cx| {
        ws.open_room(0, ROOM, OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| ws.read(cx).layout.focused_panel().raw());
    (ws, cx, panel, closed)
}

/// How many things to press are drawn whose ID ends with `end`.
fn pressable(cx: &mut VisualTestContext, end: &str) -> usize {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let drawn = crate::a11y::Pressables::drawn(window, cx);
        drawn.iter().filter(|d| d.id.ends_with(end)).count()
    })
}

/// The list of pinned messages needs no power to pin, but goes with the
/// switch: set off for the room alone it takes the button, the mark on the
/// message and the open list, and the message stays.
#[gpui::test]
fn pins_off_for_one_room_leave_nothing_of_them_there(cx: &mut TestAppContext) {
    let (ws, cx, panel, closed) = timeline(cx);
    feed(
        &ws,
        cx,
        vec![VectorDiff::Reset {
            values: [message_row(7, true)].into_iter().collect(),
        }],
    );
    let button = format!("timeline.{panel}.pins");
    let set = |cx: &mut VisualTestContext, reason| {
        ws.update(cx, |ws, cx| {
            let pins = vec![(ModuleId::new("pins"), stopped_by(reason))];
            ws.features.set_room_resolutions(0, ROOM, pins);
            ws.close_pins_off();
            cx.notify();
        });
        cx.run_until_parked();
    };
    // The rows and their pinned mark, whether the action is offered, and
    // whether the list is open.
    let shown = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = ws.read(cx);
            let rows = match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Timeline { rows, .. }) => {
                    rows.iter().map(|r| (r.key, r.pinned)).collect()
                }
                _ => Vec::new(),
            };
            (rows, ws.pins_offered(), ws.pinned_snap(panel).is_some())
        })
    };
    ws.update(cx, |ws, _| {
        account(ws, "pins", ON);
        let list = vec![message_row(900, true)];
        ws.show_pinned_list(panel, 0, ROOM, list, None);
    });
    for reason in [ON, GateReason::Room] {
        set(cx, reason);
        assert_eq!(shown(cx), (vec![(7, true)], true, true), "{reason:?}");
        assert_eq!(pressable(cx, &button), 1, "{reason:?}");
    }
    assert_eq!(*closed.lock().expect("the list"), []);
    set(cx, GateReason::Flag);
    assert_eq!(shown(cx), (vec![(7, false)], false, false));
    assert_eq!(pressable(cx, &button), 0);
    assert_eq!(*closed.lock().expect("the list"), [ROOM]);
}

/// A report dialog that is open when reporting is switched off closes, so
/// nothing can be sent from it.
#[gpui::test]
fn reporting_off_closes_its_dialog(cx: &mut TestAppContext) {
    let (ws, cx, panel, _) = timeline(cx);
    let after = |cx: &mut VisualTestContext, reason| {
        ws.update_in(cx, |ws, window, cx| {
            account(ws, "reporting", reason);
            ws.open_report_dialog(Subject::Room, panel, 0, ROOM, false, window, cx);
            ws.close_reports_off();
        });
        cx.update(|_, cx| ws.read(cx).report_snap(panel, cx).is_some())
    };
    assert!(after(cx, ON));
    assert!(!after(cx, GateReason::Flag));
}

/// A thread's reply count opens the thread where threads are on. Where they
/// are off it still says how many replies there are, and is nothing to
/// press.
#[gpui::test]
fn a_reply_count_is_no_button_where_threads_are_off(cx: &mut TestAppContext) {
    let (ws, cx, panel, _) = timeline(cx);
    let mut root = message_row(7, false);
    root.thread = Some(RowThread::Root(Arc::new(RootSummary {
        thread: ThreadKey(7),
        replies: 3,
        latest_sender: None,
        latest_body: None,
        info: None,
    })));
    feed(
        &ws,
        cx,
        vec![VectorDiff::Reset {
            values: [root].into_iter().collect(),
        }],
    );
    let count = format!("timeline.{panel}.row.7.thread");
    for (reason, buttons) in [(ON, 1), (GateReason::Flag, 0)] {
        ws.update(cx, |ws, cx| {
            account(ws, "threads", reason);
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(pressable(cx, &count), buttons, "{reason:?}");
        let replies = cx.update(|_, cx| {
            let ws = ws.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Timeline { rows, .. }) => rows
                    .iter()
                    .filter_map(|r| r.thread.as_ref()?.replies)
                    .collect(),
                _ => Vec::new(),
            }
        });
        assert_eq!(replies, [3], "{reason:?}");
    }
}
