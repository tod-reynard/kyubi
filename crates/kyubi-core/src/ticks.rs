// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Ticks: which things of a list are ticked, after a click, a key or a new
//! listing, and which of them an act takes (D1010); and what one reaction to
//! several messages does to each (D1011).
//!
//! Component 174, properties TC-1 to TC-15, *Ticks*, of
//! [verification.md](../../../docs/verification.md). A thing is named by a
//! number of the caller's, its *key*. The list shows it in one row or in
//! several, as the navigator does with a room in two spaces, so what is
//! ticked is a set of keys, and a range is drawn over rows.
//!
//! The selection, the one row that the keys and a plain click move, is the
//! caller's. [`Ticks::step`] is given its place and answers with where it is
//! afterwards. It is not a tick: moving it leaves the ticks as they are.
//!
//! The log's table keeps a rule of its own, in which the selection is what a
//! copy takes ([`crate::log_select`]).
use std::collections::BTreeSet;
use vstd::prelude::*;

verus! {

/// What the user did. A place is that of a row in the list as it is shown.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The box of the row at this place was clicked, or a key ticks it.
    Tick(usize),
    /// A range is drawn to the row at this place: `shift` and a click, or
    /// `shift` and a key that moves the selection there.
    Draw(usize),
    /// The selection went to the row at this place in any other way, a menu
    /// opened there with the pointer included.
    Move(usize),
    /// The box or the key that ticks all.
    All,
    /// The button or the key that takes every tick off.
    Clear,
}

/// What a menu was opened with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MenuBy {
    /// The pointer, on a row.
    Pointer,
    /// A key, on the selected row.
    Key,
}

/// Whom an act is about.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    /// Whatever is ticked.
    Ticked,
    /// The selected row alone: nothing is ticked, or a menu was opened with the
    /// pointer on a row that is not.
    Selected,
    /// Nobody: nothing is selected either, or whatever was ticked has left
    /// the list and the user has not chosen again.
    Nobody,
}

/// How the box that ticks all is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AllBox {
    /// No row shown is ticked.
    Empty,
    /// Some are, and some are not.
    Partial,
    /// Every row shown is ticked, and there is one.
    Full,
}

/// What the bar at the foot of the list says.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    /// How many things are ticked, each counted once.
    pub ticked: usize,
    /// How many of these stand in no row shown.
    pub hidden: usize,
    /// The box that ticks all.
    pub all: AllBox,
}

/// The range that is open: the next [`Step::Draw`] draws it anew.
struct Range {
    /// The place it starts at.
    start: usize,
    /// Whether it takes ticks off, instead of ticking.
    off: bool,
    /// What was ticked when it was started.
    beside: BTreeSet<u64>,
}

/// The ticks of one list.
pub struct Ticks {
    /// The keys that are ticked.
    ticked: BTreeSet<u64>,
    /// The open range, if there is one.
    range: Option<Range>,
    /// Whether everything ticked has left the list since the user last chose.
    lost: bool,
}

/// An open range, as the specification reads it.
#[verifier::ext_equal]
pub ghost struct RangeModel {
    /// The place it starts at.
    pub start: usize,
    /// Whether it takes ticks off, instead of ticking.
    pub off: bool,
    /// What was ticked when it was started.
    pub beside: Set<u64>,
}

/// [`Ticks`], as the specification reads them.
#[verifier::ext_equal]
pub ghost struct TicksModel {
    /// The keys that are ticked.
    pub ticked: Set<u64>,
    /// The open range, if there is one.
    pub range: Option<RangeModel>,
    /// Whether everything ticked has left the list since the user last chose.
    pub lost: bool,
}

/// TC-10. A place, where a list of `len` rows has a row at it.
pub closed spec fn spec_listed(place: Option<usize>, len: nat) -> Option<usize> {
    match place {
        Some(at) if at < len => Some(at),
        _ => None,
    }
}

/// TC-2. The keys of the rows from `a` to `b`, both included, whichever of
/// the two is the lower.
pub closed spec fn spec_stretch(rows: Seq<u64>, a: usize, b: usize) -> Set<u64> {
    if a <= b {
        rows.subrange(a as int, b + 1).to_set()
    } else {
        rows.subrange(b as int, a + 1).to_set()
    }
}

/// TC-3. The range that a draw to `to` draws: the open one, or else a new one
/// that ticks, from the selection or, without one, from `to` itself.
pub closed spec fn spec_drawn(
    now: TicksModel,
    rows: Seq<u64>,
    selection: Option<usize>,
    to: usize,
) -> RangeModel {
    match now.range {
        Some(open) if open.start < rows.len() => open,
        _ => RangeModel {
            start: match spec_listed(selection, rows.len()) {
                Some(at) => at,
                None => to,
            },
            off: false,
            beside: now.ticked,
        },
    }
}

/// TC-2. What is ticked with `range` drawn to `to`, where `ticked` was: of the
/// things that have a row, what the range says, and of the others what it was.
pub closed spec fn spec_with(ticked: Set<u64>, range: RangeModel, rows: Seq<u64>, to: usize) -> Set<
    u64,
> {
    let drawn = if range.off {
        range.beside.difference(spec_stretch(rows, range.start, to))
    } else {
        range.beside.union(spec_stretch(rows, range.start, to))
    };
    drawn.intersect(rows.to_set()).union(ticked.difference(rows.to_set()))
}

/// TC-1 to TC-6. The ticks after a step, and the place of the selection.
pub closed spec fn spec_step(
    now: TicksModel,
    rows: Seq<u64>,
    selection: Option<usize>,
    step: Step,
) -> (TicksModel, Option<usize>) {
    match step {
        Step::Tick(at) if at < rows.len() => {
            let key = rows[at as int];
            let ticked = if now.ticked.contains(key) {
                now.ticked.remove(key)
            } else {
                now.ticked.insert(key)
            };
            let off = now.ticked.contains(key) && !ticked.disjoint(rows.to_set());
            let range = Some(RangeModel { start: at, off, beside: ticked });
            (TicksModel { ticked, range, lost: false }, Some(at))
        },
        Step::Draw(to) if to < rows.len() => {
            let range = spec_drawn(now, rows, selection, to);
            (
                TicksModel {
                    ticked: spec_with(now.ticked, range, rows, to),
                    range: Some(range),
                    lost: false,
                },
                Some(to),
            )
        },
        Step::Move(at) if at < rows.len() => (
            TicksModel { ticked: now.ticked, range: None, lost: false },
            Some(at),
        ),
        Step::All if rows.len() > 0 => {
            let shown = rows.to_set();
            let ticked = if shown.subset_of(now.ticked) {
                now.ticked.difference(shown)
            } else {
                now.ticked.union(shown)
            };
            (TicksModel { ticked, range: None, lost: false }, selection)
        },
        Step::Clear => (TicksModel { ticked: Set::empty(), range: None, lost: false }, selection),
        // A place that is no row's, and every row of a list of none.
        _ => (now, selection),
    }
}

/// TC-8 and TC-9. The ticks once the list was made anew, with `still` the
/// keys that exist and `start` the place where the range's start is now.
pub closed spec fn spec_relisted(
    now: TicksModel,
    still: Seq<u64>,
    start: Option<usize>,
) -> TicksModel {
    let ticked = now.ticked.intersect(still.to_set());
    TicksModel {
        ticked,
        range: match (now.range, start) {
            (Some(open), Some(start)) => Some(
                RangeModel { start, off: open.off, beside: open.beside.intersect(still.to_set()) },
            ),
            _ => None,
        },
        lost: ticked.is_empty() && (now.lost || !now.ticked.is_empty()),
    }
}

/// TC-11. Whom an act is about.
pub closed spec fn spec_takes(now: TicksModel, rows: Seq<u64>, selection: Option<usize>) -> Takes {
    if !now.ticked.is_empty() {
        Takes::Ticked
    } else if now.lost || spec_listed(selection, rows.len()) is None {
        Takes::Nobody
    } else {
        Takes::Selected
    }
}

/// TC-7. What a menu on the row at `at` is about.
pub closed spec fn spec_menu(now: TicksModel, rows: Seq<u64>, at: usize, by: MenuBy) -> Takes {
    match by {
        MenuBy::Pointer => if at >= rows.len() {
            Takes::Nobody
        } else if now.ticked.contains(rows[at as int]) {
            Takes::Ticked
        } else {
            Takes::Selected
        },
        MenuBy::Key => spec_takes(now, rows, Some(at)),
    }
}

/// TC-12. The keys of `list` that `wanted` holds, in the order of the list,
/// each once.
pub closed spec fn spec_each_once(list: Seq<u64>, wanted: Set<u64>) -> Seq<u64>
    decreases list.len(),
{
    if list.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_each_once(list.drop_last(), wanted);
        if wanted.contains(list.last()) && !before.contains(list.last()) {
            before.push(list.last())
        } else {
            before
        }
    }
}

/// TC-12. The keys an act takes: those ticked that are shown, then those that
/// are not, or the selected row's.
pub closed spec fn spec_taken(
    now: TicksModel,
    rows: Seq<u64>,
    selection: Option<usize>,
    all: Seq<u64>,
) -> Seq<u64> {
    match spec_takes(now, rows, selection) {
        Takes::Ticked => spec_each_once(rows, now.ticked) + spec_each_once(
            all,
            now.ticked.difference(rows.to_set()),
        ),
        Takes::Selected => match selection {
            Some(at) => seq![rows[at as int]],
            None => Seq::empty(),
        },
        Takes::Nobody => Seq::empty(),
    }
}

/// TC-12, in other words. Whether `key` stands in `list` before the place `b`.
pub open spec fn spec_stands_before(list: Seq<u64>, key: u64, b: int) -> bool {
    exists|a: int| 0 <= a < b && #[trigger] list[a] == key
}

/// TC-13. How the box that ticks all is drawn.
pub closed spec fn spec_all_box(ticked: Set<u64>, rows: Seq<u64>) -> AllBox {
    if ticked.disjoint(rows.to_set()) {
        AllBox::Empty
    } else if rows.to_set().subset_of(ticked) {
        AllBox::Full
    } else {
        AllBox::Partial
    }
}

/// A key among the rows stands at a place of theirs.
broadcast proof fn lemma_shown(rows: Seq<u64>, key: u64)
    ensures
        #[trigger] rows.to_set().contains(key) <==> exists|k: int|
            0 <= k < rows.len() && #[trigger] rows[k] == key,
        rows.contains(key) <==> exists|k: int| 0 <= k < rows.len() && #[trigger] rows[k] == key,
{
    broadcast use vstd::seq_lib::group_to_multiset_ensures;

}

/// A key in a stretch stands at a place between its ends.
broadcast proof fn lemma_stretch(rows: Seq<u64>, a: usize, b: usize, key: u64)
    requires
        a < rows.len(),
        b < rows.len(),
    ensures
        #[trigger] spec_stretch(rows, a, b).contains(key) <==> exists|k: int|
            (a <= k <= b || b <= k <= a) && #[trigger] rows[k] == key,
{
    let (lo, hi) = if a <= b {
        (a as int, b + 1)
    } else {
        (b as int, a + 1)
    };
    let cut = rows.subrange(lo, hi);
    if cut.to_set().contains(key) {
        let j = choose|j: int| 0 <= j < cut.len() && cut[j] == key;
        assert(rows[lo + j] == key);
    }
    if exists|k: int| (a <= k <= b || b <= k <= a) && #[trigger] rows[k] == key {
        let k = choose|k: int| (a <= k <= b || b <= k <= a) && #[trigger] rows[k] == key;
        assert(cut[k - lo] == key);
        assert(cut.contains(key));
    }
}

/// Unfolds [`spec_each_once`] over a literal, which `seq!` builds by pushes.
broadcast proof fn lemma_once_push(list: Seq<u64>, x: u64, wanted: Set<u64>)
    ensures
        #[trigger] spec_each_once(list.push(x), wanted) == {
            let before = spec_each_once(list, wanted);
            if wanted.contains(x) && !before.contains(x) {
                before.push(x)
            } else {
                before
            }
        },
{
    assert(list.push(x).drop_last() =~= list);
}

broadcast proof fn lemma_once_none(wanted: Set<u64>)
    ensures
        #[trigger] spec_each_once(Seq::<u64>::empty(), wanted) == Seq::<u64>::empty(),
{
}

/// What a push adds, for the keys taken so far.
broadcast proof fn lemma_push_has(list: Seq<u64>, x: u64, key: u64)
    ensures
        #[trigger] list.push(x).contains(key) <==> list.contains(key) || key == x,
{
    if list.contains(key) {
        let k = choose|k: int| 0 <= k < list.len() && list[k] == key;
        assert(list.push(x)[k] == key);
    }
    assert(list.push(x)[list.len() as int] == x);
    if list.push(x).contains(key) {
        let k = choose|k: int| 0 <= k < list.push(x).len() && list.push(x)[k] == key;
        if k < list.len() {
            assert(list[k] == key);
        }
    }
}

/// TC-12. One more place of the list.
proof fn lemma_once(list: Seq<u64>, wanted: Set<u64>)
    ensures
        spec_each_once(list, wanted).no_duplicates(),
        forall|key: u64| #[trigger]
            spec_each_once(list, wanted).contains(key) <==> wanted.contains(key) && list.contains(
                key,
            ),
        forall|i: int, j: int, b: int|
            #![trigger spec_each_once(list, wanted)[i], spec_each_once(list, wanted)[j], list[b]]
            0 <= i < j < spec_each_once(list, wanted).len() && 0 <= b < list.len() && list[b]
                == spec_each_once(list, wanted)[j] ==> spec_stands_before(
                list,
                spec_each_once(list, wanted)[i],
                b,
            ),
    decreases list.len(),
{
    if list.len() > 0 {
        let short = list.drop_last();
        let last = list.last();
        lemma_once(short, wanted);
        let before = spec_each_once(short, wanted);
        let r = spec_each_once(list, wanted);
        assert forall|key: u64| list.contains(key) <==> short.contains(key) || key == last by {
            if list.contains(key) {
                let k = choose|k: int| 0 <= k < list.len() && list[k] == key;
                if k < list.len() - 1 {
                    assert(short[k] == key);
                }
            }
            if short.contains(key) {
                let k = choose|k: int| 0 <= k < short.len() && short[k] == key;
                assert(list[k] == key);
            }
            assert(list[list.len() - 1] == last);
        }
        assert forall|key: u64| #[trigger]
            r.contains(key) <==> wanted.contains(key) && list.contains(key) by {
            if r != before {
                assert(r[r.len() - 1] == last);
                assert(r =~= before.push(last));
                if before.contains(key) {
                    let k = choose|k: int| 0 <= k < before.len() && before[k] == key;
                    assert(r[k] == key);
                }
                if r.contains(key) {
                    let k = choose|k: int| 0 <= k < r.len() && r[k] == key;
                    if k < before.len() {
                        assert(before[k] == key);
                    }
                }
            }
        }
        assert forall|i: int, j: int, b: int|
            #![trigger r[i], r[j], list[b]]
            0 <= i < j < r.len() && 0 <= b < list.len() && list[b]
                == r[j] implies spec_stands_before(list, r[i], b) by {
            assert(r[i] == before[i]);
            assert(before.contains(before[i]));
            if b < short.len() {
                assert(short[b] == list[b]);
                assert(short.contains(list[b]));
                assert(before.contains(r[j]));
                if j == before.len() {
                    assert(r[j] == last);
                }
                assert(before[j] == short[b]);
                assert(spec_stands_before(short, before[i], b));
                let a = choose|a: int| 0 <= a < b && #[trigger] short[a] == before[i];
                assert(list[a] == r[i]);
            } else {
                assert(short.contains(before[i]));
                let a = choose|a: int| 0 <= a < short.len() && short[a] == before[i];
                assert(list[a] == r[i]);
            }
        }
    }
}

/// TC-12. The keys of an act on what is ticked: those of the rows, then those of
/// `all` that no row shows.
proof fn lemma_taken(rows: Seq<u64>, ticked: Set<u64>, all: Seq<u64>)
    ensures
        ({
            let keys = spec_each_once(rows, ticked) + spec_each_once(
                all,
                ticked.difference(rows.to_set()),
            );
            &&& keys.no_duplicates()
            &&& forall|key: u64| #[trigger]
                keys.contains(key) <==> ticked.contains(key) && (rows.contains(key) || all.contains(
                    key,
                ))
            &&& forall|i: int, j: int, b: int|
                #![trigger keys[i], keys[j], (rows + all)[b]]
                0 <= i < j < keys.len() && 0 <= b < rows.len() + all.len() && (rows + all)[b]
                    == keys[j] ==> spec_stands_before(rows + all, keys[i], b)
        }),
{
    broadcast use lemma_shown;

    let behind = ticked.difference(rows.to_set());
    let first = spec_each_once(rows, ticked);
    let second = spec_each_once(all, behind);
    let keys = first + second;
    lemma_once(rows, ticked);
    lemma_once(all, behind);
    assert forall|key: u64| #[trigger]
        keys.contains(key) <==> first.contains(key) || second.contains(key) by {
        if first.contains(key) {
            assert(keys[first.index_of(key)] == key);
        }
        if second.contains(key) {
            assert(keys[first.len() + second.index_of(key)] == key);
        }
    }
    assert forall|i: int, j: int| 0 <= i < j < keys.len() implies keys[i] != keys[j] by {
        if i < first.len() && j >= first.len() {
            assert(first.contains(first[i]));
            assert(second.contains(second[j - first.len()]));
        }
    }
    assert forall|i: int, j: int, b: int|
        #![trigger keys[i], keys[j], (rows + all)[b]]
        0 <= i < j < keys.len() && 0 <= b < rows.len() + all.len() && (rows + all)[b]
            == keys[j] implies spec_stands_before(rows + all, keys[i], b) by {
        if j < first.len() {
            assert(first.contains(first[j]));
            if b < rows.len() {
                assert(rows[b] == first[j]);
                assert(spec_stands_before(rows, first[i], b));
                let a = choose|a: int| 0 <= a < b && #[trigger] rows[a] == first[i];
                assert((rows + all)[a] == keys[i]);
            } else {
                assert(first.contains(first[i]));
                let a = choose|a: int| 0 <= a < rows.len() && #[trigger] rows[a] == first[i];
                assert((rows + all)[a] == keys[i]);
            }
        } else {
            let y = j - first.len();
            assert(second.contains(second[y]));
            if b < rows.len() {
                assert(rows.contains(rows[b]));
            }
            if i < first.len() {
                assert(first.contains(first[i]));
                let a = choose|a: int| 0 <= a < rows.len() && #[trigger] rows[a] == first[i];
                assert((rows + all)[a] == keys[i]);
            } else {
                let x = i - first.len();
                assert(all[b - rows.len()] == second[y]);
                assert(spec_stands_before(all, second[x], b - rows.len()));
                let a = choose|a: int| 0 <= a < b - rows.len() && #[trigger] all[a] == second[x];
                assert((rows + all)[rows.len() + a] == keys[i]);
            }
        }
    }
}

/// A set is empty where it holds nothing.
proof fn lemma_none(of: Set<u64>)
    ensures
        of.is_empty() <==> forall|key: u64| !of.contains(key),
        of.len() == 0 <==> of.is_empty(),
{
    if forall|key: u64| !of.contains(key) {
        assert(of =~= Set::empty());
    }
}

/// Two sets are disjoint where they share nothing.
proof fn lemma_apart(a: Set<u64>, b: Set<u64>)
    ensures
        a.disjoint(b) <==> a.intersect(b).is_empty(),
{
    lemma_none(a.intersect(b));
    if a.disjoint(b) {
        assert forall|key: u64| !a.intersect(b).contains(key) by {}
    } else {
        let key = choose|key: u64| a.contains(key) && b.contains(key);
        assert(a.intersect(b).contains(key));
    }
}

/// Turns every thing of `list`: takes its tick off, or ticks it.
fn turn(ticked: &mut BTreeSet<u64>, list: &[u64], off: bool)
    requires
        vstd::std_specs::btree::btree_set_wf(old(ticked)),
    ensures
        vstd::std_specs::btree::btree_set_wf(final(ticked)),
        final(ticked)@ == if off {
            old(ticked)@.difference(list@.to_set())
        } else {
            old(ticked)@.union(list@.to_set())
        },
{
    broadcast use lemma_shown;

    let ghost start = ticked@;
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            vstd::std_specs::btree::btree_set_wf(ticked),
            forall|key: u64| #[trigger]
                ticked@.contains(key) <==> if exists|k: int|
                    0 <= k < at && #[trigger] list@[k] == key {
                    !off
                } else {
                    start.contains(key)
                },
        decreases list@.len() - at,
    {
        if off {
            ticked.remove(&list[at]);
        } else {
            ticked.insert(list[at]);
        }
        at += 1;
    }
}

/// The things of `list` that are in `wanted`.
fn both(list: &[u64], wanted: &BTreeSet<u64>) -> (r: BTreeSet<u64>)
    requires
        vstd::std_specs::btree::btree_set_wf(wanted),
    ensures
        vstd::std_specs::btree::btree_set_wf(&r),
        r@ == wanted@.intersect(list@.to_set()),
{
    broadcast use lemma_shown;

    let mut r: BTreeSet<u64> = BTreeSet::new();
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            vstd::std_specs::btree::btree_set_wf(wanted),
            vstd::std_specs::btree::btree_set_wf(&r),
            forall|key: u64| #[trigger]
                r@.contains(key) <==> wanted@.contains(key) && exists|k: int|
                    0 <= k < at && #[trigger] list@[k] == key,
        decreases list@.len() - at,
    {
        if wanted.contains(&list[at]) {
            r.insert(list[at]);
        }
        at += 1;
    }
    r
}

/// Whether every thing of `list` is in `wanted`.
fn all_in(list: &[u64], wanted: &BTreeSet<u64>) -> (r: bool)
    requires
        vstd::std_specs::btree::btree_set_wf(wanted),
    ensures
        r == list@.to_set().subset_of(wanted@),
        r <==> forall|k: int| 0 <= k < list@.len() ==> wanted@.contains(#[trigger] list@[k]),
{
    broadcast use lemma_shown;

    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            vstd::std_specs::btree::btree_set_wf(wanted),
            forall|k: int| 0 <= k < at ==> wanted@.contains(#[trigger] list@[k]),
        decreases list@.len() - at,
    {
        if !wanted.contains(&list[at]) {
            assert(list@.to_set().contains(list@[at as int]));
            return false;
        }
        at += 1;
    }
    true
}

/// TC-2. What is ticked with a range drawn: `drawn` for the things that have a
/// row, and what it was for the others.
fn settle(ticked: &mut BTreeSet<u64>, rows: &[u64], drawn: &BTreeSet<u64>)
    requires
        vstd::std_specs::btree::btree_set_wf(old(ticked)),
        vstd::std_specs::btree::btree_set_wf(drawn),
    ensures
        vstd::std_specs::btree::btree_set_wf(final(ticked)),
        final(ticked)@ == drawn@.intersect(rows@.to_set()).union(
            old(ticked)@.difference(rows@.to_set()),
        ),
{
    broadcast use lemma_shown;

    let ghost start = ticked@;
    let mut at: usize = 0;
    while at < rows.len()
        invariant
            at <= rows@.len(),
            vstd::std_specs::btree::btree_set_wf(ticked),
            vstd::std_specs::btree::btree_set_wf(drawn),
            forall|key: u64| #[trigger]
                ticked@.contains(key) <==> if exists|k: int|
                    0 <= k < at && #[trigger] rows@[k] == key {
                    drawn@.contains(key)
                } else {
                    start.contains(key)
                },
        decreases rows@.len() - at,
    {
        if drawn.contains(&rows[at]) {
            ticked.insert(rows[at]);
        } else {
            ticked.remove(&rows[at]);
        }
        at += 1;
    }
}

/// TC-12. The keys of `list` that are in `wanted` and not in `but`, each once.
fn once(list: &[u64], wanted: &BTreeSet<u64>, but: &BTreeSet<u64>) -> (r: Vec<u64>)
    requires
        vstd::std_specs::btree::btree_set_wf(wanted),
        vstd::std_specs::btree::btree_set_wf(but),
    ensures
        r@ == spec_each_once(list@, wanted@.difference(but@)),
{
    let ghost take = wanted@.difference(but@);
    let mut r: Vec<u64> = Vec::new();
    let mut seen: BTreeSet<u64> = BTreeSet::new();
    let mut at: usize = 0;
    assert(list@.take(0) =~= Seq::empty());
    while at < list.len()
        invariant
            at <= list@.len(),
            take == wanted@.difference(but@),
            vstd::std_specs::btree::btree_set_wf(wanted),
            vstd::std_specs::btree::btree_set_wf(but),
            vstd::std_specs::btree::btree_set_wf(&seen),
            r@ == spec_each_once(list@.take(at as int), take),
            forall|key: u64| #[trigger] seen@.contains(key) <==> r@.contains(key),
        decreases list@.len() - at,
    {
        let key = list[at];
        assert(list@.take(at + 1).drop_last() =~= list@.take(at as int));
        if wanted.contains(&key) && !but.contains(&key) && seen.insert(key) {
            proof {
                broadcast use lemma_push_has;

            }
            r.push(key);
        }
        at += 1;
    }
    assert(list@.take(list@.len() as int) =~= list@);
    r
}

impl View for Range {
    type V = RangeModel;

    closed spec fn view(&self) -> RangeModel {
        RangeModel { start: self.start, off: self.off, beside: self.beside@ }
    }
}

impl View for Ticks {
    type V = TicksModel;

    closed spec fn view(&self) -> TicksModel {
        TicksModel {
            ticked: self.ticked@,
            range: match self.range {
                Some(range) => Some(range@),
                None => None,
            },
            lost: self.lost,
        }
    }
}

impl Default for Ticks {
    fn default() -> (r: Ticks)
        ensures
            r@.ticked == Set::<u64>::empty(),
            r@.range is None,
            !r@.lost,
    {
        Ticks::new()
    }
}

impl Ticks {
    /// TC-9. What is said to be lost is not ticked. And the sets are as the
    /// standard library keeps them.
    #[verifier::type_invariant]
    closed spec fn inv(&self) -> bool {
        &&& self.lost ==> self.ticked@.is_empty()
        &&& vstd::std_specs::btree::btree_set_wf(&self.ticked)
        &&& self.range matches Some(range) ==> vstd::std_specs::btree::btree_set_wf(&range.beside)
    }

    /// Nothing is ticked, no range is open and nothing was lost.
    pub fn new() -> (r: Ticks)
        ensures
            r@.ticked == Set::<u64>::empty(),
            r@.range is None,
            !r@.lost,
    {
        Ticks { ticked: BTreeSet::new(), range: None, lost: false }
    }

    /// Whether the thing with this key is ticked, in whichever row it stands
    /// (TC-1).
    pub fn is_ticked(&self, key: u64) -> (r: bool)
        ensures
            r == self@.ticked.contains(key),
    {
        proof {
            use_type_invariant(self);
        }
        self.ticked.contains(&key)
    }

    /// Whether anything is ticked, shown or not: every row then shows its box.
    pub fn any(&self) -> (r: bool)
        ensures
            r <==> exists|key: u64| self@.ticked.contains(key),
    {
        proof {
            lemma_none(self@.ticked);
            assert(self@.ticked == self.ticked@);
        }
        !self.ticked.is_empty()
    }

    /// Whether everything ticked has left the list since the user last chose
    /// (TC-9).
    pub fn is_lost(&self) -> (r: bool)
        ensures
            r == self@.lost,
            r ==> forall|key: u64| !self@.ticked.contains(key),
    {
        proof {
            use_type_invariant(self);
        }
        self.lost
    }

    /// The place where the open range starts, for [`Ticks::relist`].
    pub fn range_start(&self) -> (r: Option<usize>)
        ensures
            r is Some <==> self@.range is Some,
            r matches Some(at) ==> self@.range matches Some(range) && range.start == at,
    {
        if let Some(range) = &self.range {
            return Some(range.start);
        }
        None
    }

    /// What the user did, to the list whose rows have the keys `rows`, with
    /// the selection at `selection`. Answers with the place of the selection
    /// afterwards.
    ///
    /// - TC-1: a tick turns its thing over, in every row of it, and no other.
    /// - TC-2, TC-3: a range ticks its rows, or takes their ticks off, beside
    ///   what was ticked when it was started, and leaves what has no row now.
    /// - TC-4: a move of the selection leaves the ticks and ends the range.
    /// - TC-5: *all* ticks every row shown, or takes these ticks off where
    ///   each has one, and leaves what is not shown.
    /// - TC-6: *clear* leaves nothing ticked.
    /// - TC-9: nothing counts as lost any more.
    /// - TC-10: a place that is no row's changes nothing.
    /// - TC-14: the function has no precondition and never panics.
    pub fn step(&mut self, rows: &[u64], selection: Option<usize>, step: Step) -> (next: Option<
        usize,
    >)
        ensures
            final(self)@ == spec_step(old(self)@, rows@, selection, step).0,
            next == spec_step(old(self)@, rows@, selection, step).1,
            // TC-1, in literal terms.
            step matches Step::Tick(at) ==> at < rows@.len() ==> {
                let key = rows@[at as int];
                &&& next == Some(at)
                &&& final(self)@.ticked.contains(key) == !old(self)@.ticked.contains(key)
                &&& forall|other: u64|
                    other != key ==> (#[trigger] final(self)@.ticked.contains(other) == old(
                        self,
                    )@.ticked.contains(other))
                &&& final(self)@.range matches Some(range) && range.start == at && range.beside
                    == final(self)@.ticked
            },
            // TC-3. The range that a tick starts takes ticks off where the tick
            // was taken off and another row shown still has one.
            step matches Step::Tick(at) ==> at < rows@.len() ==> {
                &&& final(self)@.range matches Some(range) && (range.off <==> old(
                    self,
                )@.ticked.contains(rows@[at as int]) && exists|k: int|
                    0 <= k < rows@.len() && #[trigger] rows@[k] != rows@[at as int] && old(
                        self,
                    )@.ticked.contains(rows@[k]))
            },
            // TC-2. With the range drawn, each of its rows is ticked, or none
            // is; every other thing that has a row is as it was beside the
            // range, and whatever has none is as it was before this step.
            step matches Step::Draw(to) ==> to < rows@.len() ==> {
                &&& next == Some(to)
                &&& final(self)@.range matches Some(range) && {
                    &&& range.start < rows@.len()
                    &&& forall|k: int|
                        0 <= k < rows@.len() && (range.start <= k <= to || to <= k <= range.start)
                            ==> final(self)@.ticked.contains(#[trigger] rows@[k]) == !range.off
                    &&& forall|key: u64|
                        rows@.contains(key) && (forall|k: int|
                            0 <= k < rows@.len() && #[trigger] rows@[k] == key ==> !(range.start
                                <= k <= to || to <= k <= range.start)) ==> (
                        #[trigger] final(self)@.ticked.contains(key)) == range.beside.contains(key)
                }
            },
            step is Draw ==> forall|key: u64|
                !rows@.contains(key) ==> (#[trigger] final(self)@.ticked.contains(key) == old(
                    self,
                )@.ticked.contains(key)),
            // TC-3. Which range it is.
            step matches Step::Draw(to) ==> to < rows@.len() ==> {
                &&& old(self)@.range matches Some(open) ==> open.start < rows@.len()
                    ==> final(self)@.range == Some(open)
                &&& old(self)@.range is None ==> (final(self)@.range matches Some(range)
                    && !range.off && range.beside == old(self)@.ticked && range.start == (
                if selection is Some && selection->0 < rows@.len() {
                    selection->0
                } else {
                    to
                }))
            },
            // TC-4, in literal terms.
            step matches Step::Move(at) ==> at < rows@.len() ==> next == Some(at)
                && final(self)@.ticked == old(self)@.ticked && final(self)@.range is None,
            // TC-5, in literal terms.
            step is All ==> next == selection,
            step is All ==> forall|key: u64|
                !rows@.contains(key) ==> (#[trigger] final(self)@.ticked.contains(key) == old(
                    self,
                )@.ticked.contains(key)),
            step is All && (exists|k: int|
                0 <= k < rows@.len() && !old(self)@.ticked.contains(#[trigger] rows@[k]))
                ==> forall|k: int|
                0 <= k < rows@.len() ==> final(self)@.ticked.contains(#[trigger] rows@[k]),
            step is All && (forall|k: int|
                0 <= k < rows@.len() ==> old(self)@.ticked.contains(#[trigger] rows@[k]))
                ==> forall|k: int|
                0 <= k < rows@.len() ==> !final(self)@.ticked.contains(#[trigger] rows@[k]),
            step is All && rows@.len() > 0 ==> final(self)@.range is None,
            // TC-6, in literal terms.
            step is Clear ==> next == selection && final(self)@.range is None && !final(self)@.lost
                && forall|key: u64| !(#[trigger] final(self)@.ticked.contains(key)),
            // TC-9. What was lost is over, but for a step that changed nothing.
            final(self)@.lost ==> final(self)@ == old(self)@ && next == selection,
            // TC-10, in literal terms.
            match step {
                Step::Tick(at) | Step::Draw(at) | Step::Move(at) => at >= rows@.len(),
                Step::All => rows@.len() == 0,
                Step::Clear => false,
            } ==> final(self)@ == old(self)@ && next == selection,
    {
        broadcast use lemma_shown;

        proof {
            use_type_invariant(&*self);
        }
        let ghost before = self@;
        let mut now = Ticks::new();
        core::mem::swap(&mut now, self);
        let mut ticked = now.ticked;
        let range = now.range;
        let lost = now.lost;
        match step {
            Step::Tick(at) if at < rows.len() => {
                let key = rows[at];
                let was = ticked.contains(&key);
                if was {
                    ticked.remove(&key);
                } else {
                    ticked.insert(key);
                }
                let left = both(rows, &ticked);
                proof {
                    lemma_none(left@);
                }
                let off = was && !left.is_empty();
                let beside = ticked.clone();
                *self =
                Ticks { ticked, range: Some(Range { start: at, off, beside }), lost: false };
                proof {
                    let then = spec_step(before, rows@, selection, step).0;
                    lemma_apart(self.ticked@, rows@.to_set());
                    assert(self@.ticked =~= then.ticked);
                    if off {
                        let other = choose|other: u64| left@.contains(other);
                        let k = choose|k: int| 0 <= k < rows@.len() && rows@[k] == other;
                        assert(rows@[k] != key && before.ticked.contains(rows@[k]));
                    } else if was {
                        assert forall|k: int|
                            0 <= k < rows@.len() && #[trigger] rows@[k]
                                != key implies !before.ticked.contains(rows@[k]) by {
                            assert(!left@.contains(rows@[k]));
                            assert(rows@.to_set().contains(rows@[k]));
                        }
                    }
                }
                Some(at)
            },
            Step::Draw(to) if to < rows.len() => {
                broadcast use lemma_stretch;

                let range = match range {
                    Some(open) if open.start < rows.len() => open,
                    _ => Range {
                        start: match selection {
                            Some(at) if at < rows.len() => at,
                            _ => to,
                        },
                        off: false,
                        beside: ticked.clone(),
                    },
                };
                let (low, high) = if range.start <= to {
                    (range.start, to)
                } else {
                    (to, range.start)
                };
                let mut drawn = range.beside.clone();
                turn(&mut drawn, vstd::slice::slice_subrange(rows, low, high + 1), range.off);
                settle(&mut ticked, rows, &drawn);
                *self = Ticks { ticked, range: Some(range), lost: false };
                proof {
                    let then = spec_step(before, rows@, selection, step).0;
                    assert(self@.range == then.range);
                    assert(self@.ticked =~= then.ticked);
                }
                Some(to)
            },
            Step::Move(at) if at < rows.len() => {
                *self = Ticks { ticked, range: None, lost: false };
                Some(at)
            },
            Step::All if !rows.is_empty() => {
                let off = all_in(rows, &ticked);
                turn(&mut ticked, rows, off);
                *self = Ticks { ticked, range: None, lost: false };
                selection
            },
            // The ticks are empty since they were taken out above.
            Step::Clear => selection,
            _ => {
                *self = Ticks { ticked, range, lost };
                selection
            },
        }
    }

    /// The list was made anew: `still` has the keys of all that exists, shown
    /// or not, in any order, and `start` is the place of the row where the
    /// open range starts ([`Ticks::range_start`]), or none if it is not shown
    /// any more.
    ///
    /// - TC-8: what is gone is ticked no more, and nothing else changes; the
    ///   range ends with the row it starts at.
    /// - TC-9: the ticks are lost when something was ticked and nothing is.
    /// - TC-14: the function has no precondition and never panics.
    pub fn relist(&mut self, still: &[u64], start: Option<usize>)
        ensures
            final(self)@ == spec_relisted(old(self)@, still@, start),
            // TC-8, in literal terms.
            forall|key: u64| #[trigger]
                final(self)@.ticked.contains(key) <==> old(self)@.ticked.contains(key)
                    && still@.contains(key),
            match (old(self)@.range, start) {
                (Some(open), Some(at)) => final(self)@.range matches Some(range) && range.start
                    == at && range.off == open.off && forall|key: u64| #[trigger]
                    range.beside.contains(key) <==> open.beside.contains(key) && still@.contains(
                        key,
                    ),
                _ => final(self)@.range is None,
            },
            // TC-9, in literal terms.
            final(self)@.lost <==> (forall|key: u64|
                old(self)@.ticked.contains(key) ==> !still@.contains(key)) && (old(self)@.lost
                || exists|key: u64| old(self)@.ticked.contains(key)),
    {
        broadcast use lemma_shown;

        proof {
            use_type_invariant(&*self);
        }
        let ghost before = self@;
        let mut now = Ticks::new();
        core::mem::swap(&mut now, self);
        let ticked = now.ticked;
        let range = now.range;
        let lost = now.lost;
        let kept = both(still, &ticked);
        proof {
            lemma_none(kept@);
            lemma_none(ticked@);
            if kept@.is_empty() {
                assert forall|key: u64| before.ticked.contains(key) implies !still@.contains(
                    key,
                ) by {
                    assert(!kept@.contains(key));
                }
            } else {
                let key = choose|key: u64| kept@.contains(key);
                assert(before.ticked.contains(key) && still@.contains(key));
            }
        }
        let lost = kept.is_empty() && (lost || !ticked.is_empty());
        let range = match (range, start) {
            (Some(open), Some(start)) => Some(
                Range { start, off: open.off, beside: both(still, &open.beside) },
            ),
            _ => None,
        };
        *self = Ticks { ticked: kept, range, lost };
    }

    /// Whom an act is about, with the selection at `selection` in the list
    /// whose rows have the keys `rows`.
    ///
    /// - TC-11: whatever is ticked; the selected row where nothing is; and
    ///   nobody where everything ticked was lost, or nothing is selected.
    /// - TC-14: the function has no precondition and never panics.
    pub fn takes(&self, rows: &[u64], selection: Option<usize>) -> (r: Takes)
        ensures
            r == spec_takes(self@, rows@, selection),
            // TC-11, in literal terms.
            r is Ticked <==> exists|key: u64| self@.ticked.contains(key),
            self@.lost ==> r is Nobody,
            r is Selected ==> selection is Some && selection->0 < rows@.len(),
            r is Nobody && !self@.lost ==> selection is None || selection->0 >= rows@.len(),
    {
        proof {
            use_type_invariant(self);
        }
        if self.any() {
            return Takes::Ticked;
        }
        match selection {
            Some(at) if at < rows.len() && !self.lost => Takes::Selected,
            _ => Takes::Nobody,
        }
    }

    /// What a menu on the row at `at` is about, in the list whose rows have the
    /// keys `rows`: asked when it opens. One opened by the pointer is a
    /// [`Step::Move`] to that row too, before or after; one opened by a key is
    /// no step.
    ///
    /// - TC-7: by the pointer, whatever is ticked if that row is, and else that
    ///   row alone, whatever else is ticked: [`Takes::Selected`], and not what
    ///   [`Ticks::taken`] answers. By a key, what [`Ticks::takes`] says with
    ///   that row selected.
    /// - TC-14: the function has no precondition and never panics.
    pub fn menu(&self, rows: &[u64], at: usize, by: MenuBy) -> (r: Takes)
        ensures
            r == spec_menu(self@, rows@, at, by),
            // TC-7, in literal terms.
            by is Pointer ==> {
                &&& r is Ticked <==> at < rows@.len() && self@.ticked.contains(rows@[at as int])
                &&& r is Selected <==> at < rows@.len() && !self@.ticked.contains(rows@[at as int])
                &&& r is Nobody <==> at >= rows@.len()
            },
            by is Key ==> {
                &&& r is Ticked <==> exists|key: u64| self@.ticked.contains(key)
                &&& r is Selected <==> at < rows@.len() && !self@.lost && forall|key: u64|
                    !self@.ticked.contains(key)
            },
    {
        match by {
            MenuBy::Pointer => if at >= rows.len() {
                Takes::Nobody
            } else if self.is_ticked(rows[at]) {
                Takes::Ticked
            } else {
                Takes::Selected
            },
            MenuBy::Key => self.takes(rows, Some(at)),
        }
    }

    /// The keys an act takes. `all` has the keys of all that exists, in the
    /// list's own order: of those ticked that no row shows, it says the order.
    ///
    /// - TC-12: those ticked, in the order of the rows and each once, then
    ///   those that no row shows, in the order of `all`; or the selected row's
    ///   alone; or none.
    /// - TC-14: the function has no precondition and never panics.
    pub fn taken(&self, rows: &[u64], selection: Option<usize>, all: &[u64]) -> (keys: Vec<u64>)
        ensures
            keys@ == spec_taken(self@, rows@, selection, all@),
            // TC-12, in literal terms, over the rows with `all` behind them.
            keys@.no_duplicates(),
            (exists|key: u64| self@.ticked.contains(key)) ==> forall|key: u64| #[trigger]
                keys@.contains(key) <==> self@.ticked.contains(key) && (rows@.contains(key)
                    || all@.contains(key)),
            (exists|key: u64| self@.ticked.contains(key)) ==> forall|i: int, j: int, b: int|
                #![trigger keys@[i], keys@[j], (rows@ + all@)[b]]
                0 <= i < j < keys@.len() && 0 <= b < rows@.len() + all@.len() && (rows@ + all@)[b]
                    == keys@[j] ==> spec_stands_before(rows@ + all@, keys@[i], b),
            (forall|key: u64| !self@.ticked.contains(key)) ==> if !self@.lost && selection is Some
                && selection->0 < rows@.len() {
                keys@.len() == 1 && keys@[0] == rows@[selection->0 as int]
            } else {
                keys@.len() == 0
            },
    {
        proof {
            use_type_invariant(self);
        }
        match self.takes(rows, selection) {
            Takes::Ticked => {
                let shown = both(rows, &self.ticked);
                let mut keys = once(rows, &self.ticked, &BTreeSet::new());
                let mut hidden = once(all, &self.ticked, &shown);
                keys.append(&mut hidden);
                proof {
                    let ticked = self@.ticked;
                    let behind = ticked.difference(rows@.to_set());
                    assert(ticked.difference(Set::empty()) =~= ticked);
                    assert(ticked.difference(shown@) =~= behind);
                    lemma_taken(rows@, ticked, all@);
                }
                keys
            },
            Takes::Selected => match selection {
                Some(at) => vec![rows[at]],
                None => Vec::new(),
            },
            Takes::Nobody => Vec::new(),
        }
    }

    /// How many things are ticked, how many of these no row shows, and how the
    /// box that ticks all is drawn over the list whose rows have the keys
    /// `rows`.
    ///
    /// - TC-13: a thing counts once, however many rows it has; the box is
    ///   full exactly where *all* would take the ticks off.
    /// - TC-14: the function has no precondition and never panics.
    pub fn counts(&self, rows: &[u64]) -> (r: Counts)
        ensures
            r.ticked == self@.ticked.len(),
            r.hidden == self@.ticked.difference(rows@.to_set()).len(),
            r.all == spec_all_box(self@.ticked, rows@),
            // TC-13, in literal terms.
            r.ticked == 0 <==> forall|key: u64| !self@.ticked.contains(key),
            r.hidden == 0 <==> forall|key: u64| self@.ticked.contains(key) ==> rows@.contains(key),
            r.hidden <= r.ticked,
            r.all is Full <==> rows@.len() > 0 && forall|k: int|
                0 <= k < rows@.len() ==> self@.ticked.contains(#[trigger] rows@[k]),
            r.all is Empty <==> forall|k: int|
                0 <= k < rows@.len() ==> !self@.ticked.contains(#[trigger] rows@[k]),
    {
        broadcast use lemma_shown;

        proof {
            use_type_invariant(self);
        }
        let shown = both(rows, &self.ticked);
        let all = if shown.is_empty() {
            AllBox::Empty
        } else if all_in(rows, &self.ticked) {
            AllBox::Full
        } else {
            AllBox::Partial
        };
        proof {
            let hidden = self.ticked@.difference(rows@.to_set());
            vstd::set_lib::lemma_set_disjoint_lens(shown@, hidden);
            assert(shown@.union(hidden) =~= self.ticked@);
            lemma_none(self.ticked@);
            lemma_none(shown@);
            lemma_none(hidden);
            lemma_apart(self.ticked@, rows@.to_set());
            if rows@.len() > 0 {
                assert(rows@.to_set().contains(rows@[0]));
            }
        }
        Counts { ticked: self.ticked.len(), hidden: self.ticked.len() - shown.len(), all }
    }
}

/// A message that a reaction was chosen for, as [`react_all`] reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Reactable {
    /// Whether the account may add a reaction to it.
    pub may_add: bool,
    /// Whether the account may take a reaction of its own back from it.
    pub may_take_back: bool,
    /// Whether it has this reaction of the account's already.
    pub own: bool,
}

/// What to do with one message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum React {
    /// Send the reaction.
    Add,
    /// Take the account's own back.
    TakeBack,
    /// Nothing.
    Leave,
}

/// TC-15. Whether the reaction is to be added: a message that may take it lacks
/// it.
pub closed spec fn spec_adding(chosen: Seq<Reactable>) -> bool {
    exists|k: int| 0 <= k < chosen.len() && (#[trigger] chosen[k]).may_add && !chosen[k].own
}

/// TC-15. What to do with the message at `k`.
pub closed spec fn spec_react(chosen: Seq<Reactable>, k: int) -> React {
    if spec_adding(chosen) {
        if chosen[k].may_add && !chosen[k].own {
            React::Add
        } else {
            React::Leave
        }
    } else if chosen[k].may_take_back && chosen[k].own {
        React::TakeBack
    } else {
        React::Leave
    }
}

/// What one reaction, chosen for several messages, does to each.
///
/// - TC-15: it is sent to exactly those that may take it and lack it. Where
///   there is none, it is taken back from exactly those that have it and from
///   which it may be taken back.
/// - TC-14: the function has no precondition and never panics.
pub fn react_all(chosen: &[Reactable]) -> (r: Vec<React>)
    ensures
        r@ == Seq::new(chosen@.len(), |k: int| spec_react(chosen@, k)),
        // TC-15, in literal terms.
        r@.len() == chosen@.len(),
        forall|k: int|
            0 <= k < r@.len() ==> ((#[trigger] r@[k]) is Add <==> chosen@[k].may_add
                && !chosen@[k].own),
        forall|j: int, k: int|
            0 <= j < r@.len() && 0 <= k < r@.len() ==> !((#[trigger] r@[j]) is Add && (
            #[trigger] r@[k]) is TakeBack),
        (forall|j: int|
            0 <= j < chosen@.len() && (#[trigger] chosen@[j]).may_add ==> chosen@[j].own)
            ==> forall|k: int|
            0 <= k < r@.len() ==> ((#[trigger] r@[k]) is TakeBack <==> chosen@[k].own
                && chosen@[k].may_take_back),
{
    let mut adding = false;
    let mut at: usize = 0;
    while at < chosen.len()
        invariant
            at <= chosen@.len(),
            adding <==> exists|k: int|
                0 <= k < at && (#[trigger] chosen@[k]).may_add && !chosen@[k].own,
        decreases chosen@.len() - at,
    {
        if chosen[at].may_add && !chosen[at].own {
            adding = true;
        }
        at += 1;
    }
    let mut r: Vec<React> = Vec::new();
    at = 0;
    while at < chosen.len()
        invariant
            at <= chosen@.len(),
            adding == spec_adding(chosen@),
            r@ =~= Seq::new(at as nat, |k: int| spec_react(chosen@, k)),
        decreases chosen@.len() - at,
    {
        let one = chosen[at];
        r.push(
            if adding && one.may_add && !one.own {
                React::Add
            } else if !adding && one.may_take_back && one.own {
                React::TakeBack
            } else {
                React::Leave
            },
        );
        at += 1;
    }
    r
}

/// Ticks on `ticked`, with no range open and nothing lost.
pub open spec fn spec_only(ticked: Set<u64>) -> TicksModel {
    TicksModel { ticked, range: None, lost: false }
}

/// TC-1 to TC-4 with the mouse, over six rows and the first one selected: the
/// box of 11, `shift` and a click on 14 and then on 12, a click on 15, and
/// `shift` and a click on 14 and then on 15. The click on 15 has ended the
/// first range, so 11 and 12 stay, and the second starts at 15.
pub proof fn lemma_tc2_clicks_in_values()
    ensures
        ({
            let rows = seq![10u64, 11, 12, 13, 14, 15];
            let a = spec_step(spec_only(Set::empty()), rows, Some(0), Step::Tick(1));
            let b = spec_step(a.0, rows, a.1, Step::Draw(4));
            let c = spec_step(b.0, rows, b.1, Step::Draw(2));
            let d = spec_step(c.0, rows, c.1, Step::Move(5));
            let e = spec_step(d.0, rows, d.1, Step::Draw(4));
            let f = spec_step(e.0, rows, e.1, Step::Draw(5));
            &&& a.0.ticked =~= set![11u64] && a.1 == Some(1usize)
            &&& b.0.ticked =~= set![11u64, 12, 13, 14] && b.1 == Some(4usize)
            &&& c.0.ticked =~= set![11u64, 12] && c.1 == Some(2usize)
            &&& d.0.ticked =~= set![11u64, 12] && d.1 == Some(5usize)
            &&& e.0.ticked =~= set![11u64, 12, 14, 15] && e.1 == Some(4usize)
            &&& f.0.ticked =~= set![11u64, 12, 15] && f.1 == Some(5usize)
        }),
{
    broadcast use {lemma_shown, lemma_stretch};

    let rows = seq![10u64, 11, 12, 13, 14, 15];
    let a = spec_step(spec_only(Set::empty()), rows, Some(0), Step::Tick(1));
    let b = spec_step(a.0, rows, a.1, Step::Draw(4));
    let c = spec_step(b.0, rows, b.1, Step::Draw(2));
    let d = spec_step(c.0, rows, c.1, Step::Move(5));
    let e = spec_step(d.0, rows, d.1, Step::Draw(4));
    let f = spec_step(e.0, rows, e.1, Step::Draw(5));
    assert(rows[0] == 10u64);
    assert(rows[1] == 11);
    assert(rows[2] == 12);
    assert(rows[3] == 13);
    assert(rows[4] == 14);
    assert(rows[5] == 15);

    assert(a.0.ticked =~= set![11u64]);
    assert(a.1 == Some(1usize));
    assert(b.0.ticked =~= set![11u64, 12, 13, 14]);
    assert(b.1 == Some(4usize));
    assert(c.0.ticked =~= set![11u64, 12]);
    assert(c.1 == Some(2usize));
    assert(d.0.ticked =~= set![11u64, 12]);
    assert(d.1 == Some(5usize));
    assert(e.0.ticked =~= set![11u64, 12, 14, 15]);
    assert(e.1 == Some(4usize));
    assert(f.0.ticked =~= set![11u64, 12, 15]);
    assert(f.1 == Some(5usize));
}

/// TC-2 and TC-3 with the keys, on the row at 2: `x`, `shift-j` twice and
/// `shift-k`; and `shift-j` alone, which takes the row it starts on in.
pub proof fn lemma_tc2_keys_in_values()
    ensures
        ({
            let rows = seq![10u64, 11, 12, 13, 14, 15];
            let a = spec_step(spec_only(Set::empty()), rows, Some(2), Step::Tick(2));
            let b = spec_step(a.0, rows, a.1, Step::Draw(3));
            let c = spec_step(b.0, rows, b.1, Step::Draw(4));
            let d = spec_step(c.0, rows, c.1, Step::Draw(3));
            let alone = spec_step(spec_only(Set::empty()), rows, Some(2), Step::Draw(3));
            &&& c.0.ticked =~= set![12u64, 13, 14] && c.1 == Some(4usize)
            &&& d.0.ticked =~= set![12u64, 13] && d.1 == Some(3usize)
            &&& alone.0.ticked =~= set![12u64, 13] && alone.1 == Some(3usize)
        }),
{
    broadcast use {lemma_shown, lemma_stretch};

    let rows = seq![10u64, 11, 12, 13, 14, 15];
    let a = spec_step(spec_only(Set::empty()), rows, Some(2), Step::Tick(2));
    let b = spec_step(a.0, rows, a.1, Step::Draw(3));
    let c = spec_step(b.0, rows, b.1, Step::Draw(4));
    let d = spec_step(c.0, rows, c.1, Step::Draw(3));
    let alone = spec_step(spec_only(Set::empty()), rows, Some(2), Step::Draw(3));
    assert(rows[0] == 10u64);
    assert(rows[1] == 11);
    assert(rows[2] == 12);
    assert(rows[3] == 13);
    assert(rows[4] == 14);
    assert(rows[5] == 15);

    assert(c.0.ticked =~= set![12u64, 13, 14]);
    assert(c.1 == Some(4usize));
    assert(d.0.ticked =~= set![12u64, 13]);
    assert(d.1 == Some(3usize));
    assert(alone.0.ticked =~= set![12u64, 13]);
    assert(alone.1 == Some(3usize));
}

/// TC-3. A range that starts at a row whose tick was taken off takes ticks
/// off, and gives them back when it is drawn shorter; what was never ticked it
/// does not tick.
pub proof fn lemma_tc3_a_range_takes_off_in_values()
    ensures
        ({
            let rows = seq![10u64, 11, 12, 13, 14, 15];
            let now = spec_only(set![11u64, 12, 13, 15]);
            let a = spec_step(now, rows, None, Step::Tick(1));
            let b = spec_step(a.0, rows, a.1, Step::Draw(5));
            let c = spec_step(b.0, rows, b.1, Step::Draw(2));
            let d = spec_step(c.0, rows, c.1, Step::Draw(0));
            &&& a.0.ticked =~= set![12u64, 13, 15]
            &&& b.0.ticked =~= Set::<u64>::empty()
            &&& c.0.ticked =~= set![13u64, 15]
            &&& d.0.ticked =~= set![12u64, 13, 15]
        }),
{
    broadcast use {lemma_shown, lemma_stretch};

    let rows = seq![10u64, 11, 12, 13, 14, 15];
    let now = spec_only(set![11u64, 12, 13, 15]);
    let a = spec_step(now, rows, None, Step::Tick(1));
    let b = spec_step(a.0, rows, a.1, Step::Draw(5));
    let c = spec_step(b.0, rows, b.1, Step::Draw(2));
    let d = spec_step(c.0, rows, c.1, Step::Draw(0));
    assert(rows[0] == 10u64);
    assert(rows[1] == 11);
    assert(rows[2] == 12);
    assert(rows[3] == 13);
    assert(rows[4] == 14);
    assert(rows[5] == 15);
    assert(a.0.ticked.contains(rows[2]) && rows.to_set().contains(rows[2]));
    assert(!a.0.ticked.disjoint(rows.to_set()));
    assert(a.0.range->0.off);

    assert(a.0.ticked =~= set![12u64, 13, 15]);
    assert(b.0.ticked =~= Set::<u64>::empty());
    assert(c.0.ticked =~= set![13u64, 15]);
    assert(d.0.ticked =~= set![12u64, 13, 15]);
}

/// TC-2 in values, from the audit. A range from 11 to 14 took four ticks off,
/// and then a filter hides 12 and 13. Drawn to 14 again, it does not give these
/// two their ticks back.
pub proof fn lemma_tc2_a_range_ticks_nothing_hidden_in_values()
    ensures
        ({
            let rows = seq![10u64, 11, 12, 13, 14, 15];
            let few = seq![10u64, 11, 14, 15];
            let a = spec_step(spec_only(set![11u64, 12, 13, 14]), rows, Some(0), Step::Tick(1));
            let b = spec_step(a.0, rows, a.1, Step::Draw(4));
            let c = spec_step(spec_relisted(b.0, rows, Some(1)), few, Some(2), Step::Draw(2));
            &&& a.0.ticked =~= set![12u64, 13, 14]
            &&& b.0.ticked =~= Set::<u64>::empty()
            &&& c.0.ticked =~= Set::<u64>::empty()
        }),
{
    broadcast use {lemma_shown, lemma_stretch};

    let rows = seq![10u64, 11, 12, 13, 14, 15];
    let few = seq![10u64, 11, 14, 15];
    let a = spec_step(spec_only(set![11u64, 12, 13, 14]), rows, Some(0), Step::Tick(1));
    let b = spec_step(a.0, rows, a.1, Step::Draw(4));
    let c = spec_step(spec_relisted(b.0, rows, Some(1)), few, Some(2), Step::Draw(2));
    assert(rows[0] == 10u64);
    assert(rows[1] == 11);
    assert(rows[2] == 12);
    assert(rows[3] == 13);
    assert(rows[4] == 14);
    assert(rows[5] == 15);
    assert(few[0] == 10u64);
    assert(few[1] == 11);
    assert(few[2] == 14);
    assert(few[3] == 15);
    assert(a.0.ticked.contains(rows[2]) && rows.to_set().contains(rows[2]));
    assert(!a.0.ticked.disjoint(rows.to_set()));
    assert(a.0.range->0.off);

    assert(a.0.ticked =~= set![12u64, 13, 14]);
    assert(b.0.ticked =~= Set::<u64>::empty());
    let ghost r1 = spec_relisted(b.0, rows, Some(1usize));
    assert(r1.ticked =~= Set::<u64>::empty());
    assert(r1.range->0.beside =~= set![12u64, 13, 14]);

    assert(c.0.ticked =~= Set::<u64>::empty());
}

/// TC-2 in values, from the audit. A range ticked 11 to 14, and then a filter
/// hides 12 and 13. Drawn on to 15, it leaves these two their ticks. Once they
/// are shown again, the range says what they are, as of every other row.
pub proof fn lemma_tc2_a_range_unticks_nothing_hidden_in_values()
    ensures
        ({
            let rows = seq![10u64, 11, 12, 13, 14, 15];
            let few = seq![10u64, 11, 14, 15];
            let a = spec_step(spec_only(Set::empty()), rows, Some(0), Step::Tick(1));
            let b = spec_step(a.0, rows, a.1, Step::Draw(4));
            let c = spec_step(spec_relisted(b.0, rows, Some(1)), few, Some(2), Step::Draw(3));
            let d = spec_step(spec_relisted(c.0, rows, Some(1)), rows, Some(5), Step::Draw(2));
            &&& b.0.ticked =~= set![11u64, 12, 13, 14]
            &&& c.0.ticked =~= set![11u64, 12, 13, 14, 15]
            &&& d.0.ticked =~= set![11u64, 12]
        }),
{
    broadcast use {lemma_shown, lemma_stretch};

    let rows = seq![10u64, 11, 12, 13, 14, 15];
    let few = seq![10u64, 11, 14, 15];
    let a = spec_step(spec_only(Set::empty()), rows, Some(0), Step::Tick(1));
    let b = spec_step(a.0, rows, a.1, Step::Draw(4));
    let c = spec_step(spec_relisted(b.0, rows, Some(1)), few, Some(2), Step::Draw(3));
    let d = spec_step(spec_relisted(c.0, rows, Some(1)), rows, Some(5), Step::Draw(2));
    assert(rows[0] == 10u64);
    assert(rows[1] == 11);
    assert(rows[2] == 12);
    assert(rows[3] == 13);
    assert(rows[4] == 14);
    assert(rows[5] == 15);
    assert(few[0] == 10u64);
    assert(few[1] == 11);
    assert(few[2] == 14);
    assert(few[3] == 15);

    assert(a.0.ticked =~= set![11u64]);
    assert(b.0.ticked =~= set![11u64, 12, 13, 14]);
    let ghost r2 = spec_relisted(b.0, rows, Some(1usize));
    assert(r2.range->0.beside =~= set![11u64]);
    assert(r2.ticked =~= set![11u64, 12, 13, 14]);
    assert(c.0.ticked =~= set![11u64, 12, 13, 14, 15]);
    let ghost r3 = spec_relisted(c.0, rows, Some(1usize));
    assert(r3.range->0.beside =~= set![11u64]);

    assert(d.0.ticked =~= set![11u64, 12]);
}

/// TC-3 in values, with the keys on the row at 2: `x`, `x` and `shift-j` ticks
/// both rows, since the second `x` left no row shown with a tick, also where
/// 99, which a filter hides, has one; and still so where 99 is shown again
/// before `shift-j`. With 13 ticked too, `x` and `shift-j` takes both off; and
/// where a filter hides 13 in between, the range still ticks nothing.
pub proof fn lemma_tc3_the_last_tick_off_in_values()
    ensures
        ({
            let rows = seq![10u64, 11, 12, 13, 14, 15];
            let a = spec_step(spec_only(Set::empty()), rows, Some(2), Step::Tick(2));
            let b = spec_step(a.0, rows, a.1, Step::Tick(2));
            let c = spec_step(b.0, rows, b.1, Step::Draw(3));
            let d = spec_step(spec_only(set![99u64]), rows, Some(2), Step::Tick(2));
            let e = spec_step(d.0, rows, d.1, Step::Tick(2));
            let f = spec_step(e.0, rows, e.1, Step::Draw(3));
            let more = rows + seq![99u64];
            let g = spec_step(spec_relisted(e.0, more, Some(2)), more, Some(2), Step::Draw(3));
            let h = spec_step(spec_only(set![12u64, 13]), rows, Some(2), Step::Tick(2));
            let i = spec_step(h.0, rows, h.1, Step::Draw(3));
            let few = seq![10u64, 11, 12, 14];
            let j = spec_step(spec_relisted(h.0, rows, Some(2)), few, Some(2), Step::Draw(3));
            &&& b.0.ticked =~= Set::<u64>::empty()
            &&& c.0.ticked =~= set![12u64, 13]
            &&& e.0.ticked =~= set![99u64]
            &&& f.0.ticked =~= set![12u64, 13, 99]
            &&& g.0.ticked =~= set![12u64, 13, 99]
            &&& i.0.ticked =~= Set::<u64>::empty()
            &&& j.0.ticked =~= set![13u64]
        }),
{
    broadcast use {lemma_shown, lemma_stretch};

    let rows = seq![10u64, 11, 12, 13, 14, 15];
    let a = spec_step(spec_only(Set::empty()), rows, Some(2), Step::Tick(2));
    let b = spec_step(a.0, rows, a.1, Step::Tick(2));
    let c = spec_step(b.0, rows, b.1, Step::Draw(3));
    let d = spec_step(spec_only(set![99u64]), rows, Some(2), Step::Tick(2));
    let e = spec_step(d.0, rows, d.1, Step::Tick(2));
    let f = spec_step(e.0, rows, e.1, Step::Draw(3));
    let more = rows + seq![99u64];
    let g = spec_step(spec_relisted(e.0, more, Some(2)), more, Some(2), Step::Draw(3));
    let h = spec_step(spec_only(set![12u64, 13]), rows, Some(2), Step::Tick(2));
    let i = spec_step(h.0, rows, h.1, Step::Draw(3));
    let few = seq![10u64, 11, 12, 14];
    let j = spec_step(spec_relisted(h.0, rows, Some(2)), few, Some(2), Step::Draw(3));
    assert(rows[0] == 10u64);
    assert(rows[1] == 11);
    assert(rows[2] == 12);
    assert(rows[3] == 13);
    assert(rows[4] == 14);
    assert(rows[5] == 15);
    assert(few[0] == 10u64);
    assert(few[1] == 11);
    assert(few[2] == 12);
    assert(few[3] == 14);
    assert(h.0.ticked.contains(rows[3]) && rows.to_set().contains(rows[3]));
    assert(!h.0.ticked.disjoint(rows.to_set()));
    assert(h.0.range->0.off);

    assert(more.len() == 7);
    assert(more[0] == 10u64 && more[1] == 11u64 && more[2] == 12u64 && more[3] == 13u64 && more[4]
        == 14u64 && more[5] == 15u64 && more[6] == 99u64);

    assert(b.0.ticked =~= Set::<u64>::empty());
    assert(c.0.ticked =~= set![12u64, 13]);
    assert(e.0.ticked =~= set![99u64]);
    assert(f.0.ticked =~= set![12u64, 13, 99]);
    assert(g.0.ticked =~= set![12u64, 13, 99]);
    assert(i.0.ticked =~= Set::<u64>::empty());
    assert(j.0.ticked =~= set![13u64]);
}

/// TC-3. Where a range starts: at the row itself without a selection, or with
/// one that is no row's; at the selection where it was moved since the last
/// tick, and not at the row ticked last; and at the selection too where the
/// place of the open range is no row's.
pub proof fn lemma_tc3_where_it_starts_in_values()
    ensures
        ({
            let rows = seq![10u64, 11, 12, 13, 14, 15];
            let nowhere = spec_step(spec_only(Set::empty()), rows, None, Step::Draw(3));
            let gone = spec_step(spec_only(Set::empty()), rows, Some(6), Step::Draw(3));
            let a = spec_step(spec_only(Set::empty()), rows, None, Step::Tick(5));
            let b = spec_step(a.0, rows, a.1, Step::Move(0));
            let c = spec_step(b.0, rows, b.1, Step::Draw(1));
            let short = spec_step(a.0, seq![20u64, 21, 22], Some(2), Step::Draw(1));
            &&& nowhere.0.ticked =~= set![13u64] && nowhere.1 == Some(3usize)
            &&& gone.0.ticked =~= set![13u64]
            &&& c.0.ticked =~= set![10u64, 11, 15]
            &&& short.0.ticked =~= set![15u64, 21, 22]
        }),
{
    broadcast use {lemma_shown, lemma_stretch};

    let rows = seq![10u64, 11, 12, 13, 14, 15];
    let nowhere = spec_step(spec_only(Set::empty()), rows, None, Step::Draw(3));
    let gone = spec_step(spec_only(Set::empty()), rows, Some(6), Step::Draw(3));
    let a = spec_step(spec_only(Set::empty()), rows, None, Step::Tick(5));
    let b = spec_step(a.0, rows, a.1, Step::Move(0));
    let c = spec_step(b.0, rows, b.1, Step::Draw(1));
    let short = spec_step(a.0, seq![20u64, 21, 22], Some(2), Step::Draw(1));
    assert(rows[0] == 10u64);
    assert(rows[1] == 11);
    assert(rows[2] == 12);
    assert(rows[3] == 13);
    assert(rows[4] == 14);
    assert(rows[5] == 15);

    assert(nowhere.0.ticked =~= set![13u64]);
    assert(nowhere.1 == Some(3usize));
    assert(gone.0.ticked =~= set![13u64]);
    assert(c.0.ticked =~= set![10u64, 11, 15]);
    assert(short.0.ticked =~= set![15u64, 21, 22]);
}

/// TC-2. However a range was drawn on the way, what is ticked in the end is as
/// if it had been drawn there at once.
pub proof fn lemma_tc2_a_range_is_drawn_anew(
    now: TicksModel,
    rows: Seq<u64>,
    selection: usize,
    by: usize,
    to: usize,
)
    requires
        rows.len() <= usize::MAX,
        selection < rows.len(),
        by < rows.len(),
        to < rows.len(),
    ensures
        ({
            let on_the_way = spec_step(now, rows, Some(selection), Step::Draw(by));
            spec_step(on_the_way.0, rows, on_the_way.1, Step::Draw(to)) == spec_step(
                now,
                rows,
                Some(selection),
                Step::Draw(to),
            )
        }),
{
}

/// TC-1. Two ticks on a row leave what is ticked as it was.
pub proof fn lemma_tc1_twice_is_nothing(
    now: TicksModel,
    rows: Seq<u64>,
    selection: Option<usize>,
    at: usize,
)
    requires
        at < rows.len(),
    ensures
        ({
            let once = spec_step(now, rows, selection, Step::Tick(at));
            spec_step(once.0, rows, once.1, Step::Tick(at)).0.ticked =~= now.ticked
        }),
{
}

/// TC-5 in values. With 11 ticked, and 99, which a filter hides, *all* ticks
/// the three rows; again, it leaves 99 alone; and a range drawn after it starts
/// at the selection and takes none of the ticks away.
pub proof fn lemma_tc5_all_in_values()
    ensures
        ({
            let rows = seq![10u64, 11, 12];
            let a = spec_step(spec_only(set![11u64, 99]), rows, Some(1), Step::All);
            let b = spec_step(a.0, rows, a.1, Step::All);
            let c = spec_step(a.0, rows, a.1, Step::Draw(2));
            let none = spec_step(spec_only(set![99u64]), Seq::empty(), None, Step::All);
            &&& a.0.ticked =~= set![10u64, 11, 12, 99] && a.1 == Some(1usize)
            &&& b.0.ticked =~= set![99u64] && b.1 == Some(1usize)
            &&& c.0.ticked =~= set![10u64, 11, 12, 99]
            &&& none.0.ticked =~= set![99u64]
        }),
{
    broadcast use {lemma_shown, lemma_stretch};

    let rows = seq![10u64, 11, 12];
    let a = spec_step(spec_only(set![11u64, 99]), rows, Some(1), Step::All);
    let b = spec_step(a.0, rows, a.1, Step::All);
    let c = spec_step(a.0, rows, a.1, Step::Draw(2));
    let none = spec_step(spec_only(set![99u64]), Seq::empty(), None, Step::All);
    assert(rows[0] == 10u64);
    assert(rows[1] == 11);
    assert(rows[2] == 12);
    assert(!rows.to_set().subset_of(set![11u64, 99])) by {
        assert(rows.to_set().contains(rows[0]));
    }
    assert(a.0.ticked =~= set![10u64, 11, 12, 99]);
    assert(a.1 == Some(1usize));
    assert(b.0.ticked =~= set![99u64]);
    assert(b.1 == Some(1usize));
    assert(c.0.ticked =~= set![10u64, 11, 12, 99]);
    assert(none.0.ticked =~= set![99u64]);
}

/// TC-7 in values. With 11 and 12 ticked and the pointer, a menu on 11 is about
/// both, and one on 14 about 14 alone, with both ticks kept, so that a tick there
/// adds it to them; a key's menu on 14 is about the two. With nothing ticked
/// either is about its row; with the ticks lost, the pointer's is, and a key's
/// about nobody.
pub proof fn lemma_tc7_menus_in_values()
    ensures
        ({
            let rows = seq![10u64, 11, 12, 13, 14, 15];
            let now = spec_only(set![11u64, 12]);
            let beside = spec_step(now, rows, Some(3), Step::Move(4));
            let added = spec_step(beside.0, rows, beside.1, Step::Tick(4));
            let none = spec_only(Set::empty());
            let lost = spec_relisted(now, seq![10u64, 13, 14, 15], None);
            let left = seq![10u64, 13, 14, 15];
            &&& spec_menu(now, rows, 1, MenuBy::Pointer) is Ticked
            &&& spec_menu(now, rows, 4, MenuBy::Pointer) is Selected
            &&& spec_menu(beside.0, rows, 4, MenuBy::Pointer) is Selected
            &&& beside.0.ticked =~= set![11u64, 12] && beside.1 == Some(4usize)
            &&& added.0.ticked =~= set![11u64, 12, 14]
            &&& spec_menu(now, rows, 4, MenuBy::Key) is Ticked
            &&& spec_menu(now, rows, 6, MenuBy::Pointer) is Nobody
            &&& spec_menu(none, rows, 4, MenuBy::Pointer) is Selected
            &&& spec_menu(none, rows, 4, MenuBy::Key) is Selected
            &&& spec_menu(none, rows, 6, MenuBy::Key) is Nobody
            &&& spec_menu(lost, left, 2, MenuBy::Pointer) is Selected
            &&& spec_menu(lost, left, 2, MenuBy::Key) is Nobody
        }),
{
    broadcast use {lemma_shown, lemma_stretch};

    let rows = seq![10u64, 11, 12, 13, 14, 15];
    let now = spec_only(set![11u64, 12]);
    let beside = spec_step(now, rows, Some(3), Step::Move(4));
    let added = spec_step(beside.0, rows, beside.1, Step::Tick(4));
    let none = spec_only(Set::empty());
    let lost = spec_relisted(now, seq![10u64, 13, 14, 15], None);
    let left = seq![10u64, 13, 14, 15];
    assert(rows[0] == 10u64);
    assert(rows[1] == 11);
    assert(rows[2] == 12);
    assert(rows[3] == 13);
    assert(rows[4] == 14);
    assert(rows[5] == 15);
    assert(left[0] == 10u64);
    assert(left[1] == 13);
    assert(left[2] == 14);
    assert(left[3] == 15);

    assert(spec_menu(now, rows, 1, MenuBy::Pointer) is Ticked);
    assert(spec_menu(now, rows, 4, MenuBy::Pointer) is Selected);
    assert(spec_menu(beside.0, rows, 4, MenuBy::Pointer) is Selected);
    assert(beside.0.ticked =~= set![11u64, 12]);
    assert(beside.1 == Some(4usize));
    assert(added.0.ticked =~= set![11u64, 12, 14]);
    assert(spec_menu(now, rows, 4, MenuBy::Key) is Ticked);
    assert(spec_menu(now, rows, 6, MenuBy::Pointer) is Nobody);
    assert(spec_menu(none, rows, 4, MenuBy::Pointer) is Selected);
    assert(spec_menu(none, rows, 4, MenuBy::Key) is Selected);
    assert(spec_menu(none, rows, 6, MenuBy::Key) is Nobody);
    assert(spec_menu(lost, left, 2, MenuBy::Pointer) is Selected);
    assert(spec_menu(lost, left, 2, MenuBy::Key) is Nobody);
}

/// TC-6 and TC-11 in values. With 11 and 12 ticked an act is about both, and
/// once every tick is taken off, about the selected row.
pub proof fn lemma_tc6_clear_in_values()
    ensures
        ({
            let rows = seq![10u64, 11, 12, 13, 14, 15];
            let now = spec_only(set![11u64, 12]);
            let clear = spec_step(now, rows, Some(3), Step::Clear);
            &&& spec_taken(now, rows, Some(3), rows) =~= seq![11u64, 12]
            &&& clear.0.ticked =~= Set::<u64>::empty() && clear.1 == Some(3usize)
            &&& spec_taken(clear.0, rows, clear.1, rows) =~= seq![13u64]
        }),
{
    broadcast use {lemma_shown, lemma_stretch, lemma_once_push, lemma_once_none, lemma_push_has};

    let rows = seq![10u64, 11, 12, 13, 14, 15];
    let now = spec_only(set![11u64, 12]);
    let clear = spec_step(now, rows, Some(3), Step::Clear);
    assert(rows[0] == 10u64);
    assert(rows[1] == 11);
    assert(rows[2] == 12);
    assert(rows[3] == 13);
    assert(rows[4] == 14);
    assert(rows[5] == 15);
    assert(rows =~= Seq::empty().push(10u64).push(11u64).push(12u64).push(13u64).push(14u64).push(
        15u64,
    ));
    assert(now.ticked.contains(11));
    assert(spec_takes(now, rows, Some(3usize)) is Ticked);
    assert(now.ticked.difference(rows.to_set()) =~= Set::<u64>::empty());
    assert(spec_each_once(rows, now.ticked) =~= seq![11u64, 12]);
    assert(spec_each_once(rows, Set::empty()) =~= Seq::empty());
    assert(spec_taken(now, rows, Some(3), rows) =~= seq![11u64, 12]);
    assert(clear.0.ticked =~= Set::<u64>::empty());
    assert(clear.1 == Some(3usize));
    assert(spec_taken(clear.0, rows, clear.1, rows) =~= seq![13u64]);
}

/// TC-4 and TC-7. A menu opened with the pointer, a move to its row, ends the
/// range: `shift` and a click after it starts at that row and takes no tick off.
pub proof fn lemma_tc7_a_menu_ends_the_range()
    ensures
        ({
            let rows = seq![10u64, 11, 12, 13, 14, 15];
            let a = spec_step(spec_only(Set::empty()), rows, None, Step::Tick(1));
            let b = spec_step(a.0, rows, a.1, Step::Draw(4));
            let c = spec_step(b.0, rows, b.1, Step::Move(3));
            let d = spec_step(c.0, rows, c.1, Step::Draw(5));
            d.0.ticked =~= set![11u64, 12, 13, 14, 15]
        }),
{
    broadcast use {lemma_shown, lemma_stretch};

    let rows = seq![10u64, 11, 12, 13, 14, 15];
    let a = spec_step(spec_only(Set::empty()), rows, None, Step::Tick(1));
    let b = spec_step(a.0, rows, a.1, Step::Draw(4));
    let c = spec_step(b.0, rows, b.1, Step::Move(3));
    let d = spec_step(c.0, rows, c.1, Step::Draw(5));
    assert(rows[0] == 10u64);
    assert(rows[1] == 11);
    assert(rows[2] == 12);
    assert(rows[3] == 13);
    assert(rows[4] == 14);
    assert(rows[5] == 15);

    assert(d.0.ticked =~= set![11u64, 12, 13, 14, 15]);
}

/// TC-8 in values. A range from 11 to 13 beside 15. Then 12 and 15 are gone,
/// and 16 has come between: 15 loses its tick also beside the range, 16 has
/// none until the range is drawn over it, and drawn back it loses it again.
/// And with 11 not shown any more, the ticks stay and the next range starts at
/// the selection.
pub proof fn lemma_tc8_a_new_list_in_values()
    ensures
        ({
            let rows = seq![10u64, 11, 12, 13, 14, 15];
            let anew = seq![11u64, 16, 13, 14];
            let a = spec_step(spec_only(set![15u64]), rows, None, Step::Tick(1));
            let b = spec_step(a.0, rows, a.1, Step::Draw(3));
            let c = spec_relisted(b.0, seq![14u64, 13, 16, 11, 10], Some(0));
            let d = spec_step(c, anew, Some(2), Step::Draw(3));
            let e = spec_step(d.0, anew, d.1, Step::Draw(0));
            let hidden = spec_relisted(b.0, rows, None);
            let f = spec_step(hidden, seq![13u64, 14, 15], Some(0), Step::Draw(1));
            &&& b.0.ticked =~= set![11u64, 12, 13, 15]
            &&& c.ticked =~= set![11u64, 13]
            &&& d.0.ticked =~= set![11u64, 16, 13, 14]
            &&& e.0.ticked =~= set![11u64]
            &&& hidden.ticked =~= set![11u64, 12, 13, 15]
            &&& f.0.ticked =~= set![11u64, 12, 13, 14, 15]
        }),
{
    broadcast use {lemma_shown, lemma_stretch};

    let rows = seq![10u64, 11, 12, 13, 14, 15];
    let anew = seq![11u64, 16, 13, 14];
    let a = spec_step(spec_only(set![15u64]), rows, None, Step::Tick(1));
    let b = spec_step(a.0, rows, a.1, Step::Draw(3));
    let c = spec_relisted(b.0, seq![14u64, 13, 16, 11, 10], Some(0));
    let d = spec_step(c, anew, Some(2), Step::Draw(3));
    let e = spec_step(d.0, anew, d.1, Step::Draw(0));
    let hidden = spec_relisted(b.0, rows, None);
    let f = spec_step(hidden, seq![13u64, 14, 15], Some(0), Step::Draw(1));
    assert(rows[0] == 10u64);
    assert(rows[1] == 11);
    assert(rows[2] == 12);
    assert(rows[3] == 13);
    assert(rows[4] == 14);
    assert(rows[5] == 15);
    assert(anew[0] == 11u64);
    assert(anew[1] == 16);
    assert(anew[2] == 13);
    assert(anew[3] == 14);

    assert(b.0.ticked =~= set![11u64, 12, 13, 15]);
    assert(c.ticked =~= set![11u64, 13]);
    assert(d.0.ticked =~= set![11u64, 16, 13, 14]);
    assert(e.0.ticked =~= set![11u64]);
    assert(hidden.ticked =~= set![11u64, 12, 13, 15]);
    assert(f.0.ticked =~= set![11u64, 12, 13, 14, 15]);
}

/// TC-8. A tick that is gone does not come back with its thing: 15 was ticked
/// beside a range, is gone from one list and back in the next, and the range
/// drawn again gives it none.
pub proof fn lemma_tc8_none_comes_back_in_values()
    ensures
        ({
            let rows = seq![10u64, 11, 12, 13, 15];
            let a = spec_step(spec_only(set![15u64]), rows, None, Step::Tick(1));
            let b = spec_step(a.0, rows, a.1, Step::Draw(3));
            let gone = spec_relisted(b.0, seq![10u64, 11, 12, 13], Some(1));
            let back = spec_relisted(gone, rows, Some(1));
            let c = spec_step(back, rows, Some(3), Step::Draw(2));
            &&& b.0.ticked =~= set![11u64, 12, 13, 15]
            &&& gone.ticked =~= set![11u64, 12, 13]
            &&& back.ticked =~= set![11u64, 12, 13]
            &&& c.0.ticked =~= set![11u64, 12]
        }),
{
    broadcast use {lemma_shown, lemma_stretch};

    let rows = seq![10u64, 11, 12, 13, 15];
    let a = spec_step(spec_only(set![15u64]), rows, None, Step::Tick(1));
    let b = spec_step(a.0, rows, a.1, Step::Draw(3));
    let gone = spec_relisted(b.0, seq![10u64, 11, 12, 13], Some(1));
    let back = spec_relisted(gone, rows, Some(1));
    let c = spec_step(back, rows, Some(3), Step::Draw(2));
    assert(rows[0] == 10u64);
    assert(rows[1] == 11);
    assert(rows[2] == 12);
    assert(rows[3] == 13);
    assert(rows[4] == 15);

    assert(b.0.ticked =~= set![11u64, 12, 13, 15]);
    assert(gone.ticked =~= set![11u64, 12, 13]);
    assert(back.ticked =~= set![11u64, 12, 13]);
    assert(c.0.ticked =~= set![11u64, 12]);
}

/// TC-9 in values. With 11 and 12 ticked: one of them gone is no loss; with
/// both gone an act is about nobody, though 13 is selected, and still so when
/// the list is made anew once more, with 11 back in it; once the user moves
/// the selection, it is about the row selected. Where nothing was ticked,
/// nothing is lost.
pub proof fn lemma_tc9_lost_in_values()
    ensures
        ({
            let rows = seq![13u64, 14];
            let now = spec_only(set![11u64, 12]);
            let one = spec_relisted(now, seq![12u64, 13, 14], None);
            let both = spec_relisted(now, rows, None);
            let again = spec_relisted(both, seq![11u64, 13, 14], None);
            let moved = spec_step(again, rows, Some(0), Step::Move(1));
            let nothing = spec_relisted(spec_only(Set::empty()), rows, None);
            &&& !one.lost && spec_taken(one, rows, Some(0), rows + seq![12u64]) =~= seq![12u64]
            &&& both.lost && spec_taken(both, rows, Some(0), rows) =~= Seq::<u64>::empty()
            &&& again.lost && again.ticked =~= Set::<u64>::empty()
            &&& spec_taken(moved.0, rows, moved.1, rows) =~= seq![14u64]
            &&& !nothing.lost && spec_taken(nothing, rows, Some(0), rows) =~= seq![13u64]
        }),
{
    broadcast use {lemma_shown, lemma_stretch, lemma_once_push, lemma_once_none, lemma_push_has};

    let rows = seq![13u64, 14];
    let now = spec_only(set![11u64, 12]);
    let one = spec_relisted(now, seq![12u64, 13, 14], None);
    let both = spec_relisted(now, rows, None);
    let again = spec_relisted(both, seq![11u64, 13, 14], None);
    let moved = spec_step(again, rows, Some(0), Step::Move(1));
    let nothing = spec_relisted(spec_only(Set::empty()), rows, None);
    assert(rows[0] == 13u64);
    assert(rows[1] == 14);
    assert(rows =~= Seq::empty().push(13u64).push(14u64));
    assert(seq![13u64, 14, 12] =~= Seq::empty().push(13u64).push(14u64).push(12u64));
    assert(rows + seq![12u64] =~= seq![13u64, 14, 12]);
    assert(one.ticked =~= set![12u64]);
    assert(one.ticked.difference(rows.to_set()) =~= set![12u64]);
    assert(one.ticked.contains(12));
    assert(spec_takes(one, rows, Some(0usize)) is Ticked);
    assert(spec_each_once(rows, one.ticked) =~= Seq::empty());
    assert(spec_each_once(seq![13u64, 14, 12], one.ticked) =~= seq![12u64]);
    assert(!one.lost);
    assert(spec_taken(one, rows, Some(0), rows + seq![12u64]) =~= seq![12u64]);
    assert(both.lost);
    assert(spec_taken(both, rows, Some(0), rows) =~= Seq::<u64>::empty());
    assert(again.lost);
    assert(again.ticked =~= Set::<u64>::empty());
    assert(spec_taken(moved.0, rows, moved.1, rows) =~= seq![14u64]);
    assert(!nothing.lost);
    assert(spec_taken(nothing, rows, Some(0), rows) =~= seq![13u64]);
}

/// TC-9. No step but one that changes nothing leaves the ticks lost, whatever
/// the user does: a tick, a range, a move, *all* and *clear*.
pub proof fn lemma_tc9_the_user_chooses_again(
    now: TicksModel,
    rows: Seq<u64>,
    selection: Option<usize>,
    at: usize,
)
    requires
        at < rows.len(),
    ensures
        !spec_step(now, rows, selection, Step::Tick(at)).0.lost,
        !spec_step(now, rows, selection, Step::Draw(at)).0.lost,
        !spec_step(now, rows, selection, Step::Move(at)).0.lost,
        !spec_step(now, rows, selection, Step::All).0.lost,
        !spec_step(now, Seq::empty(), selection, Step::Clear).0.lost,
{
}

/// TC-1, TC-2, TC-12 and TC-13 for a thing in two rows: 11 stands at 1 and at
/// 3, as a room in two spaces does. A tick in one row is a tick in both and
/// counts once, a range over one row of it takes both, and an act takes it
/// once, where it stands first.
pub proof fn lemma_tc1_a_thing_in_two_rows()
    ensures
        ({
            let rows = seq![10u64, 11, 12, 11, 13];
            let empty = spec_only(Set::empty());
            let a = spec_step(empty, rows, None, Step::Tick(3));
            let b = spec_step(a.0, rows, a.1, Step::Tick(1));
            let c = spec_step(empty, rows, Some(4), Step::Draw(3));
            let d = spec_step(c.0, rows, c.1, Step::Draw(2));
            &&& a.0.ticked =~= set![11u64]
            &&& a.0.ticked.len() == 1
            &&& b.0.ticked =~= Set::<u64>::empty()
            &&& c.0.ticked =~= set![11u64, 13]
            &&& spec_taken(c.0, rows, c.1, rows) =~= seq![11u64, 13]
            &&& spec_taken(d.0, rows, d.1, rows) =~= seq![11u64, 12, 13]
        }),
{
    broadcast use {lemma_shown, lemma_stretch, lemma_once_push, lemma_once_none, lemma_push_has};

    let rows = seq![10u64, 11, 12, 11, 13];
    let empty = spec_only(Set::empty());
    let a = spec_step(empty, rows, None, Step::Tick(3));
    let b = spec_step(a.0, rows, a.1, Step::Tick(1));
    let c = spec_step(empty, rows, Some(4), Step::Draw(3));
    let d = spec_step(c.0, rows, c.1, Step::Draw(2));
    assert(rows[0] == 10u64);
    assert(rows[1] == 11);
    assert(rows[2] == 12);
    assert(rows[3] == 11);
    assert(rows[4] == 13);
    assert(rows =~= Seq::empty().push(10u64).push(11u64).push(12u64).push(11u64).push(13u64));
    assert(c.0.ticked.contains(11));
    assert(spec_takes(c.0, rows, c.1) is Ticked);
    assert(d.0.ticked.contains(11));
    assert(spec_takes(d.0, rows, d.1) is Ticked);
    assert(c.0.ticked =~= set![11u64, 13]);
    assert(d.0.ticked =~= set![11u64, 12, 13]);
    assert(c.0.ticked.difference(rows.to_set()) =~= Set::<u64>::empty());
    assert(d.0.ticked.difference(rows.to_set()) =~= Set::<u64>::empty());
    assert(spec_each_once(rows, c.0.ticked) =~= seq![11u64, 13]);
    assert(spec_each_once(rows, d.0.ticked) =~= seq![11u64, 12, 13]);
    assert(spec_each_once(rows, Set::empty()) =~= Seq::empty());
    assert(a.0.ticked =~= set![11u64]);
    assert(a.0.ticked.len() == 1);
    assert(b.0.ticked =~= Set::<u64>::empty());
    assert(spec_taken(c.0, rows, c.1, rows) =~= seq![11u64, 13]);
    assert(spec_taken(d.0, rows, d.1, rows) =~= seq![11u64, 12, 13]);
}

/// TC-12 in values. Of those ticked, the ones shown come in the order of the
/// rows, whatever the order of all is, and those hidden behind them in that
/// order; what is in neither list is not answered.
pub proof fn lemma_tc12_order_in_values()
    ensures
        ({
            let rows = seq![12u64, 11, 10, 12];
            let all = seq![10u64, 14, 11, 12, 13, 14];
            let now = spec_only(set![10u64, 12, 13, 14, 77]);
            &&& spec_taken(now, rows, Some(1), all) =~= seq![12u64, 10, 14, 13]
            &&& spec_taken(now, Seq::empty(), None, all) =~= seq![10u64, 14, 12, 13]
        }),
{
    broadcast use {lemma_shown, lemma_stretch, lemma_once_push, lemma_once_none, lemma_push_has};

    let rows = seq![12u64, 11, 10, 12];
    let all = seq![10u64, 14, 11, 12, 13, 14];
    let now = spec_only(set![10u64, 12, 13, 14, 77]);
    assert(rows[0] == 12u64);
    assert(rows[1] == 11);
    assert(rows[2] == 10);
    assert(rows[3] == 12);
    assert(all[0] == 10u64);
    assert(all[1] == 14);
    assert(all[2] == 11);
    assert(all[3] == 12);
    assert(all[4] == 13);
    assert(all[5] == 14);
    assert(rows =~= Seq::empty().push(12u64).push(11u64).push(10u64).push(12u64));
    assert(all =~= Seq::empty().push(10u64).push(14u64).push(11u64).push(12u64).push(13u64).push(
        14u64,
    ));
    assert(now.ticked.contains(10));
    assert(!rows.to_set().contains(14) && !rows.to_set().contains(13));
    assert(now.ticked.difference(rows.to_set()) =~= set![13u64, 14, 77]);
    assert(now.ticked.difference(Seq::<u64>::empty().to_set()) =~= now.ticked);
    assert(spec_takes(now, rows, Some(1usize)) is Ticked);
    assert(spec_takes(now, Seq::empty(), None) is Ticked);
    assert(spec_each_once(rows, now.ticked) =~= seq![12u64, 10]);
    assert(spec_each_once(all, set![13u64, 14, 77]) =~= seq![14u64, 13]);
    assert(spec_each_once(all, now.ticked) =~= seq![10u64, 14, 12, 13]);
    assert(spec_taken(now, rows, Some(1), all) =~= seq![12u64, 10, 14, 13]);
    assert(spec_taken(now, Seq::empty(), None, all) =~= seq![10u64, 14, 12, 13]);
}

/// TC-13 in values. How many are ticked and hidden, and the box, over the same
/// ticks and four lists.
pub proof fn lemma_tc13_counts_in_values()
    ensures
        ({
            let ticked = set![10u64, 13];
            &&& ticked.len() == 2
            &&& ticked.difference(seq![10u64, 11, 10].to_set()).len() == 1
            &&& ticked.difference(Seq::<u64>::empty().to_set()).len() == 2
            &&& spec_all_box(ticked, seq![10u64, 11, 10]) is Partial
            &&& spec_all_box(ticked, seq![10u64, 10]) is Full
            &&& spec_all_box(ticked, seq![11u64, 12]) is Empty
            &&& spec_all_box(ticked, Seq::empty()) is Empty
        }),
{
    broadcast use {lemma_shown, lemma_stretch};

    let ticked = set![10u64, 13];
    let r3 = seq![10u64, 11, 10];
    assert(r3[0] == 10u64 && r3[1] == 11u64 && r3[2] == 10u64);
    assert(ticked.difference(r3.to_set()) =~= set![13u64]);
    assert(ticked.difference(Seq::<u64>::empty().to_set()) =~= ticked);
    assert(r3.to_set().contains(r3[1]));
    assert(r3.to_set().contains(r3[0]));
    assert(ticked.contains(10));
    assert(!ticked.disjoint(r3.to_set()));
    assert(!r3.to_set().subset_of(ticked));
    assert(ticked.len() == 2);
    assert(ticked.difference(seq![10u64, 11, 10].to_set()).len() == 1);
    assert(ticked.difference(Seq::<u64>::empty().to_set()).len() == 2);
    assert(spec_all_box(ticked, seq![10u64, 11, 10]) is Partial);
    assert(spec_all_box(ticked, seq![10u64, 10]) is Full);
    assert(spec_all_box(ticked, seq![11u64, 12]) is Empty);
    assert(spec_all_box(ticked, Seq::empty()) is Empty);
}

/// TC-5 and TC-13. *All* does what its box shows: from a full one every tick on
/// a row shown goes, and from any other the box is full afterwards.
pub proof fn lemma_tc13_the_box_is_what_all_does(
    now: TicksModel,
    rows: Seq<u64>,
    selection: Option<usize>,
)
    requires
        rows.len() > 0,
    ensures
        ({
            let next = spec_step(now, rows, selection, Step::All).0;
            if spec_all_box(now.ticked, rows) is Full {
                spec_all_box(next.ticked, rows) is Empty
            } else {
                spec_all_box(next.ticked, rows) is Full
            }
        }),
{
    broadcast use lemma_shown;

    assert(rows.to_set().contains(rows[0]));
}

/// TC-15 in values. Some may take it and lack it, so it is added to these and
/// none is taken back. All that may take it have it, so it is taken back from
/// every one that has it and gives it back, one that may take no new one
/// included; and one that may not take it is left and has no say.
pub proof fn lemma_tc15_reactions_in_values()
    ensures
        ({
            let has = Reactable { may_add: true, may_take_back: true, own: true };
            let lacks = Reactable { may_add: true, may_take_back: true, own: false };
            let lacks_for_good = Reactable { may_add: true, may_take_back: false, own: false };
            let stuck = Reactable { may_add: true, may_take_back: false, own: true };
            let old = Reactable { may_add: false, may_take_back: true, own: true };
            let shut = Reactable { may_add: false, may_take_back: true, own: false };
            let some = seq![has, lacks, shut, lacks_for_good, old];
            let every = seq![has, shut, stuck, old];
            &&& spec_react(some, 0) is Leave
            &&& spec_react(some, 1) is Add
            &&& spec_react(some, 2) is Leave
            &&& spec_react(some, 3) is Add
            &&& spec_react(some, 4) is Leave
            &&& spec_react(every, 0) is TakeBack
            &&& spec_react(every, 1) is Leave
            &&& spec_react(every, 2) is Leave
            &&& spec_react(every, 3) is TakeBack
        }),
{
}

} // verus!
