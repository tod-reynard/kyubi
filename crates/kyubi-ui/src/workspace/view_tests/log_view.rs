// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the log viewer (`log_view.rs`, D108, D155): it opens in
//! the bottom dock, tall enough to read while nobody has sized it; the
//! core's filter keeps a session's records by level and by the focused
//! panel's account; the columns sort, and only the order by time follows
//! the newest record; a copy holds the values and goes only through the
//! secret clipboard, and a redacted copy holds the tags in their place;
//! no value reaches the snapshot; a term the core ignores is named on the
//! status line; and the session filter is written at session scope,
//! reloaded, refused when it does not parse, and reset to what the run
//! started with.
//!
//! Every record here is synthetic.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Entity, Modifiers, TestAppContext, VisualTestContext, point, px};
use kyubi_core::layout::{OpenKind, Region};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{Options, Settings};
use zeroize::Zeroizing;

use super::super::log_view::actions::{
    self as log, ApplySessionFilter, ColumnArg, LevelArg, MarkRecord, Select, SelectTo, SetLevel,
    SortBy,
};
use super::super::{PanelKind, Workspace};
use super::rich::Quiet;
use super::source::status;
use super::workspace;
use crate::a11y::Pressables;
use crate::actions::OpenLog;
use crate::clipboard::{Clipboard, ClipboardError, ClipboardGlobal, Copied};
use crate::logs::{
    FieldValue, FilterReload, FilterReloadGlobal, LogRing, LogRingGlobal, LogText, Record,
};
use crate::secret_clipboard::{SecretClipboard, SecretClipboardGlobal, SecretCopy};
use crate::settings::SettingsGlobal;
use crate::snapshot::{LogRowSnap, ModelSnap};
use crate::views::ViewKind;

/// What every value in [`records`] starts with, so a test can look for any
/// of them in a copy or a snapshot.
const VALUE: &str = "VALUE-";

/// What the redactor put in the place of each identifier in [`records`].
const TAG: &str = "<user::3f9a>";

/// The homeserver name the identifier-shaped values hold.
const SERVER: &str = "example.org";

/// A value kept in both forms: in the clear, and redacted to [`TAG`].
fn both(clear: String) -> FieldValue {
    FieldValue::Str(LogText::with_clear(TAG, Zeroizing::new(clear)))
}

/// A record of `level` from `target`, named `name`, in the account span of
/// `acct` when there is one.
fn record(
    level: &'static str,
    target: &str,
    name: &str,
    acct: Option<&AcctId>,
    fields: Vec<(&str, FieldValue)>,
) -> Record {
    Record {
        seq: 0,
        time_ms: 1_766_000_000_000,
        level,
        target: target.to_owned(),
        name: name.to_owned(),
        spans: acct.map_or_default(|a| vec![("acct".to_owned(), FieldValue::text(a.to_string()))]),
        fields: fields.into_iter().map(|(n, v)| (n.to_owned(), v)).collect(),
    }
}

/// A session's records, numbered 1 to 5: two of `ours` and one of
/// `theirs` at warn or above, and two below warn.
fn records(ours: &AcctId, theirs: &AcctId) -> Vec<Record> {
    vec![
        record(
            "info",
            "kyubi_matrix::sync",
            "sync.tick",
            Some(ours),
            vec![("rooms", FieldValue::Uint(3))],
        ),
        record(
            "warn",
            "kyubi_net",
            "net.retry",
            Some(ours),
            vec![("user", both(format!("{VALUE}@carol:{SERVER}")))],
        ),
        record(
            "error",
            "kyubi_matrix::send",
            "send.failed",
            Some(ours),
            vec![
                ("room", both(format!("{VALUE}!room:{SERVER}"))),
                ("reason", FieldValue::text(format!("{VALUE}timed out"))),
            ],
        ),
        record(
            "warn",
            "kyubi_net",
            "net.retry",
            Some(theirs),
            vec![("user", both(format!("{VALUE}@dave:{SERVER}")))],
        ),
        record(
            "debug",
            "kyubi_ui",
            "ui.frame",
            None,
            vec![("ms", FieldValue::Float(1.5))],
        ),
    ]
}

/// A workspace of one account whose room 1 is open in a timeline panel,
/// with a log ring holding [`records`] of that account and another, and
/// the log open: the account of the timeline panel is the one
/// `log::FilterFocusedAccount` filters by.
fn logging(
    cx: &mut TestAppContext,
) -> (Entity<Workspace>, &mut VisualTestContext, LogRing, AcctId) {
    let ours = AcctId::new_random();
    let theirs = AcctId::new_random();
    let ring = LogRing::default();
    for r in records(&ours, &theirs) {
        ring.push(r);
    }
    cx.update(|cx| cx.set_global(LogRingGlobal(ring.clone())));
    let (workspace, cx) = workspace(cx, Arc::new(Quiet { acct: ours }));
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    cx.dispatch_action(OpenLog);
    cx.run_until_parked();
    (workspace, cx, ring, ours)
}

/// The focused panel's log model, and its kind.
fn model(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (PanelKind, LogModel) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        let kind = ws.panel_kind(panel);
        match ws.panel_model(panel, cx) {
            Some(ModelSnap::Log {
                query,
                malformed,
                kept,
                rows,
                selected,
                range,
                chosen,
                marking,
                follow,
                sort_column,
                descending,
                session_filter,
                editing_session_filter,
                ..
            }) => (
                kind,
                LogModel {
                    query,
                    malformed,
                    kept,
                    rows,
                    selected,
                    range,
                    chosen,
                    marking,
                    follow,
                    sort: (sort_column, descending),
                    session_filter,
                    editing_session_filter,
                },
            ),
            other => panic!("go to the log first panel: {other:?}"),
        }
    })
}

/// What a test reads of a log panel's snapshot.
#[derive(Debug)]
struct LogModel {
    query: String,
    malformed: Vec<(usize, &'static str)>,
    kept: usize,
    rows: Vec<LogRowSnap>,
    selected: Option<u64>,
    range: Option<(u64, u64)>,
    chosen: usize,
    marking: bool,
    follow: bool,
    /// The column sorted by, and whether its order is reversed.
    sort: (&'static str, bool),
    session_filter: bool,
    editing_session_filter: bool,
}

/// The sequence numbers of a model's rows.
fn seqs(model: &LogModel) -> Vec<u64> {
    model.rows.iter().map(|r| r.seq).collect()
}

/// The numbers of the chosen rows, in the table's order.
fn chosen(model: &LogModel) -> Vec<u64> {
    let seqs: Vec<u64> = model
        .rows
        .iter()
        .filter(|r| r.chosen)
        .map(|r| r.seq)
        .collect();
    assert_eq!(seqs.len(), model.chosen, "the count says what the rows do");
    seqs
}

/// A plain clipboard that takes every copy and keeps it.
#[derive(Default)]
struct Plain {
    given: RefCell<Vec<String>>,
}

impl Clipboard for Plain {
    fn copy(&self, text: &str, _cx: &mut App) -> Result<Copied, ClipboardError> {
        self.given.borrow_mut().push(text.to_owned());
        Ok(Copied::Made)
    }
}

/// A secret clipboard that takes every copy and keeps it, or refuses every
/// one as a platform that cannot mark a copy does.
#[derive(Default)]
struct Marking {
    refuse: bool,
    given: RefCell<Vec<String>>,
}

impl SecretClipboard for Marking {
    fn copy(&self, text: &str) -> Result<SecretCopy, ClipboardError> {
        if self.refuse {
            return Err(ClipboardError::Unsupported);
        }
        self.given.borrow_mut().push(text.to_owned());
        Ok(SecretCopy::new(1))
    }

    fn clear_if_current(&self, _copy: SecretCopy) -> Result<bool, ClipboardError> {
        Ok(true)
    }
}

/// Installs both clipboards.
fn clipboards(cx: &mut VisualTestContext, refuse: bool) -> (Rc<Plain>, Rc<Marking>) {
    let plain = Rc::new(Plain::default());
    let marking = Rc::new(Marking {
        refuse,
        given: RefCell::default(),
    });
    let p: Rc<dyn Clipboard> = Rc::<Plain>::clone(&plain);
    let m: Rc<dyn SecretClipboard> = Rc::<Marking>::clone(&marking);
    cx.update(|_, cx| {
        cx.set_global(ClipboardGlobal(p));
        cx.set_global(SecretClipboardGlobal(m));
    });
    (plain, marking)
}

/// Whether `text` holds any value of [`records`] or anything shaped like a
/// Matrix identifier of theirs.
fn holds_a_value(text: &str) -> bool {
    text.contains(VALUE) || text.contains(SERVER) || text.contains("@carol")
}

/// The size of the bottom dock, in lines.
fn dock(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> u32 {
    cx.update(|_, cx| workspace.read(cx).layout.dock_size(Region::Bottom))
}

/// `workspace::OpenLog` opens the log in the bottom dock, sorted by time
/// and following its newest record; `log::SetLevel` rewrites the query
/// through the core and keeps the records at warn or above; a range is
/// kept through the next pass over the ring.
#[gpui::test]
fn the_log_opens_below_and_filters_by_level(cx: &mut TestAppContext) {
    let (workspace, cx, _, _) = logging(cx);
    let (kind, opened) = model(&workspace, cx);
    assert_eq!(kind, PanelKind::View(ViewKind::Log));
    let region = cx.update(|_, cx| {
        let layout = &workspace.read(cx).layout;
        layout.region_of(layout.group_of(layout.focused_panel())?)
    });
    assert_eq!(region, Some(Region::Bottom), "the bottom dock (Q359)");
    assert_eq!(opened.kept, 5);
    assert_eq!(opened.sort, ("time", false));
    assert_eq!((opened.selected, opened.follow), (Some(5), true));

    cx.dispatch_action(SetLevel {
        level: LevelArg::Warn,
    });
    cx.run_until_parked();
    let warned = model(&workspace, cx).1;
    assert!(warned.query.contains("level:warn"), "{:?}", warned.query);
    assert_eq!(seqs(&warned), [2, 3, 4]);
    assert_eq!(warned.selected, Some(4), "it follows the newest kept");
    // The rows hold names and the account's tag, never a value.
    assert!(!holds_a_value(&format!("{warned:?}")), "{warned:?}");
    assert_eq!(
        warned.rows[1].fields,
        ["acct", "room", "reason"],
        "span fields, then the event's"
    );

    // Select 2, start a range there and take in 3.
    cx.dispatch_action(Select { seq: 2 });
    cx.dispatch_action(log::SelectRange);
    cx.dispatch_action(log::SelectNext);
    cx.run_until_parked();
    let ranged = model(&workspace, cx).1;
    assert_eq!((ranged.range, ranged.follow), (Some((2, 3)), false));
    // The range is kept through the next full pass over the ring.
    workspace.update(cx, |ws, cx| {
        for _ in 0..4 {
            ws.refresh_log_panels(cx);
        }
    });
    assert_eq!(model(&workspace, cx).1.range, Some((2, 3)));
}

/// D155: the log view makes a bottom dock that nobody has sized tall enough
/// to read, and leaves one alone that somebody has.
#[gpui::test]
fn the_log_gives_the_dock_its_height_once(cx: &mut TestAppContext) {
    let (workspace, cx, _, _) = logging(cx);
    assert_eq!(dock(&workspace, cx), 16);
    workspace.update_in(cx, |ws, window, cx| {
        ws.edit(window, cx, |l| l.resize_dock(Region::Bottom, -7));
    });
    cx.dispatch_action(OpenLog);
    cx.run_until_parked();
    assert_eq!(dock(&workspace, cx), 9, "a chosen size is kept");
}

/// D155: a press on a column's header sorts by it and a second reverses
/// it; the selected record stays selected; only the order by time follows
/// the newest record, and `log::ToggleFollow` goes back to it.
#[gpui::test]
fn the_columns_sort_and_only_time_follows(cx: &mut TestAppContext) {
    let (workspace, cx, ring, _) = logging(cx);
    let sort_by = |column, cx: &mut VisualTestContext| {
        cx.dispatch_action(SortBy { column });
        cx.run_until_parked();
    };
    // Reversed, the newest is the first row, and is still followed.
    sort_by(ColumnArg::Time, cx);
    let newest_first = model(&workspace, cx).1;
    assert_eq!(seqs(&newest_first), [5, 4, 3, 2, 1]);
    assert_eq!(
        (newest_first.selected, newest_first.follow),
        (Some(5), true)
    );

    sort_by(ColumnArg::Level, cx);
    let by_level = model(&workspace, cx).1;
    assert_eq!(by_level.sort, ("level", false));
    assert_eq!(seqs(&by_level), [3, 2, 4, 1, 5], "most severe first");
    assert_eq!((by_level.selected, by_level.follow), (Some(5), false));
    sort_by(ColumnArg::Level, cx);
    let reversed = model(&workspace, cx).1;
    assert_eq!(reversed.sort, ("level", true));
    assert_eq!(reversed.rows[0].seq, 5);
    assert_eq!(reversed.rows[4].seq, 3);

    // The keys take the next column and reverse it.
    cx.simulate_keystrokes("s s");
    cx.run_until_parked();
    assert_eq!(model(&workspace, cx).1.sort, ("event", false));
    assert_eq!(seqs(&model(&workspace, cx).1), [2, 4, 3, 1, 5]);
    cx.simulate_keystrokes("shift-s");
    cx.run_until_parked();
    assert_eq!(model(&workspace, cx).1.sort, ("event", true));

    // A new record takes its place in the order and moves no selection.
    cx.dispatch_action(Select { seq: 3 });
    ring.push(record("info", "kyubi_ui", "zz.last", None, vec![]));
    workspace.update(cx, Workspace::refresh_log_panels);
    cx.run_until_parked();
    let grown = model(&workspace, cx).1;
    assert_eq!((grown.rows[0].seq, grown.selected), (6, Some(3)));

    cx.dispatch_action(log::ToggleFollow);
    cx.run_until_parked();
    let followed = model(&workspace, cx).1;
    assert_eq!(followed.sort, ("time", false));
    assert_eq!((followed.selected, followed.follow), (Some(6), true));
}

/// D155: a copy holds the values as the table shows them, in its order,
/// and goes only through the secret clipboard, marked; where it cannot be
/// marked nothing is copied. The snapshot holds no value.
#[gpui::test]
fn an_unredacted_copy_is_marked_or_refused(cx: &mut TestAppContext) {
    let (workspace, cx, _, _) = logging(cx);
    cx.dispatch_action(SortBy {
        column: ColumnArg::Time,
    });
    cx.dispatch_action(Select { seq: 3 });
    cx.dispatch_action(SelectTo {
        seq: 2,
        beside: false,
    });
    cx.run_until_parked();
    assert_eq!(model(&workspace, cx).1.range, Some((3, 2)));
    let snapshot = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        format!("{:?}", ws.panel_model(ws.layout.focused_panel(), cx))
    });
    assert!(!holds_a_value(&snapshot), "{snapshot}");

    let (plain, marking) = clipboards(cx, false);
    cx.dispatch_action(log::CopySelected);
    cx.run_until_parked();
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("2 log records copied unredacted, marked sensitive")
    );
    assert!(plain.given.borrow().is_empty(), "no plain copy of a value");
    let given = marking.given.borrow().clone();
    assert_eq!(given.len(), 1);
    let lines: Vec<serde_json::Value> = given[0]
        .lines()
        .map(|line| serde_json::from_str(line).expect("a JSON line"))
        .collect();
    assert_eq!(lines.len(), 2, "{given:?}");
    assert_eq!(lines[0]["name"], "send.failed", "in the table's order");
    assert!(given[0].contains(&format!("{VALUE}!room:{SERVER}")));
    assert!(given[0].contains(&format!("{VALUE}@carol:{SERVER}")));
    assert!(!given[0].contains(TAG));

    let (plain, marking) = clipboards(cx, true);
    cx.dispatch_action(log::CopySelected);
    cx.run_until_parked();
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.starts_with("2 log records not copied"), "{said}");
    assert!(plain.given.borrow().is_empty() && marking.given.borrow().is_empty());
}

/// D155: a redacted copy is a plain one of the same records with each
/// identifier replaced by its tag; `log::SelectAll` takes every record the
/// filter keeps.
#[gpui::test]
fn a_redacted_copy_of_all_records_holds_the_tags(cx: &mut TestAppContext) {
    let (workspace, cx, ring, _) = logging(cx);
    let (plain, marking) = clipboards(cx, false);
    cx.dispatch_action(log::SelectAll);
    cx.dispatch_action(log::CopySelectedRedacted);
    cx.run_until_parked();
    assert_eq!(model(&workspace, cx).1.range, Some((1, 5)));
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("5 redacted log records copied")
    );
    assert!(marking.given.borrow().is_empty());
    let given = plain.given.borrow().clone();
    assert_eq!(given.len(), 1);
    assert_eq!(given[0].lines().count(), 5);
    assert!(!given[0].contains(SERVER) && !given[0].contains("carol"));
    assert_eq!(given[0].matches(TAG).count(), 3);
    // Each line is what a log file would hold of the record.
    let expected = ring.read(&[1, 2, 3, 4, 5], |r| crate::logs::to_json(r).to_string());
    let expected: Vec<String> = expected.into_iter().flatten().collect();
    assert_eq!(given[0].lines().collect::<Vec<_>>(), expected);
}

/// `log::FilterFocusedAccount` keeps the records of the account of the
/// panel focused before the log, through the core's `acct:` term, and the
/// keys of Vim's layer reach the log's actions.
#[gpui::test]
fn the_focused_panels_account_and_the_keys_filter_the_log(cx: &mut TestAppContext) {
    let (workspace, cx, _, ours) = logging(cx);
    cx.dispatch_action(log::FilterFocusedAccount);
    cx.run_until_parked();
    let filtered = model(&workspace, cx).1;
    let ours = ours.to_string();
    let tag: String = ours
        .strip_prefix("acct-")
        .unwrap_or_default()
        .chars()
        .take(8)
        .collect();
    assert!(
        filtered.query.contains(&format!("acct:{tag}")),
        "{:?}",
        filtered.query
    );
    assert_eq!(seqs(&filtered), [1, 2, 3]);
    assert!(
        filtered
            .rows
            .iter()
            .all(|r| r.account.as_deref() == Some(&*tag))
    );

    // `1` keeps errors only; `escape` clears the query.
    cx.simulate_keystrokes("1");
    cx.run_until_parked();
    assert_eq!(seqs(&model(&workspace, cx).1), [3]);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    let cleared = model(&workspace, cx).1;
    assert_eq!((cleared.query.as_str(), cleared.kept), ("", 5));

    // Once the account is removed, its slot names no account to filter by.
    workspace.update(cx, |ws, _| ws.accounts[0].removed = true);
    cx.dispatch_action(log::FilterFocusedAccount);
    cx.run_until_parked();
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: go to a room first, then come back to the log")
    );
    assert_eq!(model(&workspace, cx).1.query, "");
}

/// A record the full ring drops between two polls leaves the list at the
/// next draw, so every row the list measures exists.
#[gpui::test]
fn a_record_dropped_between_polls_leaves_the_list(cx: &mut TestAppContext) {
    let (workspace, cx, ring, _) = logging(cx);
    let filler = || {
        record(
            "info",
            "kyubi_ui",
            "ui.frame",
            None,
            vec![("ms", FieldValue::Uint(1))],
        )
    };
    for _ in 0..crate::logs::RING_CAPACITY {
        ring.push(filler());
    }
    workspace.update(cx, Workspace::refresh_log_panels);
    cx.run_until_parked();
    let full = model(&workspace, cx).1;
    assert_eq!(full.kept, crate::logs::RING_CAPACITY);
    // One more evicts the oldest kept record; no poll runs, only a draw.
    ring.push(filler());
    workspace.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let drawn = model(&workspace, cx).1;
    assert_eq!(drawn.kept, crate::logs::RING_CAPACITY - 1);
    // Records 1 to 5 went with the fill; the fill is 6 to 4101 and the
    // push evicted 6, which waits for no poll to leave the list.
    assert_eq!(ring.first_seq(), Some(7));
    assert_eq!(drawn.selected, Some(4101), "it follows the newest kept");

    // A selection that began at a dropped record holds those that are left,
    // and no record that came after it.
    workspace.update(cx, Workspace::refresh_log_panels);
    cx.dispatch_action(log::SelectAll);
    cx.run_until_parked();
    ring.push(filler());
    workspace.update(cx, Workspace::refresh_log_panels);
    cx.run_until_parked();
    let left = model(&workspace, cx).1;
    assert_eq!((left.chosen, left.range), (4095, None));
    assert_eq!((left.selected, left.follow), (Some(4102), false));
}

/// A term the core ignores is named on the status line and in the
/// snapshot, and the terms around it still filter.
#[gpui::test]
fn an_ignored_term_is_named(cx: &mut TestAppContext) {
    let (workspace, cx, _, _) = logging(cx);
    cx.dispatch_action(log::FocusFilter);
    cx.run_until_parked();
    cx.simulate_input("level:loud name:net.");
    cx.run_until_parked();
    let typed = model(&workspace, cx).1;
    assert_eq!(typed.malformed, [(0, "no such level")]);
    assert_eq!(seqs(&typed), [2, 4], "name:net. still keeps");
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Ignored in the log filter: term 1, level:loud (no such level)")
    );
}

/// The running filter a test installs: it refuses directives holding `[`
/// and keeps what it reloaded.
struct Reloads {
    reloaded: RefCell<Vec<String>>,
    /// Whether a reload fails, as one would on a filter it cannot replace.
    fail: std::cell::Cell<bool>,
}

impl FilterReload for Reloads {
    fn check(&self, directives: &str) -> Result<(), String> {
        if directives.contains('[') {
            Err("invalid filter directive".to_owned())
        } else {
            Ok(())
        }
    }

    fn reload(&self, directives: &str) -> Result<(), String> {
        self.check(directives)?;
        if self.fail.get() {
            return Err("the filter could not be replaced".to_owned());
        }
        self.reloaded.borrow_mut().push(directives.to_owned());
        Ok(())
    }

    fn started_with(&self) -> String {
        "info".to_owned()
    }
}

/// A settings store in a directory of its own, with a machine policy
/// pinning `advanced.logs.filter` to `policy` when given, and a filter reloader;
/// both installed.
fn session_store(cx: &mut TestAppContext, name: &str, policy: Option<&str>) -> Rc<Reloads> {
    let dir = std::env::temp_dir().join(format!("kyubi-{name}-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("machine")).expect("the config directory");
    std::fs::write(dir.join("settings.jsonc"), "{}").expect("the user file");
    if let Some(policy) = policy {
        std::fs::write(
            dir.join("machine").join("policy.toml"),
            format!("\"advanced.logs.filter\" = \"{policy}\"\n"),
        )
        .expect("the policy file");
    }
    let settings = Settings::load(Options {
        config: dir.clone(),
        machine_policy: Some(dir.join("machine")),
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
    let reloads = Rc::new(Reloads {
        reloaded: RefCell::default(),
        fail: std::cell::Cell::new(false),
    });
    let installed: Rc<dyn FilterReload> = Rc::<Reloads>::clone(&reloads);
    cx.update(|cx| {
        cx.set_global(SettingsGlobal(settings));
        cx.set_global(FilterReloadGlobal(installed));
    });
    reloads
}

/// The session's `advanced.logs.filter`, if one is set.
fn session(cx: &mut VisualTestContext) -> Option<serde_json::Value> {
    cx.update(|_, cx| {
        cx.global::<SettingsGlobal>()
            .0
            .session_toggle("advanced.logs.filter")
            .cloned()
    })
}

/// A machine policy keeps its `advanced.logs.filter` in force over the session's,
/// and the running filter is reloaded with the policy's; a reload that
/// fails takes the session value back, so the setting never claims a
/// filter that is not running.
#[gpui::test]
fn a_policy_keeps_its_filter_and_a_failed_reload_writes_nothing(cx: &mut TestAppContext) {
    let reloads = session_store(cx, "log-filter-policy", Some("error"));
    let (workspace, cx, _, _) = logging(cx);
    cx.dispatch_action(ApplySessionFilter {
        directives: Some("debug".to_owned()),
    });
    cx.run_until_parked();
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Log filter set until Kyubi exits; a policy keeps another in force")
    );
    assert_eq!(
        *reloads.reloaded.borrow(),
        ["error"],
        "the policy's, not the typed"
    );

    reloads.fail.set(true);
    cx.dispatch_action(ApplySessionFilter {
        directives: Some("info".to_owned()),
    });
    cx.run_until_parked();
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.starts_with("Log filter not replaced"), "{said}");
    assert_eq!(session(cx), None);
    assert!(!model(&workspace, cx).1.session_filter);
}

/// `log::ApplySessionFilter` writes `advanced.logs.filter` at session scope and
/// reloads the running filter with it; directives that do not parse are
/// refused before anything is written; `log::ResetSessionFilter` clears it
/// and reloads what the run started with (Q361, D108).
#[gpui::test]
fn the_session_filter_is_set_refused_and_reset(cx: &mut TestAppContext) {
    let reloads = session_store(cx, "log-filter", None);
    let (workspace, cx, _, _) = logging(cx);

    // Typed into its field and applied with `enter`.
    cx.dispatch_action(log::EditSessionFilter);
    cx.run_until_parked();
    assert!(model(&workspace, cx).1.editing_session_filter);
    cx.dispatch_action(ApplySessionFilter {
        directives: Some("warn,kyubi=debug".to_owned()),
    });
    cx.run_until_parked();
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Log filter set until Kyubi exits")
    );
    assert_eq!(
        session(cx),
        Some(serde_json::Value::from("warn,kyubi=debug"))
    );
    assert_eq!(*reloads.reloaded.borrow(), ["warn,kyubi=debug"]);
    let set = model(&workspace, cx).1;
    assert!(set.session_filter && !set.editing_session_filter);

    // Refused before anything is written.
    cx.dispatch_action(ApplySessionFilter {
        directives: Some("kyubi[".to_owned()),
    });
    cx.run_until_parked();
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: invalid filter directive")
    );
    assert_eq!(
        session(cx),
        Some(serde_json::Value::from("warn,kyubi=debug"))
    );
    assert_eq!(reloads.reloaded.borrow().len(), 1);

    // Reset, it is gone and the run's own filter is back.
    cx.dispatch_action(log::ResetSessionFilter);
    cx.run_until_parked();
    assert_eq!(session(cx), None);
    assert_eq!(*reloads.reloaded.borrow(), ["warn,kyubi=debug", "info"]);
    assert!(!model(&workspace, cx).1.session_filter);
}

/// A click on a line of the selected record's fields puts the cursor there,
/// as `l` and `h` move it (B343), and a place without a field changes
/// nothing.
#[gpui::test]
fn a_field_is_selected_by_its_place(cx: &mut TestAppContext) {
    let (workspace, cx, _, _) = logging(cx);
    cx.dispatch_action(Select { seq: 3 });
    cx.dispatch_action(log::ToggleDetail);
    cx.run_until_parked();
    let field = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let panel = ws.layout.focused_panel().raw();
            ws.log.field_of(panel)
        })
    };
    assert_eq!(field(cx), Some(0));
    cx.dispatch_action(log::SelectField { field: 1 });
    cx.run_until_parked();
    assert_eq!(field(cx), Some(1));
    cx.dispatch_action(log::SelectField { field: 1_000 });
    cx.run_until_parked();
    assert_eq!(field(cx), Some(1));
    cx.dispatch_action(log::PrevField);
    cx.run_until_parked();
    assert_eq!(field(cx), Some(0));
}

/// Clicks the row of the record numbered `seq` with `held` pressed.
fn click(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    seq: u64,
    held: Modifiers,
) -> Vec<u64> {
    let at = cx.update(|window, cx| {
        let panel = workspace.read(cx).layout.focused_panel().raw();
        let id = format!("kyubi.panel.log.{panel}.record.{seq}");
        let drawn = Pressables::drawn(window, cx);
        let row = drawn.iter().find(|d| d.id.as_ref() == id);
        row.expect("the row is drawn").bounds.center()
    });
    cx.simulate_click(at, held);
    cx.run_until_parked();
    chosen(&model(workspace, cx).1)
}

/// D157: the clicks of a file list. `ctrl` (`cmd` on macOS) adds or removes
/// one record and leaves the others, `shift` selects from the record clicked
/// last in place of the others, and both do so beside them; a copy takes
/// the selected records alone, in the table's order.
#[gpui::test]
fn rows_are_clicked_as_in_a_file_list(cx: &mut TestAppContext) {
    let (workspace, cx, ring, _) = logging(cx);
    let none = Modifiers::default();
    let ctrl = cx.update(|_, cx| Modifiers::secondary_key(cx));
    let shift = Modifiers::shift();
    let both = Modifiers {
        shift: true,
        ..ctrl
    };
    assert_eq!(click(&workspace, cx, 4, none), [4]);
    assert_eq!(click(&workspace, cx, 1, ctrl), [1, 4]);
    assert_eq!(click(&workspace, cx, 3, ctrl), [1, 3, 4]);

    let (plain, _) = clipboards(cx, false);
    cx.dispatch_action(log::CopySelectedRedacted);
    cx.run_until_parked();
    let expected = ring.read(&[1, 3, 4], |r| crate::logs::to_json(r).to_string());
    let expected: Vec<String> = expected.into_iter().flatten().collect();
    assert_eq!(
        plain.given.borrow()[0].lines().collect::<Vec<_>>(),
        expected
    );

    // A second click takes the row off, and a range starts at it.
    assert_eq!(click(&workspace, cx, 4, ctrl), [1, 3]);
    assert_eq!(click(&workspace, cx, 5, both), [1, 3, 4, 5]);
    assert_eq!(click(&workspace, cx, 2, shift), [2, 3, 4]);
    assert_eq!(click(&workspace, cx, 5, shift), [4, 5], "drawn anew");
    assert_eq!(click(&workspace, cx, 5, ctrl), [4]);
    assert_eq!(click(&workspace, cx, 4, ctrl), [0_u64; 0]);
    cx.dispatch_action(log::CopySelectedRedacted);
    cx.run_until_parked();
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: select a log record first")
    );
    assert_eq!(plain.given.borrow().len(), 1);
    assert_eq!(click(&workspace, cx, 2, none), [2]);
}

/// D157: `x` marks the record the keys are on, and the keys then move
/// without changing the selection; `v` draws a range beside the marked
/// records, which `x` keeps and a second `v` drops; `u` takes the marks off.
#[gpui::test]
fn records_are_marked_by_the_keys(cx: &mut TestAppContext) {
    let (workspace, cx, _, _) = logging(cx);
    let press = |keys: &str, cx: &mut VisualTestContext| {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        let model = model(&workspace, cx).1;
        (chosen(&model), model.selected, model.marking)
    };
    assert_eq!(press("g g", cx), (vec![1], Some(1), false));
    assert_eq!(press("x j j", cx), (vec![1], Some(3), true));
    assert_eq!(press("x", cx), (vec![1, 3], Some(3), true));
    assert_eq!(press("x j", cx), (vec![1], Some(4), true));
    assert_eq!(press("v j", cx), (vec![1, 4, 5], Some(5), true));
    assert_eq!(press("v", cx), (vec![1], Some(5), true));
    assert_eq!(press("v k x k", cx), (vec![1, 4, 5], Some(3), true));
    assert_eq!(press("u", cx), (vec![3], Some(3), false));
    assert_eq!(press("j", cx), (vec![4], Some(4), false));
}

/// Rests the mouse on the element `name` draws, and gives the texts then
/// drawn on their own while the tooltip is open.
fn rest_on(cx: &mut VisualTestContext, name: &str) -> BTreeSet<String> {
    let selector: &'static str = name.to_owned().leak();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let cell = cx.debug_bounds(selector).expect("the cell is drawn");
    cx.simulate_mouse_move(cell.center(), None, Modifiers::default());
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    let _before = crate::emoji::drawn::take();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    crate::emoji::drawn::take()
}

/// Resting the mouse on a cell shows its whole value, and in the
/// details cell the one field under the pointer; a value too long for a
/// tooltip is cut and says so; a click still selects the row; and the
/// neither the snapshot nor the accessibility tree holds a value while a
/// tooltip is open. The fields of the selected record, which the keys show
/// too, stand under a line with its other cells whole.
#[gpui::test]
fn a_cells_whole_value_is_in_its_tooltip(cx: &mut TestAppContext) {
    let (workspace, cx, ring, ours) = logging(cx);
    let panel = workspace.read_with(cx, |ws, _| ws.layout.focused_panel().raw());
    let cell = |seq: u64, name: &str| format!("log-{panel}-{seq}-{name}");

    let source = rest_on(cx, &cell(3, "source"));
    assert!(source.contains("kyubi_matrix::send"), "{source:?}");
    assert!(rest_on(cx, &cell(3, "event")).contains("send.failed"));
    assert!(rest_on(cx, &cell(3, "level")).contains("error"));
    let time = rest_on(cx, &cell(3, "time"));
    assert!(time.iter().any(|t| t.contains("2025-12-1")), "{time:?}");

    let (room, reason) = (
        format!("{VALUE}!room:{SERVER}"),
        format!("{VALUE}timed out"),
    );
    let first = rest_on(cx, &cell(3, "field-0"));
    assert!(first.contains("room") && first.contains(&room), "{first:?}");
    assert!(!first.contains(&reason), "{first:?}");
    let second = rest_on(cx, &cell(3, "field-1"));
    assert!(
        second.contains(&reason) && !second.contains(&room),
        "{second:?}"
    );
    let rows = format!("{:?}", model(&workspace, cx).1.rows);
    let tree = cx.update(|window, _| window.debug_a11y_tree_json());
    let tree = tree.expect("a tree");
    assert!(tree.contains("send.failed"), "the rows are in the tree");
    assert!(
        !holds_a_value(&rows) && !holds_a_value(&tree),
        "{rows} {tree}"
    );
    let _before = crate::emoji::drawn::take();
    assert_eq!(click(&workspace, cx, 3, Modifiers::default()), [3]);
    cx.dispatch_action(log::ToggleDetail);
    cx.run_until_parked();
    let drawn = crate::emoji::drawn::take();
    let heading = drawn.iter().find(|t| t.contains("2025-12-1"));
    let heading = heading.expect("a line over the fields");
    assert!(
        heading.ends_with("send.failed  kyubi_matrix::send"),
        "{heading}"
    );

    let long = |n: usize| "word ".repeat(n);
    for words in [150, 600] {
        let fields = vec![("cause", FieldValue::text(long(words)))];
        ring.push(record("error", "kyubi_ui", "ui.long", Some(&ours), fields));
    }
    workspace.update(cx, Workspace::refresh_log_panels);
    let whole = rest_on(cx, &cell(6, "field-0"));
    assert!(whole.contains(&long(150)), "750 characters fit: {whole:?}");
    let tip = cx.debug_bounds("log-tip").expect("the tooltip is drawn");
    let window = cx.update(|window, _| window.viewport_size());
    assert!(tip.size.width <= window.width * 0.8 && tip.size.height <= window.height / 2.);
    let cut = rest_on(cx, &cell(7, "field-0"));
    assert!(cut.contains(&long(240)), "{cut:?}");
    let left = "1800 more characters: select the record to read the whole value";
    assert!(cut.contains(left), "{cut:?}");
}

/// D495: while records are marked, the row the keys are on has the wedge
/// after a key and not after the mouse, and an outline in a high-contrast
/// theme. A row selected by itself has only its fill.
#[gpui::test]
fn the_row_the_keys_are_on_has_the_wedge_while_records_are_marked(cx: &mut TestAppContext) {
    let (workspace, cx, _, _) = logging(cx);
    let panel = workspace.read_with(cx, |ws, _| ws.layout.focused_panel().raw());
    let rows = |cx: &mut VisualTestContext, mark: &str| {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let name = |seq: &u64| format!("log-{panel}-{mark}-{seq}").leak();
        (1..=5)
            .filter(|seq| cx.debug_bounds(name(seq)).is_some())
            .collect::<Vec<u64>>()
    };
    cx.simulate_keystrokes("g g");
    assert_eq!(rows(cx, "keys"), Vec::<u64>::new(), "the fill is enough");
    cx.simulate_keystrokes("x j j");
    assert_eq!(
        rows(cx, "keys"),
        [3],
        "not the marked row, but the cursor's"
    );
    cx.simulate_mouse_move(point(px(5.), px(5.)), None, Modifiers::default());
    assert_eq!(
        rows(cx, "keys"),
        Vec::<u64>::new(),
        "the mouse takes it away"
    );
    cx.simulate_keystrokes("k");
    assert_eq!(rows(cx, "keys"), [2]);
    workspace.update(cx, |ws, cx| {
        ws.tokens.high_contrast = true;
        cx.notify();
    });
    assert_eq!(rows(cx, "keys"), Vec::<u64>::new());
    assert_eq!(rows(cx, "outline"), [2]);
}

/// D157: under another sort, and when records arrive, the selected records
/// stay the selected ones; one that the filter drops is no longer selected,
/// also when the filter lists it again; and the newest record is followed
/// only while it is the one selected by itself.
#[gpui::test]
fn a_new_listing_keeps_the_selected_records(cx: &mut TestAppContext) {
    let (workspace, cx, ring, _) = logging(cx);
    let now = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        let model = model(&workspace, cx).1;
        (chosen(&model), model.follow)
    };
    assert_eq!(now(cx), (vec![5], true));
    cx.dispatch_action(MarkRecord { seq: 5 });
    assert_eq!(now(cx), (vec![], false), "none selected follows nothing");
    cx.dispatch_action(MarkRecord { seq: 2 });
    cx.dispatch_action(MarkRecord { seq: 5 });
    assert_eq!(now(cx), (vec![2, 5], false));
    ring.push(record("info", "kyubi_ui", "zz.last", None, vec![]));
    workspace.update(cx, Workspace::refresh_log_panels);
    assert_eq!(now(cx), (vec![2, 5], false));

    // By level: 3, 2, 4, 1, 6, 5. A range opened under the sort by time
    // keeps its records and is no longer drawn.
    cx.dispatch_action(Select { seq: 2 });
    cx.dispatch_action(SelectTo {
        seq: 4,
        beside: false,
    });
    cx.dispatch_action(SortBy {
        column: ColumnArg::Level,
    });
    assert_eq!(now(cx), (vec![3, 2, 4], false));
    assert_eq!(model(&workspace, cx).1.range, None);

    cx.dispatch_action(SetLevel {
        level: LevelArg::Error,
    });
    assert_eq!(now(cx), (vec![3], false));
    assert_eq!(
        model(&workspace, cx).1.selected,
        Some(3),
        "the keys go on from the first selected record left"
    );
    cx.dispatch_action(log::ClearFilter);
    assert_eq!(now(cx), (vec![3], false));

    cx.dispatch_action(log::ToggleFollow);
    assert_eq!(now(cx), (vec![6], true));
}

/// The filter is emptied by the button in its field, and by the one where no
/// record matches (D200).
#[gpui::test]
fn the_filter_is_emptied_by_mouse(cx: &mut TestAppContext) {
    let (workspace, cx, _, _) = logging(cx);
    super::super::mouse_alone_tests::empties(cx, "log", ".filter", true);
    assert_eq!(model(&workspace, cx).1.kept, 5);
}

/// What the log has no button for is in the menu that its "More" button and
/// a right click on a record open: following, the least level shown and one
/// account's records (D200). A menu on a record not selected selects it.
#[gpui::test]
fn the_logs_menu_does_what_its_keys_do(cx: &mut TestAppContext) {
    use super::super::context_menu_tests::{click, drawn, entries, pick, right_click};

    let (workspace, cx, _, _) = logging(cx);
    let more = |cx: &mut VisualTestContext, entry: &str| {
        let at = drawn(cx, "kyubi.panel.log.", ".more");
        click(cx, at);
        pick(cx, entry);
        model(&workspace, cx).1
    };
    assert!(model(&workspace, cx).1.follow);
    assert!(!more(cx, "follow").follow);
    assert!(more(cx, "follow").follow);
    assert_eq!(seqs(&more(cx, "warnings")), [2, 3, 4]);
    assert_eq!(seqs(&more(cx, "account")), [2, 3]);

    let at = drawn(cx, "kyubi.panel.log.", ".record.2");
    right_click(cx, at);
    let offered = entries(&workspace, cx);
    assert!(!offered.contains(&"follow"), "{offered:?}");
    pick(cx, "fields");
    let shown = model(&workspace, cx).1;
    assert_eq!((shown.selected, shown.follow), (Some(2), false));
    more(cx, "select_all");
    let at = drawn(cx, "kyubi.panel.log.", ".record.2");
    right_click(cx, at);
    pick(cx, "fields");
    assert_eq!(chosen(&model(&workspace, cx).1), [2, 3], "it was selected");
}

/// The session's filter is opened, given up, applied and reset by mouse.
#[gpui::test]
fn what_is_logged_is_changed_by_mouse(cx: &mut TestAppContext) {
    use super::super::context_menu_tests::{click, drawn, pick};

    let _reloads = session_store(cx, "log-filter-mouse", None);
    let (_workspace, cx, _, _) = logging(cx);
    let press = |cx: &mut VisualTestContext, end: &str| {
        let at = drawn(cx, "kyubi.panel.log.", end);
        click(cx, at);
    };
    press(cx, ".more");
    pick(cx, "logged");
    press(cx, ".session_filter.cancel");
    assert_eq!(session(cx), None);
    press(cx, ".more");
    pick(cx, "logged");
    press(cx, ".session_filter");
    cx.simulate_input("debug");
    press(cx, ".session_filter.apply");
    assert!(session(cx).is_some());
    press(cx, ".more");
    pick(cx, "logged_reset");
    assert_eq!(session(cx), None);
}
