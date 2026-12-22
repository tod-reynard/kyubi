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
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::{OpenKind, Region};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{Options, Settings};
use zeroize::Zeroizing;

use super::super::log_view::actions::{
    self as log, ApplySessionFilter, ColumnArg, LevelArg, Select, SelectTo, SetLevel, SortBy,
};
use super::super::{PanelKind, Workspace};
use super::rich::Quiet;
use super::source::status;
use super::workspace;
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
                    follow,
                    sort: (sort_column, descending),
                    session_filter,
                    editing_session_filter,
                },
            ),
            other => panic!("the focused panel is no log panel: {other:?}"),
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
    cx.dispatch_action(SelectTo { seq: 2 });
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
/// keys of the `VimLike` preset reach the log's actions.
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
        Some("Refused: no panel of an account had focus")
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

    // A range that began at a dropped record begins at the oldest left.
    workspace.update(cx, Workspace::refresh_log_panels);
    cx.dispatch_action(log::SelectAll);
    cx.run_until_parked();
    ring.push(filler());
    workspace.update(cx, Workspace::refresh_log_panels);
    cx.run_until_parked();
    assert_eq!(model(&workspace, cx).1.range, Some((8, 4102)));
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
/// pinning `log.filter` to `policy` when given, and a filter reloader;
/// both installed.
fn session_store(cx: &mut TestAppContext, name: &str, policy: Option<&str>) -> Rc<Reloads> {
    let dir = std::env::temp_dir().join(format!("kyubi-{name}-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("machine")).expect("the config directory");
    std::fs::write(dir.join("settings.jsonc"), "{}").expect("the user file");
    if let Some(policy) = policy {
        std::fs::write(
            dir.join("machine").join("policy.toml"),
            format!("\"log.filter\" = \"{policy}\"\n"),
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
    .expect("the settings load");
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

/// The session's `log.filter`, if one is set.
fn session(cx: &mut VisualTestContext) -> Option<serde_json::Value> {
    cx.update(|_, cx| {
        cx.global::<SettingsGlobal>()
            .0
            .session_toggle("log.filter")
            .cloned()
    })
}

/// A machine policy keeps its `log.filter` in force over the session's,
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
        Some("Log filter set until kyubi exits; a policy keeps another in force")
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

/// `log::ApplySessionFilter` writes `log.filter` at session scope and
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
        Some("Log filter set until kyubi exits")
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
