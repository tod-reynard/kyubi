// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Setting values as plain data, and the operations the merge kinds need:
//! equality, copying, `deep-merge` and `union`.
//!
//! A [`Value`] is what `kyubi-settings` converts a parsed JSONC, TOML or YAML
//! value into. Its model, [`ValueModel`], is what every specification of the
//! resolver speaks of.
//!
//! - A map is an ordered list of entries. A key is looked up by its first
//!   entry, and two maps are equal when they hold the same entries in the same
//!   order.
//! - A set is a [`Value::List`]. Its members are compared with
//!   [`Value::same`], repeats are allowed and mean nothing more, and the empty
//!   set is the list with no element.
use super::seqs::str_eq;
#[cfg(verus_only)]
use super::seqs::{keep, lemma_keep_step};
use vstd::prelude::*;

verus! {

/// The model of a [`Value`]: the same tree over sequences.
pub ghost enum ValueModel {
    /// A boolean.
    Bool(bool),
    /// An integer.
    Int(i64),
    /// A variant of an enumeration, by its position in the declaration.
    Enum(u16),
    /// Text.
    Str(Seq<char>),
    /// A list, or a set held as a list.
    List(Seq<ValueModel>),
    /// A map, as its entries in order.
    Map(Seq<(Seq<char>, ValueModel)>),
}

/// The models of a list's elements.
pub open spec fn list_model(items: Seq<Value>) -> Seq<ValueModel> {
    Seq::new(items.len(), |i: int| items[i]@)
}

/// The models of a map's entries.
pub open spec fn entries_model(entries: Seq<(String, Value)>) -> Seq<(Seq<char>, ValueModel)> {
    Seq::new(entries.len(), |i: int| (entries[i].0@, entries[i].1@))
}

/// The position of the first entry under `key`, or the number of entries when
/// none has that key.
pub open spec fn index_of(entries: Seq<(Seq<char>, ValueModel)>, key: Seq<char>) -> int
    decreases entries.len(),
{
    if entries.len() == 0 {
        0
    } else if entries[0].0 == key {
        0
    } else {
        1 + index_of(entries.drop_first(), key)
    }
}

/// Whether some entry has the key.
pub open spec fn has_key(entries: Seq<(Seq<char>, ValueModel)>, key: Seq<char>) -> bool {
    index_of(entries, key) < entries.len()
}

/// The value of the first entry under `key`.
pub open spec fn lookup(entries: Seq<(Seq<char>, ValueModel)>, key: Seq<char>) -> Option<
    ValueModel,
> {
    if has_key(entries, key) {
        Some(entries[index_of(entries, key)].1)
    } else {
        None
    }
}

/// The entries whose key `base` does not have.
pub open spec fn fresh_key(base: Seq<(Seq<char>, ValueModel)>) -> spec_fn(
    (Seq<char>, ValueModel),
) -> bool {
    |entry: (Seq<char>, ValueModel)| !has_key(base, entry.0)
}

/// SR-1, SR-10. `deep-merge`: two maps merge entry by entry, and anything
/// else is replaced by `over`.
///
/// The merged map keeps the entries of `base` in their order. An entry whose
/// key `over` also has becomes the merge of the two values, taken from the
/// first entry of `over` under that key. The entries of `over` whose key
/// `base` lacks follow, in their order. The recursion descends into `over`,
/// so it ends.
pub open spec fn deep_merge(base: ValueModel, over: ValueModel) -> ValueModel
    decreases over,
{
    match (base, over) {
        (ValueModel::Map(b), ValueModel::Map(o)) => ValueModel::Map(
            Seq::new(
                b.len(),
                |i: int|
                    {
                        let j = index_of(o, b[i].0);
                        if 0 <= j < o.len() {
                            (b[i].0, deep_merge(b[i].1, o[j].1))
                        } else {
                            b[i]
                        }
                    },
            ) + keep(o, fresh_key(b)),
        ),
        _ => over,
    }
}

/// One entry of `base` after `deep-merge` with the entries `over`.
pub open spec fn merged_entry(
    entry: (Seq<char>, ValueModel),
    over: Seq<(Seq<char>, ValueModel)>,
) -> (Seq<char>, ValueModel) {
    let j = index_of(over, entry.0);
    if 0 <= j < over.len() {
        (entry.0, deep_merge(entry.1, over[j].1))
    } else {
        entry
    }
}

/// The values that are members of `items`.
pub open spec fn is_in(items: Seq<ValueModel>) -> spec_fn(ValueModel) -> bool {
    |v: ValueModel| items.contains(v)
}

/// The values that are not members of `items`.
pub open spec fn not_in(items: Seq<ValueModel>) -> spec_fn(ValueModel) -> bool {
    |v: ValueModel| !items.contains(v)
}

/// The union of two sets held as lists: `a`, then the members of `b` that
/// `a` lacks.
pub open spec fn list_union(a: Seq<ValueModel>, b: Seq<ValueModel>) -> Seq<ValueModel> {
    a + keep(b, not_in(a))
}

/// The intersection of two sets held as lists: the members of `a` that `b`
/// has too.
pub open spec fn list_inter(a: Seq<ValueModel>, b: Seq<ValueModel>) -> Seq<ValueModel> {
    keep(a, is_in(b))
}

/// SR-1. `union`: two sets are united, and anything else is replaced by
/// `over`.
pub open spec fn value_union(base: ValueModel, over: ValueModel) -> ValueModel {
    match (base, over) {
        (ValueModel::List(a), ValueModel::List(b)) => ValueModel::List(list_union(a, b)),
        _ => over,
    }
}

/// SR-21. Whether a value is the empty set: a list with no element.
pub open spec fn is_empty_set(v: ValueModel) -> bool {
    match v {
        ValueModel::List(items) => items.len() == 0,
        _ => false,
    }
}

/// SR-8, SR-17. Whether two lists hold the same members, read as sets: every
/// member of one is a member of the other, whatever their order and however
/// often a member repeats.
pub open spec fn same_members(a: Seq<ValueModel>, b: Seq<ValueModel>) -> bool {
    forall|e: ValueModel|
        #![trigger a.contains(e)]
        #![trigger b.contains(e)]
        a.contains(e) <==> b.contains(e)
}

/// A setting's value, as plain data.
///
/// `kyubi-settings` builds one from each value it parsed and validated. A
/// value may hold text the user wrote, so its `Debug` form names its shape
/// and never its content.
pub enum Value {
    /// A boolean.
    Bool(bool),
    /// An integer.
    Int(i64),
    /// A variant of an enumeration, by its position in the declaration. A
    /// safety order on an enumeration lists its variants from the safest on,
    /// so the lower position is the safer value.
    Enum(u16),
    /// Text.
    Str(String),
    /// A list, or a set held as a list.
    List(Vec<Value>),
    /// A map, as its entries in the order the file gave them.
    Map(Vec<(String, Value)>),
}

/// The model of a value. The recursion descends into the value, so it ends.
pub open spec fn value_model(v: Value) -> ValueModel
    decreases v,
{
    match v {
        Value::Bool(b) => ValueModel::Bool(b),
        Value::Int(i) => ValueModel::Int(i),
        Value::Enum(e) => ValueModel::Enum(e),
        Value::Str(s) => ValueModel::Str(s@),
        Value::List(items) => ValueModel::List(
            Seq::new(
                items@.len(),
                |i: int|
                    if 0 <= i < items@.len() {
                        value_model(items@[i])
                    } else {
                        ValueModel::Bool(false)
                    },
            ),
        ),
        Value::Map(entries) => ValueModel::Map(
            Seq::new(
                entries@.len(),
                |i: int|
                    if 0 <= i < entries@.len() {
                        (entries@[i].0@, value_model(entries@[i].1))
                    } else {
                        (Seq::empty(), ValueModel::Bool(false))
                    },
            ),
        ),
    }
}

impl View for Value {
    type V = ValueModel;

    open spec fn view(&self) -> ValueModel {
        value_model(*self)
    }
}

/// The view of a list value is the list of its elements' views.
pub(crate) proof fn lemma_list_view(items: Vec<Value>)
    ensures
        Value::List(items)@ == ValueModel::List(list_model(items@)),
{
    assert(Value::List(items)@->List_0 =~= list_model(items@));
}

/// The view of a map value is the list of its entries' views.
pub(crate) proof fn lemma_map_view(entries: Vec<(String, Value)>)
    ensures
        Value::Map(entries)@ == ValueModel::Map(entries_model(entries@)),
{
    assert(Value::Map(entries)@->Map_0 =~= entries_model(entries@));
}

/// What `index_of` returns: the first position under the key.
pub(crate) proof fn lemma_index_of(entries: Seq<(Seq<char>, ValueModel)>, key: Seq<char>)
    ensures
        0 <= index_of(entries, key) <= entries.len(),
        index_of(entries, key) < entries.len() ==> entries[index_of(entries, key)].0 == key,
        forall|m: int| 0 <= m < index_of(entries, key) ==> (#[trigger] entries[m]).0 != key,
    decreases entries.len(),
{
    if entries.len() > 0 && entries[0].0 != key {
        let rest = entries.drop_first();
        lemma_index_of(rest, key);
        assert forall|m: int| 0 <= m < index_of(entries, key) implies (#[trigger] entries[m]).0
            != key by {
            if m > 0 {
                assert(rest[m - 1] == entries[m]);
            }
        }
    }
}

/// `index_of` is the position `at` when `at` is the first position under the
/// key.
pub(crate) proof fn lemma_index_of_is(
    entries: Seq<(Seq<char>, ValueModel)>,
    key: Seq<char>,
    at: int,
)
    requires
        0 <= at <= entries.len(),
        at < entries.len() ==> entries[at].0 == key,
        forall|m: int| 0 <= m < at ==> (#[trigger] entries[m]).0 != key,
    ensures
        index_of(entries, key) == at,
{
    lemma_index_of(entries, key);
    let found = index_of(entries, key);
    if found < at {
        assert(entries[found].0 == key);
    } else if found > at {
        assert(entries[at].0 == key);
    }
}

/// What `deep_merge` gives for two maps, entry by entry.
pub(crate) proof fn lemma_deep_merge_maps(
    b: Seq<(Seq<char>, ValueModel)>,
    o: Seq<(Seq<char>, ValueModel)>,
)
    ensures
        deep_merge(ValueModel::Map(b), ValueModel::Map(o)) == ValueModel::Map(
            Seq::new(b.len(), |i: int| merged_entry(b[i], o)) + keep(o, fresh_key(b)),
        ),
{
    let merged = deep_merge(ValueModel::Map(b), ValueModel::Map(o));
    assert(merged->Map_0 =~= Seq::new(b.len(), |i: int| merged_entry(b[i], o)) + keep(
        o,
        fresh_key(b),
    ));
}

impl Value {
    /// Whether two values are equal: the same shape, the same scalars and
    /// text, and the same elements and entries in the same order.
    ///
    /// SR-10: the comparison descends into the value, so it ends.
    pub fn same(&self, other: &Value) -> (same: bool)
        ensures
            same == (self@ == other@),
        decreases self,
    {
        match (self, other) {
            (Value::Bool(a), Value::Bool(b)) => *a == *b,
            (Value::Int(a), Value::Int(b)) => *a == *b,
            (Value::Enum(a), Value::Enum(b)) => *a == *b,
            (Value::Str(a), Value::Str(b)) => str_eq(a.as_str(), b.as_str()),
            (Value::List(a), Value::List(b)) => {
                proof {
                    lemma_list_view(*a);
                    lemma_list_view(*b);
                }
                list_same(a, b)
            },
            (Value::Map(a), Value::Map(b)) => {
                proof {
                    lemma_map_view(*a);
                    lemma_map_view(*b);
                }
                entries_same(a, b)
            },
            _ => false,
        }
    }

    /// A copy of the value.
    #[must_use]
    pub fn duplicate(&self) -> (copy: Value)
        ensures
            copy@ == self@,
        decreases self,
    {
        match self {
            Value::Bool(b) => Value::Bool(*b),
            Value::Int(i) => Value::Int(*i),
            Value::Enum(e) => Value::Enum(*e),
            Value::Str(s) => Value::Str(s.clone()),
            Value::List(items) => {
                let copy = list_copy(items);
                proof {
                    lemma_list_view(*items);
                    lemma_list_view(copy);
                }
                Value::List(copy)
            },
            Value::Map(entries) => {
                let copy = entries_copy(entries);
                proof {
                    lemma_map_view(*entries);
                    lemma_map_view(copy);
                }
                Value::Map(copy)
            },
        }
    }

    /// SR-21. Whether the value is the empty set: a list with no element.
    pub fn is_empty_set(&self) -> (empty: bool)
        ensures
            empty == is_empty_set(self@),
    {
        match self {
            Value::List(items) => {
                proof {
                    lemma_list_view(*items);
                }
                items.is_empty()
            },
            _ => false,
        }
    }
}

/// Whether two lists hold equal values in the same order.
fn list_same(a: &Vec<Value>, b: &Vec<Value>) -> (same: bool)
    ensures
        same == (list_model(a@) == list_model(b@)),
    decreases a,
{
    let n = a.len();
    if n != b.len() {
        proof {
            assert(list_model(a@).len() != list_model(b@).len());
        }
        return false;
    }
    let mut i: usize = 0;
    while i < n
        invariant
            n == a@.len(),
            n == b@.len(),
            i <= n,
            forall|j: int| 0 <= j < i ==> (#[trigger] a@[j])@ == b@[j]@,
        decreases n - i,
    {
        if !a.as_slice()[i].same(&b.as_slice()[i]) {
            proof {
                assert(list_model(a@)[i as int] == a@[i as int]@);
                assert(list_model(b@)[i as int] == b@[i as int]@);
            }
            return false;
        }
        i += 1;
    }
    proof {
        assert(list_model(a@) =~= list_model(b@));
    }
    true
}

/// Whether two entry lists hold equal keys and values in the same order.
fn entries_same(a: &Vec<(String, Value)>, b: &Vec<(String, Value)>) -> (same: bool)
    ensures
        same == (entries_model(a@) == entries_model(b@)),
    decreases a,
{
    let n = a.len();
    if n != b.len() {
        proof {
            assert(entries_model(a@).len() != entries_model(b@).len());
        }
        return false;
    }
    let mut i: usize = 0;
    while i < n
        invariant
            n == a@.len(),
            n == b@.len(),
            i <= n,
            forall|j: int| 0 <= j < i ==> (#[trigger] a@[j]).0@ == b@[j].0@ && a@[j].1@ == b@[j].1@,
        decreases n - i,
    {
        let same_key = str_eq(a.as_slice()[i].0.as_str(), b.as_slice()[i].0.as_str());
        if !same_key || !a.as_slice()[i].1.same(&b.as_slice()[i].1) {
            proof {
                assert(entries_model(a@)[i as int] == (a@[i as int].0@, a@[i as int].1@));
                assert(entries_model(b@)[i as int] == (b@[i as int].0@, b@[i as int].1@));
            }
            return false;
        }
        i += 1;
    }
    proof {
        assert(entries_model(a@) =~= entries_model(b@));
    }
    true
}

/// A copy of a list.
pub(crate) fn list_copy(items: &Vec<Value>) -> (copy: Vec<Value>)
    ensures
        list_model(copy@) == list_model(items@),
    decreases items,
{
    let mut copy: Vec<Value> = Vec::new();
    let mut i: usize = 0;
    while i < items.len()
        invariant
            i <= items@.len(),
            copy@.len() == i,
            forall|j: int| 0 <= j < i ==> (#[trigger] copy@[j])@ == items@[j]@,
        decreases items@.len() - i,
    {
        copy.push(items.as_slice()[i].duplicate());
        i += 1;
    }
    proof {
        assert(list_model(copy@) =~= list_model(items@));
    }
    copy
}

/// A copy of a map's entries.
pub(crate) fn entries_copy(entries: &Vec<(String, Value)>) -> (copy: Vec<(String, Value)>)
    ensures
        entries_model(copy@) == entries_model(entries@),
    decreases entries,
{
    let mut copy: Vec<(String, Value)> = Vec::new();
    let mut i: usize = 0;
    while i < entries.len()
        invariant
            i <= entries@.len(),
            copy@.len() == i,
            forall|j: int|
                0 <= j < i ==> (#[trigger] copy@[j]).0@ == entries@[j].0@ && copy@[j].1@
                    == entries@[j].1@,
        decreases entries@.len() - i,
    {
        let key = entries.as_slice()[i].0.clone();
        let value = entries.as_slice()[i].1.duplicate();
        copy.push((key, value));
        i += 1;
    }
    proof {
        assert(entries_model(copy@) =~= entries_model(entries@));
    }
    copy
}

/// The position of the first entry under `key`.
pub(crate) fn find_key(entries: &Vec<(String, Value)>, key: &str) -> (at: Option<usize>)
    ensures
        match at {
            Some(j) => j < entries@.len() && index_of(entries_model(entries@), key@) == j,
            None => index_of(entries_model(entries@), key@) == entries@.len(),
        },
{
    let mut i: usize = 0;
    while i < entries.len()
        invariant
            i <= entries@.len(),
            forall|m: int| 0 <= m < i ==> (#[trigger] entries_model(entries@)[m]).0 != key@,
        decreases entries@.len() - i,
    {
        if str_eq(entries.as_slice()[i].0.as_str(), key) {
            proof {
                assert(entries_model(entries@)[i as int].0 == key@);
                lemma_index_of_is(entries_model(entries@), key@, i as int);
            }
            return Some(i);
        }
        proof {
            assert(entries_model(entries@)[i as int].0 != key@);
        }
        i += 1;
    }
    proof {
        lemma_index_of_is(entries_model(entries@), key@, entries@.len() as int);
    }
    None
}

/// Whether `v` is a member of the list.
pub(crate) fn list_has(items: &Vec<Value>, v: &Value) -> (found: bool)
    ensures
        found == list_model(items@).contains(v@),
{
    let mut i: usize = 0;
    while i < items.len()
        invariant
            i <= items@.len(),
            forall|m: int| 0 <= m < i ==> #[trigger] list_model(items@)[m] != v@,
        decreases items@.len() - i,
    {
        if items.as_slice()[i].same(v) {
            proof {
                assert(list_model(items@)[i as int] == v@);
            }
            return true;
        }
        proof {
            assert(list_model(items@)[i as int] != v@);
        }
        i += 1;
    }
    false
}

/// Whether every member of `a` is a member of `b`.
fn members_in(a: &Vec<Value>, b: &Vec<Value>) -> (all: bool)
    ensures
        all == (forall|e: ValueModel| #[trigger]
            list_model(a@).contains(e) ==> list_model(b@).contains(e)),
{
    let mut i: usize = 0;
    while i < a.len()
        invariant
            i <= a@.len(),
            forall|m: int| 0 <= m < i ==> list_model(b@).contains(#[trigger] list_model(a@)[m]),
        decreases a@.len() - i,
    {
        let found = list_has(b, &a.as_slice()[i]);
        proof {
            assert(list_model(a@)[i as int] == a@[i as int]@);
        }
        if !found {
            proof {
                assert(list_model(a@).contains(a@[i as int]@));
            }
            return false;
        }
        i += 1;
    }
    proof {
        assert forall|e: ValueModel| #[trigger] list_model(a@).contains(e) implies list_model(
            b@,
        ).contains(e) by {
            let m = choose|m: int| 0 <= m < list_model(a@).len() && list_model(a@)[m] == e;
            assert(list_model(b@).contains(list_model(a@)[m]));
        }
    }
    true
}

/// SR-8, SR-17. Whether two lists hold the same members, read as sets.
pub(crate) fn same_members_of(a: &Vec<Value>, b: &Vec<Value>) -> (same: bool)
    ensures
        same == same_members(list_model(a@), list_model(b@)),
{
    let forward = members_in(a, b);
    let backward = members_in(b, a);
    proof {
        let x = list_model(a@);
        let y = list_model(b@);
        if forward && backward {
            assert forall|e: ValueModel| x.contains(e) <==> y.contains(e) by {
                if x.contains(e) {
                    assert(y.contains(e));
                }
                if y.contains(e) {
                    assert(x.contains(e));
                }
            }
        } else if !forward {
            let e = choose|e: ValueModel| x.contains(e) && !y.contains(e);
            assert(!(x.contains(e) <==> y.contains(e)));
        } else {
            let e = choose|e: ValueModel| y.contains(e) && !x.contains(e);
            assert(!(x.contains(e) <==> y.contains(e)));
        }
    }
    forward && backward
}

/// SR-1, SR-10. `deep-merge` of two values.
pub(crate) fn merge_values(base: &Value, over: &Value) -> (merged: Value)
    ensures
        merged@ == deep_merge(base@, over@),
    decreases over,
{
    match (base, over) {
        (Value::Map(b), Value::Map(o)) => {
            let out = merge_entries(b, o);
            proof {
                lemma_map_view(*b);
                lemma_map_view(*o);
                lemma_map_view(out);
            }
            Value::Map(out)
        },
        _ => over.duplicate(),
    }
}

/// SR-1, SR-10. `deep-merge` of two maps, as their entries.
fn merge_entries(b: &Vec<(String, Value)>, o: &Vec<(String, Value)>) -> (out: Vec<(String, Value)>)
    ensures
        ValueModel::Map(entries_model(out@)) == deep_merge(
            ValueModel::Map(entries_model(b@)),
            ValueModel::Map(entries_model(o@)),
        ),
    decreases o,
{
    let ghost eb = entries_model(b@);
    let ghost eo = entries_model(o@);
    proof {
        lemma_deep_merge_maps(eb, eo);
    }
    let mut out: Vec<(String, Value)> = Vec::new();
    let mut i: usize = 0;
    while i < b.len()
        invariant
            i <= b@.len(),
            out@.len() == i,
            eb == entries_model(b@),
            eo == entries_model(o@),
            forall|m: int|
                0 <= m < i ==> ((#[trigger] out@[m]).0@, out@[m].1@) == merged_entry(eb[m], eo),
        decreases b@.len() - i,
    {
        let key = b.as_slice()[i].0.clone();
        let value = match find_key(o, b.as_slice()[i].0.as_str()) {
            Some(j) => {
                proof {
                    assert(eo[j as int] == (o@[j as int].0@, o@[j as int].1@));
                }
                merge_values(&b.as_slice()[i].1, &o.as_slice()[j].1)
            },
            None => b.as_slice()[i].1.duplicate(),
        };
        proof {
            assert(eb[i as int] == (b@[i as int].0@, b@[i as int].1@));
            assert((key@, value@) == merged_entry(eb[i as int], eo));
        }
        out.push((key, value));
        i += 1;
    }
    let ghost head = entries_model(out@);
    proof {
        assert(head =~= Seq::new(eb.len(), |m: int| merged_entry(eb[m], eo)));
        assert(head + keep(eo.take(0), fresh_key(eb)) =~= head);
    }
    let mut m: usize = 0;
    while m < o.len()
        invariant
            m <= o@.len(),
            eb == entries_model(b@),
            eo == entries_model(o@),
            entries_model(out@) == head + keep(eo.take(m as int), fresh_key(eb)),
        decreases o@.len() - m,
    {
        let ghost before = entries_model(out@);
        proof {
            lemma_keep_step(eo, fresh_key(eb), m as int);
            assert(eo[m as int] == (o@[m as int].0@, o@[m as int].1@));
        }
        if find_key(b, o.as_slice()[m].0.as_str()).is_none() {
            let key = o.as_slice()[m].0.clone();
            let value = o.as_slice()[m].1.duplicate();
            out.push((key, value));
            proof {
                assert(entries_model(out@) =~= before.push(eo[m as int]));
                assert(before.push(eo[m as int]) =~= head + keep(
                    eo.take(m as int),
                    fresh_key(eb),
                ).push(eo[m as int]));
            }
        }
        m += 1;
    }
    proof {
        assert(eo.take(o@.len() as int) =~= eo);
    }
    out
}

/// The members of `items` that `other` has too when `wanted`, and those it
/// lacks otherwise, as copies in their order.
fn kept_members(items: &Vec<Value>, other: &Vec<Value>, wanted: bool) -> (out: Vec<Value>)
    ensures
        list_model(out@) == keep(
            list_model(items@),
            if wanted {
                is_in(list_model(other@))
            } else {
                not_in(list_model(other@))
            },
        ),
{
    let ghost src = list_model(items@);
    let ghost pred = if wanted {
        is_in(list_model(other@))
    } else {
        not_in(list_model(other@))
    };
    let mut out: Vec<Value> = Vec::new();
    let mut i: usize = 0;
    proof {
        assert(list_model(out@) =~= keep(src.take(0), pred));
    }
    while i < items.len()
        invariant
            i <= items@.len(),
            src == list_model(items@),
            pred == if wanted {
                is_in(list_model(other@))
            } else {
                not_in(list_model(other@))
            },
            list_model(out@) == keep(src.take(i as int), pred),
        decreases items@.len() - i,
    {
        let ghost before = list_model(out@);
        proof {
            lemma_keep_step(src, pred, i as int);
        }
        if list_has(other, &items.as_slice()[i]) == wanted {
            out.push(items.as_slice()[i].duplicate());
            proof {
                assert(list_model(out@) =~= before.push(src[i as int]));
            }
        }
        i += 1;
    }
    proof {
        assert(src.take(items@.len() as int) =~= src);
    }
    out
}

/// The union of two sets held as lists.
pub(crate) fn union_lists(a: &Vec<Value>, b: &Vec<Value>) -> (out: Vec<Value>)
    ensures
        list_model(out@) == list_union(list_model(a@), list_model(b@)),
{
    let mut out = list_copy(a);
    let extra = kept_members(b, a, false);
    let ghost head = list_model(out@);
    let mut i: usize = 0;
    proof {
        assert(list_model(out@) =~= head + list_model(extra@).take(0));
    }
    while i < extra.len()
        invariant
            i <= extra@.len(),
            list_model(out@) == head + list_model(extra@).take(i as int),
        decreases extra@.len() - i,
    {
        let ghost before = list_model(out@);
        out.push(extra.as_slice()[i].duplicate());
        proof {
            assert(list_model(out@) =~= before.push(list_model(extra@)[i as int]));
            assert(list_model(extra@).take(i as int + 1) =~= list_model(extra@).take(i as int).push(
                list_model(extra@)[i as int],
            ));
            assert(before.push(list_model(extra@)[i as int]) =~= head + list_model(extra@).take(
                i as int + 1,
            ));
        }
        i += 1;
    }
    proof {
        assert(list_model(extra@).take(extra@.len() as int) =~= list_model(extra@));
    }
    out
}

/// The intersection of two sets held as lists.
pub(crate) fn inter_lists(a: &Vec<Value>, b: &Vec<Value>) -> (out: Vec<Value>)
    ensures
        list_model(out@) == list_inter(list_model(a@), list_model(b@)),
{
    kept_members(a, b, true)
}

/// SR-1. `union` of two values.
pub(crate) fn union_values(base: &Value, over: &Value) -> (united: Value)
    ensures
        united@ == value_union(base@, over@),
{
    match (base, over) {
        (Value::List(a), Value::List(b)) => {
            let out = union_lists(a, b);
            proof {
                lemma_list_view(*a);
                lemma_list_view(*b);
                lemma_list_view(out);
            }
            Value::List(out)
        },
        _ => over.duplicate(),
    }
}

} // verus!
