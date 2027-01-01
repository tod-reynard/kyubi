// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of a feature module that is not active, as where the server
//! does not support it: nothing of it is left to press, and what others
//! sent stays.

use std::sync::Arc;

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_core::layout::OpenKind;
use kyubi_feature_api::ModuleId;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::facts::ServerFactsData;
use kyubi_matrix::account::rows::{RoomKey, RootSummary, RowThread};
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::{feed, message_row, workspace};
use crate::snapshot::ModelSnap;

const ROOM: RoomKey = RoomKey(1);

/// An actor that takes every command.
struct Quiet {
    acct: AcctId,
}

impl AccountHandle for Quiet {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, _command: Command) -> Result<(), ActorGone> {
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
/// that panel.
fn timeline(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext, u64) {
    let acct = AcctId::new_random();
    let (ws, cx) = workspace(cx, Arc::new(Quiet { acct }));
    ws.update_in(cx, |ws, window, cx| {
        ws.open_room(0, ROOM, OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| ws.read(cx).layout.focused_panel().raw());
    (ws, cx, panel)
}

/// How many things to press are drawn whose ID ends with `end`.
fn pressable(cx: &mut VisualTestContext, end: &str) -> usize {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let drawn = crate::a11y::Pressables::drawn(window, cx);
        drawn.iter().filter(|d| d.id.ends_with(end)).count()
    })
}

/// A thread's reply count opens the thread where threads work. Where the
/// server does not support them it still says how many replies there are, and is nothing to
/// press.
#[gpui::test]
fn a_reply_count_is_no_button_where_threads_do_not_work(cx: &mut TestAppContext) {
    let (ws, cx, panel) = timeline(cx);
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
    for (reason, buttons) in [(ON, 1), (GateReason::Server, 0)] {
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
