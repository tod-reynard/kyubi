// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The in-memory log ring buffer (D22, D155;
//! [privacy-and-security.md](../../docs/privacy-and-security.md#logs-and-the-verified-redactor)):
//! the records kyubi's logging layer stores. Every string value stands in
//! it redacted by `kyubi-core`'s redactor and, where the two differ, in the
//! clear beside that ([`LogText`]).
//!
//! **The redacted form is what a reader gets.** [`FieldValue::to_json`],
//! [`to_json`] and every `Debug` form give it, so the automation endpoint
//! (`kyubi-ctl logs`) and a log file never hold a clear value. The clear
//! form has names of its own ([`LogText::clear`], [`to_json_clear`],
//! [`details_text`]), and only the log view calls them: it shows the user
//! their own log. A clear form is wiped when its record is dropped.
//!
//! The log view reads the ring in place, so that it keeps no copy of a
//! value (D74): [`LogRing::last_seq`] says whether anything was stored
//! since it last looked, [`LogRing::shapes_since`] gives what its filter
//! may read of each new record (`kyubi_core::log_filter::Shape`: names,
//! never values, but the account's `acct-id`), and [`LogRing::read`] reads
//! the records of the rows it sorts, draws or copies.
//! [`outline_json`] is the outline of a record, D22's, which `kyubi logs`
//! prints for a log file.
//!
//! [`FilterReload`] is how the view sets `advanced.logs.filter` for the running
//! session (Q361, D108): `kyubi` installs one over its `tracing` filter.

use std::collections::VecDeque;
use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, Mutex, TryLockError};

use kyubi_core::id_escape::escape_identifier;
use kyubi_core::log_badge::{LogCounts, seen_after};
use kyubi_core::log_filter::{Level, Shape};
use tokio::sync::watch;
use zeroize::Zeroizing;

/// How many records the ring keeps.
pub const RING_CAPACITY: usize = 4096;

/// The name of the account span's field that holds the account's
/// `acct-id` (`kyubi_matrix::log_events::ACCOUNT_SPAN`'s `acct`).
pub const ACCOUNT_FIELD: &str = "acct";

/// What every `acct-id` starts with.
pub const ACCOUNT_PREFIX: &str = "acct-";

/// The name `tracing` gives an event's message.
pub const MESSAGE_FIELD: &str = "message";

/// A string value: redacted, and in the clear where that says more (D155).
#[derive(Clone, PartialEq)]
pub struct LogText {
    redacted: String,
    clear: Option<Zeroizing<String>>,
}

impl LogText {
    /// A value of which the redacted form alone is kept: one the redactor
    /// left as it is, or one that holds a credential.
    pub fn redacted_only(redacted: impl Into<String>) -> Self {
        Self {
            redacted: redacted.into(),
            clear: None,
        }
    }

    /// A value whose redacted form hides something of `clear`.
    pub fn with_clear(redacted: impl Into<String>, clear: Zeroizing<String>) -> Self {
        Self {
            redacted: redacted.into(),
            clear: Some(clear),
        }
    }

    /// The value redacted: what every reader but the log view takes.
    pub fn redacted(&self) -> &str {
        &self.redacted
    }

    /// The value in the clear, or its redacted form where that is all that
    /// was kept. For the user's own window and a copy they ask for alone.
    pub fn clear(&self) -> &str {
        self.clear.as_ref().map_or(&self.redacted, |clear| clear)
    }

    /// Appends the clear value to `out` as the log view draws it, reading at
    /// most `most` characters of it. A value the redactor hides something of
    /// holds an identifier, so every character of it outside printable ASCII
    /// is drawn escaped, as an identifier's is (D124, D130), its other words'
    /// with it. Any other value keeps its letters, and only its control
    /// characters are escaped. In a table's row, which is one line, a
    /// control character is a space instead.
    pub fn draw(&self, out: &mut String, most: usize, row: bool) {
        for c in self.clear().chars().take(most) {
            self.draw_char(out, c, row);
        }
    }

    /// Appends the clear value to `out` as [`Self::draw`] does off a row,
    /// until it has drawn `most` characters, escapes counted as drawn, and
    /// returns how many characters of the value are left.
    pub fn draw_cut(&self, out: &mut String, most: usize) -> usize {
        let mut chars = self.clear().chars();
        let mut drawn = 0;
        while drawn < most {
            let Some(c) = chars.next() else {
                return 0;
            };
            let before = out.len();
            self.draw_char(out, c, false);
            drawn += out.get(before..).map_or(0, |new| new.chars().count());
        }
        chars.count()
    }

    fn draw_char(&self, out: &mut String, c: char, row: bool) {
        if row && c.is_control() {
            out.push(' ');
        } else if matches!(c, ' '..='~') || (self.clear.is_none() && !c.is_control()) {
            out.push(c);
        } else {
            for piece in escape_identifier(c.encode_utf8(&mut [0; 4])) {
                out.push_str(&piece.drawn);
            }
        }
    }
}

/// The redacted form alone, so no panic message or log line holds the other.
impl std::fmt::Debug for LogText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.redacted, f)
    }
}

/// One field value.
#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue {
    /// A string.
    Str(LogText),
    /// A signed integer.
    Int(i64),
    /// An unsigned integer.
    Uint(u64),
    /// A floating-point number.
    Float(f64),
    /// A boolean.
    Bool(bool),
}

impl FieldValue {
    /// The value's JSON type, the only thing the outline shows of it.
    pub fn json_type(&self) -> &'static str {
        match self {
            Self::Str(_) => "string",
            Self::Int(_) | Self::Uint(_) | Self::Float(_) => "number",
            Self::Bool(_) => "boolean",
        }
    }

    /// A string value the redactor left as it is.
    pub fn text(text: impl Into<String>) -> Self {
        Self::Str(LogText::redacted_only(text))
    }

    /// The value in the clear, as the log file writes one.
    pub fn to_json_clear(&self) -> serde_json::Value {
        match self {
            Self::Str(s) => serde_json::Value::from(s.clear()),
            Self::Int(_) | Self::Uint(_) | Self::Float(_) | Self::Bool(_) => self.to_json(),
        }
    }

    /// The value as the outline and the log file write it: redacted.
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Self::Str(s) => serde_json::Value::from(s.redacted()),
            Self::Int(n) => serde_json::Value::from(*n),
            Self::Uint(n) => serde_json::Value::from(*n),
            Self::Float(n) => serde_json::Value::from(*n),
            Self::Bool(b) => serde_json::Value::from(*b),
        }
    }
}

/// One stored record.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// Its sequence number in this run, from 1.
    pub seq: u64,
    /// When it was recorded, in Unix milliseconds (UTC).
    pub time_ms: u64,
    /// `trace`, `debug`, `info`, `warn` or `error`.
    pub level: &'static str,
    /// The module path that emitted it.
    pub target: String,
    /// The event's name: a written-out constant for kyubi's own events.
    pub name: String,
    /// The fields of the spans the event is in, outermost first.
    pub spans: Vec<(String, FieldValue)>,
    /// The event's own fields.
    pub fields: Vec<(String, FieldValue)>,
}

impl Record {
    /// The `acct-id` of the innermost account span the record is in, if it
    /// is in one: the one value the log's filter reads (D108). A span
    /// field named `acct` whose value does not start with `acct-`, in either
    /// case, is some other value, never shown or filtered by, as the core
    /// reads it (LV-7).
    pub fn account(&self) -> Option<&str> {
        self.spans
            .iter()
            .rev()
            .find_map(|(name, value)| match value {
                FieldValue::Str(text) if name == ACCOUNT_FIELD => Some(text.redacted()),
                _ => None,
            })
            .filter(|text| {
                text.get(..ACCOUNT_PREFIX.len())
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case(ACCOUNT_PREFIX))
            })
    }

    /// What the log filter may read of the record: no field value but the
    /// account's `acct-id`.
    pub fn shape(&self) -> Shape {
        let names = |list: &[(String, FieldValue)]| -> Vec<Vec<u8>> {
            list.iter()
                .map(|(name, _)| name.as_bytes().to_vec())
                .collect()
        };
        Shape {
            seq: self.seq,
            time_ms: self.time_ms,
            level: level_of(self.level),
            target: self.target.as_bytes().to_vec(),
            name: self.name.as_bytes().to_vec(),
            span_fields: names(&self.spans),
            fields: names(&self.fields),
            account: self.account().map(|a| a.as_bytes().to_vec()),
        }
    }
}

/// The core's level of a record's level name. The layer writes only the
/// five names; anything else would be the least severe.
pub fn level_of(level: &str) -> Level {
    match level {
        "error" => Level::Error,
        "warn" => Level::Warn,
        "info" => Level::Info,
        "debug" => Level::Debug,
        _ => Level::Trace,
    }
}

/// One record as a JSON object, the line format of a log file, redacted.
pub fn to_json(record: &Record) -> serde_json::Value {
    object(record, FieldValue::to_json)
}

/// [`to_json`] with every value in the clear: the log view's unredacted copy
/// (D155).
pub fn to_json_clear(record: &Record) -> serde_json::Value {
    object(record, FieldValue::to_json_clear)
}

/// One record as a JSON object, its values as `write` gives them.
fn object(record: &Record, write: fn(&FieldValue) -> serde_json::Value) -> serde_json::Value {
    let fields = |list: &[(String, FieldValue)]| {
        serde_json::Value::Object(list.iter().map(|(k, v)| (k.clone(), write(v))).collect())
    };
    serde_json::json!({
        "seq": record.seq,
        "time_ms": record.time_ms,
        "level": record.level,
        "target": record.target,
        "name": record.name,
        "spans": fields(&record.spans),
        "fields": fields(&record.fields),
    })
}

/// The outline of one JSON record (D22): its time, level, target and event
/// name, and the names and JSON types of its span fields and fields; the
/// values only of the fields named in `show`. `kyubi logs` prints it for
/// each line of a log file.
pub fn outline_json(record: &serde_json::Value, show: &[String]) -> serde_json::Value {
    let shape = |key: &str| {
        record
            .get(key)
            .and_then(serde_json::Value::as_object)
            .map_or_else(Vec::new, |map| {
                map.iter()
                    .map(|(name, value)| {
                        let mut entry =
                            serde_json::json!({ "name": name, "type": json_type(value) });
                        if show.iter().any(|s| s == name) {
                            entry["value"] = value.clone();
                        }
                        entry
                    })
                    .collect()
            })
    };
    serde_json::json!({
        "seq": record.get("seq"),
        "time_ms": record.get("time_ms"),
        "level": record.get("level"),
        "target": record.get("target"),
        "name": record.get("name"),
        "spans": shape("spans"),
        "fields": shape("fields"),
    })
}

/// The fields the log view's details cell shows of a record, in its order:
/// the event's message, then its other fields and its spans'. The account
/// span's `acct` has a column of its own.
pub fn details_fields(record: &Record) -> impl Iterator<Item = &(String, FieldValue)> {
    let message = record.fields.iter().filter(|(n, _)| n == MESSAGE_FIELD);
    let own = record.fields.iter().filter(|(n, _)| n != MESSAGE_FIELD);
    let spans = record.spans.iter().filter(|(n, _)| n != ACCOUNT_FIELD);
    message.chain(own).chain(spans)
}

/// What the log view's details cell says of a record, in the clear: its
/// [`details_fields`] as `name=value`, the message without its name, on one
/// line, reading at most `most` characters of each value; and where each of
/// them stands in that line.
pub fn details_text(record: &Record, most: usize) -> (Zeroizing<String>, Vec<Range<usize>>) {
    let mut text = Zeroizing::new(String::new());
    let mut places = Vec::new();
    for (name, value) in details_fields(record) {
        if !text.is_empty() {
            text.push_str("  ");
        }
        let start = text.len();
        if name != MESSAGE_FIELD {
            text.push_str(name);
            text.push('=');
        }
        match value {
            FieldValue::Str(s) => s.draw(&mut text, most, true),
            other => text.push_str(&other.to_json().to_string()),
        }
        places.push(start..text.len());
    }
    (text, places)
}

/// The JSON type name of a value.
pub fn json_type(value: &serde_json::Value) -> &'static str {
    match value {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "boolean",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::String(_) => "string",
        serde_json::Value::Array(_) => "array",
        serde_json::Value::Object(_) => "object",
    }
}

/// The ring buffer, shared by the logging layer that fills it and the
/// readers.
#[derive(Clone, Default)]
pub struct LogRing {
    inner: Arc<Mutex<Ring>>,
    tally: watch::Sender<LogTally>,
}

/// The warnings and errors stored since the run began, and those of them
/// that a log panel has read while it was on screen, in any window (D814).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LogTally {
    pub all: LogCounts,
    pub seen: LogCounts,
}

impl Default for LogTally {
    fn default() -> Self {
        Self {
            all: LogCounts::none(),
            seen: LogCounts::none(),
        }
    }
}

#[derive(Default)]
struct Ring {
    records: VecDeque<Record>,
    next_seq: u64,
}

impl std::fmt::Debug for LogRing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LogRing").finish_non_exhaustive()
    }
}

impl LogRing {
    /// Stores a record, numbering it and dropping the oldest when full.
    ///
    /// It is counted once it is stored and the ring is free again: whoever
    /// reads the tally first and the records after it finds every record
    /// that was counted, but for those the full ring dropped.
    pub fn push(&self, mut record: Record) {
        let level = level_of(record.level);
        {
            let mut ring = self.inner.lock().unwrap();
            ring.next_seq += 1;
            record.seq = ring.next_seq;
            if ring.records.len() == RING_CAPACITY {
                ring.records.pop_front();
            }
            ring.records.push_back(record);
        }
        self.tally.send_if_modified(|tally| {
            let before = tally.all;
            tally.all = before.counted(level);
            tally.all != before
        });
    }

    /// How many warnings and errors were stored, and how many seen.
    pub fn tally(&self) -> LogTally {
        *self.tally.borrow()
    }

    /// Wakes its holder when a warning or an error is stored, and when the
    /// log was seen.
    pub fn tally_changes(&self) -> watch::Receiver<LogTally> {
        self.tally.subscribe()
    }

    /// Takes `all`, the counts from before a log panel on screen read the
    /// ring, as seen.
    pub fn look(&self, all: LogCounts) {
        self.tally.send_if_modified(|tally| {
            let before = tally.seen;
            tally.seen = seen_after(all, before, true);
            tally.seen != before
        });
    }

    /// The records after `since`, oldest first.
    pub fn since(&self, since: u64) -> Vec<Record> {
        self.inner
            .lock()
            .unwrap()
            .records
            .iter()
            .filter(|r| r.seq > since)
            .cloned()
            .collect()
    }

    /// `read` of each of the last `most` records, oldest first, in place; or
    /// nothing where another thread has the ring at this moment. The reports
    /// of freezes and panics read this way (D1160): the thread they are about
    /// may be stopped in the middle of storing a record.
    pub fn try_last<T>(&self, most: usize, read: impl FnMut(&Record) -> T) -> Option<Vec<T>> {
        let ring = match self.inner.try_lock() {
            Ok(ring) => ring,
            Err(TryLockError::Poisoned(ring)) => ring.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        let skipped = ring.records.len().saturating_sub(most);
        Some(ring.records.iter().skip(skipped).map(read).collect())
    }

    /// The sequence number of the latest record stored, 0 before any: the
    /// counter a reader watches for new records.
    pub fn last_seq(&self) -> u64 {
        self.inner.lock().unwrap().next_seq
    }

    /// The sequence number of the oldest record the ring still holds; the
    /// records before it were dropped. `None` while it holds none.
    pub fn first_seq(&self) -> Option<u64> {
        self.inner.lock().unwrap().records.front().map(|r| r.seq)
    }

    /// The shape of each record after `since`, oldest first: what the log
    /// filter reads, with no value in it but the account's `acct-id`.
    pub fn shapes_since(&self, since: u64) -> Vec<Shape> {
        self.inner
            .lock()
            .unwrap()
            .records
            .iter()
            .filter(|r| r.seq > since)
            .map(Record::shape)
            .collect()
    }

    /// `read` of each record numbered `seqs`, in the order asked, in place:
    /// `None` for one the ring no longer holds. The log view reads this way,
    /// without copying a record (D74).
    pub fn read<T>(&self, seqs: &[u64], mut read: impl FnMut(&Record) -> T) -> Vec<Option<T>> {
        let ring = self.inner.lock().unwrap();
        let first = ring.records.front().map(|r| r.seq);
        seqs.iter()
            .map(|seq| {
                // The ring holds consecutive numbers from `first`.
                let at = usize::try_from(seq.checked_sub(first?)?).ok()?;
                ring.records
                    .get(at)
                    .filter(|r| r.seq == *seq)
                    .map(&mut read)
            })
            .collect()
    }
}

/// The ring as a GPUI global, so the log view and the automation endpoint
/// reach the one `kyubi` installed.
pub struct LogRingGlobal(pub LogRing);

impl gpui::Global for LogRingGlobal {}

/// The running `tracing` filter, which the log view may replace for the
/// session (Q361, D108). `kyubi` implements it over its reload handle.
pub trait FilterReload {
    /// Whether `directives` parse as a filter; the reason when they do not.
    /// Nothing changes.
    ///
    /// # Errors
    ///
    /// The parser's reason.
    fn check(&self, directives: &str) -> Result<(), String>;

    /// Replaces the running filter with `directives`.
    ///
    /// # Errors
    ///
    /// The directives do not parse, or the filter could not be replaced.
    fn reload(&self, directives: &str) -> Result<(), String>;

    /// The directives the run started with (D34's choice of flag,
    /// `RUST_LOG` or setting).
    fn started_with(&self) -> String;
}

/// The filter the log view reloads, installed by `kyubi`; a window without
/// one cannot change its log filter.
#[derive(Clone)]
pub struct FilterReloadGlobal(pub Rc<dyn FilterReload>);

impl gpui::Global for FilterReloadGlobal {}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(name: &str, fields: Vec<(String, FieldValue)>) -> Record {
        Record {
            seq: 0,
            time_ms: 1_000,
            level: "warn",
            target: "kyubi_matrix::account".to_owned(),
            name: name.to_owned(),
            spans: vec![(
                ACCOUNT_FIELD.to_owned(),
                FieldValue::text("acct-0f0f0f0f-0000-4000-8000-000000000000"),
            )],
            fields,
        }
    }

    /// The ring numbers what it stores from 1, keeps the newest
    /// `RING_CAPACITY`, and gives the records asked for by number while it
    /// holds them.
    #[test]
    fn the_ring_reads_by_number_and_drops_the_oldest() {
        let ring = LogRing::default();
        assert_eq!((ring.last_seq(), ring.first_seq()), (0, None));
        for _ in 0..RING_CAPACITY + 3 {
            ring.push(record("a.b", Vec::new()));
        }
        let last = u64::try_from(RING_CAPACITY + 3).unwrap();
        assert_eq!(ring.last_seq(), last);
        assert_eq!(ring.first_seq(), Some(4));
        let got = ring.read(&[2, 4, last, last + 1, 5], |r| r.seq);
        assert_eq!(got, [None, Some(4), Some(last), None, Some(5)]);
        assert_eq!(
            ring.read(&[2, 4, last + 1], |r| r.seq),
            [None, Some(4), None]
        );
        assert_eq!(ring.shapes_since(last - 2).len(), 2);
    }

    /// LV-7, as the shell reads it: a span field `acct` whose value is no
    /// `acct-id` is no account, so no row shows it and no `acct:` term
    /// reads it.
    #[test]
    fn only_an_acct_id_is_an_account() {
        let mut r = record("a.b", Vec::new());
        r.spans = vec![(ACCOUNT_FIELD.to_owned(), FieldValue::text("xy-3f2a"))];
        assert_eq!(r.account(), None);
        assert!(r.shape().account.is_none());
    }

    /// The shape names the fields and holds no value but the account's.
    #[test]
    fn a_shape_holds_names_and_the_account_alone() {
        let r = record(
            "account.send_failed",
            vec![("reason".to_owned(), FieldValue::text("seeded-value"))],
        );
        let shape = r.shape();
        assert_eq!(shape.fields, vec![b"reason".to_vec()]);
        assert_eq!(shape.span_fields, vec![b"acct".to_vec()]);
        assert_eq!(
            shape.account.as_deref(),
            Some(&b"acct-0f0f0f0f-0000-4000-8000-000000000000"[..])
        );
        assert!(matches!(shape.level, Level::Warn));
    }

    /// D155: a value kept in both forms reads redacted everywhere but
    /// through the names that say "clear": not in the file's line, the
    /// outline with the field shown, or the `Debug` form.
    #[test]
    fn a_clear_value_is_read_by_its_own_name_alone() {
        let mut r = record(
            "account.send_failed",
            vec![
                ("tries".to_owned(), FieldValue::Uint(2)),
                (
                    "user".to_owned(),
                    FieldValue::Str(LogText::with_clear(
                        "<user::3f9a>",
                        Zeroizing::new("@qz:example.org".to_owned()),
                    )),
                ),
                (MESSAGE_FIELD.to_owned(), FieldValue::text("could not send")),
            ],
        );
        r.spans.push(("txn".to_owned(), FieldValue::text("m1")));
        let line = to_json(&r);
        let shown = outline_json(&line, &["user".to_owned()]).to_string();
        for text in [line.to_string(), shown, format!("{r:?}")] {
            assert!(text.contains("<user::3f9a>"), "{text}");
            assert!(!text.contains("@qz"), "{text}");
        }
        assert_eq!(to_json_clear(&r)["fields"]["user"], "@qz:example.org");
        let (details, places) = details_text(&r, 100);
        assert_eq!(
            details.as_str(),
            "could not send  tries=2  user=@qz:example.org  txn=m1"
        );
        let fields: Vec<&str> = places
            .iter()
            .filter_map(|at| details.get(at.clone()))
            .collect();
        assert_eq!(
            fields,
            [
                "could not send",
                "tries=2",
                "user=@qz:example.org",
                "txn=m1"
            ]
        );
    }

    /// D22: the outline names fields by type, and shows a value only for a
    /// field named in `show`, as `kyubi logs --show` does.
    #[test]
    fn the_outline_shows_only_named_values() {
        let r = to_json(&record(
            "account.send_failed",
            vec![
                ("reason".to_owned(), FieldValue::text("seeded-value")),
                ("count".to_owned(), FieldValue::Uint(424_242)),
            ],
        ));
        let hidden = outline_json(&r, &[]).to_string();
        assert!(!hidden.contains("seeded-value") && !hidden.contains("424242"));
        assert!(!hidden.contains("acct-0f0f"), "the account is a value too");
        assert!(hidden.contains("\"type\":\"string\""));
        let shown = outline_json(&r, &["count".to_owned()]).to_string();
        assert!(shown.contains("424242") && !shown.contains("seeded-value"));
    }
}
