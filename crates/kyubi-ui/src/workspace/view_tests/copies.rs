// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what the status line says of a plain copy
//! (`crate::clipboard`): `timeline::CopySource`, `timeline::CopyPermalink`
//! and a link's copy each say the text was copied only when the clipboard
//! took it, say it was not when the clipboard refused, and claim nothing
//! where the platform does not answer (Wayland).

use std::cell::RefCell;
use std::rc::Rc;

use eyeball_im::VectorDiff;
use gpui::{App, Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::rows::{RoomKey, RowKey};

use super::super::Workspace;
use super::super::link_opener::actions as link;
use super::super::rich_rows::actions::OpenLink;
use super::links::{self, PERMALINK, permalinking};
use super::source::{message, shown, status};
use super::{feed, workspace};
use crate::accounts::CopySource;
use crate::clipboard::{Clipboard, ClipboardError, ClipboardGlobal, Copied};

/// A clipboard that answers every copy the same way and keeps what it was
/// given.
struct Answering {
    answer: Result<Copied, ClipboardError>,
    given: RefCell<Vec<String>>,
}

impl Clipboard for Answering {
    fn copy(&self, text: &str, _cx: &mut App) -> Result<Copied, ClipboardError> {
        self.given.borrow_mut().push(text.to_owned());
        self.answer
    }
}

/// Every answer a clipboard gives, with what follows the copied thing's
/// name on the status line.
const ANSWERS: [(Result<Copied, ClipboardError>, &str); 3] = [
    (Ok(Copied::Made), "copied"),
    (
        Err(ClipboardError::Os),
        "not copied: the clipboard could not be used",
    ),
    (
        Ok(Copied::Unknown),
        "sent to the clipboard, which does not say whether it took it",
    ),
];

/// Installs a clipboard that answers `answer`.
fn install(cx: &mut VisualTestContext, answer: Result<Copied, ClipboardError>) -> Rc<Answering> {
    let clipboard = Rc::new(Answering {
        answer,
        given: RefCell::default(),
    });
    let installed: Rc<dyn Clipboard> = Rc::<Answering>::clone(&clipboard);
    cx.update(|_, cx| cx.set_global(ClipboardGlobal(installed)));
    clipboard
}

/// Runs `act` once for each answer and checks the status line names `what`
/// with it, and that the clipboard was given one text, once: a refused copy
/// is not tried again.
fn each_answer(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    what: &str,
    text: &str,
    act: impl Fn(&mut VisualTestContext),
) {
    for (answer, said) in ANSWERS {
        let clipboard = install(cx, answer);
        act(cx);
        cx.run_until_parked();
        assert_eq!(
            status(workspace, cx),
            Some(format!("{what} {said}")),
            "{answer:?}"
        );
        let given = clipboard.given.borrow();
        assert_eq!(given.len(), 1, "{answer:?}: one try");
        assert!(given[0].contains(text), "{answer:?}");
        assert!(
            cx.read_from_clipboard().is_none(),
            "only the installed clipboard is used"
        );
    }
}

/// `timeline::CopySource` of a timeline panel's selected row.
#[gpui::test]
fn a_source_is_copied_only_when_the_clipboard_took_it(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, vec![message(5)]);
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(5));
    });
    each_answer(&workspace, cx, "Source", "m.room.message", |cx| {
        cx.dispatch_action(CopySource);
    });
}

/// `timeline::CopyPermalink`, whose copy is made once the account answers.
#[gpui::test]
fn a_permalink_is_copied_only_when_the_clipboard_took_it(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx, permalinking());
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    feed(
        &workspace,
        cx,
        vec![VectorDiff::Reset {
            values: [message(5)].into_iter().collect(),
        }],
    );
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(5));
    });
    each_answer(&workspace, cx, "Permalink", PERMALINK, |cx| {
        cx.dispatch_action(link::CopyPermalink);
    });
}

/// A link's copy: `link::Copy` where the panel asked to open it, and
/// `link::Confirm` where the account's policy offers the copy alone.
#[gpui::test]
fn a_link_is_copied_only_when_the_clipboard_took_it(cx: &mut TestAppContext) {
    let href = "https://example.org/copied";
    for (name, policy, confirm) in [
        ("copies-open", NetworkPolicy::Direct, false),
        ("copies-only", NetworkPolicy::Tor, true),
    ] {
        let (workspace, cx, _) = links::shown(cx, name, Some((policy, false)), href);
        each_answer(&workspace, cx, "Link", href, |cx| {
            cx.dispatch_action(OpenLink::default());
            cx.run_until_parked();
            if confirm {
                cx.dispatch_action(link::Confirm);
            } else {
                cx.dispatch_action(link::Copy);
            }
        });
        assert_eq!(cx.opened_url(), None);
    }
}

/// With no clipboard installed a test's copy goes to GPUI's test clipboard,
/// and is made when that holds the text.
#[gpui::test]
fn an_uninstalled_clipboard_is_gpuis_in_tests(cx: &mut TestAppContext) {
    let copied = cx.update(|cx| crate::clipboard::copy("a plain text", cx));
    assert_eq!(copied, Ok(Copied::Made));
    let held = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(held.as_deref(), Some("a plain text"));
}
