// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the absolute selects that the accessibility Click
//! handlers of a timeline panel's pinned-events entries and of an event
//! panel's rows dispatch (D25; ui-and-keyboard.md, Accessibility):
//! `timeline::SelectPinned` and `event::SelectRow` select what the panel
//! lists, by key, and refuse what it does not.

use std::sync::Arc;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::focused::FocusTarget;
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::storage::AcctId;

use super::super::focused::actions::SelectRow;
use super::super::pins::actions::SelectPinned;
use super::super::{PanelKind, Workspace};
use super::{message_row, workspace};
use crate::snapshot::ModelSnap;

/// An actor that takes every command and answers none.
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

/// Whether the status line refuses something.
fn refused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| {
        workspace
            .read(cx)
            .status
            .as_ref()
            .is_some_and(|s| s.starts_with("Refused"))
    })
}

/// `timeline::SelectPinned` selects an entry of the focused timeline's
/// shown list; `event::SelectRow` selects a row of the focused event
/// panel, which until then has its event selected, and the event stays
/// its target.
#[gpui::test]
fn pinned_entries_and_event_rows_are_selected_by_key(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Quiet {
        acct: AcctId::new_random(),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let timeline = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    workspace.update(cx, |ws, _| {
        ws.show_pinned_list(
            timeline.raw(),
            0,
            RoomKey(1),
            vec![message_row(900, true), message_row(901, true)],
            Some(RowKey(900)),
        );
    });
    cx.run_until_parked();
    let pinned = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            workspace
                .read(cx)
                .pinned_snap(timeline.raw())
                .and_then(|p| p.selected)
        })
    };
    cx.dispatch_action(SelectPinned { entry: 901 });
    cx.run_until_parked();
    assert_eq!(pinned(cx), Some(901));
    assert!(!refused(&workspace, cx));
    cx.dispatch_action(SelectPinned { entry: 7 });
    cx.run_until_parked();
    assert_eq!(pinned(cx), Some(901), "no entry 7");
    assert!(refused(&workspace, cx));

    workspace.update_in(cx, |ws, window, cx| {
        let target = FocusTarget::Pinned(RowKey(901));
        ws.open_focused(timeline, 0, RoomKey(1), target, window, cx);
    });
    cx.run_until_parked();
    let focus = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_kind(ws.layout.focused_panel()) {
            PanelKind::Event(_, _, focus) => Some(focus),
            _ => None,
        }
    });
    let focus = focus.expect("the event panel is focused");
    workspace.update(cx, |ws, _| {
        ws.show_focused_rows(
            focus,
            0,
            vec![message_row(50, false), message_row(51, true)],
            Some(RowKey(51)),
        );
    });
    cx.run_until_parked();
    let event = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Event {
                    target, selected, ..
                }) => Some((target, selected)),
                _ => None,
            }
        })
    };
    assert_eq!(event(cx), Some((Some(51), Some(51))), "the event selected");
    cx.dispatch_action(SelectRow { row: 50 });
    cx.run_until_parked();
    assert_eq!(
        event(cx),
        Some((Some(51), Some(50))),
        "another row selected, the event still the target"
    );
    assert!(!refused(&workspace, cx));
    cx.dispatch_action(SelectRow { row: 99 });
    cx.run_until_parked();
    assert_eq!(event(cx), Some((Some(51), Some(50))), "no row 99");
    assert!(refused(&workspace, cx));
}
