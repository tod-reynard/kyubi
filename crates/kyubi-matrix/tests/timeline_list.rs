// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi-core::timeline_list` from the shell
//! ([verification.md](../../../docs/verification.md#property-tests-in-the-shell)):
//! the `ListState` call for each diff against what eyeball-im's own `apply`
//! does to a list, the selection's moves and its place after a change
//! against rules written here apart from their specifications, and the
//! back-pagination watch over every short run of events. TL-1 to TL-13; and
//! of the paging keys (TL-15 to TL-17) the one case that rests on no reading
//! of Q272, by neither Verus role (D77).

use std::panic::{AssertUnwindSafe, catch_unwind};

use eyeball_im::{Vector, VectorDiff};
use kyubi_core::key_pool::RowKind;
use kyubi_core::timeline_list::{
    ListCall, ListDiff, ListRow, Move, NewerSeen, NewerWatch, PAGE_THRESHOLD, PageMove,
    PageOutcome, PageSeen, PageWatch, Screen, Selected, list_call, move_selection, page_selection,
    selection_after, selection_place,
};

/// A diff as the core takes it: the variant with its places and counts, as
/// the timeline panel will convert it.
fn list_diff(diff: &VectorDiff<u64>) -> ListDiff {
    match diff {
        VectorDiff::Append { values } => ListDiff::Append {
            count: values.len(),
        },
        VectorDiff::Clear => ListDiff::Clear,
        VectorDiff::PushFront { .. } => ListDiff::PushFront,
        VectorDiff::PushBack { .. } => ListDiff::PushBack,
        VectorDiff::PopFront => ListDiff::PopFront,
        VectorDiff::PopBack => ListDiff::PopBack,
        VectorDiff::Insert { index, .. } => ListDiff::Insert { index: *index },
        VectorDiff::Set { index, .. } => ListDiff::Set { index: *index },
        VectorDiff::Remove { index } => ListDiff::Remove { index: *index },
        VectorDiff::Truncate { length } => ListDiff::Truncate { length: *length },
        VectorDiff::Reset { values } => ListDiff::Reset {
            count: values.len(),
        },
    }
}

/// Every diff worth trying on a list of `len` rows: each variant, with
/// places up to two past the end and fresh keys from `fresh` on.
fn diffs(len: usize, fresh: u64) -> Vec<VectorDiff<u64>> {
    let mut all = vec![
        VectorDiff::Clear,
        VectorDiff::PushFront { value: fresh },
        VectorDiff::PushBack { value: fresh },
        VectorDiff::PopFront,
        VectorDiff::PopBack,
    ];
    for count in 0..3_u64 {
        let values: Vector<u64> = (0..count).map(|k| fresh + k).collect();
        all.push(VectorDiff::Append {
            values: values.clone(),
        });
        all.push(VectorDiff::Reset { values });
    }
    for index in 0..len + 3 {
        all.push(VectorDiff::Insert {
            index,
            value: fresh,
        });
        all.push(VectorDiff::Set {
            index,
            value: fresh,
        });
        all.push(VectorDiff::Remove { index });
        all.push(VectorDiff::Truncate { length: index });
    }
    all
}

/// What GPUI's list holds after a call, kept here as a plain list of keys:
/// a splice puts the new rows in place of its range, a reset leaves the new
/// rows alone. The new rows are read from the mirror after the diff, as the
/// panel's draw closure reads them.
fn carry_out(list: &mut Vec<u64>, call: ListCall, mirror: &Vector<u64>) {
    match call {
        ListCall::Splice { start, end, count } => {
            let new: Vec<u64> = mirror.iter().skip(start).take(count).copied().collect();
            assert_eq!(new.len(), count, "the mirror holds the spliced rows");
            list.splice(start..end, new);
        }
        ListCall::Replace { index } => {
            list.splice(index..=index, [mirror[index]]);
        }
        ListCall::Reset { count } => {
            assert_eq!(mirror.len(), count);
            *list = mirror.iter().copied().collect();
        }
        ListCall::Nothing | ListCall::Unfit => {}
    }
}

/// TL-1, TL-2, TL-3: over every run of up to three diffs from lists of up
/// to three rows, a diff the core refuses is one eyeball-im's `apply`
/// panics on and no other; for every other diff the list after the core's
/// call is the mirror after `apply`, row for row, and the length answered
/// is the mirror's.
#[test]
fn tl1_tl2_tl3_the_call_leaves_the_list_that_apply_leaves() {
    fn run(mirror: &Vector<u64>, list: &[u64], fresh: u64, depth: usize) {
        if depth == 0 {
            return;
        }
        for diff in diffs(mirror.len(), fresh) {
            let step = list_call(mirror.len(), list_diff(&diff));
            let mut applied = mirror.clone();
            let outcome = catch_unwind(AssertUnwindSafe(|| diff.clone().apply(&mut applied)));
            if step.call == ListCall::Unfit {
                assert!(outcome.is_err(), "refused, yet apply takes {diff:?}");
                assert_eq!(step.len, mirror.len());
                continue;
            }
            assert!(outcome.is_ok(), "apply panics on {diff:?}");
            let mut after = list.to_vec();
            carry_out(&mut after, step.call, &applied);
            let want: Vec<u64> = applied.iter().copied().collect();
            assert_eq!(after, want, "{diff:?} on {list:?}");
            assert_eq!(step.len, applied.len(), "{diff:?} on {list:?}");
            if step.call == ListCall::Nothing {
                assert_eq!(want, list, "no call, yet {diff:?} changes the list");
            }
            run(&applied, &after, fresh + 10, depth - 1);
        }
    }
    for len in 0..4_u64 {
        let mirror: Vector<u64> = (1..=len).collect();
        let list: Vec<u64> = (1..=len).collect();
        run(&mirror, &list, 100, if len < 3 { 3 } else { 2 });
    }
}

/// TL-1: the design's table, row by row, on a list of five rows.
#[test]
fn tl1_the_table_of_calls() {
    let splice = |start, end, count| ListCall::Splice { start, end, count };
    let table = [
        (ListDiff::Append { count: 3 }, splice(5, 5, 3), 8),
        (ListDiff::PushBack, splice(5, 5, 1), 6),
        (ListDiff::PushFront, splice(0, 0, 1), 6),
        (ListDiff::Insert { index: 2 }, splice(2, 2, 1), 6),
        (ListDiff::Insert { index: 5 }, splice(5, 5, 1), 6),
        (
            ListDiff::Set { index: 2 },
            ListCall::Replace { index: 2 },
            5,
        ),
        (ListDiff::Remove { index: 2 }, splice(2, 3, 0), 4),
        (ListDiff::PopBack, splice(4, 5, 0), 4),
        (ListDiff::PopFront, splice(0, 1, 0), 4),
        (ListDiff::Truncate { length: 2 }, splice(2, 5, 0), 2),
        (ListDiff::Truncate { length: 5 }, ListCall::Nothing, 5),
        (ListDiff::Truncate { length: 9 }, ListCall::Nothing, 5),
        (ListDiff::Clear, ListCall::Reset { count: 0 }, 0),
        (
            ListDiff::Reset { count: 7 },
            ListCall::Reset { count: 7 },
            7,
        ),
        (ListDiff::Insert { index: 6 }, ListCall::Unfit, 5),
        (ListDiff::Set { index: 5 }, ListCall::Unfit, 5),
        (ListDiff::Remove { index: 5 }, ListCall::Unfit, 5),
    ];
    for (diff, call, len) in table {
        let step = list_call(5, diff);
        assert_eq!((step.call, step.len), (call, len), "{diff:?}");
    }
    // An empty list: a pop calls nothing, and a list as long as a `usize`
    // counts takes no more rows.
    assert_eq!(list_call(0, ListDiff::PopBack).call, ListCall::Nothing);
    assert_eq!(list_call(0, ListDiff::PopFront).call, ListCall::Nothing);
    assert_eq!(
        list_call(usize::MAX, ListDiff::PushBack).call,
        ListCall::Unfit
    );
    assert_eq!(
        list_call(usize::MAX - 1, ListDiff::Append { count: 2 }).call,
        ListCall::Unfit
    );
}

/// A kind of row the selection may rest on.
const RESTS: RowKind = RowKind::Message;
/// A kind of row it skips.
const SKIPPED: RowKind = RowKind::Virtual;

/// KS-35's rule, written out: the rows the selection may rest on.
fn may_rest(kind: RowKind) -> bool {
    matches!(
        kind,
        RowKind::Message
            | RowKind::Undecryptable
            | RowKind::Change
            | RowKind::Module
            | RowKind::Fallback
    )
}

/// Every list of up to `max` rows with the keys 1, 2, .. in order, each of
/// either kind.
fn row_lists(max: u64) -> Vec<Vec<ListRow>> {
    let mut all = vec![Vec::new()];
    let mut last: Vec<Vec<ListRow>> = vec![Vec::new()];
    for key in 1..=max {
        let mut next = Vec::new();
        for list in &last {
            for kind in [RESTS, SKIPPED] {
                let mut longer = list.clone();
                longer.push(ListRow { key, kind });
                next.push(longer);
            }
        }
        all.extend(next.iter().cloned());
        last = next;
    }
    all
}

/// TL-4 to TL-7: the selected row's place and every move on every list of
/// up to five rows, from no selection, from each row and from a key the
/// list does not hold, against the rule over the list of places the
/// selection may rest on: the selected row stands at its place in that
/// list, `Next` and `Prev` are one place on and back in it and stop at its
/// ends, `Oldest` and `Newest` are its ends, and from no selection `Next`
/// and `Prev` go to the newest.
#[test]
fn tl4_to_tl7_a_move_goes_to_the_nearest_row_and_never_wraps() {
    for rows in row_lists(5) {
        let places: Vec<usize> = (0..rows.len())
            .filter(|i| may_rest(rows[*i].kind))
            .collect();
        let mut selections = vec![None, Some(99)];
        selections.extend(rows.iter().map(|row| Some(row.key)));
        for selected in selections {
            // The selected row's place in the list of places, if the
            // selection may rest on it.
            let current = selected.and_then(|key| places.iter().position(|i| rows[*i].key == key));
            let stands = current.map(|c| Selected {
                place: places[c],
                newest: c + 1 == places.len(),
            });
            assert_eq!(
                selection_place(&rows, selected),
                stands,
                "{rows:?} {selected:?}"
            );
            for step in [Move::Next, Move::Prev, Move::Oldest, Move::Newest] {
                let want = match (step, current) {
                    (Move::Oldest, _) => places.first().copied(),
                    (Move::Newest, _) | (Move::Next | Move::Prev, None) => places.last().copied(),
                    (Move::Next, Some(c)) => Some(places[(c + 1).min(places.len() - 1)]),
                    (Move::Prev, Some(c)) => Some(places[c.saturating_sub(1)]),
                };
                let want = want.map(|place| Selected {
                    place,
                    newest: places.last() == Some(&place),
                });
                assert_eq!(
                    move_selection(&rows, selected, None, step),
                    want,
                    "{rows:?} {selected:?} {step:?}"
                );
            }
        }
    }
    // The selection rests on every kind KS-35 names and on no other.
    let kinds = [
        RowKind::Message,
        RowKind::Undecryptable,
        RowKind::Change,
        RowKind::Other,
        RowKind::Virtual,
        RowKind::Module,
        RowKind::Fallback,
        RowKind::Undrawn,
    ];
    for kind in kinds {
        let rows = [ListRow { key: 1, kind }];
        assert_eq!(
            move_selection(&rows, None, None, Move::Newest).is_some(),
            may_rest(kind),
            "{kind:?}"
        );
    }
    // Two rows of one key: the first the selection may rest on is the
    // selected one.
    let twice = [
        ListRow {
            key: 7,
            kind: SKIPPED,
        },
        ListRow {
            key: 7,
            kind: RESTS,
        },
        ListRow {
            key: 8,
            kind: RESTS,
        },
        ListRow {
            key: 7,
            kind: RESTS,
        },
    ];
    assert_eq!(selection_place(&twice, Some(7)).map(|s| s.place), Some(1));
    assert_eq!(
        move_selection(&twice, Some(7), None, Move::Next).map(|s| s.place),
        Some(2)
    );
}

/// Where the selection stands after a change, by the rule in words: its own
/// row while that is listed as a row it may rest on; else the nearest row
/// that stood after it and is left, else the nearest that stood before it;
/// else nothing. Written with the standard library's searches.
fn stands_after(before: &[u64], after: &[ListRow], selected: Option<u64>) -> Option<usize> {
    let left = |key: u64| {
        after
            .iter()
            .position(|row| row.key == key && may_rest(row.kind))
    };
    let key = selected?;
    if let Some(place) = left(key) {
        return Some(place);
    }
    let was = before.iter().position(|k| *k == key)?;
    let newer = before.iter().skip(was + 1).find_map(|k| left(*k));
    let older = before.iter().take(was).rev().find_map(|k| left(*k));
    newer.or(older)
}

/// Every list of up to `max` rows over the keys 1 to `keys`, no key twice,
/// each row of either kind.
fn changed_lists(keys: u64, max: usize) -> Vec<Vec<ListRow>> {
    let mut all = vec![Vec::new()];
    let mut last: Vec<Vec<ListRow>> = vec![Vec::new()];
    for _ in 0..max {
        let mut next = Vec::new();
        for list in &last {
            for key in 1..=keys {
                if list.iter().any(|row: &ListRow| row.key == key) {
                    continue;
                }
                for kind in [RESTS, SKIPPED] {
                    let mut longer = list.clone();
                    longer.push(ListRow { key, kind });
                    next.push(longer);
                }
            }
        }
        all.extend(next.iter().cloned());
        last = next;
    }
    all
}

/// TL-8 to TL-10: from a list of four rows, every list of up to three rows
/// over five keys (one of them new) as the list after the change, and every
/// selection: the answer is the rule's, it is a row the selection may rest
/// on, a row that is new to the list is never selected, and `newest` says
/// whether a row the selection may rest on stands after it.
#[test]
fn tl8_tl9_tl10_the_selection_follows_its_row_or_takes_the_nearest_left() {
    let before = [1_u64, 2, 3, 4];
    for after in changed_lists(5, 3) {
        for selected in [None, Some(1), Some(2), Some(3), Some(4), Some(5), Some(9)] {
            let want = stands_after(&before, &after, selected);
            let got = selection_after(&before, &after, selected);
            assert_eq!(
                got.map(|s| s.place),
                want,
                "{before:?} {after:?} {selected:?}"
            );
            if let Some(s) = got {
                let row = after[s.place];
                assert!(may_rest(row.kind));
                assert!(Some(row.key) == selected || before.contains(&row.key));
                let later = after.iter().skip(s.place + 1).any(|r| may_rest(r.kind));
                assert_eq!(s.newest, !later);
            }
        }
    }
}

/// TL-8 to TL-10 through eyeball-im's diffs, as the panel meets them: the
/// selected row keeps the selection through rows added before it and a
/// `Set` of its own key; a removed row gives way to the row below it, and
/// the last row to the one above; a row that stops being one the selection
/// may rest on gives way without a diff; and a cleared list selects
/// nothing, also once new rows have arrived.
#[test]
fn tl8_tl9_tl10_cases_from_the_stream() {
    let row = |key| ListRow { key, kind: RESTS };
    let rows = |mirror: &Vector<u64>| mirror.iter().map(|key| row(*key)).collect::<Vec<_>>();
    let place = |before: &[u64], after: &[ListRow], selected| {
        selection_after(before, after, Some(selected)).map(|s| after[s.place].key)
    };
    let before = [10_u64, 20, 30, 40];
    let start: Vector<u64> = before.iter().copied().collect();

    // Back-pagination puts rows in front: the selection follows its row.
    let mut mirror = start.clone();
    VectorDiff::PushFront { value: 5 }.apply(&mut mirror);
    VectorDiff::Insert { index: 0, value: 4 }.apply(&mut mirror);
    let after = rows(&mirror);
    assert_eq!(
        selection_after(&before, &after, Some(30)),
        Some(Selected {
            place: 4,
            newest: false
        })
    );

    // A removed row gives way to the row that stood after it.
    let mut mirror = start.clone();
    VectorDiff::<u64>::Remove { index: 1 }.apply(&mut mirror);
    assert_eq!(place(&before, &rows(&mirror), 20), Some(30));
    // The newest row removed: the one before it.
    let mut mirror = start.clone();
    VectorDiff::<u64>::PopBack.apply(&mut mirror);
    assert_eq!(place(&before, &rows(&mirror), 40), Some(30));
    // The row after it is removed in the same batch: the next that is left.
    let mut mirror = start.clone();
    VectorDiff::<u64>::Remove { index: 1 }.apply(&mut mirror);
    VectorDiff::<u64>::Remove { index: 1 }.apply(&mut mirror);
    assert_eq!(place(&before, &rows(&mirror), 20), Some(40));

    // A set that keeps the key keeps the selection; one that brings another
    // key is a removal.
    let mut mirror = start.clone();
    VectorDiff::Set {
        index: 1,
        value: 20,
    }
    .apply(&mut mirror);
    assert_eq!(place(&before, &rows(&mirror), 20), Some(20));
    let mut mirror = start.clone();
    VectorDiff::Set {
        index: 1,
        value: 21,
    }
    .apply(&mut mirror);
    assert_eq!(place(&before, &rows(&mirror), 20), Some(30));

    // No diff, but the selected row is no longer one the selection may rest
    // on (a gate or a setting changed what it shows).
    let mut after = rows(&start);
    after[1].kind = RowKind::Undrawn;
    assert_eq!(place(&before, &after, 20), Some(30));

    // A reset that brings the same rows keeps the selection; a cleared list
    // selects nothing, and neither do the rows that then arrive under new
    // keys.
    assert_eq!(place(&before, &rows(&start), 20), Some(20));
    assert_eq!(selection_after(&before, &[], Some(20)), None);
    let refilled = [row(101), row(102)];
    assert_eq!(selection_after(&[], &refilled, Some(20)), None);
    assert_eq!(selection_after(&before, &refilled, Some(20)), None);
    // Nothing selected stays nothing.
    assert_eq!(selection_after(&before, &rows(&start), None), None);
}

/// The rows a panel shows in the runs below, by name: forty messages; the
/// audit's C-1, twelve membership changes, which the selection may not
/// rest on, before thirty messages; no row at all; and five messages.
#[derive(Clone, Copy, Debug)]
enum Rows {
    Forty,
    MembershipFirst,
    Empty,
    Five,
}

impl Rows {
    fn rows(self) -> Vec<ListRow> {
        let kinds: Vec<RowKind> = match self {
            Self::Forty => vec![RowKind::Message; 40],
            Self::MembershipFirst => {
                [vec![RowKind::Other; 12], vec![RowKind::Message; 30]].concat()
            }
            Self::Empty => Vec::new(),
            Self::Five => vec![RowKind::Message; 5],
        };
        (1..)
            .zip(kinds)
            .map(|(key, kind)| ListRow { key, kind })
            .collect()
    }
}

/// One event of a timeline panel's back-pagination, as the tests run them.
#[derive(Clone, Copy, Debug)]
enum PageEvent {
    Look(Rows, PageSeen),
    Answer(PageOutcome),
    Replace,
}

/// Whether a place shown is near the start, by TL-11's words as amended on
/// 2026-12-19 (the audit's C-1): fewer than ten rows the selection may rest
/// on stand before it, and a place at or past the list's end has every row
/// of the list before it.
fn place_near(rows: &[ListRow], place: usize) -> bool {
    rows.iter()
        .take(place)
        .filter(|row| may_rest(row.kind))
        .count()
        < 10
}

/// Whether what a panel shows is near the start: the list holds a row, and
/// the first row on screen or the selected row is near it.
fn near(rows: &[ListRow], seen: PageSeen) -> bool {
    !rows.is_empty()
        && (seen
            .first_visible
            .is_some_and(|place| place_near(rows, place))
            || seen.selected.is_some_and(|place| place_near(rows, place)))
}

/// TL-11 as amended (the audit's C-1): over lists of none, one, and nine to
/// twelve rows nothing draws, then up to twenty-four messages, then up to
/// two membership rows, a fresh watch asks exactly where the first row on
/// screen, or the selected row, has fewer than ten messages before it,
/// every place up to two past the list's end included; and an empty list
/// asks for nothing, whatever the panel shows.
#[test]
fn tl11_a_fresh_watch_counts_the_rows_the_selection_may_rest_on() {
    let mut asked = 0_u32;
    for before in [0, 1, 9, 10, 11, 12] {
        for messages in 0..=24 {
            for after in 0..=2 {
                let kinds = [
                    vec![SKIPPED; before],
                    vec![RESTS; messages],
                    vec![RowKind::Other; after],
                ]
                .concat();
                let rows: Vec<ListRow> = (1..)
                    .zip(kinds)
                    .map(|(key, kind)| ListRow { key, kind })
                    .collect();
                let places = (0..=rows.len() + 2).map(Some).chain([None]);
                for first_visible in places.clone() {
                    for selected in places.clone() {
                        let seen = PageSeen {
                            first_visible,
                            selected,
                        };
                        let ask = PageWatch::idle().step(&rows, seen);
                        assert_eq!(ask, near(&rows, seen), "{rows:?} {seen:?}");
                        asked += u32::from(ask);
                    }
                }
            }
        }
    }
    assert!(asked > 10_000, "only {asked} steps asked");
    // C-1 in words: `g g` selects the oldest message, at place 12, and asks.
    let rows = Rows::MembershipFirst.rows();
    let to = move_selection(&rows, None, None, Move::Oldest).expect("a message");
    assert_eq!(to.place, 12);
    let seen = PageSeen {
        first_visible: None,
        selected: Some(to.place),
    };
    assert!(
        PageWatch::idle().step(&rows, seen),
        "g g asks for older rows"
    );
}

/// TL-20 as amended (the audit's C-1, read from the end): over messages
/// and then rows nothing draws, a fresh watch asks for newer rows exactly
/// where the last row on screen, or the selected row, has fewer than ten
/// rows the selection may rest on after it. A screen that ends past the
/// list ends at its last row; one that ends before the first row, and a
/// selected place that is no row, are as none.
#[test]
fn tl20_a_fresh_watch_counts_from_the_end_the_same_way() {
    let mut asked = 0_u32;
    for messages in 0..=24_usize {
        for after in [0, 1, 9, 12] {
            let kinds = [vec![RESTS; messages], vec![SKIPPED; after]].concat();
            let rows: Vec<ListRow> = (1..)
                .zip(kinds)
                .map(|(key, kind)| ListRow { key, kind })
                .collect();
            let near_end = |place: usize| {
                let newer = rows.iter().skip(place + 1);
                newer.filter(|row| may_rest(row.kind)).count() < 10
            };
            let places = (0..=rows.len() + 2).map(Some).chain([None]);
            for visible_end in places.clone() {
                for selected in places.clone() {
                    let last = visible_end.and_then(|end| end.min(rows.len()).checked_sub(1));
                    let chosen = selected.filter(|place| *place < rows.len());
                    let want = last.is_some_and(near_end) || chosen.is_some_and(near_end);
                    let seen = NewerSeen {
                        visible_end,
                        selected,
                    };
                    let ask = NewerWatch::idle().step(&rows, seen);
                    assert_eq!(ask, want, "{rows:?} {seen:?}");
                    asked += u32::from(ask);
                }
            }
        }
    }
    assert!(asked > 10_000, "only {asked} steps asked");
}

/// TL-11, TL-12, TL-13, and TL-19: over every run of up to five events, a page is
/// asked for exactly when the panel is near the start, no request waits for
/// its answer, and the timeline's start has not been reached since the list
/// was last replaced, where the start is reached by an answer that says so
/// to a request asked for after that replacement. The bookkeeping here is
/// kept as a history of the run, apart from the watch.
#[test]
fn tl11_tl12_tl13_one_request_at_a_time_and_none_past_the_start() {
    let seen = |first_visible, selected| PageSeen {
        first_visible,
        selected,
    };
    let alphabet = [
        PageEvent::Look(Rows::Forty, seen(Some(0), None)),
        PageEvent::Look(Rows::Forty, seen(Some(9), Some(40))),
        PageEvent::Look(Rows::Forty, seen(Some(10), Some(10))),
        PageEvent::Look(Rows::Forty, seen(Some(30), Some(3))),
        PageEvent::Look(Rows::Forty, seen(None, None)),
        PageEvent::Look(Rows::MembershipFirst, seen(Some(20), Some(12))),
        PageEvent::Look(Rows::MembershipFirst, seen(Some(22), None)),
        PageEvent::Look(Rows::Empty, seen(Some(0), Some(0))),
        PageEvent::Look(Rows::Five, seen(Some(7), None)),
        PageEvent::Answer(PageOutcome::Loaded {
            reached_start: true,
        }),
        PageEvent::Answer(PageOutcome::Loaded {
            reached_start: false,
        }),
        PageEvent::Answer(PageOutcome::Failed),
        PageEvent::Replace,
    ];
    assert_eq!(PAGE_THRESHOLD, 10);
    let mut runs: Vec<Vec<PageEvent>> = vec![Vec::new()];
    for _ in 0..5 {
        let mut longer = Vec::new();
        for run in &runs {
            for event in alphabet {
                let mut next = run.clone();
                next.push(event);
                longer.push(next);
            }
        }
        // Each run is replayed from the start, so every run of one to
        // five events is checked at its last event.
        for run in &longer {
            let mut watch = PageWatch::idle();
            // The history: at which event the open request was asked for,
            // at which the list was last replaced, and whether an answer
            // has said the start is reached since.
            let mut asked_at: Option<usize> = None;
            let mut replaced_at: Option<usize> = None;
            let mut start = false;
            for (at, event) in run.iter().enumerate() {
                match *event {
                    PageEvent::Look(shown, seen) => {
                        let rows = shown.rows();
                        let want = near(&rows, seen) && asked_at.is_none() && !start;
                        assert_eq!(watch.step(&rows, seen), want, "{run:?} at {at}");
                        if want {
                            asked_at = Some(at);
                        }
                    }
                    PageEvent::Answer(outcome) => {
                        // TL-19: the shell steps again after a page that
                        // was waited for and loaded, whatever it reached.
                        let again = watch.answered(outcome);
                        let loaded = matches!(outcome, PageOutcome::Loaded { .. });
                        assert_eq!(again, asked_at.is_some() && loaded, "{run:?} at {at}");
                        if let Some(asked) = asked_at.take() {
                            let since_replaced = replaced_at.is_none_or(|r| r < asked);
                            let says_start = matches!(
                                outcome,
                                PageOutcome::Loaded {
                                    reached_start: true
                                }
                            );
                            if since_replaced && says_start {
                                start = true;
                            }
                        }
                    }
                    PageEvent::Replace => {
                        watch.replaced();
                        replaced_at = Some(at);
                        start = false;
                    }
                }
            }
        }
        runs = longer;
    }
}

/// TL-15 to TL-17, written by neither Verus role (D77), for the one case
/// that rests on no reading of Q272: a list with one row the selection may
/// rest on (KS-35), that row selected. Whether a paging key moves the
/// selection or scrolls under it, however many rows a page or half a page
/// counts, whether it wraps, and whatever the rows on screen, there is no
/// other row for the selection to go to, so it stays on that row, which is
/// the newest it may rest on. Every list of up to six rows with exactly one
/// such row, under every key, with the rows on screen unknown and as every
/// range, empty ones and ones that end past the list included.
///
/// Every other case waits on Q272 (what a page counts, the keys moving the
/// selection, no wrap, an unknown screen, no selection), and an empty list
/// is what the stub answers.
#[test]
fn tl15_to_tl17_a_lone_row_stays_selected_under_every_paging_key() {
    let mut checked = 0;
    for rows in row_lists(6) {
        let places: Vec<usize> = (0..rows.len())
            .filter(|i| may_rest(rows[*i].kind))
            .collect();
        let [place] = places[..] else {
            continue;
        };
        let mut screens = vec![None];
        for first in 0..=rows.len() + 1 {
            for end in first..=rows.len() + 1 {
                screens.push(Some(Screen { first, end }));
            }
        }
        for screen in screens {
            for step in [
                PageMove::HalfDown,
                PageMove::HalfUp,
                PageMove::Down,
                PageMove::Up,
            ] {
                assert_eq!(
                    page_selection(&rows, Some(rows[place].key), screen, step),
                    Some(Selected {
                        place,
                        newest: true
                    }),
                    "{rows:?} {screen:?} {step:?}"
                );
                checked += 1;
            }
        }
    }
    // Lists of n rows with one that rests: n of them, each under
    // (n + 2)(n + 3) / 2 + 1 screens and four keys.
    let want: usize = (1..=6_usize)
        .map(|n| n * ((n + 2) * (n + 3) / 2 + 1) * 4)
        .sum();
    assert_eq!(checked, want);
}
