// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The reactions to one message (D513): which keys are shown as one reaction,
//! who is counted for it, and what a press on one does.
//!
//! Component 132 of [verification.md](../../../docs/verification.md),
//! properties RX-1 to RX-7. The shell gives each meaning of a key and each
//! user a number of its own, so neither a key nor a user ID comes in here.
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
    /// The account has not reacted with that meaning: send its plain key, once.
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
    // A stub until the verus-prover writes the body: nothing is shown.
    let _ = sent;
    let _ = own;
    Vec::new()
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
    // A stub until the verus-prover writes the body: it always sends.
    let _ = sent;
    let _ = meaning;
    let _ = own;
    Press::Send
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
}

} // verus!
