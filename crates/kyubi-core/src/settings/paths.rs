// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Precedence for `deep-merge`, path by path (SR-1): at every path inside
//! nested maps the result holds the value of the highest permitted layer
//! that defines the path, and a value that is not a map replaces a map.
//!
//! A path is a list of keys. [`at_path`] follows it through nested maps. A
//! layer's value *leaves a path untouched* when it is a map along the path
//! and stops defining it before its end, so that merging it changes nothing
//! there.
#[cfg(verus_only)]
use super::fold::{
    Placed, contribution, lemma_steps_push, lemma_vfold_push, spec_resolve, steps, value_at, vfold,
};
#[cfg(verus_only)]
use super::layer::{Facts, MetaModel};
#[cfg(verus_only)]
use super::seqs::keep;
#[cfg(verus_only)]
use super::value::{
    ValueModel, deep_merge, fresh_key, has_key, index_of, lemma_deep_merge_maps, lemma_index_of,
    lemma_index_of_is, merged_entry,
};
use vstd::prelude::*;

verus! {

/// SR-1. The value at a path of keys inside nested maps, or `None` when the
/// path leaves the maps.
pub open spec fn at_path(v: ValueModel, path: Seq<Seq<char>>) -> Option<ValueModel>
    decreases path.len(),
{
    if path.len() == 0 {
        Some(v)
    } else {
        match v {
            ValueModel::Map(entries) => if has_key(entries, path[0]) {
                at_path(entries[index_of(entries, path[0])].1, path.drop_first())
            } else {
                None
            },
            _ => None,
        }
    }
}

/// SR-1. Whether a value leaves a path untouched when it is merged in: it
/// is a map, and it has no entry under the path's first key or the value
/// there leaves the rest of the path untouched.
pub open spec fn untouched(v: ValueModel, path: Seq<Seq<char>>) -> bool
    decreases path.len(),
{
    path.len() > 0 && match v {
        ValueModel::Map(entries) => !has_key(entries, path[0]) || untouched(
            entries[index_of(entries, path[0])].1,
            path.drop_first(),
        ),
        _ => false,
    }
}

/// A value that leaves a path untouched has no value there.
proof fn lemma_untouched_has_no_value(v: ValueModel, path: Seq<Seq<char>>)
    requires
        untouched(v, path),
    ensures
        at_path(v, path) is None,
    decreases path.len(),
{
    match v {
        ValueModel::Map(entries) => {
            if has_key(entries, path[0]) {
                lemma_untouched_has_no_value(
                    entries[index_of(entries, path[0])].1,
                    path.drop_first(),
                );
            }
        },
        _ => {},
    }
}

/// The first entry under a key in a list with one more entry at its end.
proof fn lemma_index_of_push(
    e: Seq<(Seq<char>, ValueModel)>,
    x: (Seq<char>, ValueModel),
    key: Seq<char>,
)
    ensures
        index_of(e.push(x), key) == if has_key(e, key) {
            index_of(e, key)
        } else if x.0 == key {
            e.len() as int
        } else {
            e.len() as int + 1
        },
{
    let after = e.push(x);
    lemma_index_of(e, key);
    let at = index_of(e, key);
    if at < e.len() {
        assert(after[at] == e[at]);
        assert forall|m: int| 0 <= m < at implies (#[trigger] after[m]).0 != key by {
            assert(after[m] == e[m]);
        }
        lemma_index_of_is(after, key, at);
    } else if x.0 == key {
        assert forall|m: int| 0 <= m < e.len() implies (#[trigger] after[m]).0 != key by {
            assert(after[m] == e[m]);
        }
        lemma_index_of_is(after, key, e.len() as int);
    } else {
        assert forall|m: int| 0 <= m < after.len() implies (#[trigger] after[m]).0 != key by {
            if m < e.len() {
                assert(after[m] == e[m]);
            }
        }
        lemma_index_of_is(after, key, after.len() as int);
    }
}

/// The first entry under a key in two lists joined.
proof fn lemma_index_of_concat(
    x: Seq<(Seq<char>, ValueModel)>,
    y: Seq<(Seq<char>, ValueModel)>,
    key: Seq<char>,
)
    ensures
        index_of(x + y, key) == if has_key(x, key) {
            index_of(x, key)
        } else {
            x.len() + index_of(y, key)
        },
{
    let joined = x + y;
    lemma_index_of(x, key);
    lemma_index_of(y, key);
    let ix = index_of(x, key);
    let iy = index_of(y, key);
    if ix < x.len() {
        assert(joined[ix] == x[ix]);
        assert forall|m: int| 0 <= m < ix implies (#[trigger] joined[m]).0 != key by {
            assert(joined[m] == x[m]);
        }
        lemma_index_of_is(joined, key, ix);
    } else {
        let at = x.len() + iy;
        if iy < y.len() {
            assert(joined[at] == y[iy]);
        }
        assert forall|m: int| 0 <= m < at implies (#[trigger] joined[m]).0 != key by {
            if m < x.len() {
                assert(joined[m] == x[m]);
            } else {
                assert(joined[m] == y[m - x.len()]);
            }
        }
        lemma_index_of_is(joined, key, at);
    }
}

/// Keeping the entries whose key `base` lacks keeps the first entry under a
/// key that `base` lacks.
proof fn lemma_fresh_entries_keep_the_first(
    e: Seq<(Seq<char>, ValueModel)>,
    base: Seq<(Seq<char>, ValueModel)>,
    key: Seq<char>,
)
    requires
        !has_key(base, key),
    ensures
        has_key(keep(e, fresh_key(base)), key) <==> has_key(e, key),
        has_key(e, key) ==> keep(e, fresh_key(base))[index_of(keep(e, fresh_key(base)), key)]
            == e[index_of(e, key)],
    decreases e.len(),
{
    let pred = fresh_key(base);
    if e.len() > 0 {
        let t = e.drop_last();
        let x = e.last();
        assert(e =~= t.push(x));
        lemma_fresh_entries_keep_the_first(t, base, key);
        lemma_index_of_push(t, x, key);
        lemma_index_of(t, key);
        let kt = keep(t, pred);
        if pred(x) {
            lemma_index_of_push(kt, x, key);
            lemma_index_of(kt, key);
            assert(keep(e, pred) == kt.push(x));
            if has_key(t, key) {
                assert(kt.push(x)[index_of(kt, key)] == kt[index_of(kt, key)]);
                assert(e[index_of(t, key)] == t[index_of(t, key)]);
            } else if x.0 == key {
                assert(kt.push(x)[kt.len() as int] == x);
                assert(e[t.len() as int] == x);
            }
        } else {
            assert(keep(e, pred) == kt);
            assert(x.0 != key);
            if has_key(t, key) {
                assert(e[index_of(t, key)] == t[index_of(t, key)]);
            }
        }
    }
}

/// What the merge of two maps holds under a key.
proof fn lemma_merged_map_under_a_key(
    b: Seq<(Seq<char>, ValueModel)>,
    o: Seq<(Seq<char>, ValueModel)>,
    key: Seq<char>,
)
    ensures
        ({
            let merged = deep_merge(ValueModel::Map(b), ValueModel::Map(o))->Map_0;
            &&& deep_merge(ValueModel::Map(b), ValueModel::Map(o)) is Map
            &&& has_key(merged, key) <==> has_key(b, key) || has_key(o, key)
            &&& has_key(b, key) ==> merged[index_of(merged, key)] == merged_entry(
                b[index_of(b, key)],
                o,
            )
            &&& !has_key(b, key) && has_key(o, key) ==> merged[index_of(merged, key)] == o[index_of(
                o,
                key,
            )]
        }),
{
    lemma_deep_merge_maps(b, o);
    let head = Seq::new(b.len(), |i: int| merged_entry(b[i], o));
    let extra = keep(o, fresh_key(b));
    let merged = head + extra;
    lemma_index_of(b, key);
    lemma_index_of(head, key);
    lemma_index_of_concat(head, extra, key);
    let at = index_of(b, key);
    // The head has the keys of `b`, entry by entry.
    assert forall|m: int| 0 <= m < b.len() implies (#[trigger] head[m]).0 == b[m].0 by {}
    if at < b.len() {
        assert(head[at].0 == key);
        assert forall|m: int| 0 <= m < at implies (#[trigger] head[m]).0 != key by {
            assert(b[m].0 != key);
        }
        lemma_index_of_is(head, key, at);
        assert(merged[at] == head[at]);
    } else {
        assert forall|m: int| 0 <= m < head.len() implies (#[trigger] head[m]).0 != key by {
            assert(b[m].0 != key);
        }
        lemma_index_of_is(head, key, head.len() as int);
        lemma_fresh_entries_keep_the_first(o, b, key);
        lemma_index_of(extra, key);
        if has_key(o, key) {
            assert(merged[head.len() + index_of(extra, key)] == extra[index_of(extra, key)]);
        }
    }
}

/// SR-1. `deep-merge` of two values, path by path. A value of `over` that is
/// not a map shows at its path in the result, whatever `base` holds there:
/// a non-map value replaces a map. And a path `over` leaves untouched holds
/// in the result what it held in `base`.
pub proof fn lemma_sr1_deep_merge_by_path(base: ValueModel, over: ValueModel, path: Seq<Seq<char>>)
    ensures
        at_path(over, path) is Some && !(at_path(over, path)->0 is Map) ==> at_path(
            deep_merge(base, over),
            path,
        ) == at_path(over, path),
        untouched(over, path) ==> at_path(deep_merge(base, over), path) == at_path(base, path),
    decreases path.len(),
{
    if path.len() > 0 {
        let key = path[0];
        let rest = path.drop_first();
        match (base, over) {
            (ValueModel::Map(b), ValueModel::Map(o)) => {
                lemma_merged_map_under_a_key(b, o, key);
                lemma_index_of(b, key);
                let merged = deep_merge(base, over)->Map_0;
                if has_key(b, key) {
                    let entry = b[index_of(b, key)];
                    assert(entry.0 == key);
                    if has_key(o, key) {
                        lemma_index_of(o, key);
                        let child = o[index_of(o, key)].1;
                        assert(merged_entry(entry, o) == (entry.0, deep_merge(entry.1, child)));
                        lemma_sr1_deep_merge_by_path(entry.1, child, rest);
                    } else {
                        lemma_index_of(o, key);
                        assert(merged_entry(entry, o) == entry);
                    }
                } else if has_key(o, key) {
                    if untouched(over, path) {
                        lemma_untouched_has_no_value(o[index_of(o, key)].1, rest);
                    }
                }
            },
            (_, ValueModel::Map(o)) => {
                if untouched(over, path) {
                    lemma_untouched_has_no_value(over, path);
                }
            },
            _ => {},
        }
    }
}

/// The layers after `n` that leave a path untouched leave the result as it
/// was there.
proof fn lemma_untouched_layers_keep_a_path(
    s: Seq<Placed>,
    n: int,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
    path: Seq<Seq<char>>,
)
    requires
        meta.merge is DeepMerge,
        meta.order is None,
        0 <= n <= s.len(),
        forall|i: int|
            n <= i < s.len() && contribution(#[trigger] s[i], key, meta, facts) is Some
                ==> untouched(value_at(s[i], key), path) && !(s[i].layer.key.scope is Policy),
    ensures
        at_path(vfold(meta, steps(s, key, meta, facts)).acc, path) == at_path(
            vfold(meta, steps(s.take(n), key, meta, facts)).acc,
            path,
        ),
    decreases s.len() - n,
{
    if n == s.len() {
        assert(s.take(n) =~= s);
    } else {
        let t = s.drop_last();
        let last = s.last();
        assert(last == s[s.len() - 1]);
        assert forall|i: int|
            n <= i < t.len() && contribution(
                #[trigger] t[i],
                key,
                meta,
                facts,
            ) is Some implies untouched(value_at(t[i], key), path) && !(
        t[i].layer.key.scope is Policy) by {
            assert(t[i] == s[i]);
        }
        lemma_untouched_layers_keep_a_path(t, n, key, meta, facts, path);
        assert(t.take(n) =~= s.take(n));
        match contribution(last, key, meta, facts) {
            Some(step) => {
                let before = vfold(meta, steps(t, key, meta, facts));
                lemma_vfold_push(meta, steps(t, key, meta, facts), step);
                lemma_sr1_deep_merge_by_path(before.acc, step.value, path);
            },
            None => {},
        }
    }
}

/// SR-1. Precedence for `deep-merge`. For a `deep-merge` setting that is
/// not security-ordered: if the layer at `top` contributes a value that
/// holds a non-map value at a path, and every later layer that contributes
/// leaves the path untouched and is no policy layer, then the result holds
/// that value at the path. So at every path the value is that of the highest
/// permitted layer that defines the path, and a non-map value replaces a
/// map.
pub proof fn lemma_sr1_deep_merge_takes_the_highest_layer_at_each_path(
    s: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
    top: int,
    path: Seq<Seq<char>>,
)
    requires
        meta.merge is DeepMerge,
        meta.order is None,
        0 <= top < s.len(),
        contribution(s[top], key, meta, facts) is Some,
        at_path(value_at(s[top], key), path) is Some,
        !(at_path(value_at(s[top], key), path)->0 is Map),
        forall|i: int|
            top < i < s.len() && contribution(#[trigger] s[i], key, meta, facts) is Some
                ==> untouched(value_at(s[i], key), path) && !(s[i].layer.key.scope is Policy),
    ensures
        at_path(spec_resolve(s, key, meta, facts).value, path) == at_path(
            value_at(s[top], key),
            path,
        ),
{
    lemma_untouched_layers_keep_a_path(s, top + 1, key, meta, facts, path);
    let head = s.take(top + 1);
    assert(head.drop_last() =~= s.take(top));
    assert(head.last() == s[top]);
    let step = contribution(s[top], key, meta, facts)->0;
    let before = vfold(meta, steps(s.take(top), key, meta, facts));
    lemma_vfold_push(meta, steps(s.take(top), key, meta, facts), step);
    lemma_sr1_deep_merge_by_path(before.acc, step.value, path);
}

/// SR-1. Precedence for `deep-merge`, where no layer defines a path: when
/// every layer that contributes leaves the path untouched and is no policy
/// layer, the result holds there what the default holds.
pub proof fn lemma_sr1_deep_merge_keeps_the_default_elsewhere(
    s: Seq<Placed>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
    path: Seq<Seq<char>>,
)
    requires
        meta.merge is DeepMerge,
        meta.order is None,
        forall|i: int|
            0 <= i < s.len() && contribution(#[trigger] s[i], key, meta, facts) is Some
                ==> untouched(value_at(s[i], key), path) && !(s[i].layer.key.scope is Policy),
    ensures
        at_path(spec_resolve(s, key, meta, facts).value, path) == at_path(meta.default, path),
{
    lemma_untouched_layers_keep_a_path(s, 0, key, meta, facts, path);
    assert(s.take(0) =~= Seq::<Placed>::empty());
}

} // verus!
