// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what the automation endpoint's `do` is told of the action
//! it dispatched (`Workspace::before_action`, `Workspace::action_answer`):
//! the refusal or the failure that action left in the status line, never a
//! success's text and never what an earlier action left there.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{Action, App, Entity, TestAppContext, VisualTestContext};
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_feature_api::actions::ActionCx;
use kyubi_feature_api::host;
use kyubi_matrix::account::rows::{RoomKey, RowKey};

use super::super::link_opener::actions::CopyPermalink;
use super::super::status::StatusLine;
use super::super::{ActionError, Workspace};
use super::source::{message, shown, status};
use crate::accounts::CopySource;
use crate::clipboard::{Clipboard, ClipboardError, ClipboardGlobal, Copied};

/// Dispatches `action` as the endpoint's `do` does, and reads its answer
/// at the same moment: before any task runs.
fn answer(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    action: &impl Action,
) -> Option<ActionError> {
    workspace.update(cx, |ws, _| ws.before_action());
    cx.update(|window, cx| window.dispatch_action(action.boxed_clone(), cx));
    cx.update(|_, cx| workspace.read(cx).action_answer())
}

/// A clipboard that refuses every copy.
struct Refusing;

impl Clipboard for Refusing {
    fn copy(&self, _text: &str, _cx: &mut App) -> Result<Copied, ClipboardError> {
        Err(ClipboardError::Os)
    }
}

/// The same refusal twice is each action's own answer, though the status
/// line's text does not change; a copy made after it answers nothing, and
/// neither does the text it leaves.
#[gpui::test]
fn each_action_answers_for_itself(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, vec![message(5)]);
    let refused = Some(ActionError::Refused(
        "Refused: no source to copy".to_owned(),
    ));
    assert_eq!(answer(&workspace, cx, &CopySource), refused);
    assert_eq!(answer(&workspace, cx, &CopySource), refused, "again");

    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(5));
    });
    assert_eq!(answer(&workspace, cx, &CopySource), None, "a success");
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Source copied"),
        "which the window still shows"
    );
}

/// What an earlier action left in the status line is not the answer of one
/// that says nothing, and stays on the screen.
#[gpui::test]
fn an_earlier_refusal_is_not_the_next_actions_answer(cx: &mut TestAppContext) {
    let (workspace, cx, _) = shown(cx, vec![message(5)]);
    assert!(answer(&workspace, cx, &CopySource).is_some(), "refused");
    workspace.update(cx, |ws, _| ws.before_action());
    assert_eq!(
        cx.update(|_, cx| workspace.read(cx).action_answer()),
        None,
        "nothing was dispatched since"
    );
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: no source to copy")
    );
}

/// A copy the clipboard refused is a failure, not a refusal of kyubi's.
#[gpui::test]
fn a_failed_copy_is_a_failure(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, vec![message(5)]);
    let refusing: Rc<dyn Clipboard> = Rc::new(Refusing);
    cx.update(|_, cx| cx.set_global(ClipboardGlobal(refusing)));
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(5));
    });
    assert_eq!(
        answer(&workspace, cx, &CopySource),
        Some(ActionError::Failed(
            "Source not copied: the clipboard could not be used".to_owned()
        ))
    );
}

/// An answer a task brings is not the action's: `timeline::CopyPermalink`
/// asks the account first, and when the account's answer lands after
/// another action was dispatched, that action is not blamed for it.
#[gpui::test]
fn a_late_result_is_no_actions_answer(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, vec![message(5)]);
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(5));
    });
    let asked = answer(&workspace, cx, &CopyPermalink);
    assert_eq!(asked, None, "asked, with no answer yet");
    assert_eq!(answer(&workspace, cx, &CopySource), None);
    cx.run_until_parked();
    let said = status(&workspace, cx).expect("the account's answer landed");
    assert!(said.starts_with("Refused"), "{said}");
}

/// What a feature module tells says why its action did nothing
/// (`ViewHost::tell`), so it is a refusal whatever its first word.
#[gpui::test]
fn a_modules_text_is_a_refusal(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, vec![message(5)]);
    workspace.update(cx, |ws, _| ws.before_action());
    let told = cx.update(|window, cx| {
        let account = Arc::clone(&workspace.read(cx).accounts[0].handle);
        let action = ActionCx {
            account,
            room: Some(RoomKey(1)),
            resolution: Resolution {
                active: true,
                tier: ServerTier::Unstable,
                reason: GateReason::Active(ServerTier::Unstable),
            },
            panel,
        };
        host::tell("Select a poll first".to_owned(), &action, window, cx)
    });
    assert!(told.is_ok(), "the workspace is the window's host");
    assert_eq!(
        cx.update(|_, cx| workspace.read(cx).action_answer()),
        Some(ActionError::Refused("Select a poll first".to_owned()))
    );
}

/// Which texts are refusals: those that start with "Refused", and the few
/// that say so themselves.
#[test]
fn a_text_is_a_refusal_by_its_first_word() {
    for (line, refusal) in [
        (StatusLine::from("Refused: no row selected"), true),
        (StatusLine::from("Source copied".to_owned()), false),
        (StatusLine::from("Starting the direct chat"), false),
        (
            StatusLine::refused("Poll not sent: polls are off here"),
            true,
        ),
        (StatusLine::failed("Send failed: no answer"), false),
    ] {
        assert_eq!(
            line == StatusLine::refused(line.text()),
            refusal,
            "{line:?}"
        );
    }
}
