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
use kyubi_feature_api::host::HostRequest;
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

/// A timeline of room 1 with rows 7 and 900, whose pinned list is shown with
/// `pinned`, none selected.
fn with_pins<'a>(
    cx: &'a mut TestAppContext,
    handle: Arc<dyn AccountHandle>,
    pinned: &[u64],
) -> (Entity<Workspace>, u64, &'a mut VisualTestContext) {
    let (workspace, cx) = workspace(cx, handle);
    let panel = workspace.update_in(cx, |ws, window, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            model.timelines.insert(
                RoomKey(1),
                [message_row(7, true), message_row(900, true)]
                    .into_iter()
                    .collect(),
            );
        }
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        ws.layout.focused_panel().raw()
    });
    cx.run_until_parked();
    workspace.update(cx, |ws, cx| {
        let rows = pinned.iter().map(|key| message_row(*key, true)).collect();
        ws.show_pinned_list(panel, 0, RoomKey(1), rows, None);
        cx.notify();
    });
    cx.run_until_parked();
    (workspace, panel, cx)
}

/// The pinned list's selected entry and the timeline's selected row.
fn chosen(
    workspace: &Entity<Workspace>,
    panel: u64,
    cx: &mut VisualTestContext,
) -> (Option<u64>, Option<RowKey>) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        (
            ws.pinned_snap(panel).and_then(|p| p.selected),
            ws.timeline_ui.get(&panel).and_then(|u| u.selected),
        )
    })
}

/// A click on an entry of the pinned list selects it and goes to its event:
/// to the row the actor finds, or in an event panel where the timeline has
/// not loaded it.
#[gpui::test]
fn a_click_on_a_pinned_message_goes_to_it(cx: &mut TestAppContext) {
    let focuses = super::Focuses::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(super::Locating {
        acct: AcctId::new_random(),
        focuses: Arc::clone(&focuses),
    });
    let (workspace, panel, cx) = with_pins(cx, handle, &[900, 901]);
    super::click(cx, ".pinned.entry.900");
    assert_eq!(chosen(&workspace, panel, cx), (Some(900), Some(RowKey(7))));
    assert!(focuses.lock().is_ok_and(|f| f.is_empty()));

    super::click(cx, ".pinned.entry.901");
    assert_eq!(
        chosen(&workspace, panel, cx),
        (Some(901), Some(RowKey(7))),
        "the timeline keeps its place"
    );
    assert_eq!(
        focuses.lock().map(|f| f.len()).ok(),
        Some(1),
        "an event panel opens"
    );
}

/// Once a message of the timeline is chosen by the pointer, as its menu does
/// before it runs an entry, "Unpin" takes that message's pin off, and not
/// the one of the entry the pinned list had selected.
#[gpui::test]
fn unpin_acts_on_the_message_chosen_last(cx: &mut TestAppContext) {
    let seen: Arc<std::sync::Mutex<Vec<super::RowCommand>>> = Arc::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(super::RowActing {
        acct: AcctId::new_random(),
        seen: Arc::clone(&seen),
    });
    let (workspace, panel, cx) = with_pins(cx, handle, &[900, 7]);
    let unpin = |cx: &mut VisualTestContext| {
        workspace
            .update_in(cx, |ws, window, cx| {
                ws.host_request(HostRequest::UnpinSelected, panel, window, cx)
            })
            .expect("the request is taken");
        cx.run_until_parked();
    };
    cx.dispatch_action(SelectPinned { entry: 900 });
    cx.run_until_parked();
    unpin(cx);
    cx.dispatch_action(crate::accounts::SelectRow { row: 7 });
    cx.run_until_parked();
    assert_eq!(chosen(&workspace, panel, cx), (None, Some(RowKey(7))));
    unpin(cx);
    let seen = seen.lock().map_or_default(|s| s.clone());
    assert_eq!(
        seen,
        [
            super::RowCommand::Unpin(900, false),
            super::RowCommand::Unpin(7, false)
        ]
    );
}
