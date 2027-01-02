// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The log viewer ([plan](../../../../docs/plans/log-viewer.md),
//! [D108, D155](../../../../docs/architecture.md#decision-records)): the
//! in-memory ring's records as a table whose columns sort, unredacted,
//! filtered by a query the core decides.
//!
//! - **Opening.** `workspace::OpenLog` focuses the log panel where it is,
//!   or opens one in the bottom dock (Q359), which it makes tall enough to
//!   read while nobody has sized it.
//! - **Rows.** One line per record the filter keeps: local time to the
//!   millisecond, the level as a word, the account's user ID, the event
//!   name, the target, and the message and fields in the clear. A row's
//!   accessible label is the outline alone, names and types: a value and a
//!   user ID are drawn as text with no role or label, so neither the
//!   accessibility tree nor the snapshot holds one, and nothing here logs.
//! - **The order.** `kyubi_core::log_order` decides the rows' order and
//!   what a press on a column's header sorts by (LO-1 to LO-8).
//! - **The selection.** `kyubi_core::log_select` decides which rows are
//!   chosen after a click, a key or a new listing (LS-1 to LS-11, D157): a
//!   click with `ctrl` (`cmd` on macOS) adds or removes one row, and one
//!   with `shift` draws a range. The panel keeps the chosen records by
//!   sequence number.
//! - **The filter.** The query line's text goes to
//!   `kyubi_core::log_filter::parse`, and each record's shape, which holds
//!   no value but the account's `acct-id`, to `keeps` (D15). The panel
//!   keeps the matching sequence numbers, never a record: it reads the ring
//!   for the rows it sorts, draws and copies (D74). The quick keys
//!   rewrite the query text through the core (`with_level`,
//!   `with_account`), so the line always says what is filtered.
//! - **Live.** While a log panel is open, a task looks at the ring's
//!   counter every 250 ms and reads only what changed. Sorted by time, the
//!   panel follows the newest record until another row is selected.
//! - **Copy.** `log::CopySelected` copies the selected records as JSON
//!   Lines, as shown, through the secret clipboard: marked, and refused
//!   where marking is impossible. `log::CopySelectedRedacted` copies the
//!   same lines with the values redacted, a plain copy.
//! - **The session filter.** `log::EditSessionFilter` opens a field over
//!   `advanced.logs.filter`; `log::ApplySessionFilter` sets it at session scope and
//!   reloads the running filter, and `log::ResetSessionFilter` goes back to
//!   what the run started with (Q361).

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, ScrollHandle, ScrollStrategy, SharedString,
    StatefulInteractiveElement, Styled as _, Subscription, Task, UniformListScrollHandle, Window,
    div, px, uniform_list,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};
use kyubi_core::appearance::RowMark;
use kyubi_core::layout::{DOCK_MIN_LINES, Dest, OpenKind, Region};
use kyubi_core::log_badge::{LogBadge, log_badge};
use kyubi_core::log_filter::{self, Level, Query};
use kyubi_core::log_order::{self, Column, LogRow, Sort};
use kyubi_core::log_select::{self, Act, Row, Selection};
use zeroize::Zeroizing;

use super::context_menu::HasMenu as _;
use super::context_menu::actions::{Open as OpenMenu, Subject};
use super::keys_mark::wedge;
use super::log_tip::{Of, field_tips, log_tip, moment};
use super::status::StatusLine;
use super::{PanelKind, Workspace, dividers, id_draw, labels};
use crate::a11y::Pressable as _;
use crate::assets::Icon;
use crate::logs::{
    FieldValue, FilterReloadGlobal, LogRing, LogRingGlobal, LogTally, Record, details_text,
    level_of, to_json, to_json_clear,
};
use crate::scroll::{past_inset, scroll_bar, scrolled};
use crate::secret_clipboard;
use crate::settings::SettingsGlobal;
use crate::snapshot::{LogRowSnap, ModelSnap};
use crate::theme::{FOCUS, OUTLINE, RADIUS_CONTROL, fonts, scaled, spaced};
use crate::views::ViewKind;

/// The setting the session filter writes (D34, D108).
const LOG_FILTER: &str = "advanced.logs.filter";

/// How often an open log panel looks at the ring's counter.
const POLL: Duration = Duration::from_millis(250);

/// How long the log's button waits before it draws what the log counted
/// (D814). A window that shows the log draws at once, so its look reaches
/// the others within this time and none of them shows a badge for it.
pub(super) const WAKE: Duration = Duration::from_millis(250);

/// What the table says when its filter leaves no record.
const NO_RECORD: &str = "No record matches the filter";

/// How many of the kept records the snapshot lists, around the selected one.
const SNAP_ROWS: usize = 200;

/// The height, in lines, a view opened in a bottom dock that nobody has
/// sized gives it (D155), in a window with room for it.
const DOCK_LINES: u32 = 16;

/// That height in a window of `lines` lines: at most two fifths of it, so
/// that what was being read stays in view, and at least twice the least.
fn first_dock_lines(lines: u32) -> u32 {
    (lines * 2 / 5).clamp(DOCK_MIN_LINES * 2, DOCK_LINES)
}

/// How many characters of a record's details its row shows and sorts by; the
/// detail under the table shows them all.
const DETAILS_SHOWN: usize = 600;

/// The table's columns, from the left, each with its header and its width at
/// the default text size; the last takes what is left.
const COLUMNS: [(Column, &str, f32); 6] = [
    (Column::Time, "Time", 92.),
    (Column::Level, "Level", 46.),
    (Column::Account, "Account", 170.),
    (Column::Event, "Event", 180.),
    (Column::Source, "Source", 190.),
    (Column::Details, "Details", 0.),
];

/// How many hex digits of an `acct-id` a row shows as the account's tag.
const TAG_DIGITS: usize = 8;

/// The log viewer's actions (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold plain data"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    gpui::actions!(
        log,
        [
            /// Put focus in the log filter.
            FocusFilter,
            /// Show the reports of freezes and crashes, or put them away.
            OpenReports,
            /// Clear the log filter and go back to the records.
            ClearFilter,
            /// Keep the log filter and go back to the records.
            LeaveFilter,
            /// Keep only the records of the account of the panel focused before.
            FilterFocusedAccount,
            /// Follow the newest record, or stop following it.
            ToggleFollow,
            /// Copy the selected log records as JSON Lines, unredacted.
            CopySelected,
            /// Copy the selected log records as JSON Lines, redacted.
            CopySelectedRedacted,
            /// Select every record the filter keeps.
            SelectAll,
            /// Sort the log by the next column.
            SortNextColumn,
            /// Reverse the log's sort.
            ReverseSort,
            /// Start or end a range of records at the selected one.
            SelectRange,
            /// Mark the selected record, or take the mark off: a copy takes
            /// every marked record. A range that is open is kept as marked.
            Mark,
            /// Take every mark off.
            ClearMarks,
            /// Show or hide the selected record's fields.
            ToggleDetail,
            /// Select the next record.
            SelectNext,
            /// Select the previous record.
            SelectPrev,
            /// Select the first record listed.
            SelectFirst,
            /// Move to the next field of the selected record.
            NextField,
            /// Move to the previous field of the selected record.
            PrevField,
            /// Set the log filter for this session.
            EditSessionFilter,
            /// Leave the session log filter as it is.
            CancelSessionFilter,
            /// Go back to the log filter this run started with.
            ResetSessionFilter,
        ]
    );

    /// A level the log filter keeps, as an action argument.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum LevelArg {
        /// Errors only.
        Error,
        /// Warnings and errors.
        Warn,
        /// Information and above.
        Info,
        /// Debug and above.
        Debug,
        /// Everything.
        Trace,
    }

    /// Keep the records at a level or more severe.
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = log)]
    pub struct SetLevel {
        /// The least severe level kept.
        pub level: LevelArg,
    }

    /// A column of the log's table, as an action argument.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum ColumnArg {
        /// When it was recorded.
        Time,
        /// How severe it is.
        Level,
        /// The account it is about.
        Account,
        /// The event's name.
        Event,
        /// The module that emitted it.
        Source,
        /// Its message and fields.
        Details,
    }

    /// Sort the log by a column, or reverse the sort when it is sorted by it.
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = log)]
    pub struct SortBy {
        /// The column.
        pub column: ColumnArg,
    }

    /// Mark a record by its sequence number, or take the mark off, and leave
    /// the others as they are: what a click with `ctrl` (`cmd` on macOS)
    /// does.
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = log)]
    pub struct MarkRecord {
        /// The record's sequence number.
        pub seq: u64,
    }

    /// Select the records from the selected one to the one numbered, in
    /// place of the others or beside them.
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = log)]
    pub struct SelectTo {
        /// The record's sequence number.
        pub seq: u64,
        /// Whether the records selected before stay selected.
        #[serde(default)]
        pub beside: bool,
    }

    /// Put the detail's cursor on a field of the selected record.
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = log)]
    pub struct SelectField {
        /// The field's place in the list, from 0.
        pub field: usize,
    }

    /// Select a record by its sequence number.
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = log)]
    pub struct Select {
        /// The record's sequence number.
        pub seq: u64,
    }

    /// Set the session log filter to what its field holds, or to the
    /// directives given.
    #[derive(Clone, PartialEq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = log)]
    pub struct ApplySessionFilter {
        /// The directives, in `EnvFilter` syntax; without them, the field's
        /// text.
        #[serde(default)]
        pub directives: Option<String>,
    }
}

use actions::{ColumnArg, LevelArg};

/// The core's level of an action's.
fn level_arg(arg: LevelArg) -> Level {
    match arg {
        LevelArg::Error => Level::Error,
        LevelArg::Warn => Level::Warn,
        LevelArg::Info => Level::Info,
        LevelArg::Debug => Level::Debug,
        LevelArg::Trace => Level::Trace,
    }
}

/// The core's column of an action's.
fn column_arg(arg: ColumnArg) -> Column {
    match arg {
        ColumnArg::Time => Column::Time,
        ColumnArg::Level => Column::Level,
        ColumnArg::Account => Column::Account,
        ColumnArg::Event => Column::Event,
        ColumnArg::Source => Column::Source,
        ColumnArg::Details => Column::Details,
    }
}

/// A column as an action's argument.
fn arg_of(column: Column) -> ColumnArg {
    match column {
        Column::Time => ColumnArg::Time,
        Column::Level => ColumnArg::Level,
        Column::Account => ColumnArg::Account,
        Column::Event => ColumnArg::Event,
        Column::Source => ColumnArg::Source,
        Column::Details => ColumnArg::Details,
    }
}

/// A column's name in the snapshot.
fn column_name(column: Column) -> &'static str {
    match column {
        Column::Time => "time",
        Column::Level => "level",
        Column::Account => "account",
        Column::Event => "event",
        Column::Source => "source",
        Column::Details => "details",
    }
}

/// How a header's label says a column is sorted.
fn sorted_words(sort: Sort) -> &'static str {
    match (sort.column, sort.descending) {
        (Column::Time, false) => "oldest first",
        (Column::Time, true) => "newest first",
        (Column::Level, false) => "most severe first",
        (Column::Level, true) => "least severe first",
        (_, false) => "A to Z",
        (_, true) => "Z to A",
    }
}

/// What changes the table's sort: a press on a header, or a key.
#[derive(Clone, Copy)]
pub(super) enum Press {
    /// A press on this column's header.
    Column(ColumnArg),
    /// `log::SortNextColumn`.
    Next,
    /// `log::ReverseSort`.
    Reverse,
}

/// The account tag a snapshot and a label give of an `acct-id`, and a row
/// where no account has it any more: its first hex digits.
pub(super) fn account_tag(acct: &str) -> String {
    acct.strip_prefix("acct-")
        .unwrap_or(acct)
        .chars()
        .take(TAG_DIGITS)
        .collect()
}

/// A text field of a log panel.
struct Field {
    input: Entity<InputState>,
    _changes: Option<Subscription>,
}

/// The user ID each account is drawn by, by `acct-id`.
type AccountNames = HashMap<String, String>;

/// One log panel's state. It holds sequence numbers, never a record's value
/// (D74).
struct LogPanel {
    /// The query line.
    filter: Field,
    /// The session filter's field, while it is open.
    directives: Option<Field>,
    /// The query as the core parsed it.
    query: Query,
    /// The query's terms the core ignored: (term index, why).
    malformed: Vec<(usize, &'static str)>,
    /// The sequence numbers of the records the filter keeps, oldest first.
    kept: Vec<u64>,
    /// The same numbers in the order the table lists them.
    order: Vec<u64>,
    /// What the table is sorted by.
    sort: Sort,
    /// The ring's counter when the panel last read it.
    scanned: u64,
    /// The record the keys move from, and the one whose fields the detail
    /// lists.
    selected: Option<u64>,
    /// The chosen records, which a copy takes.
    chosen: BTreeSet<u64>,
    /// Those of them that are chosen beside the open range.
    beside: BTreeSet<u64>,
    /// Where the open range starts, while one is open.
    start: Option<u64>,
    /// Whether records were marked, so that the keys leave the chosen ones.
    marking: bool,
    /// Whether the newest record stays selected and in view.
    follow: bool,
    /// Whether the selected record's fields are listed under the rows.
    detail: bool,
    /// The detail's cursor, among the selected record's field names.
    field: usize,
    scroll: UniformListScrollHandle,
    /// The detail's scroll position.
    detail_scroll: ScrollHandle,
}

impl LogPanel {
    /// Where the table lists the record numbered `seq`.
    fn place(&self, seq: u64) -> Option<usize> {
        self.order.iter().position(|s| *s == seq)
    }

    /// The selection as the core reads it, over the rows listed now.
    fn selection(&self) -> Selection {
        Selection {
            rows: self
                .order
                .iter()
                .map(|seq| Row {
                    chosen: self.chosen.contains(seq),
                    beside: self.beside.contains(seq),
                })
                .collect(),
            cursor: self.selected.and_then(|seq| self.place(seq)),
            start: self.start.and_then(|seq| self.place(seq)),
            marking: self.marking,
        }
    }

    /// Does `act` to the selection, as the core decides it (LS-1 to LS-9).
    fn select(&mut self, act: Act) {
        let next = log_select::after(&self.selection(), act);
        let which = |of: fn(&Row) -> bool| {
            self.order
                .iter()
                .zip(&next.rows)
                .filter(|(_, row)| of(row))
                .map(|(seq, _)| *seq)
                .collect()
        };
        let seq = |at: Option<usize>| at.and_then(|at| self.order.get(at)).copied();
        let (chosen, beside) = (which(|row| row.chosen), which(|row| row.beside));
        let (selected, start) = (seq(next.cursor), seq(next.start));
        self.chosen = chosen;
        self.beside = beside;
        self.selected = selected;
        self.start = start;
        self.marking = next.marking;
    }

    /// Lists the rows `order`, of the records `kept`. The chosen ones stay
    /// chosen where they are still listed (LS-9).
    fn list(&mut self, kept: Vec<u64>, order: Vec<u64>, sorted: bool) {
        self.kept = kept;
        self.order = order;
        let start_left = self.start.is_some_and(|seq| self.place(seq).is_none());
        self.select(Act::Relist { start_left, sorted });
        // The keys go on from a row while any is chosen (LS-11).
        let at = log_select::rests(&self.selection());
        self.selected = at.and_then(|at| self.order.get(at)).copied();
    }

    /// The numbers of the chosen records, in the table's order.
    fn chosen_seqs(&self) -> Vec<u64> {
        self.order
            .iter()
            .copied()
            .filter(|seq| self.chosen.contains(seq))
            .collect()
    }

    /// The first and last record of the open range, in the table's order.
    fn range(&self) -> Option<(u64, u64)> {
        let (from, to) = (self.start?, self.selected?);
        Some(if self.place(from)? <= self.place(to)? {
            (from, to)
        } else {
            (to, from)
        })
    }

    /// Whether the panel goes on following the newest record, after an act
    /// of the user's (LS-10).
    fn still_follows(&self) -> bool {
        let newest = self.kept.last().and_then(|seq| self.place(*seq));
        log_select::follows(&self.selection(), self.by_time(), newest)
    }

    /// Whether the table is sorted by time: following the newest record is
    /// for that column alone (D155). One comparison with a literal, so it
    /// stays here (D88).
    fn by_time(&self) -> bool {
        self.sort.column == Column::Time
    }

    /// Lists `kept` in the order the core gives it under `sort`.
    fn arrange(&mut self, kept: Vec<u64>, sort: Sort, ring: &LogRing, names: &AccountNames) {
        let order = table_order(ring, &kept, sort, names);
        let sorted = sort != self.sort;
        self.sort = sort;
        self.list(kept, order, sorted);
    }

    /// Keeps the rows `kept` alone, those the ring still holds, in the order
    /// they stand in.
    fn drop_rows(&mut self, kept: Vec<u64>) {
        let left: Vec<u64> = self
            .order
            .iter()
            .copied()
            .filter(|seq| kept.binary_search(seq).is_ok())
            .collect();
        self.list(kept, left, false);
    }

    /// Scrolls to the selected row.
    fn show_selected(&self) {
        if let Some(at) = self.selected.and_then(|seq| self.place(seq)) {
            self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
    }
}

/// What one column's cell shows of a record, for its order: the core reads
/// the sorted column of a row alone (LO-2), so the rest stay empty.
struct Cell {
    seq: u64,
    level: Level,
    account: Option<String>,
    text: Zeroizing<String>,
}

/// The numbers `kept` in the order the table lists them under `sort`.
fn table_order(ring: &LogRing, kept: &[u64], sort: Sort, names: &AccountNames) -> Vec<u64> {
    let cells: Vec<Cell> = ring
        .read(kept, |r| Cell {
            seq: r.seq,
            level: level_of(r.level),
            account: r.account().map(|acct| account_text(acct, names)),
            text: match sort.column {
                Column::Event => Zeroizing::new(r.name.clone()),
                Column::Source => Zeroizing::new(r.target.clone()),
                Column::Details => details_shown(r).0,
                Column::Time | Column::Level | Column::Account => Zeroizing::default(),
            },
        })
        .into_iter()
        .flatten()
        .collect();
    let rows: Vec<LogRow<'_>> = cells
        .iter()
        .map(|c| LogRow {
            seq: c.seq,
            level: c.level,
            account: c.account.as_deref().map(str::as_bytes),
            event: c.text.as_bytes(),
            source: c.text.as_bytes(),
            details: c.text.as_bytes(),
        })
        .collect();
    log_order::log_order(&rows, sort)
        .into_iter()
        .filter_map(|at| cells.get(at).map(|c| c.seq))
        .collect()
}

/// What the account cell draws of an `acct-id`: the account's user ID, with
/// its characters outside ASCII escaped (D124), or the tag of an account the
/// window no longer has.
fn account_text(acct: &str, names: &AccountNames) -> String {
    names
        .get(acct)
        .cloned()
        .unwrap_or_else(|| account_tag(acct))
}

/// What the details cell draws of a record, one line, cut, and where each
/// field it names stands in that.
fn details_shown(record: &Record) -> (Zeroizing<String>, Vec<Range<usize>>) {
    let (mut line, mut fields) = details_text(record, DETAILS_SHOWN);
    if let Some((end, _)) = line.char_indices().nth(DETAILS_SHOWN) {
        line.truncate(end);
        fields.retain(|field| field.start < end);
    }
    (line, fields)
}

/// The workspace's log panels.
#[derive(Default)]
pub(super) struct LogUi {
    panels: HashMap<u64, LogPanel>,
    /// The account of the panel that last had focus and was bound to one:
    /// what `log::FilterFocusedAccount` filters by.
    pub(super) account_focus: Option<usize>,
    /// The task that looks at the ring while a log panel is open.
    poll: Option<Task<()>>,
    /// How many polls since the last full pass, for `age:` terms.
    ticks: u32,
    /// The badge the log's button shows (D814).
    badge: Option<LogBadge>,
    /// The task that draws the button again when that changed.
    wake: Option<Task<()>>,
}

impl LogUi {
    /// Forgets every panel's state, for a newly loaded workspace whose panel
    /// numbers mean other panels (`layouts.rs`).
    pub(super) fn forget_panels(&mut self) {
        self.panels.clear();
    }
}

/// The ring, if one is installed.
pub(super) fn log_ring(cx: &gpui::App) -> Option<LogRing> {
    cx.try_global::<LogRingGlobal>().map(|g| g.0.clone())
}

/// Now, in Unix milliseconds, for `age:` terms.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// What the status line and the snapshot say of a term the core ignored.
fn problem_name(problem: log_filter::Problem) -> &'static str {
    match problem {
        log_filter::Problem::LoneMinus => "a lone minus",
        log_filter::Problem::EmptyValue => "no value",
        log_filter::Problem::UnknownLevel => "no such level",
        log_filter::Problem::NotANumber => "not a number",
        log_filter::Problem::BadUnit => "not s, m or h",
        log_filter::Problem::TooLarge => "too large",
    }
}

impl Workspace {
    /// `workspace::OpenLog`: focuses the log panel where it is, or opens
    /// one in the bottom dock (Q359, D108). A bottom dock that still has its
    /// least size, which shows no row, gets [`first_dock_lines`] (D155).
    pub(super) fn open_log(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open_in_bottom_dock(ViewKind::Log, window, cx);
    }

    /// Focuses the panel of `view` where it is, or opens one in the bottom
    /// dock, which gets [`first_dock_lines`] where it still has its least
    /// size.
    pub(super) fn open_in_bottom_dock(
        &mut self,
        view: ViewKind,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let from = self.layout.focused_panel();
        let facts = view.facts();
        let open = self
            .layout
            .panels()
            .into_iter()
            .any(|p| self.panel_kind(p) == PanelKind::View(view));
        let lines = window.viewport_size().height / (window.rem_size() * dividers::LINE_REMS);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a window's height in lines, clamped after"
        )]
        let first = first_dock_lines(lines as u32);
        self.edit(window, cx, |l| {
            let panel = l.open(from, facts, OpenKind::Target)?;
            if !open {
                l.move_panel(panel, Dest::Region(Region::Bottom))?;
            }
            let region = l.group_of(panel).and_then(|g| l.region_of(g));
            if region == Some(Region::Bottom) && l.dock_size(Region::Bottom) == DOCK_MIN_LINES {
                l.resize_dock(Region::Bottom, i64::from(first - DOCK_MIN_LINES))?;
            }
            Ok(())
        });
    }

    /// The name each account is drawn by, for the account column.
    fn log_accounts(&self) -> AccountNames {
        self.accounts
            .iter()
            .filter(|model| !model.removed)
            .filter_map(|model| {
                let id = id_draw::draw_id(model.drawn_id()?).text;
                Some((model.acct.to_string(), id))
            })
            .collect()
    }

    /// Gives each open log panel its fields and reads the ring for it, and
    /// drops the state of the panels that closed. The poll runs while one
    /// is open.
    pub(super) fn reconcile_log(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let open: Vec<u64> = self
            .layout
            .panels()
            .into_iter()
            .filter(|p| self.panel_kind(*p) == PanelKind::View(ViewKind::Log))
            .map(|p| p.raw())
            .collect();
        self.log.panels.retain(|p, _| open.contains(p));
        // Records the ring dropped since the last poll leave the list now, so
        // every row the list measures or draws exists.
        let first = log_ring(cx).and_then(|ring| ring.first_seq());
        for state in self.log.panels.values_mut() {
            let gone = first.map_or(state.kept.len(), |first| {
                state.kept.partition_point(|seq| *seq < first)
            });
            if gone > 0 {
                let kept = state.kept.split_off(gone);
                // The rows that are left keep their order, so nothing is
                // read or sorted again here.
                let before = state.selected;
                state.drop_rows(kept);
                Self::settle_log_selection(state, before);
            }
        }
        for panel in &open {
            if self.log.panels.contains_key(panel) {
                continue;
            }
            let filter = Self::log_field(*panel, false, window, cx);
            self.log.panels.insert(
                *panel,
                LogPanel {
                    filter,
                    directives: None,
                    query: log_filter::parse(b"").query,
                    malformed: Vec::new(),
                    kept: Vec::new(),
                    order: Vec::new(),
                    sort: log_order::first_sort(Column::Time),
                    scanned: 0,
                    selected: None,
                    chosen: BTreeSet::new(),
                    beside: BTreeSet::new(),
                    start: None,
                    marking: false,
                    follow: true,
                    detail: false,
                    field: 0,
                    scroll: UniformListScrollHandle::new(),
                    detail_scroll: ScrollHandle::new(),
                },
            );
            self.rescan_log(*panel, cx);
        }
        self.look_at_log(cx);
        if open.is_empty() {
            self.log.poll = None;
        } else if self.log.poll.is_none() && !cfg!(test) {
            // GPUI's test clock runs every timer that comes due while it
            // advances, so a view test reads the ring itself
            // (`refresh_log_panels`) instead.
            self.log.poll = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(POLL).await;
                    if this.update(cx, Self::refresh_log_panels).is_err() {
                        break;
                    }
                }
            }));
        }
    }

    /// Whether a log panel is on screen in this window.
    pub(super) fn log_on_screen(&self) -> bool {
        self.layout
            .panels()
            .into_iter()
            .any(|p| self.panel_kind(p) == PanelKind::View(ViewKind::Log) && self.on_screen(p))
    }

    /// What the first frame, and every frame with a log panel on screen,
    /// shows of the log's warnings and errors (D814): the panel reads those
    /// it has not read, which are then seen. Any other frame shows the badge
    /// as [`Self::draw_log_tally`] left it, so that what a frame shows does
    /// not depend on why it was drawn.
    fn look_at_log(&mut self, cx: &mut Context<'_, Self>) {
        let Some(ring) = log_ring(cx) else {
            return;
        };
        let on_screen = self.log_on_screen();
        // Follows the counts before it reads them, so that no change falls
        // between the two.
        let first = self.log.wake.is_none();
        if first {
            self.log.wake = Some(Self::follow_log(&ring, cx));
        }
        if on_screen {
            // Counted before the panels read, so that a record stored
            // meanwhile is not taken for seen.
            let LogTally { all, seen } = ring.tally();
            if all != seen {
                self.refresh_log_panels(cx);
                ring.look(all);
            }
        }
        if first || on_screen {
            let LogTally { all, seen } = ring.tally();
            self.log.badge = log_badge(all, seen, on_screen);
        }
    }

    /// Draws the window again when the log counted something that its last
    /// frame does not show.
    fn follow_log(ring: &LogRing, cx: &Context<'_, Self>) -> Task<()> {
        let mut changes = ring.tally_changes();
        cx.spawn(async move |this, cx| {
            while changes.changed().await.is_ok() {
                let shown = this.update(cx, |ws, cx| {
                    if ws.log_on_screen() {
                        ws.draw_log_tally(cx);
                    }
                });
                if shown.is_err() {
                    return;
                }
                cx.background_executor().timer(WAKE).await;
                let drawn = this.update(cx, |ws, cx| {
                    // A window that shows the log has drawn already, and
                    // what came since wakes the task at once.
                    if !ws.log_on_screen() {
                        // What changes from here on wakes the task again.
                        changes.mark_unchanged();
                        ws.draw_log_tally(cx);
                    }
                });
                if drawn.is_err() {
                    return;
                }
            }
        })
    }

    /// Takes over the log's counts, and asks for a frame if it shows them
    /// otherwise than the last one.
    fn draw_log_tally(&mut self, cx: &mut Context<'_, Self>) {
        let Some(LogTally { all, seen }) = log_ring(cx).map(|ring| ring.tally()) else {
            return;
        };
        let on_screen = self.log_on_screen();
        let badge = log_badge(all, seen, on_screen);
        if self.log.badge != badge || (on_screen && all != seen) {
            self.log.badge = badge;
            cx.notify();
        }
    }

    /// The badge the log's button shows.
    pub(super) fn log_badge(&self) -> Option<LogBadge> {
        self.log.badge
    }

    /// Makes a text field of log panel `panel`: its query line, or with
    /// `directives` the session filter's field.
    fn log_field(
        panel: u64,
        directives: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Field {
        let view = ViewKind::Log.name();
        let (placeholder, label, id) = if directives {
            (
                "advanced.logs.filter directives, such as warn,kyubi=debug",
                "Log filter for this session",
                format!("kyubi.panel.{view}.{panel}.session_filter"),
            )
        } else {
            (
                "Filter: level:warn name: target: acct: age:5m has: -term",
                "Filter the log",
                format!("kyubi.panel.{view}.{panel}.filter"),
            )
        };
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(placeholder);
            state.set_accessibility(
                InputAccessibility::new(Some(Role::SearchInput))
                    .with_label(Some(label.into()))
                    .with_placeholder(Some(placeholder.into()))
                    .with_accessibility_id(Some(id.into())),
            );
            state
        });
        let changes = (!directives).then(|| {
            cx.subscribe_in(&input, window, move |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.requery_log(panel, cx);
                }
            })
        });
        Field {
            input,
            _changes: changes,
        }
    }

    /// Parses log panel `panel`'s query again and filters the whole ring by
    /// it; says which terms the core ignored.
    fn requery_log(&mut self, panel: u64, cx: &mut Context<'_, Self>) {
        let Some(state) = self.log.panels.get_mut(&panel) else {
            return;
        };
        let text = state.filter.input.read(cx).value().to_string();
        let parsed = log_filter::parse(text.as_bytes());
        let malformed: Vec<(usize, &'static str)> = parsed
            .malformed
            .iter()
            .map(|m| (m.term, problem_name(m.problem)))
            .collect();
        if malformed != state.malformed {
            self.status = parsed.malformed.first().map(|m| {
                StatusLine::from(format!(
                    "Ignored in the log filter: term {}, {} ({})",
                    m.term + 1,
                    String::from_utf8_lossy(&m.text),
                    problem_name(m.problem)
                ))
            });
        }
        state.query = parsed.query;
        state.malformed = malformed;
        self.rescan_log(panel, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Filters the whole ring for log panel `panel`.
    fn rescan_log(&mut self, panel: u64, cx: &gpui::App) {
        let names = self.log_accounts();
        let Some(state) = self.log.panels.get_mut(&panel) else {
            return;
        };
        let Some(ring) = log_ring(cx) else {
            state.list(Vec::new(), Vec::new(), false);
            return;
        };
        let now = now_ms();
        let before = state.selected;
        // The counter is read from what was scanned, under the one lock: a
        // record stored after the read is the next pass's, never kept twice.
        let shapes = ring.shapes_since(0);
        state.scanned = shapes.last().map_or(0, |shape| shape.seq);
        let kept = shapes
            .iter()
            .filter(|shape| log_filter::keeps(&state.query, shape, now))
            .map(|shape| shape.seq)
            .collect();
        state.arrange(kept, state.sort, &ring, &names);
        Self::settle_log_selection(state, before);
    }

    /// Selects the newest record while the panel follows. Where the listing
    /// moved the selection from `before`, scrolls to it.
    fn settle_log_selection(state: &mut LogPanel, before: Option<u64>) {
        if state.follow
            && let Some(at) = state.kept.last().and_then(|seq| state.place(*seq))
        {
            state.select(Act::Alone(at));
        }
        if state.selected == before {
            // A scroll away from the selected row stays where the user put it.
            return;
        }
        // The detail's cursor is on the new record's first field.
        state.field = 0;
        state.show_selected();
    }

    /// Reads what the ring stored since each log panel last looked, and
    /// filters it; once a second, every record again, for `age:` terms.
    pub(super) fn refresh_log_panels(&mut self, cx: &mut Context<'_, Self>) {
        let Some(ring) = log_ring(cx) else {
            return;
        };
        self.log.ticks += 1;
        let full = self.log.ticks >= 4;
        if full {
            self.log.ticks = 0;
        }
        let last = ring.last_seq();
        let names = self.log_accounts();
        let panels: Vec<u64> = self.log.panels.keys().copied().collect();
        let mut changed = false;
        for panel in panels {
            let Some(state) = self.log.panels.get_mut(&panel) else {
                continue;
            };
            if full {
                let before = state.order.clone();
                self.rescan_log(panel, cx);
                changed |= self
                    .log
                    .panels
                    .get(&panel)
                    .is_some_and(|s| s.order != before);
                continue;
            }
            if state.scanned == last {
                continue;
            }
            let now = now_ms();
            let first = ring.first_seq().unwrap_or(0);
            let mut kept = state.kept.clone();
            kept.retain(|seq| *seq >= first);
            let shapes = ring.shapes_since(state.scanned);
            kept.extend(
                shapes
                    .iter()
                    .filter(|shape| log_filter::keeps(&state.query, shape, now))
                    .map(|shape| shape.seq),
            );
            if let Some(shape) = shapes.last() {
                state.scanned = shape.seq;
            }
            if kept != state.kept {
                let before = state.selected;
                state.arrange(kept, state.sort, &ring, &names);
                Self::settle_log_selection(state, before);
                changed = true;
            }
        }
        if changed {
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// The focused panel's log state, or a refusal on the status line.
    fn focused_log(&mut self, cx: &mut Context<'_, Self>) -> Option<u64> {
        let panel = self.layout.focused_panel().raw();
        if self.log.panels.contains_key(&panel) {
            Some(panel)
        } else {
            self.refuse("Refused: go to the log first", cx);
            None
        }
    }

    /// `log::SelectNext`, `SelectPrev` and `SelectFirst`: moves the
    /// cursor among the rows, and with it the selection where nothing is
    /// marked; selecting the newest record follows it.
    pub(super) fn step_log(&mut self, by: Option<bool>, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        let Some(state) = self.log.panels.get_mut(&panel) else {
            return;
        };
        let len = state.order.len();
        if len == 0 {
            return;
        }
        let at = state.selected.and_then(|seq| state.place(seq));
        let to = match (by, at) {
            (None, _) => 0,
            (Some(true), Some(i)) => (i + 1).min(len - 1),
            (Some(false), Some(i)) => i.saturating_sub(1),
            (Some(_), None) => len - 1,
        };
        self.choose_log(panel, Act::Move(to), cx);
    }

    /// Does `act` to log panel `panel`'s selection. The panel follows the
    /// newest record only where that leaves it alone selected.
    fn choose_log(&mut self, panel: u64, act: Act, cx: &mut Context<'_, Self>) {
        if let Some(state) = self.log.panels.get_mut(&panel) {
            let before = state.selected;
            state.select(act);
            state.follow = state.still_follows();
            if state.selected != before {
                state.field = 0;
            }
            // Every row is chosen from where the user is looking.
            if act != Act::All {
                state.show_selected();
            }
        }
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// Does what `act` gives for the row of the record numbered `seq`, where
    /// the focused log panel lists it.
    fn choose_log_record(&mut self, seq: u64, act: fn(usize) -> Act, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.log_keeping(seq, cx) else {
            return;
        };
        let at = self.log.panels.get(&panel).and_then(|s| s.place(seq));
        if let Some(at) = at {
            self.choose_log(panel, act(at), cx);
        }
    }

    /// `log::Select`: selects the record numbered `seq` alone.
    pub(super) fn select_log(&mut self, seq: u64, cx: &mut Context<'_, Self>) {
        self.choose_log_record(seq, Act::Alone, cx);
    }

    /// `log::MarkRecord`: adds the record numbered `seq` to the selected
    /// ones, or takes it off.
    pub(super) fn mark_log(&mut self, seq: u64, cx: &mut Context<'_, Self>) {
        self.choose_log_record(seq, Act::Toggle, cx);
    }

    /// `log::SelectTo`: selects the rows from the start of the open range, or
    /// from the selected one, to the record numbered `seq`, and with `beside`
    /// keeps those selected before.
    pub(super) fn select_log_to(&mut self, seq: u64, beside: bool, cx: &mut Context<'_, Self>) {
        self.choose_log_record(seq, if beside { Act::AddTo } else { Act::To }, cx);
    }

    /// `log::SelectAll`, `SelectRange`, `Mark` and `ClearMarks`: does `act`
    /// to the focused log panel's selection.
    pub(super) fn select_log_by_key(&mut self, act: Act, cx: &mut Context<'_, Self>) {
        if let Some(panel) = self.focused_log(cx) {
            self.choose_log(panel, act, cx);
        }
    }

    /// The focused log panel, where it keeps the record numbered `seq`, or a
    /// refusal on the status line.
    fn log_keeping(&mut self, seq: u64, cx: &mut Context<'_, Self>) -> Option<u64> {
        let panel = self.focused_log(cx)?;
        let kept = self
            .log
            .panels
            .get(&panel)
            .is_some_and(|state| state.kept.binary_search(&seq).is_ok());
        if !kept {
            self.refuse("Refused: the log panel keeps no such record", cx);
        }
        kept.then_some(panel)
    }

    /// `log::SortBy`, `SortNextColumn` and `ReverseSort`: sorts the table as
    /// the core says the press does (LO-7). The selection stays on its
    /// records. Sorted by another column than time, the panel no longer
    /// follows the newest record.
    pub(super) fn sort_log(&mut self, press: Press, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        let Some(state) = self.log.panels.get(&panel) else {
            return;
        };
        let sort = match press {
            Press::Column(column) => log_order::sort_after_press(state.sort, column_arg(column)),
            Press::Next => log_order::next_sort(state.sort),
            Press::Reverse => log_order::sort_after_press(state.sort, state.sort.column),
        };
        self.apply_log_sort(panel, sort, cx);
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// Lists log panel `panel`'s rows under `sort`.
    fn apply_log_sort(&mut self, panel: u64, sort: Sort, cx: &gpui::App) {
        let names = self.log_accounts();
        let (Some(state), Some(ring)) = (self.log.panels.get_mut(&panel), log_ring(cx)) else {
            return;
        };
        let kept = std::mem::take(&mut state.kept);
        state.arrange(kept, sort, &ring, &names);
        state.follow &= state.by_time();
        if state.selected.is_some() {
            state.show_selected();
        } else {
            state.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
    }

    /// `log::ToggleFollow`: follows the newest record again, sorted by time,
    /// or stops following it with it selected.
    pub(super) fn toggle_log_follow(&mut self, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        let by_time = self.log.panels.get(&panel).is_some_and(LogPanel::by_time);
        if !by_time {
            self.apply_log_sort(panel, log_order::first_sort(Column::Time), cx);
        }
        if let Some(state) = self.log.panels.get_mut(&panel) {
            state.follow = !state.follow;
            let before = state.selected;
            Self::settle_log_selection(state, before);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Whether log panel `panel` follows its newest record; none for one
    /// that is not open.
    pub(super) fn log_follows(&self, panel: u64) -> Option<bool> {
        self.log.panels.get(&panel).map(|state| state.follow)
    }

    /// Selects the record `seq` in the focused log panel, unless it is
    /// among those selected: a menu opened on one of them is about all.
    pub(super) fn keep_or_select_log(&mut self, seq: u64, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let chosen = self.log.panels.get(&panel);
        if chosen.is_none_or(|state| !state.chosen.contains(&seq)) {
            self.select_log(seq, cx);
        }
    }

    /// `log::ToggleDetail`.
    pub(super) fn toggle_log_detail(&mut self, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        if let Some(state) = self.log.panels.get_mut(&panel) {
            state.detail = !state.detail;
            state.field = 0;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The field names of log panel `panel`'s selected record, span fields
    /// first, as the detail lists them.
    fn log_field_names(&self, panel: u64, cx: &gpui::App) -> Vec<String> {
        let Some(seq) = self.log.panels.get(&panel).and_then(|s| s.selected) else {
            return Vec::new();
        };
        log_ring(cx)
            .map_or_default(|ring| ring.read(&[seq], field_names))
            .into_iter()
            .flatten()
            .flatten()
            .collect()
    }

    /// `log::NextField` and `PrevField`: moves the detail's cursor.
    pub(super) fn step_log_field(&mut self, forward: bool, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        let count = self.log_field_names(panel, cx).len();
        if let Some(state) = self.log.panels.get_mut(&panel)
            && count > 0
        {
            state.field = if forward {
                (state.field + 1).min(count - 1)
            } else {
                state.field.saturating_sub(1)
            };
            // The heading stands before the first field.
            let at = if state.field == 0 { 0 } else { state.field + 1 };
            state.detail_scroll.scroll_to_item(at);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `log::SelectField`: puts the detail's cursor on field `field`, which a
    /// click on its line does. Nothing for a place the record has no field
    /// at.
    pub(super) fn select_log_field(&mut self, field: usize, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        let count = self.log_field_names(panel, cx).len();
        if let Some(state) = self.log.panels.get_mut(&panel)
            && field < count
        {
            state.field = field;
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// `log::FocusFilter`: puts focus in the focused log panel's query line.
    pub(super) fn focus_log_filter(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        if let Some(state) = self.log.panels.get(&panel) {
            let handle = state.filter.input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    /// `log::ClearFilter` and `LeaveFilter`: goes back to the records,
    /// clearing the query first or keeping it.
    pub(super) fn leave_log_filter(
        &mut self,
        clear: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel().raw();
        if clear && let Some(state) = self.log.panels.get(&panel) {
            let input = state.filter.input.clone();
            input.update(cx, |state, cx| state.set_value("", window, cx));
            self.requery_log(panel, cx);
        }
        self.sync_focus(window, cx);
        cx.notify();
    }

    /// Replaces the focused log panel's query text with `edit` of it, as
    /// the core writes it; `edit` answers `None` for a term it cannot write.
    fn edit_log_query(
        &mut self,
        edit: impl FnOnce(&[u8]) -> Option<Vec<u8>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        let Some(input) = self.log.panels.get(&panel).map(|s| s.filter.input.clone()) else {
            return;
        };
        let text = input.read(cx).value().to_string();
        let Some(edited) = edit(text.as_bytes()) else {
            self.refuse("Refused: the log filter cannot hold that term", cx);
            return;
        };
        let edited = String::from_utf8_lossy(&edited).into_owned();
        input.update(cx, |state, cx| state.set_value(edited, window, cx));
        self.requery_log(panel, cx);
    }

    /// `log::SetLevel`: keeps the records at `level` or more severe.
    pub(super) fn set_log_level(
        &mut self,
        level: LevelArg,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.edit_log_query(
            |text| Some(log_filter::with_level(text, level_arg(level))),
            window,
            cx,
        );
    }

    /// The tag of the account of the panel that last had focus and was bound
    /// to one.
    pub(super) fn log_account(&self) -> Option<String> {
        self.log
            .account_focus
            .and_then(|a| self.accounts.get(a))
            .filter(|model| !model.removed)
            .map(|model| account_tag(&model.acct.to_string()))
    }

    /// `log::FilterFocusedAccount`: keeps the records of the account of the
    /// panel that last had focus and was bound to one.
    pub(super) fn filter_log_account(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(tag) = self.log_account() else {
            self.refuse("Refused: go to a room first, then come back to the log", cx);
            return;
        };
        self.edit_log_query(
            |text| log_filter::with_account(text, tag.as_bytes()),
            window,
            cx,
        );
    }

    /// `log::CopySelected` and `log::CopySelectedRedacted`: copies the
    /// selected records as JSON Lines, in the table's order. Unredacted they
    /// go through the secret clipboard, marked, or are refused; redacted
    /// they are a plain copy (D155).
    pub(super) fn copy_log(&mut self, redacted: bool, cx: &mut Context<'_, Self>) {
        if self.copy_withheld("Log records", cx) {
            return;
        }
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        let Some(state) = self.log.panels.get(&panel) else {
            return;
        };
        let write = if redacted { to_json } else { to_json_clear };
        let lines: Vec<Zeroizing<String>> = log_ring(cx)
            .map_or_default(|ring| {
                ring.read(&state.chosen_seqs(), |r| {
                    Zeroizing::new(write(r).to_string())
                })
            })
            .into_iter()
            .flatten()
            .collect();
        if lines.is_empty() {
            self.refuse("Refused: select a log record first", cx);
            return;
        }
        let mut text = Zeroizing::new(String::with_capacity(
            lines.iter().map(|line| line.len() + 1).sum(),
        ));
        for line in &lines {
            text.push_str(line);
            text.push('\n');
        }
        let records = if lines.len() == 1 {
            "record"
        } else {
            "records"
        };
        let count = lines.len();
        self.status = Some(if redacted {
            StatusLine::copied(
                &format!("{count} redacted log {records}"),
                crate::clipboard::copy(&text, None, cx),
            )
        } else {
            match secret_clipboard::current(cx).copy(&text) {
                Ok(_) => StatusLine::from(format!(
                    "{count} log {records} copied unredacted, marked sensitive"
                )),
                Err(e) => StatusLine::failed(format!(
                    "{count} log {records} not copied: {e}; they can be copied redacted"
                )),
            }
        });
        cx.notify();
    }

    /// The session's `advanced.logs.filter` as the store resolves it, or why not.
    pub(super) fn resolved_log_filter(cx: &gpui::App) -> Result<String, String> {
        let settings = cx
            .try_global::<SettingsGlobal>()
            .ok_or_else(|| "no settings store in this window".to_owned())?;
        settings
            .0
            .stack(&kyubi_settings::store::Context::Window {
                profile: kyubi_core::settings::DEFAULT_PROFILE,
            })
            .and_then(|stack| stack.group::<kyubi_settings::groups::Log>())
            .map(|group| group.filter)
            .map_err(|e| format!("advanced.logs.filter did not resolve: {e}"))
    }

    /// `log::EditSessionFilter`: opens the session filter's field in the
    /// focused log panel, holding the filter in force.
    pub(super) fn edit_session_filter(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        if cx.try_global::<FilterReloadGlobal>().is_none() {
            self.refuse("Refused: this window cannot change its log filter", cx);
            return;
        }
        let current = Self::resolved_log_filter(cx).unwrap_or_default();
        let field = Self::log_field(panel, true, window, cx);
        let input = field.input.clone();
        input.update(cx, |state, cx| state.set_value(current, window, cx));
        if let Some(state) = self.log.panels.get_mut(&panel) {
            state.directives = Some(field);
        }
        let handle = input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `log::CancelSessionFilter`: closes the session filter's field.
    pub(super) fn cancel_session_filter(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel().raw();
        if let Some(state) = self.log.panels.get_mut(&panel) {
            state.directives = None;
        }
        self.sync_focus(window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `log::ApplySessionFilter`: sets `advanced.logs.filter` at session scope to the
    /// directives given or typed, and reloads the running filter with
    /// `advanced.logs.filter` as the store then resolves it (Q361, D108). Directives
    /// that do not parse are refused before anything is written.
    pub(super) fn apply_session_filter(
        &mut self,
        given: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel().raw();
        let typed = self
            .log
            .panels
            .get(&panel)
            .and_then(|s| s.directives.as_ref())
            .map(|f| f.input.read(cx).value().to_string());
        let Some(directives) = given.or(typed) else {
            self.refuse("Refused: no log filter given", cx);
            return;
        };
        let Some(reload) = cx
            .try_global::<FilterReloadGlobal>()
            .map(|g| Rc::clone(&g.0))
        else {
            self.refuse("Refused: this window cannot change its log filter", cx);
            return;
        };
        if let Err(reason) = reload.check(&directives) {
            self.status = Some(StatusLine::refused(format!("Refused: {reason}")));
            cx.notify();
            return;
        }
        let written = cx.has_global::<SettingsGlobal>().then(|| {
            cx.global_mut::<SettingsGlobal>()
                .0
                .set_session(LOG_FILTER, serde_json::Value::String(directives.clone()))
        });
        match written {
            Some(Ok(())) => {}
            Some(Err(e)) => {
                self.status = Some(StatusLine::refused(format!(
                    "Refused: advanced.logs.filter was not set: {e}"
                )));
                cx.notify();
                return;
            }
            None => {
                self.refuse("Refused: no settings store in this window", cx);
                return;
            }
        }
        let outcome = Self::resolved_log_filter(cx).and_then(|resolved| {
            reload.reload(&resolved)?;
            Ok(resolved)
        });
        self.status = Some(match outcome {
            Ok(resolved) if resolved == directives => {
                StatusLine::from("Log filter set until Kyubi exits".to_owned())
            }
            Ok(_) => StatusLine::from(
                "Log filter set until Kyubi exits; a policy keeps another in force".to_owned(),
            ),
            Err(reason) => {
                // The running filter did not change, so neither does the
                // setting: the session value would claim a filter not in
                // force.
                cx.global_mut::<SettingsGlobal>()
                    .0
                    .clear_session(LOG_FILTER);
                StatusLine::failed(format!("Log filter not replaced: {reason}"))
            }
        });
        if let Some(state) = self.log.panels.get_mut(&panel) {
            state.directives = None;
        }
        self.sync_focus(window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `log::ResetSessionFilter`: clears the session's `advanced.logs.filter` and
    /// reloads the filter the run started with.
    pub(super) fn reset_session_filter(&mut self, cx: &mut Context<'_, Self>) {
        let Some(reload) = cx
            .try_global::<FilterReloadGlobal>()
            .map(|g| Rc::clone(&g.0))
        else {
            self.refuse("Refused: this window cannot change its log filter", cx);
            return;
        };
        let had = cx
            .try_global::<SettingsGlobal>()
            .is_some_and(|s| s.0.session_toggle(LOG_FILTER).is_some());
        if !had {
            self.refuse("Refused: no log filter is set for this session", cx);
            return;
        }
        cx.global_mut::<SettingsGlobal>()
            .0
            .clear_session(LOG_FILTER);
        self.status = Some(match reload.reload(&reload.started_with()) {
            Ok(()) => StatusLine::from("Log filter back to the one this run started with"),
            Err(reason) => StatusLine::failed(format!("Log filter not replaced: {reason}")),
        });
        self.data_revision += 1;
        cx.notify();
    }

    /// The key context of log panel `panel`: `LogViewer`, with
    /// `session_filter` while its field is open.
    pub(super) fn log_key_context(&self, panel: u64) -> &'static str {
        if self
            .log
            .panels
            .get(&panel)
            .is_some_and(|s| s.directives.is_some())
        {
            "LogViewer session_filter"
        } else {
            ViewKind::Log.key_context()
        }
    }

    /// A log panel's view model: names, levels and sequence numbers, never
    /// a value.
    pub(super) fn log_model(&self, panel: u64, cx: &gpui::App) -> Option<ModelSnap> {
        let state = self.log.panels.get(&panel)?;
        let ring = log_ring(cx);
        let from = state
            .selected
            .and_then(|seq| state.place(seq))
            .unwrap_or(0)
            .saturating_sub(SNAP_ROWS / 2)
            .min(state.order.len().saturating_sub(SNAP_ROWS));
        let to = (from + SNAP_ROWS).min(state.order.len());
        let seqs = state.order.get(from..to).unwrap_or_default();
        let rows = ring
            .as_ref()
            .map_or_default(|r| {
                r.read(seqs, |r| LogRowSnap {
                    seq: r.seq,
                    level: r.level,
                    account: r.account().map(account_tag),
                    target: r.target.clone(),
                    name: r.name.clone(),
                    fields: field_names(r),
                    chosen: state.chosen.contains(&r.seq),
                })
            })
            .into_iter()
            .flatten()
            .collect();
        let field = self
            .log_field_names(panel, cx)
            .into_iter()
            .nth(state.field)
            .filter(|_| state.detail);
        Some(ModelSnap::Log {
            query: state.filter.input.read(cx).value().to_string(),
            malformed: state.malformed.clone(),
            kept: state.kept.len(),
            dropped: ring.and_then(|r| r.first_seq()).map_or(0, |f| f - 1),
            rows,
            selected: state.selected,
            range: state.range(),
            chosen: state.chosen.len(),
            marking: state.marking,
            follow: state.follow,
            detail: state.detail,
            field,
            sort_column: column_name(state.sort.column),
            descending: state.sort.descending,
            session_filter: cx
                .try_global::<SettingsGlobal>()
                .is_some_and(|s| s.0.session_toggle(LOG_FILTER).is_some()),
            editing_session_filter: state.directives.is_some(),
        })
    }

    /// Draws log panel `p`: the query line with the buttons, the session
    /// filter's field while open, the table and the detail.
    pub(super) fn render_log_panel(&self, p: u64, cx: &mut Context<'_, Self>) -> AnyElement {
        let t = &self.tokens;
        let id = format!("kyubi.panel.{}.{p}", ViewKind::Log.name());
        let Some(state) = self.log.panels.get(&p) else {
            return div().into_any_element();
        };
        let dropped = log_ring(cx)
            .as_ref()
            .and_then(LogRing::first_seq)
            .map_or(0, |f| f - 1);
        let mut summary = format!("{} records", state.kept.len());
        let chosen = state.chosen.len();
        if chosen > 1 || state.marking {
            let _infallible = write!(summary, ", {chosen} selected");
        }
        if state.follow {
            summary.push_str(", following");
        }
        if dropped > 0 {
            let _infallible = write!(summary, ", {dropped} older dropped");
        }
        let clear = self.clear_button(
            p,
            format!("{id}.filter.clear"),
            super::CLEAR_FILTER,
            &state.filter.input,
            Box::new(actions::ClearFilter),
            cx,
        );
        let filtered = clear.is_some();
        let field_box = |input: &Entity<InputState>, context: &'static str, name: &str| {
            div()
                .key_context(context)
                .relative()
                .child(crate::a11y::field_target(
                    format!("{id}.{name}"),
                    input.read(cx).focus_handle(cx),
                ))
                .child(crate::a11y::field_border(input, t))
                .flex_1()
                .min_w(scaled(120.))
                .h(scaled(26.))
                .px(scaled(8.))
                .flex()
                .items_center()
                .rounded(RADIUS_CONTROL)
                .bg(t.background)
                .text_size(scaled(12.))
                .child(div().flex_1().min_w_0().child(Input::new(input)))
        };
        let button = |name: &str, label: &'static str, action: Box<dyn Action>| {
            self.text_button(p, format!("{id}.{name}"), label, false, action)
        };
        let count = state.order.len();
        let rows = uniform_list(
            SharedString::from(format!("log-{p}-rows")),
            count,
            cx.processor(move |this, range: Range<usize>, _window, cx| this.log_rows(p, range, cx)),
        )
        .flex_grow(1.)
        .min_h(px(0.))
        .track_scroll(&state.scroll);
        past_inset(div())
            .flex()
            .flex_col()
            .flex_1()
            .gap_1()
            .min_h_0()
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(6.))
                    .child(field_box(&state.filter.input, "LogFilter", "filter").children(clear))
                    .child(
                        div()
                            .id(SharedString::from(format!("log-{p}-summary")))
                            .role(Role::Paragraph)
                            .aria_label(summary.clone())
                            .accessibility_id(format!("{id}.summary"))
                            .flex_none()
                            .text_size(scaled(12.))
                            .text_color(t.text_muted)
                            .child(summary),
                    )
                    .child(button("copy", "Copy", Box::new(actions::CopySelected)))
                    .child(button(
                        "copy_redacted",
                        "Copy redacted",
                        Box::new(actions::CopySelectedRedacted),
                    ))
                    .child(button("fields", "Fields", Box::new(actions::ToggleDetail)))
                    .child(button("reports", "Reports", Box::new(actions::OpenReports)))
                    .child(self.log_more_button(p, &id)),
            )
            .when_some(state.directives.as_ref(), |d, field| {
                d.child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(scaled(6.))
                        .child(field_box(
                            &field.input,
                            "LogSessionFilter",
                            "session_filter",
                        ))
                        .child(button(
                            "session_filter.apply",
                            "Apply",
                            Box::<actions::ApplySessionFilter>::default(),
                        ))
                        .child(button(
                            "session_filter.cancel",
                            "Cancel",
                            Box::new(actions::CancelSessionFilter),
                        )),
                )
            })
            .child(self.log_header(p, state.sort))
            .when(count == 0 && filtered, |d| {
                d.child(
                    div()
                        .flex_none()
                        .px(scaled(6.))
                        .py(spaced(6.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(scaled(10.))
                        .text_size(scaled(12.))
                        .text_color(t.text_muted)
                        .child(
                            div()
                                .id(SharedString::from(format!("log-{p}-empty")))
                                .role(Role::Status)
                                .aria_label(NO_RECORD)
                                .accessibility_id(format!("{id}.empty"))
                                .child(NO_RECORD),
                        )
                        .child(button(
                            "show_all",
                            super::CLEAR_FILTER,
                            Box::new(actions::ClearFilter),
                        )),
                )
            })
            .child(
                past_inset(div())
                    .id(SharedString::from(format!("log-{p}-list")))
                    .role(Role::List)
                    .aria_label("Log records")
                    .accessibility_id(format!("{id}.list"))
                    .flex()
                    .flex_col()
                    .flex_grow(1.)
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .font_family(fonts::code())
                    .text_size(scaled(11.5))
                    .menu_of(Subject::Log {
                        panel: p,
                        record: None,
                    })
                    .child(rows)
                    .child(scroll_bar(&state.scroll)),
            )
            .when(state.detail, |d| d.child(self.render_log_detail(p, cx)))
            .into_any_element()
    }

    /// The button that opens the menu of the log, for what has no button.
    fn log_more_button(&self, p: u64, id: &str) -> AnyElement {
        let of = Subject::Log {
            panel: p,
            record: None,
        };
        let open = OpenMenu {
            on: Some(of.clone()),
            at: None,
        };
        self.icon_button(
            format!("{id}.more"),
            Icon::More,
            "More",
            false,
            Some(p),
            Box::new(open),
        )
        .menu_of(of)
        .into_any_element()
    }

    /// The table's header: a button for each column that sorts by it, with
    /// an arrow on the one it is sorted by.
    fn log_header(&self, p: u64, sort: Sort) -> AnyElement {
        let t = &self.tokens;
        let cells = COLUMNS.map(|(column, title, width)| {
            let sorted = sort.column == column;
            let name = column_name(column);
            let label = if sorted {
                format!("{title}, sorted {}", sorted_words(sort))
            } else {
                format!("Sort by {name}")
            };
            let action = Box::new(actions::SortBy {
                column: arg_of(column),
            });
            cell(width)
                .id(SharedString::from(format!("log-{p}-column-{name}")))
                .role(Role::Button)
                .aria_label(label)
                .pressable(
                    format!("kyubi.panel.{}.{p}.column.{name}", ViewKind::Log.name()),
                    crate::a11y::click_handler(Some(p), action),
                )
                .cursor_pointer()
                .hover(|d| d.text_color(t.text))
                .when(sorted, |d| d.text_color(t.text))
                .child(match (sorted, sort.descending) {
                    (false, _) => title.to_owned(),
                    (true, false) => format!("{title} \u{2191}"),
                    (true, true) => format!("{title} \u{2193}"),
                })
        });
        div()
            .flex_none()
            .w_full()
            .px(scaled(6.))
            .py(spaced(2.))
            .flex()
            .flex_row()
            .gap(scaled(8.))
            .border_b(OUTLINE)
            .border_color(t.divider)
            .text_size(scaled(12.))
            .text_color(t.text_muted)
            .children(cells)
            .into_any_element()
    }

    /// The rows of log panel `p` in `range` of the table, read from the ring
    /// now.
    fn log_rows(&self, p: u64, range: Range<usize>, cx: &gpui::App) -> Vec<AnyElement> {
        let Some(state) = self.log.panels.get(&p) else {
            return Vec::new();
        };
        let seqs = state
            .order
            .get(range.start..range.end.min(state.order.len()))
            .unwrap_or_default();
        let names = self.log_accounts();
        let focused = self.layout.focused_panel().raw() == p;
        let texts = log_ring(cx).map_or_else(
            || vec![None; seqs.len()],
            |r| r.read(seqs, |record| row_text(record, &names)),
        );
        seqs.iter()
            .zip(texts)
            .enumerate()
            .map(|(i, (seq, text))| {
                let at = range.start + i;
                let text = text.unwrap_or_else(RowText::dropped);
                let here = state.selected == Some(*seq);
                let drawn = RowState {
                    at,
                    of: state.order.len(),
                    chosen: state.chosen.contains(seq),
                    // The keys move the cursor among the rows, or go through
                    // the record's fields.
                    under: here && state.field == 0,
                    // While records are marked their fill is not the
                    // cursor's, which need not be on one of them (D495).
                    keys: self.row_mark(focused, here && state.marking),
                };
                self.log_row(p, *seq, text, drawn)
            })
            .collect()
    }

    /// One record's row. Its accessible label is the outline alone; the
    /// values and the user ID are drawn as text with no role or label.
    fn log_row(&self, p: u64, seq: u64, text: RowText, drawn: RowState) -> AnyElement {
        let t = &self.tokens;
        let RowState {
            at,
            of,
            chosen,
            under,
            keys,
        } = drawn;
        let level_colour = match text.level {
            "error" => t.danger,
            "warn" => t.warning,
            _ => t.text_muted,
        };
        // A dropped record's row has no cell to say more of.
        let held = !text.level.is_empty();
        let muted = t.text_muted;
        let tipped = |cell: gpui::Div, name: &str, of: Of| {
            let id = format!("log-{p}-{seq}-{name}");
            cell.id(SharedString::from(id.clone()))
                .debug_selector(|| id)
                .when(held, |cell| cell.tooltip(log_tip(seq, of, muted)))
        };
        let action = Box::new(actions::Select { seq });
        let [time, level, account, event, source, details] =
            COLUMNS.map(|(_, _, width)| cell(width));
        let line = crate::emoji::text(text.details);
        let layout = line.layout().clone();
        div()
            .id(SharedString::from(format!("log-{p}-{seq}")))
            .role(Role::ListItem)
            .aria_label(text.label)
            .when(under, StatefulInteractiveElement::aria_active_descendant)
            .aria_selected(chosen)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(of)
            .on_a11y_action(
                gpui::AccessibleAction::Click,
                crate::a11y::select_handler(Some(p), action),
            )
            .pressable(
                format!("kyubi.panel.{}.{p}.record.{seq}", ViewKind::Log.name()),
                move |event, window, cx| {
                    let held = event.modifiers();
                    let beside = held.secondary(cx);
                    let act: Box<dyn Action> = if held.shift {
                        Box::new(actions::SelectTo { seq, beside })
                    } else if beside {
                        Box::new(actions::MarkRecord { seq })
                    } else {
                        Box::new(actions::Select { seq })
                    };
                    window.dispatch_action(act, cx);
                },
            )
            .menu_of(Subject::Log {
                panel: p,
                record: Some(seq),
            })
            .cursor_pointer()
            .w_full()
            .px(scaled(6.))
            .flex()
            .flex_row()
            .gap(scaled(8.))
            .map(|d| {
                if chosen {
                    d.bg(t.selection)
                } else {
                    d.hover(|d| d.bg(t.hover))
                }
            })
            .relative()
            .when(keys == RowMark::Wedge, |d| {
                d.child(wedge(t, false).debug_selector(|| format!("log-{p}-keys-{seq}")))
            })
            .when(keys == RowMark::Outline, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .border(FOCUS)
                        .border_color(t.focus_ring)
                        .debug_selector(|| format!("log-{p}-outline-{seq}")),
                )
            })
            .child(tipped(
                time.text_color(t.text_muted).child(text.time),
                "time",
                Of::Time,
            ))
            .child(tipped(
                level.text_color(level_colour).child(text.level),
                "level",
                Of::Level,
            ))
            .child(if text.account.is_empty() {
                account.into_any_element()
            } else {
                let name = SharedString::from(text.account);
                let cell = account.text_color(t.accent).child(name.clone());
                tipped(cell, "account", Of::Account(name)).into_any_element()
            })
            .child(tipped(event.child(text.name), "event", Of::Event))
            .child(tipped(
                source.text_color(t.text_muted).child(text.target),
                "source",
                Of::Source,
            ))
            .child(details.relative().child(line).child(field_tips(
                format!("log-{p}-{seq}-field"),
                layout,
                text.fields,
                seq,
                muted,
            )))
            .into_any_element()
    }

    /// The selected record's span fields and fields, one per line, with the
    /// cursor's field marked.
    fn render_log_detail(&self, p: u64, cx: &gpui::App) -> AnyElement {
        let t = &self.tokens;
        let id = format!("kyubi.panel.{}.{p}.detail", ViewKind::Log.name());
        let Some(state) = self.log.panels.get(&p) else {
            return div().into_any_element();
        };
        let names = self.log_accounts();
        let read = |record: &Record| (heading(record, &names), detail_lines(record));
        let (heading, detail) = state
            .selected
            .and_then(|seq| log_ring(cx).map(|r| r.read(&[seq], read)))
            .and_then(|mut lines| lines.pop().flatten())
            .unzip();
        let lines: Vec<AnyElement> = detail.map_or_else(Vec::new, |lines| {
            lines
                .into_iter()
                .enumerate()
                .map(|(i, DetailLine { name, label, text })| {
                    let under = i == state.field;
                    div()
                        .id(SharedString::from(format!("log-{p}-detail-{i}")))
                        .role(Role::ListItem)
                        .aria_label(label)
                        .aria_selected(under)
                        .when(
                            under && state.field > 0,
                            StatefulInteractiveElement::aria_active_descendant,
                        )
                        .selectable(
                            format!("{id}.field.{name}"),
                            Some(p),
                            Box::new(actions::SelectField { field: i }),
                        )
                        .px(scaled(6.))
                        .when(under, |d| d.bg(t.selection))
                        .child(crate::emoji::text(text))
                        .into_any_element()
                })
                .collect()
        });
        let list = div()
            .id(SharedString::from(format!("log-{p}-detail")))
            .role(Role::List)
            .aria_label("Fields of the selected record")
            .accessibility_id(id)
            .font_family(fonts::code())
            .text_size(scaled(11.5))
            .children(heading.map(|heading| {
                div()
                    .px(scaled(6.))
                    .text_color(t.text_muted)
                    .child(crate::emoji::text(heading))
            }))
            .children(lines);
        let frame = div()
            .flex_none()
            .max_h(scaled(160.))
            .border_t(OUTLINE)
            .border_color(t.divider);
        scrolled(format!("log-{p}-detail-scroll"), frame, list)
            .past_inset()
            .track(&state.detail_scroll)
            .into_any_element()
    }
}

/// An empty cell of a column `width` wide, or of the last one, which takes
/// what is left. The header and the rows share it, so they line up.
fn cell(width: f32) -> gpui::Div {
    let cell = div().truncate();
    if width > 0. {
        cell.flex_none().w(scaled(width))
    } else {
        cell.flex_1().min_w(px(0.))
    }
}

/// Where a row stands in the table, and how the selection draws it.
#[derive(Clone, Copy)]
struct RowState {
    /// Its place, from 0.
    at: usize,
    /// How many rows the table has.
    of: usize,
    /// Whether it is chosen.
    chosen: bool,
    /// Whether the keys are on it, and not on one of its fields.
    under: bool,
    /// How it shows that the keys are on it while records are marked.
    keys: RowMark,
}

/// What a row shows of a record: its accessible label, which is the
/// outline alone, and its drawn cells.
#[derive(Clone)]
struct RowText {
    time: String,
    level: &'static str,
    account: String,
    target: String,
    name: String,
    details: String,
    /// Where each field stands in `details`.
    fields: Vec<Range<usize>>,
    label: String,
}

impl RowText {
    /// The row of a record the ring dropped since the panel last looked.
    fn dropped() -> Self {
        Self {
            time: String::new(),
            level: "",
            account: String::new(),
            target: String::new(),
            name: "(dropped)".to_owned(),
            details: String::new(),
            fields: Vec::new(),
            label: "A record the log no longer holds".to_owned(),
        }
    }
}

/// A record's row.
fn row_text(record: &Record, names: &AccountNames) -> RowText {
    let time = labels::log_time(record.time_ms).unwrap_or_default();
    let mut label = format!("{time} {} ", record.level);
    if let Some(acct) = record.account() {
        label.push_str("acct ");
        label.push_str(&account_tag(acct));
        label.push(' ');
    }
    label.push_str(&record.target);
    label.push(' ');
    label.push_str(&record.name);
    for (name, value) in record.spans.iter().chain(&record.fields) {
        label.push_str(", ");
        label.push_str(name);
        label.push_str(": ");
        label.push_str(value.json_type());
    }
    let (details, fields) = details_shown(record);
    RowText {
        time,
        level: record.level,
        account: record
            .account()
            .map_or_default(|acct| account_text(acct, names)),
        target: record.target.clone(),
        name: record.name.clone(),
        details: details.to_string(),
        fields,
        label,
    }
}

/// What stands over the detail's fields: the record's other cells, whole, as
/// their tooltips say them, for whoever has no mouse on them.
fn heading(record: &Record, names: &AccountNames) -> String {
    let account = record.account().map(|acct| account_text(acct, names));
    [
        moment(record),
        Some(record.level.to_owned()),
        account,
        Some(record.name.clone()),
        Some(record.target.clone()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<String>>()
    .join("  ")
}

/// One line of the detail: the field's name, its accessible label (kind,
/// name and type) and its drawn text, with the value.
struct DetailLine {
    name: String,
    label: String,
    text: String,
}

/// The detail's lines of a record, span fields first.
fn detail_lines(record: &Record) -> Vec<DetailLine> {
    let spans = record.spans.iter().map(|f| ("span", f));
    let own = record.fields.iter().map(|f| ("field", f));
    spans
        .chain(own)
        .map(|(kind, (name, value))| {
            let mut text = format!("{kind} {name} = ");
            match value {
                FieldValue::Str(value) => value.draw(&mut text, usize::MAX, false),
                other => text.push_str(&other.to_json().to_string()),
            }
            DetailLine {
                name: name.clone(),
                label: format!("{kind} {name}: {}", value.json_type()),
                text,
            }
        })
        .collect()
}

/// A record's span-field and field names, in order.
fn field_names(record: &Record) -> Vec<String> {
    record
        .spans
        .iter()
        .chain(&record.fields)
        .map(|(n, _)| n.clone())
        .collect()
}

#[cfg(test)]
impl LogUi {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("LogUi.panels", self.panels.keys().copied().collect())]
    }

    /// The place of the detail's cursor in log panel `panel`.
    pub(super) fn field_of(&self, panel: u64) -> Option<usize> {
        self.panels.get(&panel).map(|state| state.field)
    }
}

#[cfg(test)]
mod tests {
    use zeroize::Zeroizing;

    use super::{AccountNames, DETAILS_SHOWN, detail_lines, first_dock_lines, row_text};
    use crate::logs::{ACCOUNT_FIELD, FieldValue, LogText, MESSAGE_FIELD, Record};

    const ACCT: &str = "acct-3f2a9c00-0000-4000-8000-000000000000";

    /// A record in an account span with a message, a string kept in both
    /// forms and a number, each holding a seeded value.
    fn record() -> Record {
        Record {
            seq: 3,
            time_ms: 1_766_000_000_000,
            level: "warn",
            target: "kyubi_net".to_owned(),
            name: "net.retry".to_owned(),
            spans: vec![(ACCOUNT_FIELD.to_owned(), FieldValue::text(ACCT))],
            fields: vec![
                (
                    "user".to_owned(),
                    FieldValue::Str(LogText::with_clear(
                        "<user::3f9a>",
                        Zeroizing::new("@seeded:example.org".to_owned()),
                    )),
                ),
                ("tries".to_owned(), FieldValue::Uint(424_242)),
                (MESSAGE_FIELD.to_owned(), FieldValue::text("line\nbreak")),
            ],
        }
    }

    /// D155: a value is drawn in the clear and the account as its user ID,
    /// but neither a row's nor a detail line's accessible label holds a
    /// value or a user ID, so the accessibility tree does not (D25).
    #[test]
    fn a_value_is_drawn_and_never_labelled() {
        let names = AccountNames::from([(ACCT.to_owned(), "@me:example.org".to_owned())]);
        let row = row_text(&record(), &names);
        assert_eq!(
            row.details,
            "line break  user=@seeded:example.org  tries=424242"
        );
        assert_eq!(row.account, "@me:example.org");
        assert_eq!(
            row_text(&record(), &AccountNames::new()).account,
            "3f2a9c00"
        );
        assert!(row.label.contains("acct 3f2a9c00 ") && !row.label.contains("acct-3f2a"));
        assert!(row.label.contains("user: string") && row.label.contains("tries: number"));
        let lines = detail_lines(&record());
        assert_eq!(lines[1].text, "field user = @seeded:example.org");
        for label in lines.iter().map(|line| &line.label).chain([&row.label]) {
            for value in ["example.org", "3f9a>", "424242", "break", "acct-3f2a"] {
                assert!(!label.contains(value), "{label}");
            }
        }
    }

    /// D124, D130: a value that holds an identifier is drawn with every
    /// character outside printable ASCII escaped, so a look-alike or a
    /// bidirectional override shows; any other keeps its letters; and no
    /// value breaks a line of the detail.
    #[test]
    fn a_look_alike_and_a_line_feed_are_drawn_escaped() {
        let mut odd = record();
        odd.fields = vec![
            (
                "room".to_owned(),
                FieldValue::Str(LogText::with_clear(
                    "<alias::3f9a>",
                    Zeroizing::new("#r\u{43e}om\u{202e}:example.org".to_owned()),
                )),
            ),
            (
                "error".to_owned(),
                FieldValue::text("pas trouv\u{e9}\nfield room = ok"),
            ),
        ];
        let lines = detail_lines(&odd);
        assert_eq!(lines[1].text, "field room = #rU+043EomU+202E:example.org");
        assert_eq!(
            lines[2].text,
            "field error = pas trouv\u{e9}U+000Afield room = ok"
        );
        assert_eq!(
            row_text(&odd, &AccountNames::new()).details,
            "room=#rU+043EomU+202E:example.org  error=pas trouv\u{e9} field room = ok"
        );
    }

    /// A row draws a long value cut, whatever its characters take.
    #[test]
    fn a_long_value_is_cut_in_its_row() {
        let mut long = record();
        long.fields = vec![(
            MESSAGE_FIELD.to_owned(),
            FieldValue::text("\u{e9}".repeat(2 * DETAILS_SHOWN)),
        )];
        let row = row_text(&long, &AccountNames::new());
        assert_eq!(row.details.chars().count(), DETAILS_SHOWN);
    }

    /// A dock nobody has sized takes at most two fifths of a small window,
    /// never more than its full height, and shows rows in the smallest.
    #[test]
    fn a_new_dock_leaves_the_conversation_room() {
        let opened = [0, 20, 25, 31, 40, 90].map(first_dock_lines);
        assert_eq!(opened, [8, 8, 10, 12, 16, 16]);
    }
}
