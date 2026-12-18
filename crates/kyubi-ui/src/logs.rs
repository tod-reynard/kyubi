// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The in-memory log ring buffer (D22;
//! [privacy-and-security.md](../../docs/privacy-and-security.md#logs-and-the-verified-redactor)):
//! the records kyubi's logging layer stores after every string value has
//! passed through `kyubi-core`'s redactor. The log view shows it, and in a
//! development build `kyubi-ctl logs` reads it through the automation
//! endpoint. Nothing here sees a value before redaction.
//!
//! The log view (D106) reads the ring three ways, so that it never keeps a
//! copy of a value (D74): [`LogRing::last_seq`] says whether anything was
//! stored since it last looked, [`LogRing::shapes_since`] gives what its
//! filter may read of each new record (`kyubi_core::log_filter::Shape`:
//! names, never values, but the account's `acct-id`), and
//! [`LogRing::records`] gives the records of the rows it draws or copies.
//! [`outline`] is the one outline of a record, D22's, which `kyubi logs`
//! prints for a log file and the view copies as JSON Lines.
//!
//! [`FilterReload`] is how the view sets `log.filter` for the running
//! session (Q361, D106): `kyubi` installs one over its `tracing` filter.

use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use kyubi_core::log_filter::{Level, Shape};

/// How many records the ring keeps.
pub const RING_CAPACITY: usize = 4096;

/// The name of the account span's field that holds the account's
/// `acct-id` (`kyubi_matrix::log_events::ACCOUNT_SPAN`'s `acct`).
pub const ACCOUNT_FIELD: &str = "acct";

/// What every `acct-id` starts with.
pub const ACCOUNT_PREFIX: &str = "acct-";

/// One field value, already redacted when it is a string.
#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue {
    /// A string, redacted.
    Str(String),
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

    /// The value as the outline and the log file write it.
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Self::Str(s) => serde_json::Value::from(s.as_str()),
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
    /// is in one: the one value the log view shows unasked (D106). A span
    /// field named `acct` whose value does not start with `acct-`, in either
    /// case, is some other value, never shown or filtered by, as the core
    /// reads it (LV-7).
    pub fn account(&self) -> Option<&str> {
        self.spans
            .iter()
            .rev()
            .find_map(|(name, value)| match value {
                FieldValue::Str(text) if name == ACCOUNT_FIELD => Some(text.as_str()),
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

/// One record as a JSON object, the line format of a log file.
pub fn to_json(record: &Record) -> serde_json::Value {
    let fields = |list: &[(String, FieldValue)]| {
        serde_json::Value::Object(list.iter().map(|(k, v)| (k.clone(), v.to_json())).collect())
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

/// The outline of a stored record: exactly what `kyubi logs --show` prints
/// for the same record in a log file, since both pass through
/// [`outline_json`].
pub fn outline(record: &Record, show: &[String]) -> serde_json::Value {
    outline_json(&to_json(record), show)
}

/// Whether the outline of `record` with `show` carries any value: whether
/// a field it has, in a span or its own, is named in `show`.
pub fn carries_value(record: &Record, show: &[String]) -> bool {
    record
        .spans
        .iter()
        .chain(&record.fields)
        .any(|(name, _)| show.iter().any(|s| s == name))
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
    pub fn push(&self, mut record: Record) {
        let mut ring = self.inner.lock().unwrap();
        ring.next_seq += 1;
        record.seq = ring.next_seq;
        if ring.records.len() == RING_CAPACITY {
            ring.records.pop_front();
        }
        ring.records.push_back(record);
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
    /// `None` for one the ring no longer holds. The log view reads names
    /// this way, and values only of the fields revealed, without copying a
    /// record (D74).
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

    /// The records numbered `seqs` that the ring still holds, in the order
    /// asked: what the log view copies, read when it does.
    pub fn records(&self, seqs: &[u64]) -> Vec<Record> {
        let ring = self.inner.lock().unwrap();
        let Some(first) = ring.records.front().map(|r| r.seq) else {
            return Vec::new();
        };
        seqs.iter()
            .filter_map(|seq| {
                // The ring holds consecutive numbers from `first`.
                let at = usize::try_from(seq.checked_sub(first)?).ok()?;
                ring.records.get(at).filter(|r| r.seq == *seq).cloned()
            })
            .collect()
    }
}

/// The ring as a GPUI global, so the log view and the automation endpoint
/// reach the one `kyubi` installed.
pub struct LogRingGlobal(pub LogRing);

impl gpui::Global for LogRingGlobal {}

/// The running `tracing` filter, which the log view may replace for the
/// session (Q361, D106). `kyubi` implements it over its reload handle.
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
                FieldValue::Str("acct-0f0f0f0f-0000-4000-8000-000000000000".to_owned()),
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
        let got: Vec<u64> = ring
            .records(&[2, 4, last, last + 1, 5])
            .iter()
            .map(|r| r.seq)
            .collect();
        assert_eq!(got, [4, last, 5]);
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
        r.spans = vec![(
            ACCOUNT_FIELD.to_owned(),
            FieldValue::Str("xy-3f2a".to_owned()),
        )];
        assert_eq!(r.account(), None);
        assert!(r.shape().account.is_none());
    }

    /// The shape names the fields and holds no value but the account's.
    #[test]
    fn a_shape_holds_names_and_the_account_alone() {
        let r = record(
            "account.send_failed",
            vec![(
                "reason".to_owned(),
                FieldValue::Str("seeded-value".to_owned()),
            )],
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

    /// D22: the outline names fields by type, and shows a value only for a
    /// field named in `show`, as `kyubi logs --show` does.
    #[test]
    fn the_outline_shows_only_named_values() {
        let r = record(
            "account.send_failed",
            vec![
                (
                    "reason".to_owned(),
                    FieldValue::Str("seeded-value".to_owned()),
                ),
                ("count".to_owned(), FieldValue::Uint(424_242)),
            ],
        );
        let hidden = outline(&r, &[]).to_string();
        assert!(!hidden.contains("seeded-value") && !hidden.contains("424242"));
        assert!(!hidden.contains("acct-0f0f"), "the account is a value too");
        assert!(hidden.contains("\"type\":\"string\""));
        assert!(!carries_value(&r, &[]));
        let show = vec!["count".to_owned()];
        let shown = outline(&r, &show).to_string();
        assert!(shown.contains("424242") && !shown.contains("seeded-value"));
        assert!(carries_value(&r, &show));
        assert!(!carries_value(&r, &["absent".to_owned()]));
    }
}
