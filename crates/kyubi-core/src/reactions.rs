// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The reactions to one message (D513): which keys are shown as one reaction,
//! who is counted for it, and what a press on one does.
//!
//! Component 132 of [verification.md](../../../docs/verification.md),
//! properties RX-1 to RX-7. The shell gives each meaning of a key and each
//! user a number of its own, so neither a key nor a user ID comes in here.
use std::collections::{BTreeMap, BTreeSet};
use vstd::prelude::*;

verus! {

/// One key a message was reacted with, as the SDK keeps it, and who sent it.
#[derive(Clone, PartialEq, Eq)]
pub struct SentKey {
    /// The shell's number for what the key means. Keys that mean one emoji of
    /// Unicode have one number, every other key has one of its own.
    pub meaning: u64,
    /// The shell's numbers for the users who sent it, in the SDK's order.
    pub people: Vec<u64>,
}

/// One reaction as it is shown: all keys with one meaning.
#[derive(Clone, PartialEq, Eq)]
pub struct MergedReaction {
    /// Its keys, as indices into what the message was reacted with, rising.
    /// There is at least one.
    pub keys: Vec<usize>,
    /// Who reacted, each once. Their number is the count to show.
    pub people: Vec<u64>,
    /// Whether the account is one of them, so that a press takes back.
    pub own: bool,
}

/// What a press on a reaction, or a pick of an emoji, does.
#[derive(Clone, PartialEq, Eq)]
pub enum Press {
    /// The account has not reacted with that meaning: send its plain key once,
    /// which is the emoji as the picker sends it and never a short code.
    Send,
    /// The account has: take back its reaction with each of these keys, and
    /// send nothing.
    TakeBack {
        /// Indices into what the message was reacted with, rising. There is at
        /// least one.
        keys: Vec<usize>,
    },
}

/// A [`SentKey`] in a specification.
pub ghost struct SentKeyModel {
    /// What the key means.
    pub meaning: u64,
    /// Who sent it.
    pub people: Seq<u64>,
}

/// A [`MergedReaction`] in a specification.
pub ghost struct MergedModel {
    /// Its keys.
    pub keys: Seq<usize>,
    /// Who reacted.
    pub people: Seq<u64>,
    /// Whether the account did.
    pub own: bool,
}

impl View for SentKey {
    type V = SentKeyModel;

    open spec fn view(&self) -> SentKeyModel {
        SentKeyModel { meaning: self.meaning, people: self.people@ }
    }
}

impl View for MergedReaction {
    type V = MergedModel;

    open spec fn view(&self) -> MergedModel {
        MergedModel { keys: self.keys@, people: self.people@, own: self.own }
    }
}

/// What a message was reacted with, in a specification.
pub open spec fn spec_sent(sent: Seq<SentKey>) -> Seq<SentKeyModel> {
    Seq::new(sent.len(), |i: int| sent[i]@)
}

/// The reactions shown, in a specification.
pub open spec fn spec_shown(merged: Seq<MergedReaction>) -> Seq<MergedModel> {
    Seq::new(merged.len(), |k: int| merged[k]@)
}

/// Whether the account's user is one of `people`. An account whose user is not
/// known is nobody.
pub open spec fn spec_is_among(own: Option<u64>, people: Seq<u64>) -> bool {
    own is Some && people.contains(own->0)
}

/// `list` with those of `more` behind it that it does not hold yet, each once,
/// by a walk over `more`.
pub closed spec fn spec_joined(list: Seq<u64>, more: Seq<u64>) -> Seq<u64>
    decreases more.len(),
{
    if more.len() == 0 {
        list
    } else {
        let before = spec_joined(list, more.drop_last());
        if before.contains(more.last()) {
            before
        } else {
            before.push(more.last())
        }
    }
}

/// RX-2. What the keys mean, each meaning once, at the place of its first key.
pub closed spec fn spec_meanings(sent: Seq<SentKeyModel>) -> Seq<u64> {
    spec_joined(Seq::empty(), Seq::new(sent.len(), |i: int| sent[i].meaning))
}

/// RX-1. The keys that mean `meaning`, by a walk over all keys.
pub closed spec fn spec_keys_of(sent: Seq<SentKeyModel>, meaning: u64) -> Seq<usize>
    decreases sent.len(),
{
    if sent.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_keys_of(sent.drop_last(), meaning);
        if sent.last().meaning == meaning {
            before.push((sent.len() - 1) as usize)
        } else {
            before
        }
    }
}

/// RX-3. Who reacted with `meaning`, by a walk over the keys and over the
/// people of each: somebody met before is passed over.
pub closed spec fn spec_people_of(sent: Seq<SentKeyModel>, meaning: u64) -> Seq<u64>
    decreases sent.len(),
{
    if sent.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_people_of(sent.drop_last(), meaning);
        if sent.last().meaning == meaning {
            spec_joined(before, sent.last().people)
        } else {
            before
        }
    }
}

/// RX-1 to RX-4. The reactions shown, by the walks.
pub closed spec fn spec_merged(sent: Seq<SentKeyModel>, own: Option<u64>) -> Seq<MergedModel> {
    let meanings = spec_meanings(sent);
    Seq::new(
        meanings.len(),
        |k: int|
            {
                let people = spec_people_of(sent, meanings[k]);
                MergedModel {
                    keys: spec_keys_of(sent, meanings[k]),
                    people,
                    own: spec_is_among(own, people),
                }
            },
    )
}

/// RX-5. The keys that mean `meaning` and that the account sent, by a walk
/// over all keys.
pub closed spec fn spec_own_keys(sent: Seq<SentKeyModel>, meaning: u64, own: Option<u64>) -> Seq<
    usize,
>
    decreases sent.len(),
{
    if sent.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_own_keys(sent.drop_last(), meaning, own);
        if sent.last().meaning == meaning && spec_is_among(own, sent.last().people) {
            before.push((sent.len() - 1) as usize)
        } else {
            before
        }
    }
}

/// Whether the key `i` is one of `keys`.
pub open spec fn spec_holds(keys: Seq<usize>, i: int) -> bool {
    exists|a: int| 0 <= a < keys.len() && #[trigger] keys[a] == i
}

/// Whether `keys` are places of `n` keys, each behind the one before it.
pub open spec fn spec_rising(keys: Seq<usize>, n: int) -> bool {
    &&& forall|a: int| 0 <= a < keys.len() ==> (#[trigger] keys[a]) < n
    &&& forall|a: int, b: int|
        #![trigger keys[a], keys[b]]
        0 <= a < b < keys.len() ==> keys[a] < keys[b]
}

/// Whether `person` is the one at `x` of those who sent the key `i`, and the
/// key means `meaning`.
pub open spec fn spec_sent_at(
    sent: Seq<SentKey>,
    meaning: u64,
    person: u64,
    i: int,
    x: int,
) -> bool {
    &&& 0 <= i < sent.len()
    &&& sent[i].meaning == meaning
    &&& 0 <= x < sent[i].people@.len()
    &&& sent[i].people@[x] == person
}

/// Whether `person` sent any key that means `meaning`.
pub open spec fn spec_reacted(sent: Seq<SentKey>, meaning: u64, person: u64) -> bool {
    exists|i: int, x: int| #[trigger] spec_sent_at(sent, meaning, person, i, x)
}

/// RX-3, in the terms of the keys: `p` sent a key that means `meaning` that
/// stands before every such key of `q`, or stands before `q` at the same key.
pub open spec fn spec_first_met(sent: Seq<SentKey>, meaning: u64, p: u64, q: u64) -> bool {
    exists|i: int, x: int| #[trigger]
        spec_sent_at(sent, meaning, p, i, x) && forall|j: int, y: int| #[trigger]
            spec_sent_at(sent, meaning, q, j, y) ==> i < j || (i == j && x < y)
}

/// RX-1, RX-3 and RX-4, in the terms of the keys: `one` is the reaction with
/// `meaning`.
pub open spec fn spec_reaction_of(
    sent: Seq<SentKey>,
    own: Option<u64>,
    one: MergedReaction,
    meaning: u64,
) -> bool {
    // RX-1: its keys are all those with the meaning, and there is one.
    &&& one.keys@.len() > 0
    &&& spec_rising(one.keys@, sent.len() as int)
    &&& forall|i: int|
        #![trigger sent[i]]
        0 <= i < sent.len() ==> (spec_holds(one.keys@, i) <==> sent[i].meaning
            == meaning)
        // RX-3: its people are all who sent one of them, each once, by the first
        // place each stands at.
    &&& one.people@.no_duplicates()
    &&& forall|p: u64|
        #![trigger one.people@.contains(p)]
        #![trigger spec_reacted(sent, meaning, p)]
        one.people@.contains(p) <==> spec_reacted(sent, meaning, p)
    &&& forall|a: int, b: int|
        #![trigger one.people@[a], one.people@[b]]
        0 <= a < b < one.people@.len() ==> spec_first_met(
            sent,
            meaning,
            one.people@[a],
            one.people@[b],
        )
    // RX-4: it is the account's own exactly if the account sent one of them.
    &&& one.own <==> own is Some && spec_reacted(sent, meaning, own->0)
}

/// RX-1. Whether the key `i` stands in one of the reactions shown.
pub open spec fn spec_is_shown(merged: Seq<MergedReaction>, i: int) -> bool {
    exists|k: int| 0 <= k < merged.len() && spec_holds((#[trigger] merged[k]).keys@, i)
}

/// RX-1 to RX-4, in the terms of the keys: every key stands in a reaction,
/// each reaction is that of the meaning of its first key, and each first key
/// stands before that of the next reaction.
pub open spec fn spec_merging(
    sent: Seq<SentKey>,
    own: Option<u64>,
    merged: Seq<MergedReaction>,
) -> bool {
    &&& forall|i: int| 0 <= i < sent.len() ==> #[trigger] spec_is_shown(merged, i)
    &&& forall|k: int|
        0 <= k < merged.len() ==> spec_reaction_of(
            sent,
            own,
            #[trigger] merged[k],
            sent[merged[k].keys@[0] as int].meaning,
        )
    &&& forall|k: int, l: int|
        #![trigger merged[k], merged[l]]
        0 <= k < l < merged.len() ==> merged[k].keys@[0] < merged[l].keys@[0]
}

/// RX-5, in the terms of the keys: whether the key `i` means `meaning` and the
/// account sent it.
pub open spec fn spec_is_own_key(
    sent: Seq<SentKey>,
    meaning: u64,
    own: Option<u64>,
    i: int,
) -> bool {
    sent[i].meaning == meaning && own is Some && exists|x: int|
        0 <= x < sent[i].people@.len() && #[trigger] sent[i].people@[x] == own->0
}

/// What [`spec_joined`] gives: `list`, and behind it, each once, those of
/// `more` that it does not hold, by the first place each stands at.
proof fn lemma_joined(list: Seq<u64>, more: Seq<u64>)
    requires
        list.no_duplicates(),
    ensures
        ({
            let joined = spec_joined(list, more);
            &&& joined.no_duplicates()
            &&& list.len() <= joined.len()
            &&& forall|a: int| 0 <= a < list.len() ==> #[trigger] joined[a] == list[a]
            &&& forall|p: u64| #[trigger]
                joined.contains(p) <==> list.contains(p) || more.contains(p)
            &&& forall|b: int|
                list.len() <= b < joined.len() ==> !list.contains(#[trigger] joined[b])
            &&& forall|a: int, b: int|
                #![trigger joined[a], joined[b]]
                list.len() <= a < b < joined.len() ==> spec_stands_before(
                    more,
                    joined[a],
                    joined[b],
                )
        }),
    decreases more.len(),
{
    if more.len() > 0 {
        let rest = more.drop_last();
        let before = spec_joined(list, rest);
        let joined = spec_joined(list, more);
        let last = more.last();
        lemma_joined(list, rest);
        assert(more =~= rest.push(last));
        assert forall|p: u64| #[trigger]
            joined.contains(p) <==> list.contains(p) || more.contains(p) by {
            if before.contains(p) {
                assert(joined[before.index_of(p)] == p);
            }
            if !before.contains(last) {
                assert(joined[before.len() as int] == last);
            }
        }
        assert forall|a: int, b: int|
            #![trigger joined[a], joined[b]]
            list.len() <= a < b < joined.len() implies spec_stands_before(
            more,
            joined[a],
            joined[b],
        ) by {
            if b == before.len() {
                assert(before.contains(before[a]));
            }
        }
    }
}

/// Whether `p` stands in `list` before `q` ever does.
spec fn spec_stands_before(list: Seq<u64>, p: u64, q: u64) -> bool {
    exists|x: int|
        0 <= x < list.len() && #[trigger] list[x] == p && forall|y: int|
            0 <= y < list.len() && #[trigger] list[y] == q ==> x < y
}

/// The meanings in the terms of the keys: each once, none left out, and each
/// by the place of its first key.
proof fn lemma_meanings(sent: Seq<SentKeyModel>)
    ensures
        ({
            let meanings = spec_meanings(sent);
            &&& meanings.no_duplicates()
            &&& forall|i: int| 0 <= i < sent.len() ==> meanings.contains(#[trigger] sent[i].meaning)
            &&& forall|k: int|
                0 <= k < meanings.len() ==> exists|i: int|
                    0 <= i < sent.len() && #[trigger] sent[i].meaning == #[trigger] meanings[k]
            &&& forall|k: int, l: int|
                #![trigger meanings[k], meanings[l]]
                0 <= k < l < meanings.len() ==> exists|i: int|
                    0 <= i < sent.len() && #[trigger] sent[i].meaning == meanings[k] && forall|
                        j: int,
                    |
                        0 <= j < sent.len() && #[trigger] sent[j].meaning == meanings[l] ==> i < j
        }),
{
    let all = Seq::new(sent.len(), |i: int| sent[i].meaning);
    let meanings = spec_meanings(sent);
    lemma_joined(Seq::empty(), all);
    assert forall|i: int| 0 <= i < sent.len() implies meanings.contains(
        #[trigger] sent[i].meaning,
    ) by {
        assert(all[i] == sent[i].meaning);
    }
    assert forall|k: int| 0 <= k < meanings.len() implies exists|i: int|
        0 <= i < sent.len() && #[trigger] sent[i].meaning == #[trigger] meanings[k] by {
        assert(meanings.contains(meanings[k]));
    }
    assert forall|k: int, l: int|
        #![trigger meanings[k], meanings[l]]
        0 <= k < l < meanings.len() implies exists|i: int|
        0 <= i < sent.len() && #[trigger] sent[i].meaning == meanings[k] && forall|j: int|
            0 <= j < sent.len() && #[trigger] sent[j].meaning == meanings[l] ==> i < j by {
        let i = choose|x: int|
            0 <= x < all.len() && #[trigger] all[x] == meanings[k] && forall|y: int|
                0 <= y < all.len() && #[trigger] all[y] == meanings[l] ==> x < y;
        assert forall|j: int|
            0 <= j < sent.len() && #[trigger] sent[j].meaning == meanings[l] implies i < j by {
            assert(all[j] == meanings[l]);
        }
    }
}

/// One more key's meaning goes behind those before it, if it is new.
proof fn lemma_one_more_meaning(sent: Seq<SentKeyModel>)
    requires
        sent.len() > 0,
    ensures
        ({
            let before = spec_meanings(sent.drop_last());
            let last = sent.last().meaning;
            spec_meanings(sent) == if before.contains(last) {
                before
            } else {
                before.push(last)
            }
        }),
{
    let all = Seq::new(sent.len(), |i: int| sent[i].meaning);
    let rest = sent.drop_last();
    assert(all.drop_last() =~= Seq::new(rest.len(), |i: int| rest[i].meaning));
}

/// The keys with a meaning in the terms of the keys.
proof fn lemma_keys_of(sent: Seq<SentKeyModel>, meaning: u64)
    requires
        sent.len() <= usize::MAX,
    ensures
        ({
            let keys = spec_keys_of(sent, meaning);
            &&& spec_rising(keys, sent.len() as int)
            &&& forall|i: int| #[trigger]
                spec_holds(keys, i) <==> 0 <= i < sent.len() && sent[i].meaning == meaning
        }),
    decreases sent.len(),
{
    if sent.len() > 0 {
        let rest = sent.drop_last();
        lemma_keys_of(rest, meaning);
        lemma_one_more_key(
            spec_keys_of(rest, meaning),
            spec_keys_of(sent, meaning),
            (sent.len() - 1) as usize,
            sent.last().meaning == meaning,
        );
    }
}

/// The account's keys with a meaning in the terms of the keys.
proof fn lemma_own_keys(sent: Seq<SentKeyModel>, meaning: u64, own: Option<u64>)
    requires
        sent.len() <= usize::MAX,
    ensures
        ({
            let keys = spec_own_keys(sent, meaning, own);
            &&& spec_rising(keys, sent.len() as int)
            &&& forall|i: int| #[trigger]
                spec_holds(keys, i) <==> 0 <= i < sent.len() && sent[i].meaning == meaning
                    && spec_is_among(own, sent[i].people)
        }),
    decreases sent.len(),
{
    if sent.len() > 0 {
        let rest = sent.drop_last();
        lemma_own_keys(rest, meaning, own);
        lemma_one_more_key(
            spec_own_keys(rest, meaning, own),
            spec_own_keys(sent, meaning, own),
            (sent.len() - 1) as usize,
            sent.last().meaning == meaning && spec_is_among(own, sent.last().people),
        );
    }
}

/// The next key goes behind the ones before it, if it is `taken`.
proof fn lemma_one_more_key(before: Seq<usize>, keys: Seq<usize>, i: usize, taken: bool)
    requires
        spec_rising(before, i as int),
        keys == if taken {
            before.push(i)
        } else {
            before
        },
    ensures
        spec_rising(keys, i + 1),
        forall|j: int| #[trigger]
            spec_holds(keys, j) <==> spec_holds(before, j) || (taken && j == i),
{
    assert forall|j: int| #[trigger]
        spec_holds(keys, j) <==> spec_holds(before, j) || (taken && j == i) by {
        if spec_holds(before, j) {
            let a = choose|a: int| 0 <= a < before.len() && #[trigger] before[a] == j;
            assert(keys[a] == j);
        }
        if taken {
            assert(keys[before.len() as int] == i);
        }
    }
}

/// Who reacted with a meaning: whoever sent a key with it, each once.
proof fn lemma_people_of(sent: Seq<SentKeyModel>, meaning: u64)
    ensures
        ({
            let people = spec_people_of(sent, meaning);
            &&& people.no_duplicates()
            &&& forall|p: u64| #[trigger]
                people.contains(p) <==> exists|i: int|
                    0 <= i < sent.len() && sent[i].meaning == meaning
                        && #[trigger] sent[i].people.contains(p)
        }),
    decreases sent.len(),
{
    if sent.len() > 0 {
        let rest = sent.drop_last();
        let people = spec_people_of(sent, meaning);
        let before = spec_people_of(rest, meaning);
        lemma_people_of(rest, meaning);
        lemma_joined(before, sent.last().people);
        assert forall|p: u64| #[trigger]
            people.contains(p) <==> exists|i: int|
                0 <= i < sent.len() && sent[i].meaning == meaning
                    && #[trigger] sent[i].people.contains(p) by {
            if before.contains(p) {
                let i = choose|i: int|
                    0 <= i < rest.len() && rest[i].meaning == meaning
                        && #[trigger] rest[i].people.contains(p);
                assert(sent[i].people.contains(p));
            }
            if exists|i: int|
                0 <= i < sent.len() && sent[i].meaning == meaning
                    && #[trigger] sent[i].people.contains(p) {
                let i = choose|i: int|
                    0 <= i < sent.len() && sent[i].meaning == meaning
                        && #[trigger] sent[i].people.contains(p);
                if i < rest.len() {
                    assert(rest[i].people.contains(p));
                }
            }
        }
    }
}

/// Who reacted with a meaning, in the terms of what the contract speaks of.
proof fn lemma_reacted(sent: Seq<SentKey>, meaning: u64)
    ensures
        forall|p: u64|
            #![trigger spec_reacted(sent, meaning, p)]
            #![trigger spec_people_of(spec_sent(sent), meaning).contains(p)]
            spec_people_of(spec_sent(sent), meaning).contains(p) <==> spec_reacted(
                sent,
                meaning,
                p,
            ),
{
    let model = spec_sent(sent);
    lemma_people_of(model, meaning);
    assert forall|p: u64|
        #![trigger spec_reacted(sent, meaning, p)]
        spec_people_of(model, meaning).contains(p) <==> spec_reacted(sent, meaning, p) by {
        if spec_people_of(model, meaning).contains(p) {
            let i = choose|i: int|
                0 <= i < model.len() && model[i].meaning == meaning
                    && #[trigger] model[i].people.contains(p);
            assert(spec_sent_at(sent, meaning, p, i, model[i].people.index_of(p)));
        }
        if spec_reacted(sent, meaning, p) {
            let (i, x) = choose|i: int, x: int| #[trigger] spec_sent_at(sent, meaning, p, i, x);
            assert(model[i].people.contains(p));
        }
    }
}

/// People stand by the first place each is met at.
proof fn lemma_first_met(sent: Seq<SentKey>, meaning: u64)
    ensures
        ({
            let people = spec_people_of(spec_sent(sent), meaning);
            forall|a: int, b: int|
                #![trigger people[a], people[b]]
                0 <= a < b < people.len() ==> spec_first_met(sent, meaning, people[a], people[b])
        }),
    decreases sent.len(),
{
    if sent.len() > 0 {
        let rest = sent.drop_last();
        let last = sent.last().people@;
        let n = sent.len() - 1;
        let before = spec_people_of(spec_sent(rest), meaning);
        let people = spec_people_of(spec_sent(sent), meaning);
        assert(spec_sent(sent).drop_last() =~= spec_sent(rest));
        lemma_first_met(rest, meaning);
        lemma_reacted(rest, meaning);
        lemma_joined(before, last);
        assert forall|p: u64, i: int, x: int| #[trigger]
            spec_sent_at(sent, meaning, p, i, x) && i < n implies spec_sent_at(
            rest,
            meaning,
            p,
            i,
            x,
        ) by {}
        assert forall|a: int, b: int|
            #![trigger people[a], people[b]]
            0 <= a < b < people.len() implies spec_first_met(
            sent,
            meaning,
            people[a],
            people[b],
        ) by {
            let p = people[a];
            let q = people[b];
            if b < before.len() {
                let (i, x) = choose|i: int, x: int| #[trigger]
                    spec_sent_at(rest, meaning, p, i, x) && forall|j: int, y: int| #[trigger]
                        spec_sent_at(rest, meaning, q, j, y) ==> i < j || (i == j && x < y);
                assert(spec_sent_at(sent, meaning, p, i, x));
            } else {
                if a < before.len() {
                    assert(spec_reacted(rest, meaning, p));
                    let (i, x) = choose|i: int, x: int| #[trigger]
                        spec_sent_at(rest, meaning, p, i, x);
                    assert(spec_sent_at(sent, meaning, p, i, x));
                } else {
                    let x = choose|x: int|
                        0 <= x < last.len() && #[trigger] last[x] == p && forall|y: int|
                            0 <= y < last.len() && #[trigger] last[y] == q ==> x < y;
                    assert(spec_sent_at(sent, meaning, p, n, x));
                }
            }
        }
    }
}

/// The reaction with `meaning`, by the walks.
spec fn spec_one(sent: Seq<SentKeyModel>, own: Option<u64>, meaning: u64) -> MergedModel {
    let people = spec_people_of(sent, meaning);
    MergedModel { keys: spec_keys_of(sent, meaning), people, own: spec_is_among(own, people) }
}

/// What the walks give is what the terms of the keys ask for.
proof fn lemma_merging(sent: Seq<SentKey>, own: Option<u64>, merged: Seq<MergedReaction>)
    requires
        sent.len() <= usize::MAX,
        spec_shown(merged) == spec_merged(spec_sent(sent), own),
    ensures
        spec_merging(sent, own, merged),
{
    let model = spec_sent(sent);
    let meanings = spec_meanings(model);
    lemma_meanings(model);
    assert(merged.len() == spec_shown(merged).len());
    assert forall|k: int| 0 <= k < merged.len() implies {
        &&& (#[trigger] merged[k])@ == spec_one(model, own, meanings[k])
        &&& merged[k].keys@.len() > 0
        &&& sent[merged[k].keys@[0] as int].meaning == meanings[k]
        &&& spec_reaction_of(sent, own, merged[k], meanings[k])
        &&& forall|i: int|
            0 <= i < sent.len() && #[trigger] sent[i].meaning == meanings[k] ==> merged[k].keys@[0]
                <= i
    } by {
        assert(spec_shown(merged)[k] == merged[k]@);
        let keys = merged[k].keys@;
        lemma_keys_of(model, meanings[k]);
        lemma_reacted(sent, meanings[k]);
        lemma_first_met(sent, meanings[k]);
        let i = choose|i: int| 0 <= i < model.len() && #[trigger] model[i].meaning == meanings[k];
        assert(spec_holds(keys, i));
        assert(spec_holds(keys, keys[0] as int));
        assert forall|i: int|
            0 <= i < sent.len() && #[trigger] sent[i].meaning == meanings[k] implies keys[0]
            <= i by {
            assert(spec_holds(keys, i));
        }
    }
    assert forall|i: int| 0 <= i < sent.len() implies #[trigger] spec_is_shown(merged, i) by {
        let k = meanings.index_of(model[i].meaning);
        assert(spec_holds(merged[k].keys@, i));
    }
    assert forall|k: int, l: int|
        #![trigger merged[k], merged[l]]
        0 <= k < l < merged.len() implies merged[k].keys@[0] < merged[l].keys@[0] by {
        let i = choose|i: int|
            0 <= i < model.len() && #[trigger] model[i].meaning == meanings[k] && forall|j: int|
                0 <= j < model.len() && #[trigger] model[j].meaning == meanings[l] ==> i < j;
        assert(model[merged[l].keys@[0] as int].meaning == meanings[l]);
    }
}

/// A meaning that no key has yet has neither keys nor people.
proof fn lemma_unmet(sent: Seq<SentKeyModel>, meaning: u64)
    requires
        !spec_meanings(sent).contains(meaning),
    ensures
        spec_keys_of(sent, meaning) == Seq::<usize>::empty(),
        spec_people_of(sent, meaning) == Seq::<u64>::empty(),
    decreases sent.len(),
{
    if sent.len() > 0 {
        lemma_meanings(sent);
        lemma_one_more_meaning(sent);
        let before = spec_meanings(sent.drop_last());
        assert(!before.contains(meaning)) by {
            if before.contains(meaning) {
                assert(spec_meanings(sent)[before.index_of(meaning)] == meaning);
            }
        }
        lemma_unmet(sent.drop_last(), meaning);
    }
}

/// Whether `known` holds the people of a list, and nobody else.
spec fn spec_knows(known: BTreeSet<u64>, people: Seq<u64>) -> bool {
    &&& vstd::std_specs::btree::btree_set_wf(&known)
    &&& forall|p: u64| #[trigger] known@.contains(p) <==> people.contains(p)
}

/// Whether `merged` holds the reactions of the keys met so far, with `known`
/// the people of each and `places` where each meaning stands.
spec fn spec_so_far(
    met: Seq<SentKeyModel>,
    own: Option<u64>,
    merged: Seq<MergedReaction>,
    known: Seq<BTreeSet<u64>>,
    places: BTreeMap<u64, usize>,
) -> bool {
    let meanings = spec_meanings(met);
    &&& merged.len() == meanings.len()
    &&& known.len() == merged.len()
    &&& forall|k: int|
        0 <= k < merged.len() ==> (#[trigger] merged[k])@ == spec_one(met, own, meanings[k])
    &&& forall|k: int| 0 <= k < merged.len() ==> spec_knows(#[trigger] known[k], merged[k].people@)
    &&& vstd::std_specs::btree::btree_map_wf(&places)
    &&& forall|meaning: u64| #[trigger]
        places@.contains_key(meaning) <==> meanings.contains(meaning)
    &&& forall|meaning: u64| #[trigger]
        places@.contains_key(meaning) ==> places@[meaning] < meanings.len()
            && meanings[places@[meaning] as int] == meaning
}

/// Puts those of `more` behind `list` that it does not hold yet. `known` holds
/// those of `list`, before and afterwards.
fn join(list: &mut Vec<u64>, known: &mut BTreeSet<u64>, more: &[u64])
    requires
        spec_knows(*old(known), old(list)@),
    ensures
        final(list)@ == spec_joined(old(list)@, more@),
        spec_knows(*final(known), final(list)@),
{
    let ghost start = list@;
    let mut x: usize = 0;
    while x < more.len()
        invariant
            x <= more.len(),
            list@ == spec_joined(start, more@.take(x as int)),
            spec_knows(*known, list@),
        decreases more.len() - x,
    {
        let person = more[x];
        let ghost before = list@;
        assert(more@.take(x + 1).drop_last() =~= more@.take(x as int));
        if known.insert(person) {
            proof {
                let after = before.push(person);
                assert forall|p: u64| #[trigger]
                    after.contains(p) <==> before.contains(p) || p == person by {
                    if before.contains(p) {
                        assert(after[before.index_of(p)] == p);
                    }
                    assert(after[before.len() as int] == person);
                }
            }
            list.push(person);
        }
        x += 1;
    }
    assert(more@.take(more@.len() as int) =~= more@);
}

/// Whether the account's user is one of `people`.
fn is_among(own: Option<u64>, people: &[u64]) -> (r: bool)
    ensures
        r == spec_is_among(own, people@),
{
    let Some(user) = own else {
        return false;
    };
    let mut x: usize = 0;
    while x < people.len()
        invariant
            x <= people.len(),
            own == Some(user),
            forall|y: int| 0 <= y < x ==> #[trigger] people@[y] != user,
        decreases people.len() - x,
    {
        if people[x] == user {
            return true;
        }
        x += 1;
    }
    false
}

/// Decides how the reactions to a message are shown (D513): which of the keys
/// in `sent` stand together, and who is counted. `own` is the account's user,
/// where it is known.
///
/// - RX-1: a reaction holds all keys with one meaning, and every key stands in
///   exactly one.
/// - RX-2: the reactions are in the order of the first key of each.
/// - RX-3: whoever sent one of its keys is counted, once, in the order of the
///   keys and, within a key, of its people.
/// - RX-4: it is the account's own where the account sent any of its keys.
/// - RX-7: the function has no precondition and never panics.
pub fn merge_reactions(sent: &[SentKey], own: Option<u64>) -> (merged: Vec<MergedReaction>)
    ensures
        spec_shown(merged@) == spec_merged(spec_sent(sent@), own),
        spec_merging(sent@, own, merged@),
{
    let ghost model = spec_sent(sent@);
    let mut merged: Vec<MergedReaction> = Vec::new();
    let mut known: Vec<BTreeSet<u64>> = Vec::new();
    let mut places: BTreeMap<u64, usize> = BTreeMap::new();
    let mut i: usize = 0;
    while i < sent.len()
        invariant
            i <= sent.len(),
            model == spec_sent(sent@),
            spec_so_far(model.take(i as int), own, merged@, known@, places),
        decreases sent.len() - i,
    {
        let meaning = sent[i].meaning;
        let ghost met = model.take(i as int);
        let ghost more = model.take(i + 1);
        proof {
            assert(more.drop_last() =~= met);
            lemma_meanings(met);
            lemma_one_more_meaning(more);
        }
        let at = if let Some(at) = places.get(&meaning) {
            *at
        } else {
            proof {
                lemma_unmet(met, meaning);
            }
            let end = merged.len();
            places.insert(meaning, end);
            merged.push(MergedReaction { keys: Vec::new(), people: Vec::new(), own: false });
            known.push(BTreeSet::new());
            end
        };
        let ghost meanings = spec_meanings(more);
        merged[at].keys.push(i);
        join(&mut merged[at].people, &mut known[at], &sent[i].people);
        if let Some(user) = own {
            merged[at].own = known[at].contains(&user);
        }
        proof {
            assert forall|k: int| 0 <= k < merged.len() implies (#[trigger] merged[k])@ == spec_one(
                more,
                own,
                meanings[k],
            ) by {}
            assert forall|m: u64| #[trigger] places@.contains_key(m) <==> meanings.contains(m) by {
                let old_meanings = spec_meanings(met);
                if old_meanings.contains(m) {
                    assert(meanings[old_meanings.index_of(m)] == m);
                }
            }
        }
        i += 1;
    }
    proof {
        assert(model.take(sent@.len() as int) =~= model);
        assert(spec_shown(merged@) =~= spec_merged(model, own));
        lemma_merging(sent@, own, merged@);
    }
    merged
}

/// Decides what a press on the reaction with `meaning`, or a pick of the emoji
/// it stands for, does (D513). `sent` is what the message was reacted with
/// when the press is carried out.
///
/// - RX-5: it takes back each of the account's reactions with that meaning, or
///   sends the plain key where there is none.
/// - RX-7: the function has no precondition and never panics.
pub fn press(sent: &[SentKey], meaning: u64, own: Option<u64>) -> (r: Press)
    ensures
        match r {
            Press::Send => spec_own_keys(spec_sent(sent@), meaning, own).len() == 0,
            Press::TakeBack { keys } => keys@ == spec_own_keys(spec_sent(sent@), meaning, own),
        },
        // RX-5, by each key: it sends exactly if none is the account's own
        // with that meaning, and else names those that are and no other.
        r is Send <==> forall|i: int|
            0 <= i < sent.len() ==> !#[trigger] spec_is_own_key(sent@, meaning, own, i),
        r matches Press::TakeBack { keys } ==> {
            &&& keys@.len() > 0
            &&& spec_rising(keys@, sent.len() as int)
            &&& forall|i: int|
                0 <= i < sent.len() ==> (spec_holds(keys@, i) <==> #[trigger] spec_is_own_key(
                    sent@,
                    meaning,
                    own,
                    i,
                ))
        },
{
    let ghost model = spec_sent(sent@);
    let mut keys: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    while i < sent.len()
        invariant
            i <= sent.len(),
            model == spec_sent(sent@),
            keys@ == spec_own_keys(model.take(i as int), meaning, own),
        decreases sent.len() - i,
    {
        proof {
            assert(model.take(i + 1).drop_last() =~= model.take(i as int));
        }
        if sent[i].meaning == meaning && is_among(own, &sent[i].people) {
            keys.push(i);
        }
        i += 1;
    }
    proof {
        assert(model.take(sent@.len() as int) =~= model);
        lemma_own_keys(model, meaning, own);
        assert forall|i: int| 0 <= i < sent.len() implies (spec_holds(keys@, i)
            <==> #[trigger] spec_is_own_key(sent@, meaning, own, i)) by {}
        if keys@.len() > 0 {
            assert(spec_is_own_key(sent@, meaning, own, keys@[0] as int));
        }
    }
    if keys.is_empty() {
        Press::Send
    } else {
        Press::TakeBack { keys }
    }
}

/// RX-6. What is shown and what a press does agree: a press on a reaction takes
/// back exactly if the reaction is shown as the account's own, and then nothing
/// but keys of that reaction.
pub proof fn lemma_rx6_a_press_does_what_is_shown(sent: Seq<SentKeyModel>, own: Option<u64>, k: int)
    requires
        sent.len() <= usize::MAX,
        0 <= k < spec_merged(sent, own).len(),
    ensures
        ({
            let one = spec_merged(sent, own)[k];
            let taken = spec_own_keys(sent, sent[one.keys[0] as int].meaning, own);
            &&& one.own <==> taken.len() > 0
            &&& forall|i: int| #[trigger] spec_holds(taken, i) ==> spec_holds(one.keys, i)
        }),
{
    let meaning = spec_meanings(sent)[k];
    let one = spec_merged(sent, own)[k];
    let taken = spec_own_keys(sent, meaning, own);
    lemma_meanings(sent);
    lemma_keys_of(sent, meaning);
    lemma_own_keys(sent, meaning, own);
    lemma_people_of(sent, meaning);
    let i = choose|i: int| 0 <= i < sent.len() && #[trigger] sent[i].meaning == meaning;
    assert(spec_holds(one.keys, i));
    assert(spec_holds(one.keys, one.keys[0] as int));
    if one.own {
        let i = choose|i: int|
            0 <= i < sent.len() && sent[i].meaning == meaning && #[trigger] sent[i].people.contains(
                own->0,
            );
        assert(spec_holds(taken, i));
    }
    if taken.len() > 0 {
        assert(spec_holds(taken, taken[0] as int));
    }
}

/// The keys of the worked example: the emoji 7 by users 5 and 2, the emoji 6
/// by user 3, the emoji 7 again, by its short code, from users 2, 4 and 5, and
/// a text of its own by user 2.
pub open spec fn spec_example() -> Seq<SentKeyModel> {
    seq![
        SentKeyModel { meaning: 7, people: seq![5u64, 2] },
        SentKeyModel { meaning: 6, people: seq![3u64] },
        SentKeyModel { meaning: 7, people: seq![2u64, 4, 5] },
        SentKeyModel { meaning: 9, people: seq![2u64] },
    ]
}

/// RX-1 to RX-4, by example: the emoji and its short code are one reaction of
/// three people, not five, where the emoji stood; the others stay apart. It is
/// the account's own for user 4, who sent the short code alone, and nobody's
/// where the account's user is not known.
pub proof fn lemma_rx1_to_rx4_by_example()
    ensures
        spec_merged(spec_example(), Some(4)) =~= seq![
            MergedModel { keys: seq![0usize, 2], people: seq![5u64, 2, 4], own: true },
            MergedModel { keys: seq![1usize], people: seq![3u64], own: false },
            MergedModel { keys: seq![3usize], people: seq![2u64], own: false },
        ],
        spec_merged(spec_example(), None)[0].own == false,
        spec_merged(Seq::empty(), Some(4)).len() == 0,
{
    let e = spec_example();
    reveal_with_fuel(spec_joined, 5);
    let none = Seq::<u64>::empty();
    assert(spec_joined(none, seq![7u64, 6]) =~= seq![7u64, 6]);
    reveal_with_fuel(spec_keys_of, 5);
    reveal_with_fuel(spec_people_of, 5);
    assert(spec_keys_of(e, 7) =~= seq![0usize, 2]);
    let first = seq![5u64, 2];
    assert(spec_joined(none, first) =~= first);
    assert(spec_joined(first, seq![2u64, 4]) =~= seq![5u64, 2, 4]);
}

/// RX-5, by example: user 2, who sent the emoji and its short code, takes both
/// back and keeps the text; user 4 takes back the short code; user 3 and an
/// account whose user is not known send the emoji; and so does anybody for one
/// that nobody sent.
pub proof fn lemma_rx5_by_example()
    ensures
        spec_own_keys(spec_example(), 7, Some(2)) =~= seq![0usize, 2],
        spec_own_keys(spec_example(), 7, Some(4)) =~= seq![2usize],
        spec_own_keys(spec_example(), 7, Some(3)).len() == 0,
        spec_own_keys(spec_example(), 7, None).len() == 0,
        spec_own_keys(spec_example(), 8, Some(2)).len() == 0,
{
    reveal_with_fuel(spec_own_keys, 5);
}

} // verus!
