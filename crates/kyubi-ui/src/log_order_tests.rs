// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::log_order` (component 58 of
//! verification.md, LO-1 to LO-8; D77), kept in the shell that calls it
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by the log view's implementer, by neither Verus role, from D155,
//! [ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#logviewer) and the
//! prose of LO-1 to LO-8, without reading the specification functions. A
//! table worked out by hand, then random rows against the standard
//! library's stable sort and its order of byte strings. Tested here,
//! verified in `kyubi-core`.

use std::cmp::Ordering;

use kyubi_core::log_filter::Level;
use kyubi_core::log_order::{
    Column, LogRow, Sort, first_sort, log_order, next_sort, sort_after_press,
};
use proptest::prelude::*;

/// The columns from the left, as ui-and-keyboard.md lists them.
const COLUMNS: [Column; 6] = [
    Column::Time,
    Column::Level,
    Column::Account,
    Column::Event,
    Column::Source,
    Column::Details,
];

/// The levels, most severe first.
const LEVELS: [Level; 5] = [
    Level::Error,
    Level::Warn,
    Level::Info,
    Level::Debug,
    Level::Trace,
];

/// A row with texts of its own; its level by its place in [`LEVELS`].
#[derive(Clone, Debug)]
struct Row {
    seq: u64,
    level: usize,
    account: Option<Vec<u8>>,
    event: Vec<u8>,
    source: Vec<u8>,
    details: Vec<u8>,
}

/// The places the core answers for `rows`.
fn core(rows: &[Row], sort: Sort) -> Vec<usize> {
    let rows: Vec<LogRow<'_>> = rows
        .iter()
        .map(|r| LogRow {
            seq: r.seq,
            level: LEVELS[r.level],
            account: r.account.as_deref(),
            event: &r.event,
            source: &r.source,
            details: &r.details,
        })
        .collect();
    log_order(&rows, sort)
}

/// The places as the design has them: by the column, then as recorded, and
/// the whole turned round when descending.
fn model(rows: &[Row], sort: Sort) -> Vec<usize> {
    let compare = |a: &Row, b: &Row| -> Ordering {
        match sort.column {
            Column::Time => Ordering::Equal,
            Column::Level => a.level.cmp(&b.level),
            // `None` is before every `Some` in the standard library too.
            Column::Account => a.account.cmp(&b.account),
            Column::Event => a.event.cmp(&b.event),
            Column::Source => a.source.cmp(&b.source),
            Column::Details => a.details.cmp(&b.details),
        }
        .then(a.seq.cmp(&b.seq))
    };
    let mut places: Vec<usize> = (0..rows.len()).collect();
    places.sort_by(|a, b| compare(&rows[*a], &rows[*b]));
    if sort.descending {
        places.reverse();
    }
    places
}

fn row(seq: u64, level: usize, account: Option<&str>, event: &str, details: &str) -> Row {
    Row {
        seq,
        level,
        account: account.map(|a| a.as_bytes().to_vec()),
        event: event.as_bytes().to_vec(),
        source: b"kyubi_net".to_vec(),
        details: details.as_bytes().to_vec(),
    }
}

/// Four records whose order under each column is read off the design.
#[test]
fn a_table_by_hand() {
    let rows = [
        row(1, 2, Some("@b:example.org"), "sync.tick", "rooms=3"),
        row(2, 0, None, "net.retry", "tries=10"),
        row(3, 2, Some("@a:example.org"), "net", "tries=9"),
        row(4, 1, Some("@a:example.org"), "Net", ""),
    ];
    for (column, ascending) in [
        (Column::Time, [0, 1, 2, 3]),
        (Column::Level, [1, 3, 0, 2]),
        (Column::Account, [1, 2, 3, 0]),
        (Column::Event, [3, 2, 1, 0]),
        (Column::Source, [0, 1, 2, 3]),
        (Column::Details, [3, 0, 1, 2]),
    ] {
        let first = first_sort(column);
        assert_eq!(core(&rows, first), ascending);
        let mut turned = ascending;
        turned.reverse();
        assert_eq!(core(&rows, sort_after_press(first, column)), turned);
    }
    assert_eq!(core(&[], first_sort(Column::Level)), Vec::<usize>::new());
}

/// Every press and every step from every sort (LO-7).
#[test]
fn presses_and_steps() {
    for (at, column) in COLUMNS.into_iter().enumerate() {
        assert!(first_sort(column).column == column && !first_sort(column).descending);
        for descending in [false, true] {
            let current = Sort { column, descending };
            for pressed in COLUMNS {
                let sort = sort_after_press(current, pressed);
                assert_eq!(sort.column, pressed);
                assert_eq!(sort.descending, pressed == column && !descending);
            }
            let next = next_sort(current);
            assert!(next.column == COLUMNS[(at + 1) % COLUMNS.len()] && !next.descending);
        }
    }
}

/// Short texts over few bytes, so that equal ones and prefixes are common.
fn text() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(prop::sample::select(b"aAb \xc3\x00\xff".to_vec()), 0..4)
}

fn any_row() -> impl Strategy<Value = Row> {
    (
        0..40_u64,
        0..LEVELS.len(),
        prop::option::of(text()),
        text(),
        text(),
        text(),
    )
        .prop_map(|(seq, level, account, event, source, details)| Row {
            seq,
            level,
            account,
            event,
            source,
            details,
        })
}

proptest! {
    /// Random rows, some of one number, under every sort (LO-1 to LO-6).
    #[test]
    fn random_rows_sort_as_the_model_does(rows in prop::collection::vec(any_row(), 0..40)) {
        for column in COLUMNS {
            for descending in [false, true] {
                let sort = Sort { column, descending };
                prop_assert_eq!(core(&rows, sort), model(&rows, sort));
            }
        }
    }
}
