// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The log viewer ([plan](../../../../docs/plans/log-viewer.md),
//! [D108](../../../../docs/architecture.md#decision-records)): the
//! in-memory ring's records as D22's outline, filtered by a query the core
//! decides, with the values of named fields revealed on request.
//!
//! - **Opening.** `workspace::OpenLog` focuses the log panel where it is,
//!   or opens one in the bottom dock (Q359).
//! - **Rows.** One line per record the filter keeps, oldest first: local
//!   time to the millisecond, the level as a word, the account's `acct-id`
//!   tag where the record is in an account span, the target, the event
//!   name, and each field as `name: type`, or `name = value` once revealed.
//!   A row's accessible label is the outline alone: a revealed value is
//!   drawn as text with no role or label, so neither the accessibility
//!   tree nor the snapshot holds it, and nothing here logs.
//! - **The filter.** The query line's text goes to
//!   `kyubi_core::log_filter::parse`, and each record's shape, which holds
//!   no value but the account's `acct-id`, to `keeps` (D15). The panel
//!   keeps the matching sequence numbers, never a record: it reads the ring
//!   for the rows it draws and the records it copies (D74). The quick keys
//!   rewrite the query text through the core (`with_level`,
//!   `with_account`), so the line always says what is filtered.
//! - **Live.** While a log panel is open, a task looks at the ring's
//!   counter every 250 ms and reads only what changed. The panel follows
//!   the newest record until a row above it is selected.
//! - **Copy.** `log::CopySelected` and `log::CopyShown` copy one outline
//!   line per record, the lines `kyubi logs --show` prints for the revealed
//!   fields (Q360). A copy carrying any value goes through the secret
//!   clipboard, marked, and is refused where marking is impossible; one
//!   without values is a plain copy.
//! - **The session filter.** `log::EditSessionFilter` opens a field over
//!   `log.filter`; `log::ApplySessionFilter` sets it at session scope and
//!   reloads the running filter, and `log::ResetSessionFilter` goes back to
//!   what the run started with (Q361).

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, ScrollStrategy, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, UniformListScrollHandle,
    Window, div, px, uniform_list,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};
use kyubi_core::layout::{Dest, OpenKind, Region};
use kyubi_core::log_filter::{self, Level, Query};

use super::status::StatusLine;
use super::{PanelKind, Workspace, labels};
use crate::a11y::Pressable as _;
use crate::assets::MONO;
use crate::logs::{FilterReloadGlobal, LogRingGlobal, Record, carries_value, outline};
use crate::secret_clipboard;
use crate::settings::SettingsGlobal;
use crate::snapshot::{LogRowSnap, ModelSnap};
use crate::theme::scaled;
use crate::views::ViewKind;

/// The setting the session filter writes (D34, D108).
const LOG_FILTER: &str = "log.filter";

/// How often an open log panel looks at the ring's counter.
const POLL: Duration = Duration::from_millis(250);

/// How many of the kept records, the newest, the snapshot lists.
const SNAP_ROWS: usize = 200;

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
            /// Clear the log filter and go back to the records.
            ClearFilter,
            /// Keep the log filter and go back to the records.
            LeaveFilter,
            /// Keep only the records of the account of the panel focused before.
            FilterFocusedAccount,
            /// Hide every revealed field value.
            HideValues,
            /// Follow the newest record, or stop following it.
            ToggleFollow,
            /// Copy the selected records as JSON Lines.
            CopySelected,
            /// Copy every record the filter keeps as JSON Lines.
            CopyShown,
            /// Start or end a range of records at the selected one.
            SelectRange,
            /// Show or hide the selected record's fields.
            ToggleDetail,
            /// Select the next record.
            SelectNext,
            /// Select the previous record.
            SelectPrev,
            /// Select the oldest record kept.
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

    /// Reveal or hide the values of a field, in this log panel.
    #[derive(Clone, PartialEq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = log)]
    pub struct RevealField {
        /// The field's name; without one, the field under the detail's
        /// cursor.
        #[serde(default)]
        pub name: Option<String>,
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

use actions::LevelArg;

/// The core's level of an action's.
fn level_of(arg: LevelArg) -> Level {
    match arg {
        LevelArg::Error => Level::Error,
        LevelArg::Warn => Level::Warn,
        LevelArg::Info => Level::Info,
        LevelArg::Debug => Level::Debug,
        LevelArg::Trace => Level::Trace,
    }
}

/// The account tag a row shows of an `acct-id`: its first hex digits.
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

/// One log panel's state. It holds sequence numbers and field names, never
/// a record's value (D74).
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
    /// The ring's counter when the panel last read it.
    scanned: u64,
    /// The selected record.
    selected: Option<u64>,
    /// The other end of a range, once `log::SelectRange` started one.
    anchor: Option<u64>,
    /// Whether the newest record stays selected and in view.
    follow: bool,
    /// Whether the selected record's fields are listed under the rows.
    detail: bool,
    /// The detail's cursor, among the selected record's field names.
    field: usize,
    /// The fields whose values are revealed, in the order revealed.
    revealed: Vec<String>,
    scroll: UniformListScrollHandle,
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
}

/// The ring, if one is installed.
fn log_ring(cx: &gpui::App) -> Option<crate::logs::LogRing> {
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
    /// one in the bottom dock (Q359, D108).
    pub(super) fn open_log(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let from = self.layout.focused_panel();
        let facts = ViewKind::Log.facts();
        let open = self
            .layout
            .panels()
            .into_iter()
            .any(|p| self.panel_kind(p) == PanelKind::View(ViewKind::Log));
        if open {
            self.edit(window, cx, |l| l.open(from, facts, OpenKind::Target));
        } else {
            self.edit(window, cx, |l| {
                let panel = l.open(from, facts, OpenKind::Target)?;
                l.move_panel(panel, Dest::Region(Region::Bottom))
            });
        }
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
                state.kept.drain(..gone);
                Self::settle_log_selection(state);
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
                    scanned: 0,
                    selected: None,
                    anchor: None,
                    follow: true,
                    detail: false,
                    field: 0,
                    revealed: Vec::new(),
                    scroll: UniformListScrollHandle::new(),
                },
            );
            self.rescan_log(*panel, cx);
        }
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
                "log.filter directives, such as warn,kyubi=debug",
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
        let Some(state) = self.log.panels.get_mut(&panel) else {
            return;
        };
        let Some(ring) = log_ring(cx) else {
            state.kept.clear();
            return;
        };
        let now = now_ms();
        // The counter is read from what was scanned, under the one lock: a
        // record stored after the read is the next pass's, never kept twice.
        let shapes = ring.shapes_since(0);
        state.scanned = shapes.last().map_or(0, |shape| shape.seq);
        state.kept = shapes
            .iter()
            .filter(|shape| log_filter::keeps(&state.query, shape, now))
            .map(|shape| shape.seq)
            .collect();
        Self::settle_log_selection(state);
    }

    /// Keeps a selection that names a kept record, or the newest while the
    /// panel follows, and scrolls to it.
    fn settle_log_selection(state: &mut LogPanel) {
        let before = state.selected;
        if state.follow {
            state.selected = state.kept.last().copied();
            state.anchor = None;
        } else if state
            .selected
            .is_some_and(|seq| state.kept.binary_search(&seq).is_err())
        {
            state.selected = None;
            state.anchor = None;
        }
        if state.selected == before {
            // A scroll away from the selected row stays where the user put it.
            return;
        }
        // The detail's cursor is on the new record's first field.
        state.field = 0;
        if let Some(at) = state
            .selected
            .and_then(|seq| state.kept.binary_search(&seq).ok())
        {
            state.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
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
        let panels: Vec<u64> = self.log.panels.keys().copied().collect();
        let mut changed = false;
        for panel in panels {
            let Some(state) = self.log.panels.get_mut(&panel) else {
                continue;
            };
            if full {
                let before = state.kept.clone();
                self.rescan_log(panel, cx);
                changed |= self
                    .log
                    .panels
                    .get(&panel)
                    .is_some_and(|s| s.kept != before);
                continue;
            }
            if state.scanned == last {
                continue;
            }
            let now = now_ms();
            let first = ring.first_seq().unwrap_or(0);
            state.kept.retain(|seq| *seq >= first);
            let shapes = ring.shapes_since(state.scanned);
            state.kept.extend(
                shapes
                    .iter()
                    .filter(|shape| log_filter::keeps(&state.query, shape, now))
                    .map(|shape| shape.seq),
            );
            if let Some(shape) = shapes.last() {
                state.scanned = shape.seq;
            }
            Self::settle_log_selection(state);
            changed = true;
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
            self.refuse("Refused: the focused panel is no log", cx);
            None
        }
    }

    /// `log::SelectNext`, `SelectPrev` and `SelectFirst`: moves the
    /// selection among the kept records; selecting the newest follows it.
    pub(super) fn step_log(&mut self, by: Option<bool>, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        let Some(state) = self.log.panels.get_mut(&panel) else {
            return;
        };
        let len = state.kept.len();
        if len == 0 {
            return;
        }
        let at = state
            .selected
            .and_then(|seq| state.kept.binary_search(&seq).ok());
        let to = match (by, at) {
            (None, _) => 0,
            (Some(true), Some(i)) => (i + 1).min(len - 1),
            (Some(false), Some(i)) => i.saturating_sub(1),
            (Some(_), None) => len - 1,
        };
        state.selected = state.kept.get(to).copied();
        // A range held open stops the panel following, so a rescan keeps it.
        state.follow = to + 1 == len && state.anchor.is_none();
        state.field = 0;
        state.scroll.scroll_to_item(to, ScrollStrategy::Nearest);
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// `log::Select`: selects the record numbered `seq`, where the focused
    /// log panel keeps it.
    pub(super) fn select_log(&mut self, seq: u64, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        let Some(state) = self.log.panels.get_mut(&panel) else {
            return;
        };
        let Ok(at) = state.kept.binary_search(&seq) else {
            self.refuse("Refused: the log panel keeps no such record", cx);
            return;
        };
        state.selected = Some(seq);
        state.follow = at + 1 == state.kept.len() && state.anchor.is_none();
        state.field = 0;
        state.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// `log::ToggleFollow`: follows the newest record again, or stops
    /// following it with it selected.
    pub(super) fn toggle_log_follow(&mut self, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        if let Some(state) = self.log.panels.get_mut(&panel) {
            state.follow = !state.follow;
            if state.follow {
                state.anchor = None;
            }
            Self::settle_log_selection(state);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `log::SelectRange`: starts a range at the selected record, or ends
    /// the one started.
    pub(super) fn log_range(&mut self, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        if let Some(state) = self.log.panels.get_mut(&panel) {
            state.anchor = match state.anchor {
                Some(_) => None,
                None => state.selected,
            };
            if state.anchor.is_some() {
                state.follow = false;
            }
        }
        self.data_revision += 1;
        cx.notify();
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
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `log::RevealField`: reveals the values of the field named, or of the
    /// field under the detail's cursor, in the focused log panel alone, or
    /// hides them again if they are shown.
    pub(super) fn reveal_log_field(&mut self, name: Option<String>, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        let name = match name {
            Some(name) if !name.is_empty() => name,
            _ => {
                let at = self.log.panels.get(&panel).map_or(0, |s| s.field);
                if let Some(name) = self.log_field_names(panel, cx).into_iter().nth(at) {
                    name
                } else {
                    self.refuse("Refused: no field to reveal", cx);
                    return;
                }
            }
        };
        if let Some(state) = self.log.panels.get_mut(&panel) {
            if let Some(at) = state.revealed.iter().position(|n| *n == name) {
                state.revealed.remove(at);
            } else {
                state.revealed.push(name);
            }
        }
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// `log::HideValues`: hides every revealed value of the focused log
    /// panel.
    pub(super) fn hide_log_values(&mut self, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        if let Some(state) = self.log.panels.get_mut(&panel) {
            state.revealed.clear();
        }
        self.data_revision += 1;
        cx.notify();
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
            |text| Some(log_filter::with_level(text, level_of(level))),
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
            self.refuse("Refused: no panel of an account had focus", cx);
            return;
        };
        self.edit_log_query(
            |text| log_filter::with_account(text, tag.as_bytes()),
            window,
            cx,
        );
    }

    /// The sequence numbers `log::CopySelected` copies: the range from the
    /// anchor to the selection, or the selected record.
    fn log_selection(state: &LogPanel) -> Vec<u64> {
        let Some(selected) = state.selected else {
            return Vec::new();
        };
        let (low, high) = match state.anchor {
            Some(anchor) => (anchor.min(selected), anchor.max(selected)),
            None => (selected, selected),
        };
        state
            .kept
            .iter()
            .copied()
            .filter(|seq| (low..=high).contains(seq))
            .collect()
    }

    /// `log::CopySelected` and `log::CopyShown`: copies the selected
    /// records, or every one the filter keeps, as outline JSON Lines with
    /// the revealed fields' values; marked as a secret when a value goes
    /// with them (Q360, D108).
    pub(super) fn copy_log(&mut self, all: bool, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_log(cx) else {
            return;
        };
        let Some(state) = self.log.panels.get(&panel) else {
            return;
        };
        let seqs = if all {
            state.kept.clone()
        } else {
            Self::log_selection(state)
        };
        let show = state.revealed.clone();
        let records = log_ring(cx).map_or_default(|r| r.records(&seqs));
        if records.is_empty() {
            self.refuse("Refused: no log records to copy", cx);
            return;
        }
        let (text, valued) = copy_text(&records, &show);
        let count = records.len();
        let what = if count == 1 {
            "1 log record".to_owned()
        } else {
            format!("{count} log records")
        };
        self.status = Some(if valued.is_empty() {
            StatusLine::copied(&what, crate::clipboard::copy(&text, cx))
        } else {
            let fields = valued.join(", ");
            match secret_clipboard::current(cx).copy(&text) {
                Ok(_) => StatusLine::from(format!(
                    "{what} copied, marked sensitive, with the values of {fields}"
                )),
                Err(e) => StatusLine::failed(format!(
                    "{what} not copied: {e}; hide the values to copy the outline alone"
                )),
            }
        });
        cx.notify();
    }

    /// The session's `log.filter` as the store resolves it, or why not.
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
            .map_err(|e| format!("log.filter did not resolve: {e}"))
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

    /// `log::ApplySessionFilter`: sets `log.filter` at session scope to the
    /// directives given or typed, and reloads the running filter with
    /// `log.filter` as the store then resolves it (Q361, D108). Directives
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
                    "Refused: log.filter was not set: {e}"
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
                StatusLine::from("Log filter set until kyubi exits".to_owned())
            }
            Ok(_) => StatusLine::from(
                "Log filter set until kyubi exits; a policy keeps another in force".to_owned(),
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

    /// `log::ResetSessionFilter`: clears the session's `log.filter` and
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
    /// a value, and the revealed fields by name.
    pub(super) fn log_model(&self, panel: u64, cx: &gpui::App) -> Option<ModelSnap> {
        let state = self.log.panels.get(&panel)?;
        let ring = log_ring(cx);
        let newest = state.kept.len().saturating_sub(SNAP_ROWS);
        let seqs = state.kept.get(newest..).unwrap_or_default();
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
            range: state
                .anchor
                .zip(state.selected)
                .map(|(a, s)| (a.min(s), a.max(s))),
            follow: state.follow,
            detail: state.detail,
            field,
            revealed: state.revealed.clone(),
            session_filter: cx
                .try_global::<SettingsGlobal>()
                .is_some_and(|s| s.0.session_toggle(LOG_FILTER).is_some()),
            editing_session_filter: state.directives.is_some(),
        })
    }

    /// Draws log panel `p`: the query line, the session filter's field
    /// while open, what is kept and revealed, the rows and the detail.
    pub(super) fn render_log_panel(&self, p: u64, cx: &mut Context<'_, Self>) -> AnyElement {
        let t = &self.tokens;
        let id = format!("kyubi.panel.{}.{p}", ViewKind::Log.name());
        let Some(state) = self.log.panels.get(&p) else {
            return div().into_any_element();
        };
        let ring = log_ring(cx);
        let dropped = ring
            .as_ref()
            .and_then(crate::logs::LogRing::first_seq)
            .map_or(0, |f| f - 1);
        let mut summary = format!("{} records kept", state.kept.len());
        if state.follow {
            summary.push_str(", following the newest");
        }
        if !state.revealed.is_empty() {
            summary.push_str(", values shown: ");
            summary.push_str(&state.revealed.join(", "));
        }
        let field_box = |input: &Entity<InputState>, context: &'static str| {
            div()
                .key_context(context)
                .flex_none()
                .h(px(26.))
                .px(px(8.))
                .flex()
                .items_center()
                .border_1()
                .border_color(t.divider)
                .bg(t.background)
                .text_size(scaled(12.))
                .child(Input::new(input))
        };
        let count = state.kept.len();
        let rows = uniform_list(
            SharedString::from(format!("log-{p}-rows")),
            count,
            cx.processor(move |this, range: Range<usize>, _window, cx| this.log_rows(p, range, cx)),
        )
        .flex_grow(1.)
        .min_h(px(0.))
        .track_scroll(&state.scroll);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .gap_1()
            .min_h_0()
            .overflow_hidden()
            .child(field_box(&state.filter.input, "LogFilter"))
            .when_some(state.directives.as_ref(), |d, field| {
                d.child(field_box(&field.input, "LogSessionFilter"))
            })
            .child(
                div()
                    .id(SharedString::from(format!("log-{p}-summary")))
                    .role(Role::Paragraph)
                    .aria_label(summary.clone())
                    .accessibility_id(format!("{id}.summary"))
                    .text_sm()
                    .text_color(t.text_muted)
                    .child(summary),
            )
            .when(dropped > 0, |d| {
                let text = format!("{dropped} older records were dropped");
                d.child(
                    div()
                        .id(SharedString::from(format!("log-{p}-dropped")))
                        .role(Role::Paragraph)
                        .aria_label(text.clone())
                        .accessibility_id(format!("{id}.dropped"))
                        .text_sm()
                        .text_color(t.text_muted)
                        .child(text),
                )
            })
            .child(
                div()
                    .id(SharedString::from(format!("log-{p}-list")))
                    .role(Role::List)
                    .aria_label("Log records")
                    .accessibility_id(format!("{id}.list"))
                    .flex()
                    .flex_col()
                    .flex_grow(1.)
                    .min_h_0()
                    .overflow_hidden()
                    .font_family(MONO)
                    .text_size(scaled(11.5))
                    .child(rows),
            )
            .when(state.detail, |d| d.child(self.render_log_detail(p, cx)))
            .into_any_element()
    }

    /// The rows of log panel `p` in `range` of its kept records, read from
    /// the ring now.
    fn log_rows(&self, p: u64, range: Range<usize>, cx: &gpui::App) -> Vec<AnyElement> {
        let Some(state) = self.log.panels.get(&p) else {
            return Vec::new();
        };
        let seqs = state
            .kept
            .get(range.start..range.end.min(state.kept.len()))
            .unwrap_or_default();
        let selection = Self::log_selection(state);
        let texts = log_ring(cx).map_or_else(
            || vec![None; seqs.len()],
            |r| r.read(seqs, |record| row_text(record, &state.revealed)),
        );
        seqs.iter()
            .zip(texts)
            .enumerate()
            .map(|(i, (seq, text))| {
                let text = text.unwrap_or_else(RowText::dropped);
                let chosen = selection.contains(seq);
                self.log_row(p, *seq, text, range.start + i, state, chosen)
            })
            .collect()
    }

    /// One record's row. Its accessible label is the outline alone; a
    /// revealed value is drawn as text with no role or label.
    fn log_row(
        &self,
        p: u64,
        seq: u64,
        text: RowText,
        at: usize,
        state: &LogPanel,
        chosen: bool,
    ) -> AnyElement {
        let t = &self.tokens;
        let level_colour = match text.level {
            "error" => t.danger,
            "warn" => t.warning,
            _ => t.text_muted,
        };
        let action = Box::new(actions::Select { seq });
        div()
            .id(SharedString::from(format!("log-{p}-{seq}")))
            .role(Role::ListItem)
            .aria_label(text.label)
            .aria_selected(chosen)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(state.kept.len())
            .on_a11y_action(
                gpui::AccessibleAction::Click,
                crate::a11y::select_handler(Some(p), action.boxed_clone()),
            )
            .pressable(
                format!("kyubi.panel.{}.{p}.record.{seq}", ViewKind::Log.name()),
                crate::a11y::click_handler(None, action),
            )
            .cursor_pointer()
            .w_full()
            .px(px(6.))
            .flex()
            .flex_row()
            .gap(px(8.))
            .whitespace_nowrap()
            .overflow_hidden()
            .map(|d| {
                if chosen {
                    d.bg(t.selection)
                } else {
                    d.hover(|d| d.bg(t.hover))
                }
            })
            .child(div().text_color(t.text_muted).child(text.time))
            .child(div().text_color(level_colour).child(text.level))
            .children(
                text.account
                    .map(|tag| div().text_color(t.accent).child(tag)),
            )
            .child(div().text_color(t.text_muted).child(text.target))
            .child(div().child(text.name))
            .child(div().text_color(t.text_muted).child(text.fields))
            .into_any_element()
    }

    /// The selected record's span fields and fields, one per line, by type
    /// unless revealed, with the cursor's field marked.
    fn render_log_detail(&self, p: u64, cx: &gpui::App) -> AnyElement {
        let t = &self.tokens;
        let id = format!("kyubi.panel.{}.{p}.detail", ViewKind::Log.name());
        let Some(state) = self.log.panels.get(&p) else {
            return div().into_any_element();
        };
        let detail = state
            .selected
            .and_then(|seq| {
                log_ring(cx).map(|r| r.read(&[seq], |r| detail_lines(r, &state.revealed)))
            })
            .and_then(|mut lines| lines.pop().flatten());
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
                        .accessibility_id(format!("{id}.field.{name}"))
                        .px(px(6.))
                        .when(under, |d| d.bg(t.selection))
                        .child(text)
                        .into_any_element()
                })
                .collect()
        });
        div()
            .id(SharedString::from(format!("log-{p}-detail")))
            .role(Role::List)
            .aria_label("Fields of the selected record")
            .accessibility_id(id)
            .flex_none()
            .max_h(px(160.))
            .overflow_y_scroll()
            .border_t_1()
            .border_color(t.divider)
            .font_family(MONO)
            .text_size(scaled(11.5))
            .children(lines)
            .into_any_element()
    }
}

/// What a row shows of a record: its accessible label, which is the
/// outline alone, and its drawn parts, which show the values of the
/// revealed fields.
#[derive(Clone)]
struct RowText {
    time: String,
    level: &'static str,
    account: Option<String>,
    target: String,
    name: String,
    label: String,
    fields: String,
}

impl RowText {
    /// The row of a record the ring dropped since the panel last looked.
    fn dropped() -> Self {
        Self {
            time: String::new(),
            level: "",
            account: None,
            target: String::new(),
            name: "(dropped)".to_owned(),
            label: "A record the log no longer holds".to_owned(),
            fields: String::new(),
        }
    }
}

/// A record's row, with `revealed` the fields whose values are shown.
fn row_text(record: &Record, revealed: &[String]) -> RowText {
    let time = labels::log_time(record.time_ms).unwrap_or_default();
    let account = record.account().map(account_tag);
    let mut label = format!("{time} {} ", record.level);
    if let Some(tag) = &account {
        label.push_str("acct ");
        label.push_str(tag);
        label.push(' ');
    }
    label.push_str(&record.target);
    label.push(' ');
    label.push_str(&record.name);
    let mut fields = Vec::new();
    for (name, value) in record.spans.iter().chain(&record.fields) {
        label.push_str(", ");
        label.push_str(name);
        label.push_str(": ");
        label.push_str(value.json_type());
        if revealed.iter().any(|r| r == name) {
            fields.push(format!("{name} = {}", value.to_json()));
        } else {
            fields.push(format!("{name}: {}", value.json_type()));
        }
    }
    RowText {
        time,
        level: record.level,
        account,
        target: record.target.clone(),
        name: record.name.clone(),
        label,
        fields: fields.join("  "),
    }
}

/// One line of the detail: the field's name, its accessible label (kind,
/// name and type) and its drawn text (the value, once revealed).
struct DetailLine {
    name: String,
    label: String,
    text: String,
}

/// The detail's lines of a record, span fields first.
fn detail_lines(record: &Record, revealed: &[String]) -> Vec<DetailLine> {
    let spans = record.spans.iter().map(|f| ("span", f));
    let own = record.fields.iter().map(|f| ("field", f));
    spans
        .chain(own)
        .map(|(kind, (name, value))| {
            let label = format!("{kind} {name}: {}", value.json_type());
            let text = if revealed.iter().any(|n| n == name) {
                format!("{kind} {name} = {}", value.to_json())
            } else {
                label.clone()
            };
            DetailLine {
                name: name.clone(),
                label,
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

/// The JSON Lines a copy of `records` holds with `show` revealed, and the
/// revealed fields whose values went with them, in the order revealed.
pub(super) fn copy_text(records: &[Record], show: &[String]) -> (String, Vec<String>) {
    let mut text = String::new();
    for record in records {
        text.push_str(&outline(record, show).to_string());
        text.push('\n');
    }
    let valued = show
        .iter()
        .filter(|name| {
            records
                .iter()
                .any(|r| carries_value(r, std::slice::from_ref(*name)))
        })
        .cloned()
        .collect();
    (text, valued)
}

#[cfg(test)]
impl LogUi {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("LogUi.panels", self.panels.keys().copied().collect())]
    }
}

#[cfg(test)]
mod tests {
    use super::{detail_lines, row_text};
    use crate::logs::{ACCOUNT_FIELD, FieldValue, Record};

    /// A record in an account span with one string and one number field,
    /// each holding a seeded value.
    fn record() -> Record {
        Record {
            seq: 3,
            time_ms: 1_766_000_000_000,
            level: "warn",
            target: "kyubi_net".to_owned(),
            name: "net.retry".to_owned(),
            spans: vec![(
                ACCOUNT_FIELD.to_owned(),
                FieldValue::Str("acct-3f2a9c00-0000-4000-8000-000000000000".to_owned()),
            )],
            fields: vec![
                (
                    "reason".to_owned(),
                    FieldValue::Str("seeded-value".to_owned()),
                ),
                ("tries".to_owned(), FieldValue::Uint(424_242)),
            ],
        }
    }

    /// D108: a revealed value is drawn, but neither a row's nor a detail
    /// line's accessible label holds it, so the accessibility tree does
    /// not; the account shows as its tag alone.
    #[test]
    fn a_revealed_value_is_drawn_and_never_labelled() {
        let revealed = vec!["reason".to_owned(), "tries".to_owned()];
        let row = row_text(&record(), &revealed);
        assert!(row.fields.contains("seeded-value") && row.fields.contains("424242"));
        for label in [&row.label, &row_text(&record(), &[]).label] {
            assert!(!label.contains("seeded-value") && !label.contains("424242"));
            assert!(label.contains("acct 3f2a9c00 ") && !label.contains("acct-3f2a"));
            assert!(label.contains("reason: string") && label.contains("tries: number"));
        }
        let lines = detail_lines(&record(), &revealed);
        assert_eq!(lines.len(), 3);
        for line in &lines {
            assert!(!line.label.contains("seeded-value") && !line.label.contains("424242"));
            assert!(!line.label.contains("acct-3f2a"));
        }
        assert_eq!(lines[1].text, "field reason = \"seeded-value\"");
        assert_eq!(lines[0].text, lines[0].label, "acct is not revealed");
    }
}
