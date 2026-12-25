// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What is written after a move on the space rail (component 162 of
//! [verification.md](../../../../docs/verification.md), RA-11 and RA-12), and
//! that the rail afterwards is the one the move asked for (RA-5).
#[cfg(verus_only)]
use super::listing::{lemma_rail_entries, lemma_rail_once, spec_before, spec_on_rail, spec_places};
#[cfg(verus_only)]
use super::moving::{spec_dealt, spec_in_line, spec_lent};
#[cfg(verus_only)]
use super::orders::lemma_less_total;
use super::orders::{effective, held, lent, own, same};
#[cfg(verus_only)]
use super::{
    ArrangedModel, ShareIssue, lemma_ra5_the_rail_after_a_move, lemma_ra12_no_move_is_lost,
    spec_arranged, spec_arranged_at, spec_change, spec_effective, spec_given, spec_given_out,
    spec_held, spec_kept_after, spec_lands, spec_less, spec_moves_well, spec_noted, spec_orders_at,
    spec_own_after, spec_rail, spec_rail_entries, spec_read, spec_readable, spec_shares,
    spec_shown, spec_spaces, spec_tab, spec_tabs, spec_writable, spec_written,
};
use super::{ArrangedSpace, KeptOrder, OrderWrite, RailSpace, ShareOrderPermit, SpaceTab};
use crate::settings::bytes_copy;
use vstd::prelude::*;

verus! {

// What `arrange` hands to the other parts.
/// The spaces as [`super::rail`] is given them.
pub(super) fn tabs(spaces: &[ArrangedSpace]) -> (tabs: Vec<RailSpace>)
    ensures
        spec_spaces(tabs@) == spec_tabs(spec_arranged(spaces@)),
{
    let ghost all = spec_tabs(spec_arranged(spaces@));
    let mut tabs: Vec<RailSpace> = Vec::new();
    let mut i: usize = 0;
    while i < spaces.len()
        invariant
            all == spec_tabs(spec_arranged(spaces@)),
            i <= spaces@.len(),
            spec_spaces(tabs@) == all.take(i as int),
        decreases spaces@.len() - i,
    {
        let one = &spaces[i];
        let tab = RailSpace {
            space: one.space,
            top_level: one.top_level,
            choice: one.choice,
            order: held(effective(lent(&one.kept), lent(&one.shared))),
        };
        assert(tab@ == all[i as int]);
        let ghost before = tabs@;
        tabs.push(tab);
        assert(spec_spaces(tabs@) =~= spec_spaces(before).push(tab@));
        assert(all.take(i + 1) =~= all.take(i as int).push(all[i as int]));
        i += 1;
    }
    assert(all.take(all.len() as int) =~= all);
    tabs
}

/// The orders of the rail, by place.
pub(super) fn orders_at<'a>(tabs: &'a [RailSpace], places: &[usize]) -> (orders: Vec<
    Option<&'a [u8]>,
>)
    requires
        spec_places(places@) == spec_rail_entries(spec_spaces(tabs@)),
    ensures
        spec_lent(orders@) == spec_orders_at(spec_spaces(tabs@), spec_places(places@)),
{
    let ghost all = spec_spaces(tabs@);
    let ghost rail = spec_places(places@);
    let mut orders: Vec<Option<&'a [u8]>> = Vec::new();
    proof {
        lemma_rail_once(all);
    }
    let mut p: usize = 0;
    while p < places.len()
        invariant
            all == spec_spaces(tabs@),
            rail == spec_places(places@),
            forall|a: int| 0 <= a < rail.len() ==> spec_on_rail(all, #[trigger] rail[a]),
            p <= places@.len(),
            orders@.len() == p,
            forall|q: int|
                0 <= q < p ==> spec_given(#[trigger] orders@[q]) == spec_orders_at(all, rail)[q],
        decreases places@.len() - p,
    {
        assert(rail[p as int] == places@[p as int]);
        assert(spec_on_rail(all, rail[p as int]));
        orders.push(lent(&tabs[places[p]].order));
        p += 1;
    }
    assert(spec_lent(orders@) =~= spec_orders_at(all, rail));
    orders
}

/// An order that a space has counts.
proof fn lemma_effective_counts(one: ArrangedModel)
    ensures
        spec_read(spec_tab(one).order) == spec_tab(one).order,
        spec_tab(one).order matches Some(order) ==> spec_readable(order),
{
}

/// The orders of the rail are in its order.
pub(super) proof fn lemma_in_line(spaces: Seq<ArrangedModel>)
    ensures
        spec_in_line(spec_orders_at(spec_tabs(spaces), spec_rail_entries(spec_tabs(spaces)))),
{
    let all = spec_tabs(spaces);
    let places = spec_rail_entries(all);
    let orders = spec_orders_at(all, places);
    lemma_rail_entries(all);
    lemma_rail_once(all);
    assert forall|p: int| 0 <= p < orders.len() implies spec_read(#[trigger] orders[p]) == orders[p]
        && (orders[p] matches Some(order) ==> spec_readable(order)) by {
        assert(spec_on_rail(all, places[p]));
        lemma_effective_counts(spaces[places[p]]);
    }
    assert forall|p: int, q: int|
        #![trigger orders[p], orders[q]]
        0 <= p < q < orders.len() implies match (orders[p], orders[q]) {
        (Some(a), Some(b)) => !spec_less(b, a),
        (None, Some(_)) => false,
        _ => true,
    } by {
        assert(spec_before(all, places[p], places[q]));
        if let (Some(a), Some(b)) = (orders[p], orders[q]) {
            lemma_less_total(a, b);
        }
    }
}

// The writes.
/// Whether a write, or none, says of one space what it must.
pub(super) open spec fn spec_says(
    one: ArrangedModel,
    order: Option<Seq<u8>>,
    sharing: bool,
    write: Option<OrderWrite>,
) -> bool {
    match write {
        None => spec_kept_after(one, order, sharing) is Unchanged && !spec_shares(
            one,
            order,
            sharing,
        ),
        Some(it) => {
            &&& !(spec_kept_after(one, order, sharing) is Unchanged) || spec_shares(
                one,
                order,
                sharing,
            )
            &&& it.kept@ == spec_kept_after(one, order, sharing)
            &&& it.share is Some <==> spec_shares(one, order, sharing)
            &&& it.share matches Some(permit) ==> permit@.space == one.space && Some(permit@.order)
                == spec_own_after(one, order) && permit.issued_under() == (ShareIssue {
                one,
                order,
                sharing,
            })
        },
    }
}

/// Whether a space may be given this order: the one it has, or one that Kyubi
/// writes.
pub(super) open spec fn spec_may_have(one: ArrangedModel, order: Option<Seq<u8>>) -> bool {
    order == spec_effective(one.kept, one.shared) || (order matches Some(new) && spec_writable(new))
}

/// The order that a space has once the writes are noted.
pub(super) open spec fn spec_then(one: ArrangedModel, writes: Seq<(u64, OrderWrite)>) -> Option<
    Seq<u8>,
> {
    spec_effective(spec_held(one.kept, spec_change(writes, one.space)), one.shared)
}

/// What is written of one space that has `order` after the move (RA-11 and
/// RA-12).
fn write_of(one: &ArrangedSpace, order: Option<&[u8]>, sharing: bool) -> (write: Option<OrderWrite>)
    requires
        spec_may_have(one@, spec_given(order)),
    ensures
        spec_says(one@, spec_given(order), sharing, write),
{
    let (kept, shared, sent) = (lent(&one.kept), lent(&one.shared), lent(&one.sent));
    let mine = if same(order, effective(kept, shared)) {
        own(kept)
    } else {
        order
    };
    let shows = one.top_level && !matches!(one.choice, SpaceTab::Hidden);
    let on_the_way = if sent.is_some() {
        sent
    } else {
        shared
    };
    let share = match mine {
        Some(bytes) if sharing && shows && !same(mine, on_the_way) => Some(
            ShareOrderPermit {
                space: one.space,
                order: bytes_copy(bytes),
                _issued: Ghost(ShareIssue { one: one@, order: spec_given(order), sharing }),
            },
        ),
        _ => None,
    };
    let change = match mine {
        Some(_) if sharing && one.top_level && sent.is_none() && same(mine, shared) => {
            KeptOrder::Drop
        },
        Some(bytes) if !same(mine, own(kept)) => KeptOrder::Keep(bytes_copy(bytes)),
        _ => KeptOrder::Unchanged,
    };
    if share.is_none() && matches!(change, KeptOrder::Unchanged) {
        None
    } else {
        Some(OrderWrite { kept: change, share })
    }
}

/// Whether the writes say what they must of the first `n` places of the rail:
/// the write `w` of the place `at[w]`.
pub(super) open spec fn spec_reports(
    spaces: Seq<ArrangedModel>,
    places: Seq<int>,
    new: Seq<Option<Seq<u8>>>,
    sharing: bool,
    writes: Seq<(u64, OrderWrite)>,
    at: Seq<int>,
    n: int,
) -> bool {
    &&& at.len() == writes.len()
    &&& forall|w: int|
        #![trigger writes[w]]
        #![trigger at[w]]
        0 <= w < writes.len() ==> {
            &&& 0 <= at[w] < n
            &&& writes[w].0 == spaces[places[at[w]]].space
            &&& spec_says(spaces[places[at[w]]], new[at[w]], sharing, Some(writes[w].1))
        }
    &&& forall|v: int, w: int| #![trigger at[v], at[w]] 0 <= v < w < at.len() ==> at[v] < at[w]
    &&& forall|p: int|
        0 <= p < n && !(#[trigger] at.contains(p)) ==> spec_says(
            spaces[places[p]],
            new[p],
            sharing,
            None,
        )
}

/// What is written for a move, by the orders before it and the new ones.
pub(super) fn writes(
    spaces: &[ArrangedSpace],
    places: &[usize],
    before: &[Option<&[u8]>],
    fresh: &[Option<Vec<u8>>],
    sharing: bool,
) -> (out: (Vec<(u64, OrderWrite)>, Ghost<Seq<int>>))
    requires
        before@.len() == places@.len(),
        fresh@.len() == places@.len(),
        forall|p: int| 0 <= p < places@.len() ==> #[trigger] places@[p] < spaces@.len(),
        forall|p: int|
            0 <= p < places@.len() ==> spec_may_have(
                spec_arranged(spaces@)[#[trigger] spec_places(places@)[p]],
                spec_dealt(spec_lent(before@), fresh@)[p],
            ),
    ensures
        spec_reports(
            spec_arranged(spaces@),
            spec_places(places@),
            spec_dealt(spec_lent(before@), fresh@),
            sharing,
            out.0@,
            out.1@,
            places@.len() as int,
        ),
{
    let ghost all = spec_arranged(spaces@);
    let ghost rail = spec_places(places@);
    let ghost new = spec_dealt(spec_lent(before@), fresh@);
    let mut writes: Vec<(u64, OrderWrite)> = Vec::new();
    let ghost mut at: Seq<int> = Seq::empty();
    let mut p: usize = 0;
    while p < places.len()
        invariant
            all == spec_arranged(spaces@),
            rail == spec_places(places@),
            new == spec_dealt(spec_lent(before@), fresh@),
            before@.len() == places@.len(),
            fresh@.len() == places@.len(),
            forall|p: int| 0 <= p < places@.len() ==> #[trigger] places@[p] < spaces@.len(),
            forall|p: int|
                0 <= p < places@.len() ==> spec_may_have(all[#[trigger] rail[p]], new[p]),
            p <= places@.len(),
            spec_reports(all, rail, new, sharing, writes@, at, p as int),
        decreases places@.len() - p,
    {
        let one = &spaces[places[p]];
        let order = match &fresh[p] {
            Some(bytes) => Some(bytes.as_slice()),
            None => before[p],
        };
        assert(rail[p as int] == places@[p as int]);
        assert(all[rail[p as int]] == one@);
        assert(spec_given(order) == new[p as int]);
        let ghost had = at;
        if let Some(write) = write_of(one, order, sharing) {
            proof {
                at = at.push(p as int);
                assert(at[had.len() as int] == p);
            }
            writes.push((one.space, write));
        }
        proof {
            assert forall|q: int| 0 <= q < p + 1 && !(#[trigger] at.contains(q)) implies spec_says(
                all[rail[q]],
                new[q],
                sharing,
                None,
            ) by {
                if had.contains(q) {
                    let w = had.index_of(q);
                    assert(at[w] == q);
                }
            }
        }
        p += 1;
    }
    (writes, Ghost(at))
}

/// What the writes say of the space at a place, and nothing else of it.
proof fn lemma_change(
    spaces: Seq<ArrangedModel>,
    writes: Seq<(u64, OrderWrite)>,
    at: Seq<int>,
    new: Seq<Option<Seq<u8>>>,
    sharing: bool,
    p: int,
)
    requires
        ({
            let places = spec_rail_entries(spec_tabs(spaces));
            &&& new.len() == places.len()
            &&& 0 <= p < places.len()
            &&& spec_reports(spaces, places, new, sharing, writes, at, places.len() as int)
            &&& spec_may_have(spaces[places[p]], new[p])
        }),
    ensures
        ({
            let one = spaces[spec_rail_entries(spec_tabs(spaces))[p]];
            &&& spec_change(writes, one.space) == spec_kept_after(one, new[p], sharing)
            &&& spec_effective(spec_held(one.kept, spec_change(writes, one.space)), one.shared)
                == new[p]
            &&& spec_written(one, writes, sharing)
        }),
{
    let all = spec_tabs(spaces);
    let places = spec_rail_entries(all);
    let one = spaces[places[p]];
    lemma_rail_once(all);
    lemma_ra12_no_move_is_lost(one, new[p], sharing);
    assert forall|w: int|
        0 <= w < writes.len() && (#[trigger] writes[w]).0 == one.space implies at[w] == p by {
        let q = at[w];
        assert(spec_on_rail(all, places[p]) && spec_on_rail(all, places[q]));
        assert(spec_rail(all)[q] == all[places[q]].space);
        assert(spec_rail(all)[p] == all[places[p]].space);
    }
    if at.contains(p) {
        let w = at.index_of(p);
        assert(writes[w].0 == one.space);
    }
}

/// RA-5 to RA-12 for the writes of a move, from the new orders.
pub(super) proof fn lemma_noted(
    spaces: Seq<ArrangedModel>,
    writes: Seq<(u64, OrderWrite)>,
    at: Seq<int>,
    new: Seq<Option<Seq<u8>>>,
    from: int,
    to: int,
    sharing: bool,
)
    requires
        ({
            let places = spec_rail_entries(spec_tabs(spaces));
            let old = spec_orders_at(spec_tabs(spaces), places);
            &&& new.len() == places.len()
            &&& 0 <= from < places.len()
            &&& 0 <= to < places.len()
            &&& spec_reports(spaces, places, new, sharing, writes, at, places.len() as int)
            &&& spec_lands(old, new, from, to)
            &&& spec_given_out(old, new, from, to)
        }),
    ensures
        ({
            let rail = spec_shown(spaces);
            let places = spec_rail_entries(spec_tabs(spaces));
            &&& spec_shown(spec_noted(spaces, writes)) == rail.remove(from).insert(to, rail[from])
            &&& spec_moves_well(spaces, writes, rail[from], to)
            &&& forall|p: int|
                0 <= p < places.len() ==> spec_written(
                    spaces[#[trigger] places[p]],
                    writes,
                    sharing,
                ) && spec_may_have(spaces[places[p]], spec_then(spaces[places[p]], writes))
            &&& forall|c: int, d: int|
                #![trigger writes[c], writes[d]]
                0 <= c < d < writes.len() ==> writes[c].0 != writes[d].0
            &&& forall|c: int| 0 <= c < writes.len() ==> rail.contains((#[trigger] writes[c]).0)
        }),
{
    let all = spec_tabs(spaces);
    let later = spec_tabs(spec_noted(spaces, writes));
    let places = spec_rail_entries(all);
    let old = spec_orders_at(all, places);
    let rail = spec_shown(spaces);
    lemma_rail_once(all);
    assert forall|p: int| 0 <= p < places.len() implies {
        &&& spec_written(spaces[#[trigger] places[p]], writes, sharing)
        &&& spec_may_have(spaces[places[p]], spec_then(spaces[places[p]], writes))
        &&& later[places[p]].order == new[p]
    } by {
        assert(spec_on_rail(all, places[p]));
        lemma_may_have(spaces, new, from, to, p);
        lemma_change(spaces, writes, at, new, sharing, p);
    }
    assert(spec_orders_at(later, places) =~= new);
    assert(rail.index_of(rail[from]) == from);
    assert forall|i: int|
        0 <= i < all.len() && #[trigger] places.contains(i) && later[i].order
            != all[i].order implies spec_read(later[i].order) is Some by {
        let p = places.index_of(i);
        assert(places[p] == i);
        lemma_may_have(spaces, new, from, to, p);
    }
    lemma_ra5_the_rail_after_a_move(all, later, from, to);
    assert forall|c: int| 0 <= c < writes.len() implies rail.contains((#[trigger] writes[c]).0) by {
        assert(spec_on_rail(all, places[at[c]]));
        assert(rail[at[c]] == writes[c].0);
    }
    assert forall|c: int, d: int|
        #![trigger writes[c], writes[d]]
        0 <= c < d < writes.len() implies writes[c].0 != writes[d].0 by {
        assert(at[c] < at[d]);
        assert(spec_on_rail(all, places[at[c]]) && spec_on_rail(all, places[at[d]]));
        assert(rail[at[c]] == writes[c].0 && rail[at[d]] == writes[d].0);
    }
}

/// A place gets the order it had, or one that Kyubi writes.
pub(super) proof fn lemma_may_have(
    spaces: Seq<ArrangedModel>,
    new: Seq<Option<Seq<u8>>>,
    from: int,
    to: int,
    p: int,
)
    requires
        ({
            let places = spec_rail_entries(spec_tabs(spaces));
            &&& 0 <= p < places.len()
            &&& spec_given_out(spec_orders_at(spec_tabs(spaces), places), new, from, to)
        }),
    ensures
        spec_may_have(spaces[spec_rail_entries(spec_tabs(spaces))[p]], new[p]),
{
    let all = spec_tabs(spaces);
    lemma_rail_once(all);
    assert(spec_on_rail(all, spec_rail_entries(all)[p]));
    assert(new[p] == new[p]);
}

/// RA-12, written out: what a permit says is what its space keeps, and neither
/// on its way nor there.
pub(super) proof fn lemma_sent_written_out(
    spaces: Seq<ArrangedSpace>,
    writes: Seq<(u64, OrderWrite)>,
    sharing: bool,
)
    requires
        ({
            let all = spec_arranged(spaces);
            let places = spec_rail_entries(spec_tabs(all));
            &&& forall|p: int|
                0 <= p < places.len() ==> spec_written(all[#[trigger] places[p]], writes, sharing)
                    && spec_may_have(all[places[p]], spec_then(all[places[p]], writes))
            &&& forall|c: int|
                0 <= c < writes.len() ==> spec_shown(all).contains((#[trigger] writes[c]).0)
        }),
    ensures
        forall|c: int, i: int|
            #![trigger writes[c], spec_arranged_at(spaces, i, writes[c].0)]
            0 <= c < writes.len() && spec_arranged_at(spaces, i, writes[c].0) ==> (
            writes[c].1.share matches Some(permit) ==> {
                &&& sharing
                &&& spaces[i].top_level
                &&& !(spaces[i].choice is Hidden)
                &&& permit@.space == spaces[i].space
                &&& 1 <= permit@.order.len() <= 50
                &&& spec_held(spaces[i]@.kept, writes[c].1.kept@) == Some(permit@.order)
                &&& spaces[i]@.sent != Some(permit@.order)
                &&& spaces[i]@.sent is None ==> spaces[i]@.shared != Some(permit@.order)
            }),
{
    let all = spec_arranged(spaces);
    let tabs = spec_tabs(all);
    let places = spec_rail_entries(tabs);
    lemma_rail_once(tabs);
    assert forall|c: int, i: int|
        #![trigger writes[c], spec_arranged_at(spaces, i, writes[c].0)]
        0 <= c < writes.len() && spec_arranged_at(spaces, i, writes[c].0)
            && writes[c].1.share is Some implies ({
        let permit = writes[c].1.share->0;
        &&& sharing
        &&& spaces[i].top_level
        &&& !(spaces[i].choice is Hidden)
        &&& permit@.space == spaces[i].space
        &&& 1 <= permit@.order.len() <= 50
        &&& spec_held(spaces[i]@.kept, writes[c].1.kept@) == Some(permit@.order)
        &&& spaces[i]@.sent != Some(permit@.order)
        &&& spaces[i]@.sent is None ==> spaces[i]@.shared != Some(permit@.order)
    }) by {
        let name = writes[c].0;
        assert(spec_shown(all).contains(name));
        let p = spec_shown(all).index_of(name);
        let j = places[p];
        assert(spec_on_rail(tabs, j));
        assert(tabs[j].space == name && tabs[i].space == name);
        assert(i == j) by {
            if i < j {
                assert(tabs[i].space != tabs[j].space);
            } else if j < i {
                assert(spaces[j].space == name);
            }
        }
        let one = all[j];
        assert(spec_written(one, writes, sharing));
        let permit = writes[c].1.share->0;
        let order = spec_then(one, writes);
        assert(spec_shares(one, order, sharing));
        assert(spec_own_after(one, order) == Some(permit@.order));
        assert(spec_writable(permit@.order));
    }
}

} // verus!
