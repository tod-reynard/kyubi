// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the list of reports (D1160): opened from the log view by
//! key and by button, walked, read, copied, and a report deleted after a
//! question, with the keys alone and with the mouse alone (D200).

use std::sync::{Arc, Mutex};

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use kyubi_settings::groups::KeymapPreset;

use super::account_page_tests::{run, status};
use super::preset_tests::workspace_with;
use super::{Workspace, log_actions};
use crate::actions;
use crate::reports::{Report, ReportKind, Reports, ReportsGlobal};

/// The reports of a test, newest first, and the names of those deleted.
#[derive(Default)]
struct Kept {
    all: Mutex<Option<Vec<Report>>>,
    fails: bool,
}

impl Reports for Kept {
    fn all(&self) -> Option<Vec<Report>> {
        self.all.lock().unwrap().clone()
    }

    fn delete(&self, name: &str) -> bool {
        if let Some(all) = self.all.lock().unwrap().as_mut()
            && !self.fails
        {
            all.retain(|report| report.name != name);
        }
        !self.fails
    }
}

fn report(name: &str, kind: ReportKind) -> Report {
    Report {
        name: name.to_owned(),
        kind,
        at_ms: Some(1_767_225_605_000),
        text: format!("{name} is here\n\n  0  kyubi.exe+0x1\n       a_function"),
    }
}

fn two() -> Arc<Kept> {
    Arc::new(Kept {
        all: Mutex::new(Some(vec![
            report("second", ReportKind::Freeze { seconds: Some(12) }),
            report("first", ReportKind::Panic),
        ])),
        fails: false,
    })
}

fn window(cx: &mut TestAppContext, kept: Arc<Kept>) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| cx.set_global(ReportsGlobal(kept)));
    let (workspace, cx) = workspace_with(cx, KeymapPreset::Vim);
    run(cx, actions::OpenLog);
    (workspace, cx)
}

/// The text shown and whether it asks, while the list is open.
fn shown(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<(String, bool)> {
    cx.run_until_parked();
    cx.update(|_, cx| {
        let open = workspace.read(cx).freeze_reports.clone()?;
        Some(open.read(cx).shown())
    })
}

fn starts(shown: Option<(String, bool)>, with: &str, asking: bool) -> bool {
    shown.is_some_and(|(text, asks)| text.starts_with(with) && asks == asking)
}

fn click(cx: &mut VisualTestContext, what: &'static str) {
    cx.run_until_parked();
    let at = cx
        .debug_bounds(what)
        .unwrap_or_else(|| panic!("{what} is not drawn"))
        .center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn the_keys_alone_read_copy_and_delete(cx: &mut TestAppContext) {
    let kept = two();
    let (workspace, cx) = window(cx, Arc::clone(&kept));
    cx.simulate_keystrokes("r");
    assert!(starts(shown(&workspace, cx), "second", false));
    cx.simulate_keystrokes("j");
    assert!(starts(shown(&workspace, cx), "first", false));
    cx.simulate_keystrokes("y");
    assert_eq!(status(&workspace, cx).as_deref(), Some("Report copied"));

    cx.simulate_keystrokes("enter");
    assert!(
        starts(shown(&workspace, cx), "first", false),
        "asks for nothing"
    );
    cx.simulate_keystrokes("d");
    assert!(starts(shown(&workspace, cx), "first", true));
    cx.simulate_keystrokes("k");
    assert!(starts(shown(&workspace, cx), "first", true), "it waits");
    cx.simulate_keystrokes("escape");
    assert!(starts(shown(&workspace, cx), "first", false), "it was kept");
    cx.simulate_keystrokes("d enter");
    assert!(starts(shown(&workspace, cx), "second", false));
    assert_eq!(kept.all().map(|all| all.len()), Some(1));

    cx.simulate_keystrokes("escape");
    assert!(shown(&workspace, cx).is_none());
    cx.simulate_keystrokes("r");
    assert!(
        shown(&workspace, cx).is_some(),
        "the log has the keys again"
    );
}

#[gpui::test]
fn the_mouse_alone_reads_and_deletes(cx: &mut TestAppContext) {
    let kept = two();
    let (workspace, cx) = window(cx, Arc::clone(&kept));
    run(cx, log_actions::OpenReports);
    click(cx, "freeze-report-1");
    assert!(starts(shown(&workspace, cx), "first", false));
    click(cx, "freeze-reports-copy");
    assert_eq!(status(&workspace, cx).as_deref(), Some("Report copied"));
    click(cx, "freeze-reports-delete");
    assert!(starts(shown(&workspace, cx), "first", true));
    click(cx, "freeze-reports-keep");
    assert!(starts(shown(&workspace, cx), "first", false));
    assert_eq!(kept.all().map(|all| all.len()), Some(2));
    click(cx, "freeze-reports-delete");
    assert!(starts(shown(&workspace, cx), "first", true), "asks again");
    click(cx, "freeze-reports-yes");
    assert_eq!(kept.all().map(|all| all.len()), Some(1));
    assert!(starts(shown(&workspace, cx), "second", false));
    click(cx, "freeze-reports-close");
    assert!(shown(&workspace, cx).is_none());
}

/// Without a report, or where they cannot be read or deleted, it says so.
#[gpui::test]
fn what_cannot_be_shown_is_said(cx: &mut TestAppContext) {
    let kept = Arc::new(Kept {
        all: Mutex::new(Some(vec![report("only", ReportKind::Unreadable)])),
        fails: true,
    });
    let (workspace, cx) = window(cx, Arc::clone(&kept));
    let note = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|_, cx| {
            let open = workspace.read(cx).freeze_reports.clone()?;
            open.read(cx).note()
        })
    };
    cx.simulate_keystrokes("r");
    assert_eq!(note(cx), None);
    cx.simulate_keystrokes("d enter");
    assert_eq!(note(cx), Some("The report could not be deleted"));
    cx.simulate_keystrokes("escape");
    *kept.all.lock().unwrap() = Some(Vec::new());
    cx.simulate_keystrokes("r");
    assert_eq!(note(cx), Some("There are no reports"));
    cx.simulate_keystrokes("d y j escape");
    *kept.all.lock().unwrap() = None;
    cx.simulate_keystrokes("r");
    assert_eq!(note(cx), Some("The reports could not be read"));
}

/// Found by a live run: the action that opened the list puts it away, and a
/// report that comes while it is open is listed, with what was selected and
/// asked left as it was.
#[gpui::test]
fn the_open_list_takes_a_new_report_and_is_put_away(cx: &mut TestAppContext) {
    let kept = two();
    let (workspace, cx) = window(cx, Arc::clone(&kept));
    run(cx, log_actions::OpenReports);
    cx.simulate_keystrokes("j d");
    assert!(starts(shown(&workspace, cx), "first", true));
    let third = report("third", ReportKind::Freeze { seconds: Some(6) });
    kept.all.lock().unwrap().as_mut().unwrap().insert(0, third);
    workspace.update(cx, |workspace, cx| workspace.say_report("A report", cx));
    assert!(
        starts(shown(&workspace, cx), "first", true),
        "it still asks"
    );
    cx.simulate_keystrokes("escape k k");
    assert!(
        starts(shown(&workspace, cx), "third", false),
        "it is listed"
    );

    run(cx, log_actions::OpenReports);
    assert_eq!(shown(&workspace, cx), None, "it is put away");
    run(cx, log_actions::OpenReports);
    assert!(shown(&workspace, cx).is_some(), "and opens again");
}
