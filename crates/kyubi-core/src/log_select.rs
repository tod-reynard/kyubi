// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The log viewer's selection: which rows of its table are chosen, for a
//! copy to take, after a click, a key or a new listing (D157).
//!
//! Component 59, properties LS-1 to LS-11, *The log table's selection*, of
//! [verification.md](../../../docs/verification.md). The shell holds the
//! selection by the records' sequence numbers. For each act it gives the
//! rows as they are listed now, each with whether it is chosen, and the
//! places of the cursor and of the open range's start; [`after`] answers
//! what they are after the act:
//!
//! - a click chooses one row alone, and one with `ctrl` (`cmd` on macOS)
//!   adds the row to the chosen ones or takes it off;
//! - one with `shift` chooses the rows from the range's start to the row in
//!   place of the others, and with `ctrl` and `shift` beside them;
//! - the keys move the cursor, which takes the choice along, draws an open
//!   range, or leaves rows that were marked as they are.
//!
//! Which records the table lists is [`crate::log_filter`]'s, and their order
//! [`crate::log_order`]'s.
use vstd::prelude::*;

verus! {

/// A row of the table, as the selection reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Row {
    /// Whether it is chosen: a copy takes it, and it is drawn as selected.
    pub chosen: bool,
    /// Whether it is chosen beside the open range, and so stays chosen
    /// however the range is drawn. Without an open range nobody reads it.
    pub beside: bool,
}

/// The selection over the rows listed.
pub struct Selection {
    /// The rows, in the table's order.
    pub rows: Vec<Row>,
    /// The place of the row the keys move from.
    pub cursor: Option<usize>,
    /// The place an open range starts at; none while no range is open.
    pub start: Option<usize>,
    /// Whether rows were marked: a move of the cursor then leaves the chosen
    /// rows as they are.
    pub marking: bool,
}

/// What the user did, or what happened to the list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// A click on the row at this place.
    Alone(usize),
    /// A click with `ctrl` on it.
    Toggle(usize),
    /// A click with `shift` on it.
    To(usize),
    /// A click with `ctrl` and `shift` on it.
    AddTo(usize),
    /// A key moved the cursor to it.
    Move(usize),
    /// The key that opens a range at the cursor, or ends the open one.
    Range,
    /// The key that marks the cursor's row, or takes its mark off.
    Mark,
    /// The key that takes every mark off.
    Clear,
    /// The key that chooses every row.
    All,
    /// The list was made anew, the rows given being those listed now.
    Relist {
        /// Whether a range was open whose start is no longer listed.
        start_left: bool,
        /// Whether the table is sorted another way than before.
        sorted: bool,
    },
}

/// A place, where `rows` has a row at it.
pub closed spec fn spec_listed(place: Option<usize>, rows: Seq<Row>) -> Option<usize> {
    match place {
        Some(at) if at < rows.len() => Some(at),
        _ => None,
    }
}

/// LS-3. Whether the place `k` is one of the places from `a` to `b`, both
/// included, whichever of the two is the lower.
pub closed spec fn spec_between(a: int, b: int, k: int) -> bool {
    a <= k <= b || b <= k <= a
}

/// LS-3. Where a range drawn to `to` starts: at the open range's start, else
/// at the cursor, else at `to` itself.
pub closed spec fn spec_from(now: Selection, to: usize) -> usize {
    match (spec_listed(now.start, now.rows@), spec_listed(now.cursor, now.rows@)) {
        (Some(start), _) => start,
        (None, Some(cursor)) => cursor,
        (None, None) => to,
    }
}

/// Whether any row is chosen.
pub closed spec fn spec_any(rows: Seq<Row>) -> bool {
    exists|k: int| 0 <= k < rows.len() && (#[trigger] rows[k]).chosen
}

/// LS-1. The row at `at` alone is chosen, with no range open and nothing
/// marked.
pub closed spec fn spec_alone(now: Selection, at: Option<usize>, next: Selection) -> bool {
    &&& next.rows@ == Seq::new(
        now.rows@.len(),
        |k: int| Row { chosen: at == Some(k as usize), beside: false },
    )
    &&& next.cursor == at
    &&& next.start is None
    &&& !next.marking
}

/// LS-2. The row at `at` is chosen if it was not, and is not if it was; the
/// others stay as they are; no range is open any more, and the rows count
/// as marked.
pub closed spec fn spec_toggled(now: Selection, at: usize, next: Selection) -> bool {
    &&& next.rows@ == Seq::new(
        now.rows@.len(),
        |k: int| Row { chosen: now.rows@[k].chosen != (k == at), beside: false },
    )
    &&& next.cursor == Some(at)
    &&& next.start is None
    &&& next.marking
}

/// LS-3, LS-4 and LS-5. A range is open from `from` to `to`, the cursor at
/// `to`. The rows chosen are the range's and those `beside` it.
pub closed spec fn spec_drawn(
    from: usize,
    to: usize,
    beside: Seq<bool>,
    marking: bool,
    next: Selection,
) -> bool {
    &&& next.rows@ == Seq::new(
        beside.len(),
        |k: int|
            Row { chosen: beside[k] || spec_between(from as int, to as int, k), beside: beside[k] },
    )
    &&& next.cursor == Some(to)
    &&& next.start == Some(from)
    &&& next.marking == marking
}

/// LS-6 and LS-9. The chosen rows stay chosen as marked ones, with no range
/// open.
pub closed spec fn spec_settled(now: Selection, next: Selection) -> bool {
    &&& next.rows@ == Seq::new(
        now.rows@.len(),
        |k: int| Row { chosen: now.rows@[k].chosen, beside: false },
    )
    &&& next.cursor == now.cursor
    &&& next.start is None
    &&& next.marking
}

/// Nothing changes.
pub closed spec fn spec_same(now: Selection, next: Selection) -> bool {
    &&& next.rows@ == now.rows@
    &&& next.cursor == now.cursor
    &&& next.start == now.start
    &&& next.marking == now.marking
}

/// Which rows are chosen.
pub closed spec fn spec_chosen(rows: Seq<Row>) -> Seq<bool> {
    Seq::new(rows.len(), |k: int| rows[k].chosen)
}

/// Which rows are chosen beside the open range.
pub closed spec fn spec_beside(rows: Seq<Row>) -> Seq<bool> {
    Seq::new(rows.len(), |k: int| rows[k].beside)
}

/// No row.
pub closed spec fn spec_none(rows: Seq<Row>) -> Seq<bool> {
    Seq::new(rows.len(), |k: int| false)
}

/// Whether `next` is the selection `now` after `act` (LS-1 to LS-9).
pub closed spec fn spec_after(now: Selection, act: Act, next: Selection) -> bool {
    let rows = now.rows@;
    let cursor = spec_listed(now.cursor, rows);
    let start = spec_listed(now.start, rows);
    match act {
        Act::Alone(at) if at < rows.len() => spec_alone(now, Some(at), next),
        Act::Toggle(at) if at < rows.len() => spec_toggled(now, at, next),
        Act::To(at) if at < rows.len() => spec_drawn(
            spec_from(now, at),
            at,
            spec_none(rows),
            false,
            next,
        ),
        Act::AddTo(at) if at < rows.len() => spec_drawn(
            spec_from(now, at),
            at,
            spec_chosen(rows),
            true,
            next,
        ),
        Act::Move(at) if at < rows.len() => match start {
            Some(from) => spec_drawn(from, at, spec_beside(rows), now.marking, next),
            None => if now.marking && spec_any(rows) {
                &&& next.rows@ == rows
                &&& next.cursor == Some(at)
                &&& next.start is None
                &&& next.marking
            } else {
                spec_alone(now, Some(at), next)
            },
        },
        Act::Range => match (start, cursor) {
            (Some(_), _) => if now.marking {
                &&& next.rows@ == Seq::new(
                    rows.len(),
                    |k: int| Row { chosen: rows[k].beside, beside: false },
                )
                &&& next.cursor == now.cursor
                &&& next.start is None
                &&& next.marking
            } else {
                spec_alone(now, cursor, next)
            },
            (None, Some(at)) => spec_drawn(
                at,
                at,
                if now.marking {
                    spec_chosen(rows)
                } else {
                    spec_none(rows)
                },
                now.marking,
                next,
            ),
            (None, None) => spec_same(now, next),
        },
        Act::Mark => match (start, cursor) {
            (Some(_), _) => spec_settled(now, next),
            (None, Some(at)) => if now.marking {
                spec_toggled(now, at, next)
            } else {
                &&& next.rows@ == Seq::new(
                    rows.len(),
                    |k: int| Row { chosen: rows[k].chosen || k == at, beside: false },
                )
                &&& next.cursor == Some(at)
                &&& next.start is None
                &&& next.marking
            },
            (None, None) => spec_same(now, next),
        },
        Act::Clear => spec_alone(now, cursor, next),
        Act::All if rows.len() > 0 => spec_drawn(
            0,
            (rows.len() - 1) as usize,
            spec_none(rows),
            false,
            next,
        ),
        Act::Relist { start_left, sorted } => if start_left || (start is Some && (sorted
            || cursor is None)) {
            spec_settled(now, next)
        } else {
            spec_same(now, next)
        },
        // A place that is no row's, and every row of a list of none.
        _ => spec_same(now, next),
    }
}

/// Which of a row's two answers a new choice is laid over.
#[derive(Clone, Copy)]
enum Base {
    /// Neither: no row stays chosen.
    Nothing,
    /// The rows chosen now.
    Chosen,
    /// The rows chosen beside the open range.
    Beside,
}

/// Which of the rows `base` names.
spec fn spec_kept(base: Base, rows: Seq<Row>) -> Seq<bool> {
    match base {
        Base::Nothing => spec_none(rows),
        Base::Chosen => spec_chosen(rows),
        Base::Beside => spec_beside(rows),
    }
}

/// Whether the place `k` is in the range `drawn`, where there is one.
spec fn spec_in(drawn: Option<(usize, usize)>, k: int) -> bool {
    drawn matches Some((a, b)) && spec_between(a as int, b as int, k)
}

/// The range of the one place `at`, where there is one.
spec fn spec_one(at: Option<usize>) -> Option<(usize, usize)> {
    match at {
        Some(at) => Some((at, at)),
        None => None,
    }
}

/// The place, where `rows` has a row at it.
fn listed(place: Option<usize>, rows: &[Row]) -> (r: Option<usize>)
    ensures
        r == spec_listed(place, rows@),
{
    match place {
        Some(at) if at < rows.len() => Some(at),
        _ => None,
    }
}

/// Whether any row is chosen.
fn any(rows: &[Row]) -> (r: bool)
    ensures
        r == spec_any(rows@),
{
    let mut k: usize = 0;
    while k < rows.len()
        invariant
            k <= rows@.len(),
            forall|j: int| 0 <= j < k ==> !(#[trigger] rows@[j]).chosen,
        decreases rows@.len() - k,
    {
        if rows[k].chosen {
            return true;
        }
        k += 1;
    }
    false
}

/// The rows of `base` and those of the range `drawn`, chosen; with `open`,
/// the rows of `base` are beside that range.
fn paint(rows: &[Row], base: Base, drawn: Option<(usize, usize)>, open: bool) -> (r: Vec<Row>)
    ensures
        r@ == Seq::new(
            rows@.len(),
            |k: int|
                Row {
                    chosen: spec_kept(base, rows@)[k] || spec_in(drawn, k),
                    beside: open && spec_kept(base, rows@)[k],
                },
        ),
{
    let mut r: Vec<Row> = Vec::with_capacity(rows.len());
    let mut k: usize = 0;
    while k < rows.len()
        invariant
            k <= rows@.len(),
            r@.len() == k,
            forall|j: int|
                0 <= j < k ==> #[trigger] r@[j] == (Row {
                    chosen: spec_kept(base, rows@)[j] || spec_in(drawn, j),
                    beside: open && spec_kept(base, rows@)[j],
                }),
        decreases rows@.len() - k,
    {
        let kept = match base {
            Base::Nothing => false,
            Base::Chosen => rows[k].chosen,
            Base::Beside => rows[k].beside,
        };
        let within = match drawn {
            Some((a, b)) => (a <= k && k <= b) || (b <= k && k <= a),
            None => false,
        };
        r.push(Row { chosen: kept || within, beside: open && kept });
        k += 1;
    }
    r
}

/// The range of the one place `at`.
fn one(at: Option<usize>) -> (r: Option<(usize, usize)>)
    ensures
        r == spec_one(at),
{
    let place = at?;
    Some((place, place))
}

/// LS-1. The row at `at` alone, or none.
fn alone(now: &Selection, at: Option<usize>) -> (next: Selection)
    ensures
        spec_alone(*now, at, next),
{
    let rows = paint(&now.rows, Base::Nothing, one(at), false);
    assert(now.rows@.len() == now.rows.len());
    assert(rows@ =~= Seq::new(
        now.rows@.len(),
        |k: int| Row { chosen: at == Some(k as usize), beside: false },
    ));
    Selection { rows, cursor: at, start: None, marking: false }
}

/// The rows of `spec_toggled`. Written out in `toggled` itself, the closure
/// is encoded otherwise than in a specification function (`k == at` compares
/// integers there and boxed values here), and the solver takes the two for
/// different ones.
spec fn spec_turned(now: Selection, at: usize) -> Seq<Row> {
    Seq::new(
        now.rows@.len(),
        |k: int| Row { chosen: now.rows@[k].chosen != (k == at), beside: false },
    )
}

/// LS-2. The row at `at` turned over.
fn toggled(now: &Selection, at: usize) -> (next: Selection)
    requires
        at < now.rows@.len(),
    ensures
        spec_toggled(*now, at, next),
{
    let mut rows = paint(&now.rows, Base::Chosen, None, false);
    rows.set(at, Row { chosen: !now.rows[at].chosen, beside: false });
    assert(rows@ =~= spec_turned(*now, at));
    Selection { rows, cursor: Some(at), start: None, marking: true }
}

/// LS-3 to LS-5. A range open from `from` to `to`, beside the rows of
/// `base`.
fn drawn(now: &Selection, from: usize, to: usize, base: Base, marking: bool) -> (next: Selection)
    ensures
        spec_drawn(from, to, spec_kept(base, now.rows@), marking, next),
{
    let rows = paint(&now.rows, base, Some((from, to)), true);
    let ghost beside = spec_kept(base, now.rows@);
    assert(rows@ =~= Seq::new(
        beside.len(),
        |k: int|
            Row { chosen: beside[k] || spec_between(from as int, to as int, k), beside: beside[k] },
    ));
    Selection { rows, cursor: Some(to), start: Some(from), marking }
}

/// The selection with the rows of `base` marked, and with them the row at
/// `also`; no range is open.
fn marked(now: &Selection, base: Base, also: Option<usize>, cursor: Option<usize>) -> (next:
    Selection)
    ensures
        next.rows@ == Seq::new(
            now.rows@.len(),
            |k: int|
                Row {
                    chosen: spec_kept(base, now.rows@)[k] || spec_in(spec_one(also), k),
                    beside: false,
                },
        ),
        next.cursor == cursor,
        next.start is None,
        next.marking,
{
    Selection { rows: paint(&now.rows, base, one(also), false), cursor, start: None, marking: true }
}

/// LS-6 and LS-9. The chosen rows kept as marked ones.
fn settled(now: &Selection) -> (next: Selection)
    ensures
        spec_settled(*now, next),
{
    let next = marked(now, Base::Chosen, None, now.cursor);
    assert(next.rows@ =~= Seq::new(
        now.rows@.len(),
        |k: int| Row { chosen: now.rows@[k].chosen, beside: false },
    ));
    next
}

/// The selection as it is.
fn same(now: &Selection) -> (next: Selection)
    ensures
        spec_same(*now, next),
{
    Selection { rows: now.rows.clone(), cursor: now.cursor, start: now.start, marking: now.marking }
}

/// LS-3. Where a range drawn to `to` starts.
fn range_from(now: &Selection, to: usize) -> (r: usize)
    ensures
        r == spec_from(*now, to),
{
    match (listed(now.start, &now.rows), listed(now.cursor, &now.rows)) {
        (Some(start), _) => start,
        (None, Some(cursor)) => cursor,
        (None, None) => to,
    }
}

/// The selection after an act.
///
/// - LS-1: a click chooses its row alone.
/// - LS-2: a click with `ctrl` adds its row to the chosen ones or takes it
///   off, and changes no other.
/// - LS-3: a click with `shift` chooses the rows from the range's start to
///   its row, and no other.
/// - LS-4: a click with both chooses those rows beside the ones chosen.
/// - LS-5, LS-6: the keys draw an open range, leave marked rows chosen, and
///   otherwise take the choice along.
/// - LS-7: a place that is no row's changes nothing.
/// - LS-8: the function has no precondition and never panics.
/// - LS-9: a new listing takes no row off the chosen ones and adds none.
pub fn after(now: &Selection, act: Act) -> (next: Selection)
    ensures
        spec_after(*now, act, next),
        // LS-8. The answer has the rows it was given, no more and no fewer.
        next.rows@.len() == now.rows@.len(),
        // LS-1, in literal terms.
        act matches Act::Alone(at) ==> at < now.rows@.len() ==> {
            &&& next.cursor == Some(at)
            &&& next.start is None
            &&& forall|k: int|
                0 <= k < next.rows@.len() ==> (#[trigger] next.rows@[k]).chosen == (k == at)
        },
        // LS-2. The row clicked is turned over, and no other.
        act matches Act::Toggle(at) ==> at < now.rows@.len() ==> {
            &&& next.cursor == Some(at)
            &&& next.start is None
            &&& next.rows@[at as int].chosen == !now.rows@[at as int].chosen
            &&& forall|k: int|
                0 <= k < next.rows@.len() && k != at ==> (#[trigger] next.rows@[k]).chosen
                    == now.rows@[k].chosen
        },
        // LS-3 and LS-4. The row clicked is chosen and holds the cursor; with
        // `ctrl` too, no row chosen before is lost.
        act matches Act::To(at) ==> at < now.rows@.len() ==> next.cursor == Some(at)
            && next.start is Some && next.rows@[at as int].chosen,
        act matches Act::AddTo(at) ==> at < now.rows@.len() ==> {
            &&& next.cursor == Some(at)
            &&& next.start is Some
            &&& next.rows@[at as int].chosen
            &&& forall|k: int|
                0 <= k < next.rows@.len() && now.rows@[k].chosen ==> (
                #[trigger] next.rows@[k]).chosen
        },
        // LS-9.
        act matches Act::Relist { .. } ==> forall|k: int|
            0 <= k < next.rows@.len() ==> (#[trigger] next.rows@[k]).chosen == now.rows@[k].chosen,
{
    let len = now.rows.len();
    let cursor = listed(now.cursor, &now.rows);
    let start = listed(now.start, &now.rows);
    match act {
        Act::Alone(at) if at < len => alone(now, Some(at)),
        Act::Toggle(at) if at < len => toggled(now, at),
        Act::To(at) if at < len => drawn(now, range_from(now, at), at, Base::Nothing, false),
        Act::AddTo(at) if at < len => drawn(now, range_from(now, at), at, Base::Chosen, true),
        Act::Move(at) if at < len => match start {
            Some(from) => drawn(now, from, at, Base::Beside, now.marking),
            None => if now.marking && any(&now.rows) {
                Selection { cursor: Some(at), start: None, ..same(now) }
            } else {
                alone(now, Some(at))
            },
        },
        Act::Range => match (start, cursor) {
            (Some(_), _) => if now.marking {
                let next = marked(now, Base::Beside, None, now.cursor);
                assert(next.rows@ =~= Seq::new(
                    now.rows@.len(),
                    |k: int| Row { chosen: now.rows@[k].beside, beside: false },
                ));
                next
            } else {
                alone(now, cursor)
            },
            (None, Some(at)) => {
                let base = if now.marking {
                    Base::Chosen
                } else {
                    Base::Nothing
                };
                drawn(now, at, at, base, now.marking)
            },
            (None, None) => same(now),
        },
        Act::Mark => match (start, cursor) {
            (Some(_), _) => settled(now),
            (None, Some(at)) => if now.marking {
                toggled(now, at)
            } else {
                let next = marked(now, Base::Chosen, Some(at), Some(at));
                assert(next.rows@ =~= Seq::new(
                    now.rows@.len(),
                    |k: int| Row { chosen: now.rows@[k].chosen || k == at, beside: false },
                ));
                next
            },
            (None, None) => same(now),
        },
        Act::Clear => alone(now, cursor),
        Act::All if len > 0 => drawn(now, 0, len - 1, Base::Nothing, false),
        Act::Relist { start_left, sorted } => if start_left || (start.is_some() && (sorted
            || cursor.is_none())) {
            settled(now)
        } else {
            same(now)
        },
        _ => same(now),
    }
}

/// LS-10. Whether the panel follows the newest record: the table is sorted
/// by time, and the newest record's row is the one the cursor is on and the
/// only one chosen, with no range open and nothing marked.
pub closed spec fn spec_follows(now: Selection, by_time: bool, newest: Option<usize>) -> bool {
    &&& by_time
    &&& now.start is None
    &&& !now.marking
    &&& now.cursor == newest
    &&& newest matches Some(at) && at < now.rows@.len() && spec_chosen(now.rows@) == Seq::new(
        now.rows@.len(),
        |k: int| k == at,
    )
}

/// LS-10, read row by row: a row chosen beside the newest one, or the newest
/// one not chosen, ends the following.
proof fn lemma_not_alone(now: Selection, by_time: bool, newest: usize, k: int)
    requires
        0 <= k < now.rows@.len(),
        now.rows@[k].chosen != (k == newest),
    ensures
        !spec_follows(now, by_time, Some(newest)),
{
    let one = Seq::new(now.rows@.len(), |k: int| k == newest);
    assert(spec_chosen(now.rows@)[k] != one[k]);
}

/// Whether the panel goes on to the newest record when one arrives.
///
/// LS-10: exactly while the table is sorted by time and the newest record,
/// whose place is `newest`, is the one row chosen by itself. An open range,
/// a mark, or a selection of none stops it.
pub fn follows(now: &Selection, by_time: bool, newest: Option<usize>) -> (follow: bool)
    ensures
        follow == spec_follows(*now, by_time, newest),
        // LS-10, in literal terms: what stops it.
        !by_time ==> !follow,
        now.start is Some ==> !follow,
        now.marking ==> !follow,
        newest is None ==> !follow,
        follow ==> forall|k: int|
            0 <= k < now.rows@.len() ==> (#[trigger] now.rows@[k]).chosen == (Some(k as usize)
                == newest),
{
    if !by_time || now.start.is_some() || now.marking {
        return false;
    }
    let (Some(cursor), Some(at)) = (now.cursor, newest) else {
        return false;
    };
    if cursor != at || at >= now.rows.len() {
        return false;
    }
    let mut k: usize = 0;
    while k < now.rows.len()
        invariant
            newest == Some(at),
            k <= now.rows@.len(),
            forall|j: int| 0 <= j < k ==> (#[trigger] now.rows@[j]).chosen == (j == at),
        decreases now.rows@.len() - k,
    {
        if now.rows[k].chosen != (k == at) {
            proof {
                lemma_not_alone(*now, by_time, at, k as int);
            }
            return false;
        }
        k += 1;
    }
    assert(spec_chosen(now.rows@) =~= Seq::new(now.rows@.len(), |k: int| k == at));
    true
}

/// LS-11. The row the cursor stands on after a new listing: its own where
/// that is still listed, else the first of the chosen ones, else none.
pub closed spec fn spec_rests(now: Selection, at: Option<usize>) -> bool {
    match (spec_listed(now.cursor, now.rows@), at) {
        (Some(own), _) => at == Some(own),
        (None, Some(at)) => {
            &&& at < now.rows@.len()
            &&& now.rows@[at as int].chosen
            &&& forall|k: int| 0 <= k < at ==> !(#[trigger] now.rows@[k]).chosen
        },
        (None, None) => !spec_any(now.rows@),
    }
}

/// Where the cursor stands once the list was made anew, so that the keys
/// and a screen reader are not left without a row while rows are chosen.
///
/// LS-11: on its own row while that is listed, else on the first chosen row,
/// and nowhere where none is chosen. What is chosen does not change.
pub fn rests(now: &Selection) -> (at: Option<usize>)
    ensures
        spec_rests(*now, at),
        // LS-11, in literal terms.
        at matches Some(place) ==> place < now.rows@.len() && (now.cursor == at
            || now.rows@[place as int].chosen),
        now.cursor matches Some(own) ==> own < now.rows@.len() ==> at == now.cursor,
        at is None ==> forall|k: int|
            0 <= k < now.rows@.len() ==> !(#[trigger] now.rows@[k]).chosen,
{
    let own = listed(now.cursor, &now.rows);
    if own.is_some() {
        return own;
    }
    let mut k: usize = 0;
    while k < now.rows.len()
        invariant
            spec_listed(now.cursor, now.rows@) is None,
            k <= now.rows@.len(),
            forall|j: int| 0 <= j < k ==> !(#[trigger] now.rows@[j]).chosen,
        decreases now.rows@.len() - k,
    {
        if now.rows[k].chosen {
            return Some(k);
        }
        k += 1;
    }
    None
}

/// LS-11 in values: of four rows with those at 1 and 3 chosen, a cursor that
/// is no longer listed goes to 1, the first of them, and one on 2 stays.
pub proof fn lemma_ls11_the_first_left(gone: Selection, there: Selection, at: Option<usize>)
    requires
        gone.rows@.len() == 4,
        !gone.rows@[0].chosen,
        gone.rows@[1].chosen,
        !gone.rows@[2].chosen,
        gone.rows@[3].chosen,
        there.rows@ == gone.rows@,
        there.cursor == Some(2usize),
    ensures
        gone.cursor is None && spec_rests(gone, at) ==> at == Some(1usize),
        gone.cursor == Some(9usize) && spec_rests(gone, at) ==> at == Some(1usize),
        spec_rests(there, at) ==> at == Some(2usize),
{
    assert(gone.rows@[1].chosen);
}

/// What a list of at most four places holds.
proof fn lemma_holds()
    ensures
        forall|places: Seq<int>, k: int|
            places.len() <= 4 ==> (#[trigger] places.contains(k) <==> {
                ||| places.len() > 0 && places[0] == k
                ||| places.len() > 1 && places[1] == k
                ||| places.len() > 2 && places[2] == k
                ||| places.len() > 3 && places[3] == k
            }),
{
}

/// LS-5, LS-6 and LS-9 in the cases the values below leave out. A range that
/// ends leaves the rows beside it where rows were marked, and the cursor's
/// row alone where none was; every row is a range from the first to the
/// last; with marks but nothing chosen a move chooses its row alone; and a
/// new listing ends a range whose cursor's row is gone, and leaves one open
/// that has both its ends under the same sort.
pub proof fn lemma_ls_ranges_end(
    now: Selection,
    at: usize,
    ended: Selection,
    all: Selection,
    moved: Selection,
    listed: Selection,
)
    requires
        0 < now.rows@.len(),
        at < now.rows@.len(),
        spec_after(now, Act::Range, ended),
        spec_after(now, Act::All, all),
        spec_after(now, Act::Move(at), moved),
        spec_after(now, Act::Relist { start_left: false, sorted: false }, listed),
    ensures
        spec_listed(now.start, now.rows@) is Some && now.marking ==> ended.start is None && (forall|
            k: int,
        |
            0 <= k < now.rows@.len() ==> (#[trigger] ended.rows@[k]).chosen == now.rows@[k].beside),
        spec_listed(now.start, now.rows@) is Some && !now.marking ==> ended.start is None && (
        forall|k: int|
            0 <= k < now.rows@.len() ==> (#[trigger] ended.rows@[k]).chosen == (spec_listed(
                now.cursor,
                now.rows@,
            ) == Some(k as usize))),
        all.start == Some(0usize),
        all.cursor == Some((now.rows@.len() - 1) as usize),
        forall|k: int| 0 <= k < now.rows@.len() ==> (#[trigger] all.rows@[k]).chosen,
        now.start is None && !spec_any(now.rows@) ==> forall|k: int|
            0 <= k < now.rows@.len() ==> (#[trigger] moved.rows@[k]).chosen == (k == at),
        spec_listed(now.start, now.rows@) is Some && spec_listed(now.cursor, now.rows@) is None
            ==> listed.start is None,
        spec_listed(now.start, now.rows@) is Some && spec_listed(now.cursor, now.rows@) is Some
            ==> listed.start == now.start,
{
    let len = now.rows.len();
    assert(len == now.rows@.len());
    assert forall|k: int| 0 <= k < now.rows@.len() implies (#[trigger] all.rows@[k]).chosen by {
        assert(spec_none(now.rows@).len() == now.rows@.len());
        assert(spec_between(0, now.rows@.len() - 1, k));
    }
    if now.start is None && !spec_any(now.rows@) {
        assert forall|k: int| 0 <= k < now.rows@.len() implies (#[trigger] moved.rows@[k]).chosen
            == (k == at) by {
            assert(!now.rows@[k].chosen);
            assert((k as usize) as int == k);
        }
    }
}

/// LS-10 in cases, on a table sorted by time whose newest record is at
/// `last`: a click on it follows, and a click on another row, a range opened
/// at it, a mark on it and taking it off do not.
pub proof fn lemma_ls10_what_follows(
    now: Selection,
    last: usize,
    other: usize,
    click: Selection,
    elsewhere: Selection,
    open: Selection,
    marked: Selection,
    off: Selection,
)
    requires
        last < now.rows@.len(),
        other < now.rows@.len(),
        other != last,
        spec_after(now, Act::Alone(last), click),
        spec_after(now, Act::Alone(other), elsewhere),
        spec_after(click, Act::Range, open),
        spec_after(click, Act::Mark, marked),
        spec_after(click, Act::Toggle(last), off),
    ensures
        spec_follows(click, true, Some(last)),
        !spec_follows(click, false, Some(last)),
        !spec_follows(elsewhere, true, Some(last)),
        !spec_follows(open, true, Some(last)),
        !spec_follows(marked, true, Some(last)),
        !spec_follows(off, true, Some(last)),
{
    assert(now.rows@.len() == now.rows.len());
    assert(spec_chosen(click.rows@) =~= Seq::new(now.rows@.len(), |k: int| k == last));
}

/// Seven rows of which those at `places` are chosen, for the statements in
/// values.
pub closed spec fn spec_only_these(places: Seq<int>) -> Seq<bool> {
    Seq::new(7, |k: int| places.contains(k))
}

/// LS-1 to LS-4 as in a file list, on seven rows with the row at 2 clicked
/// first: `ctrl` on 5 gives 2 and 5; `ctrl` on 2 leaves 5 alone; `shift` on
/// 0 then gives 0 to 2, from the row clicked last, and loses 5; with `ctrl`
/// held as well 5 stays; and `shift` on 3 after it draws the range anew from
/// 2, the same start.
pub proof fn lemma_ls_clicks_in_values(
    click: Selection,
    ctrl5: Selection,
    ctrl2: Selection,
    shift0: Selection,
    both0: Selection,
    shift3: Selection,
    before: Selection,
)
    requires
        before.rows@.len() == 7,
        spec_after(before, Act::Alone(2), click),
        spec_after(click, Act::Toggle(5), ctrl5),
        spec_after(ctrl5, Act::Toggle(2), ctrl2),
        spec_after(ctrl2, Act::To(0), shift0),
        spec_after(ctrl2, Act::AddTo(0), both0),
        spec_after(shift0, Act::To(3), shift3),
    ensures
        spec_chosen(click.rows@) =~= spec_only_these(seq![2int]),
        spec_chosen(ctrl5.rows@) =~= spec_only_these(seq![2int, 5]),
        spec_chosen(ctrl2.rows@) =~= spec_only_these(seq![5int]),
        spec_chosen(shift0.rows@) =~= spec_only_these(seq![0int, 1, 2]),
        spec_chosen(both0.rows@) =~= spec_only_these(seq![0int, 1, 2, 5]),
        spec_chosen(shift3.rows@) =~= spec_only_these(seq![2int, 3]),
{
    lemma_holds();
}

/// LS-5 and LS-6 on seven rows, by the keys alone, the cursor on 1: moving
/// takes the choice along; a mark on 1 stays while the cursor moves to 4,
/// which a second mark adds; a range from 4 drawn to 6 and back to 5 holds 4
/// and 5 beside 1; marking then keeps the three without a range; and taking
/// the marks off leaves the cursor's row.
pub proof fn lemma_ls_keys_in_values(
    before: Selection,
    at1: Selection,
    marked: Selection,
    moved: Selection,
    second: Selection,
    open: Selection,
    to6: Selection,
    to5: Selection,
    kept: Selection,
    cleared: Selection,
)
    requires
        before.rows@.len() == 7,
        before.start is None,
        !before.marking,
        spec_after(before, Act::Move(1), at1),
        spec_after(at1, Act::Mark, marked),
        spec_after(marked, Act::Move(4), moved),
        spec_after(moved, Act::Mark, second),
        spec_after(second, Act::Range, open),
        spec_after(open, Act::Move(6), to6),
        spec_after(to6, Act::Move(5), to5),
        spec_after(to5, Act::Mark, kept),
        spec_after(kept, Act::Clear, cleared),
    ensures
        spec_chosen(at1.rows@) =~= spec_only_these(seq![1int]),
        spec_chosen(marked.rows@) =~= spec_only_these(seq![1int]),
        spec_chosen(moved.rows@) =~= spec_only_these(seq![1int]) && moved.cursor == Some(4usize),
        spec_chosen(second.rows@) =~= spec_only_these(seq![1int, 4]),
        spec_chosen(open.rows@) =~= spec_only_these(seq![1int, 4]) && open.start == Some(4usize),
        spec_chosen(to6.rows@) =~= spec_only_these(seq![1int, 4, 5, 6]),
        spec_chosen(to5.rows@) =~= spec_only_these(seq![1int, 4, 5]),
        spec_chosen(kept.rows@) =~= spec_only_these(seq![1int, 4, 5]) && kept.start is None,
        spec_chosen(cleared.rows@) =~= spec_only_these(seq![5int]),
{
    lemma_holds();
    assert(marked.rows@[1].chosen);
}

/// LS-2, as a relation: a second click with `ctrl` on the same row undoes
/// the first.
pub proof fn lemma_ls2_twice_is_nothing(
    now: Selection,
    at: usize,
    once: Selection,
    twice: Selection,
)
    requires
        at < now.rows@.len(),
        spec_after(now, Act::Toggle(at), once),
        spec_after(once, Act::Toggle(at), twice),
    ensures
        spec_chosen(twice.rows@) =~= spec_chosen(now.rows@),
{
}

/// LS-3, as a relation: clicks with `shift` on two rows, one after the
/// other, give what the second gives alone, since both start from one place.
pub proof fn lemma_ls3_a_range_is_drawn_anew(
    now: Selection,
    a: usize,
    b: usize,
    first: Selection,
    second: Selection,
    direct: Selection,
)
    requires
        a < now.rows@.len(),
        b < now.rows@.len(),
        spec_listed(now.start, now.rows@) is Some || spec_listed(now.cursor, now.rows@) is Some,
        spec_after(now, Act::To(a), first),
        spec_after(first, Act::To(b), second),
        spec_after(now, Act::To(b), direct),
    ensures
        second.rows@ =~= direct.rows@,
        second.start == direct.start,
        second.cursor == direct.cursor,
{
}

/// LS-7. A place that is no row's changes nothing.
pub proof fn lemma_ls7_no_row_no_change(now: Selection, at: usize, act: Act, next: Selection)
    requires
        at >= now.rows@.len(),
        act == Act::Alone(at) || act == Act::Toggle(at) || act == Act::To(at) || act == Act::AddTo(
            at,
        ) || act == Act::Move(at),
        spec_after(now, act, next),
    ensures
        next.rows@ == now.rows@,
        next.cursor == now.cursor,
        next.start == now.start,
        next.marking == now.marking,
{
}

/// LS-9 in cases. A listing that no longer has the range's start, or has the
/// rows in another order, ends the range with its rows still chosen, and the
/// next move of the cursor leaves them so.
pub proof fn lemma_ls9_a_range_ends_with_its_rows(
    now: Selection,
    start_left: bool,
    sorted: bool,
    listed: Selection,
    at: usize,
    moved: Selection,
)
    requires
        start_left || (spec_listed(now.start, now.rows@) is Some && sorted),
        spec_any(now.rows@),
        at < now.rows@.len(),
        spec_after(now, Act::Relist { start_left, sorted }, listed),
        spec_after(listed, Act::Move(at), moved),
    ensures
        listed.start is None,
        spec_chosen(listed.rows@) =~= spec_chosen(now.rows@),
        spec_chosen(moved.rows@) =~= spec_chosen(now.rows@),
{
    let k = choose|k: int| 0 <= k < now.rows@.len() && (#[trigger] now.rows@[k]).chosen;
    assert(listed.rows@[k].chosen);
}

} // verus!
