// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The in-memory log ring buffer (D22;
//! [privacy-and-security.md](../../docs/privacy-and-security.md#logs-and-the-verified-redactor)):
//! the records kyubi's logging layer stores after every string value has
//! passed through `kyubi-core`'s redactor. The log view shows it, and in a
//! development build `kyubi-ctl logs` reads it through the automation
//! endpoint. Nothing here sees a value before redaction.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// How many records the ring keeps.
pub const RING_CAPACITY: usize = 4096;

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
}

/// The ring as a GPUI global, so the log view and the automation endpoint
/// reach the one `kyubi` installed.
pub struct LogRingGlobal(pub LogRing);

impl gpui::Global for LogRingGlobal {}
