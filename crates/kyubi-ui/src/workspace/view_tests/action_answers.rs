// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what the automation endpoint's `do` is told of the action
//! it dispatched (`Workspace::before_action`, `Workspace::action_answer`):
//! the refusal or the failure that action left in the status line, never a
//! success's text and never what an earlier action left there. The runs are
//! those walked in verification.md §19, "When the endpoint asks"; the one
//! of a request refused after the mark, and what a read behind an await
//! would break, are the endpoint's (`kyubi-automation`'s `do_tests`).

use std::rc::Rc;
use std::sync::Arc;

use gpui::{Action, App, Entity, TestAppContext, VisualTestContext};
use kyubi_core::action_answer::DoAnswer;
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_feature_api::actions::ActionCx;
use kyubi_feature_api::host;
use kyubi_matrix::account::rows::{RoomKey, RowKey};

use super::super::link_opener::actions::CopyPermalink;
use super::super::status::StatusLine;
use super::super::{ActionAnswer, Workspace};
use super::source::{message, shown, status};
use crate::accounts::CopySource;
use crate::actions::palette;
use crate::clipboard::{Clipboard, ClipboardError, ClipboardGlobal, Copied};

/// Dispatches `action` as the endpoint's `do` does, and reads its answer
/// at the same moment: before any task runs.
fn answer(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    action: &impl Action,
) -> ActionAnswer {
    cx.update(|window, cx| {
        workspace.update(cx, |ws, _| ws.before_action());
        window.dispatch_action(action.boxed_clone(), cx);
    });
    cx.update(|_, cx| workspace.read(cx).action_answer())
}

/// A refusal with this text.
fn refused(text: &str) -> ActionAnswer {
    ActionAnswer {
        answer: DoAnswer::Refused,
        text: text.to_owned(),
    }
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
    let no_source = refused("Refused: no source to copy");
    assert_eq!(answer(&workspace, cx, &CopySource), no_source);
    assert_eq!(answer(&workspace, cx, &CopySource), no_source, "again");

    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(5));
    });
    assert_eq!(
        answer(&workspace, cx, &CopySource).answer,
        DoAnswer::Dispatched,
        "a success"
    );
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Source copied"),
        "which the window still shows"
    );
}

/// A stale text: a refusal of a key the user pressed, which no `do`
/// dispatched, is not the answer of an action that says nothing, nor of the
/// one after it, and stays on the screen.
#[gpui::test]
fn an_earlier_refusal_is_not_the_next_actions_answer(cx: &mut TestAppContext) {
    let (workspace, cx, _) = shown(cx, vec![message(5)]);
    cx.update(|window, cx| window.dispatch_action(CopySource.boxed_clone(), cx));
    let stale = Some("Refused: no source to copy");
    assert_eq!(status(&workspace, cx).as_deref(), stale);
    for quiet in [&palette::Open as &dyn Action, &palette::Close] {
        cx.update(|window, cx| {
            workspace.update(cx, |ws, _| ws.before_action());
            window.dispatch_action(quiet.boxed_clone(), cx);
        });
        let answer = cx.update(|_, cx| workspace.read(cx).action_answer());
        assert_eq!(answer.answer, DoAnswer::Dispatched, "{}", quiet.name());
        assert_eq!(status(&workspace, cx).as_deref(), stale, "{}", quiet.name());
        cx.run_until_parked();
    }
}

/// An empty line answers nothing, and has no text to answer with.
#[gpui::test]
fn an_empty_line_answers_nothing(cx: &mut TestAppContext) {
    let (workspace, cx, _) = shown(cx, vec![message(5)]);
    workspace.update(cx, |ws, _| ws.status = None);
    assert_eq!(
        answer(&workspace, cx, &palette::Open),
        ActionAnswer {
            answer: DoAnswer::Dispatched,
            text: String::new(),
        }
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
        ActionAnswer {
            answer: DoAnswer::Failed,
            text: "Source not copied: the clipboard could not be used".to_owned(),
        }
    );
}

/// A late result after the read: `timeline::CopyPermalink` asks the account
/// first, and when the account's answer lands after another action was
/// dispatched, that action is not blamed for it.
#[gpui::test]
fn a_late_result_is_no_actions_answer(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, vec![message(5)]);
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(5));
    });
    let asked = answer(&workspace, cx, &CopyPermalink);
    assert_eq!(
        asked.answer,
        DoAnswer::Dispatched,
        "asked, with no answer yet"
    );
    assert_eq!(
        answer(&workspace, cx, &CopySource).answer,
        DoAnswer::Dispatched
    );
    cx.run_until_parked();
    let said = status(&workspace, cx).expect("the account's answer landed");
    assert!(said.starts_with("Refused"), "{said}");
}

/// A late result before the mark: the account's refusal is in the line when
/// the next action is dispatched, which says nothing and does not answer
/// for it. The refusal carries a new mark until then, so it would answer a
/// `do` that did not pass it.
#[gpui::test]
fn a_late_result_is_passed_by_the_next_action(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, vec![message(5)]);
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(5));
    });
    let asked = answer(&workspace, cx, &CopyPermalink);
    assert_eq!(asked.answer, DoAnswer::Dispatched);
    cx.run_until_parked();
    let late = cx.update(|_, cx| workspace.read(cx).action_answer());
    assert_eq!(late.answer, DoAnswer::Refused, "landed, and not passed yet");

    let next = answer(&workspace, cx, &palette::Open);
    assert_eq!(next.answer, DoAnswer::Dispatched);
    assert_eq!(
        status(&workspace, cx),
        Some(late.text),
        "the line keeps the text"
    );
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
        refused("Select a poll first")
    );
}

/// A refusal is drawn as its reason alone, which begins as a sentence does,
/// unless its first word is typed somewhere as it stands. Every other text
/// is drawn as it is;
/// a screen reader gets the whole text (`status_bar.rs`).
#[test]
fn a_refusal_is_drawn_as_a_sentence() {
    for (line, drawn) in [
        (
            StatusLine::from("Refused: write the message first"),
            "Write the message first",
        ),
        (
            StatusLine::from("Refused: élan is no room"),
            "Élan is no room",
        ),
        (
            StatusLine::from("Refused: 8 files are being saved already"),
            "8 files are being saved already",
        ),
        (
            StatusLine::from("Refused: /topic: it has no text"),
            "/topic: it has no text",
        ),
        (
            StatusLine::from("Refused: advanced.logs.filter was not set"),
            "advanced.logs.filter was not set",
        ),
        (StatusLine::from("Refused"), "Refused"),
        (
            StatusLine::refused("Poll not sent: polls are off here"),
            "Poll not sent: polls are off here",
        ),
        (
            StatusLine::failed("Refused: by the homeserver"),
            "Refused: by the homeserver",
        ),
        (StatusLine::from("source copied"), "source copied"),
    ] {
        assert_eq!(line.drawn(), drawn, "{line:?}");
    }
}

/// Which texts are refusals: those that start with "Refused", and the few
/// that say so themselves. It pins the literal the shell compares with
/// (D88, proposed), no shorter and no longer, and so what Q331 asks about:
/// "Join failed" is no refusal today.
#[test]
fn a_text_is_a_refusal_by_its_first_word() {
    for (line, refusal) in [
        (StatusLine::from("Refused: select a message first"), true),
        (StatusLine::from("Refused"), true),
        (StatusLine::from("Refuse: no message selected"), false),
        (StatusLine::from("refused: no message selected"), false),
        (StatusLine::from("Not Refused"), false),
        (StatusLine::from("Join failed"), false),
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
