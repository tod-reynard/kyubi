// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings editor's search, and the scope a setting is set in (D150).
//!
//! Component 55 of [verification.md](../../../docs/verification.md),
//! properties SE-1 to SE-8.
//!
//! [`settings_listed`] says which settings the editor lists under a query.
//! The query is split into words at spaces and tabs, and a setting is
//! listed exactly when every word finds it: a word that starts with `@` is a
//! filter and finds a setting that has a tag beginning with the word; any
//! other word finds a setting whose text holds it. The settings listed keep
//! the order they were given in. The shell folds the case of the query, the
//! texts and the tags, turns every other white space of Unicode into a space,
//! and passes them as code points (EX-3).
//!
//! [`nearest_scope`] says which scope file a set of a setting is written to:
//! the edited one when it may hold the setting, and otherwise the nearest
//! that may, broader ones first. A reset asks it only when the edited file
//! does not set the key; which file that is, the shell reads (D150).
use vstd::prelude::*;
use vstd::slice::slice_subrange;

verus! {

/// SE-3. Whether a code point stands between words: a space, `U+0020`, or a
/// tab, `U+0009`. No other code point does.
pub closed spec fn spec_between_words(code: u32) -> bool {
    code == 0x20 || code == 0x09
}

/// SE-3. Whether a word of the query stands from place `start` up to and
/// without place `end`: at least one code point, none of them between words,
/// and none that belongs to the word right before it or right after it.
pub closed spec fn spec_word_at(query: Seq<u32>, start: int, end: int) -> bool {
    &&& 0 <= start < end <= query.len()
    &&& forall|k: int| start <= k < end ==> !spec_between_words(#[trigger] query[k])
    &&& start == 0 || spec_between_words(query[start - 1])
    &&& end == query.len() || spec_between_words(query[end])
}

/// SE-4. Whether a tag begins with the whole word.
pub closed spec fn spec_begins_with(tag: Seq<u32>, word: Seq<u32>) -> bool {
    word.len() <= tag.len() && tag.subrange(0, word.len() as int) == word
}

/// SE-5. Whether the word stands in the text from place `at` on, as one
/// unbroken run.
pub closed spec fn spec_stands_at(text: Seq<u32>, word: Seq<u32>, at: int) -> bool {
    0 <= at && at + word.len() <= text.len() && text.subrange(at, at + word.len()) == word
}

/// SE-4 and SE-5. Whether a word finds a setting with this text and these
/// tags: a word that starts with `@`, `U+0040`, by a tag that begins with
/// it, any other word by standing in the text.
pub closed spec fn spec_finds(word: Seq<u32>, text: Seq<u32>, tags: Seq<Seq<u32>>) -> bool {
    if word.len() > 0 && word[0] == 0x40 {
        exists|t: int| 0 <= t < tags.len() && spec_begins_with(#[trigger] tags[t], word)
    } else {
        exists|at: int| spec_stands_at(text, word, at)
    }
}

/// SE-2. Whether a query lists a setting with this text and these tags:
/// every word of the query finds it.
pub closed spec fn spec_lists(query: Seq<u32>, text: Seq<u32>, tags: Seq<Seq<u32>>) -> bool {
    forall|start: int, end: int| #[trigger]
        spec_word_at(query, start, end) ==> spec_finds(query.subrange(start, end), text, tags)
}

/// SE-4. A setting's tags, each as its code points.
pub closed spec fn spec_tags(tags: Seq<Vec<u32>>) -> Seq<Seq<u32>> {
    Seq::new(tags.len(), |t: int| tags[t]@)
}

/// SE-1 and SE-2. Whether `listed` is the list of the settings under a
/// query: places in rising order, and exactly the places of the settings the
/// query lists.
pub closed spec fn spec_listed(
    query: Seq<u32>,
    entries: Seq<SettingEntry>,
    listed: Seq<usize>,
) -> bool {
    &&& forall|j: int, k: int|
        0 <= j < k < listed.len() ==> (#[trigger] listed[j]) < (#[trigger] listed[k])
    &&& forall|place: usize| #[trigger]
        listed.contains(place) <==> place < entries.len() && spec_lists(
            query,
            entries[place as int].text@,
            spec_tags(entries[place as int].tags@),
        )
}

/// SE-7. The last scope before place `end` that may hold the setting, or
/// none.
pub closed spec fn spec_last_before(permitted: Seq<bool>, end: int) -> Option<int>
    decreases end,
{
    if end <= 0 {
        None
    } else if end <= permitted.len() && permitted[end - 1] {
        Some(end - 1)
    } else {
        spec_last_before(permitted, end - 1)
    }
}

/// SE-7. The first scope from place `start` on that may hold the setting, or
/// none.
pub closed spec fn spec_first_from(permitted: Seq<bool>, start: int) -> Option<int>
    decreases permitted.len() - start,
{
    if start < 0 || start >= permitted.len() {
        None
    } else if permitted[start] {
        Some(start)
    } else {
        spec_first_from(permitted, start + 1)
    }
}

/// SE-7. The scope a setting is set in: the edited one if it may hold the
/// setting, else the nearest broader one that may, else the nearest narrower
/// one that may, else none.
pub closed spec fn spec_nearest_scope(permitted: Seq<bool>, edited: int) -> Option<int> {
    if 0 <= edited < permitted.len() && permitted[edited] {
        Some(edited)
    } else if spec_last_before(permitted, edited) is Some {
        spec_last_before(permitted, edited)
    } else {
        spec_first_from(permitted, edited + 1)
    }
}

/// A setting, as the settings editor's search reads it.
pub struct SettingEntry {
    /// The text a word is looked for in: the setting's section, title,
    /// description, key and extra search words, with their case folded, as
    /// code points.
    pub text: Vec<u32>,
    /// The setting's tags, each with its leading `@` and its case folded, as
    /// code points.
    pub tags: Vec<Vec<u32>>,
}

/// Decides which settings the editor lists under a query. `entries` are the
/// settings in the editor's order; the answer holds places into them, the
/// first to list first.
///
/// - SE-1: the answer is in rising order without repeats, so the settings
///   listed keep the editor's order.
/// - SE-2: a setting is listed exactly when every word of the query finds it.
/// - SE-3: a word is a longest run of code points that are neither a space,
///   `U+0020`, nor a tab, `U+0009`.
/// - SE-4: a word that starts with `@` finds a setting that has a tag
///   beginning with the whole word, and reads nothing else of the setting.
/// - SE-5: any other word finds a setting whose text holds it as one unbroken
///   run, and does not read the tags.
/// - SE-6: a query without a word lists every setting.
/// - SE-8: the function has no precondition and never panics.
pub fn settings_listed(query: &[u32], entries: &[SettingEntry]) -> (listed: Vec<usize>)
    ensures
        spec_listed(query@, entries@, listed@),
        // SE-1. Places of settings, rising.
        forall|k: int| 0 <= k < listed@.len() ==> (#[trigger] listed@[k]) < entries@.len(),
        forall|j: int, k: int|
            0 <= j < k < listed@.len() ==> (#[trigger] listed@[j]) < (#[trigger] listed@[k]),
        // SE-6. A query of spaces and tabs alone, or of nothing, lists every
        // setting, each at its own place.
        (forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) == 0x20 || query@[k] == 0x09) ==> {
            &&& listed@.len() == entries@.len()
            &&& forall|k: int| 0 <= k < listed@.len() ==> (#[trigger] listed@[k]) == k
        },
        // SE-4. A query that is one word starting with `@` lists the settings
        // that have a tag made of the word and what follows it.
        query@.len() > 0 && query@[0] == 0x40 && (forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) != 0x20 && query@[k] != 0x09) ==> {
            forall|place: usize| #[trigger]
                listed@.contains(place) <==> place < entries@.len() && exists|
                    t: int,
                    rest: Seq<u32>,
                |
                    0 <= t < entries@[place as int].tags@.len() && (
                    #[trigger] entries@[place as int].tags@[t])@ == #[trigger] (query@ + rest)
        },
        // SE-5. A query that is one other word lists the settings whose text
        // is the word with something, or nothing, on either side of it.
        query@.len() > 0 && query@[0] != 0x40 && (forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) != 0x20 && query@[k] != 0x09) ==> {
            forall|place: usize| #[trigger]
                listed@.contains(place) <==> place < entries@.len() && exists|
                    before: Seq<u32>,
                    after: Seq<u32>,
                |
                    entries@[place as int].text@ == #[trigger] (before + query@ + after)
        },
{
    let mut listed: Vec<usize> = Vec::new();
    let mut place: usize = 0;
    while place < entries.len()
        invariant
            place <= entries@.len(),
            forall|k: int| 0 <= k < listed@.len() ==> (#[trigger] listed@[k]) < place,
            forall|j: int, k: int|
                0 <= j < k < listed@.len() ==> (#[trigger] listed@[j]) < (#[trigger] listed@[k]),
            forall|p: usize| #[trigger]
                listed@.contains(p) <==> p < place && spec_lists(
                    query@,
                    entries@[p as int].text@,
                    spec_tags(entries@[p as int].tags@),
                ),
        decreases entries@.len() - place,
    {
        let entry = &entries[place];
        if lists(query, entry.text.as_slice(), entry.tags.as_slice()) {
            proof {
                lemma_push_contains(listed@, place);
            }
            listed.push(place);
        }
        place += 1;
    }
    proof {
        if forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) == 0x20 || query@[k] == 0x09 {
            lemma_all_places(query@, entries@, listed@);
        }
        if query@.len() > 0 && forall|k: int|
            0 <= k < query@.len() ==> (#[trigger] query@[k]) != 0x20 && query@[k] != 0x09 {
            assert forall|place: usize| place < entries@.len() implies spec_lists(
                query@,
                (#[trigger] entries@[place as int]).text@,
                spec_tags(entries@[place as int].tags@),
            ) == spec_finds(
                query@,
                entries@[place as int].text@,
                spec_tags(entries@[place as int].tags@),
            ) by {
                lemma_one_word(
                    query@,
                    entries@[place as int].text@,
                    spec_tags(entries@[place as int].tags@),
                );
            }
            if query@[0] == 0x40 {
                assert forall|place: usize| #[trigger]
                    listed@.contains(place) <==> place < entries@.len() && exists|
                        t: int,
                        rest: Seq<u32>,
                    |
                        0 <= t < entries@[place as int].tags@.len() && (
                        #[trigger] entries@[place as int].tags@[t])@ == #[trigger] (query@
                            + rest) by {
                    if place < entries@.len() {
                        lemma_filter_finds(query@, entries@[place as int]);
                    }
                }
            } else {
                assert forall|place: usize| #[trigger]
                    listed@.contains(place) <==> place < entries@.len() && exists|
                        before: Seq<u32>,
                        after: Seq<u32>,
                    |
                        entries@[place as int].text@ == #[trigger] (before + query@ + after) by {
                    if place < entries@.len() {
                        lemma_text_finds(query@, entries@[place as int]);
                    }
                }
            }
        }
    }
    listed
}

/// Whether a code point stands between words.
fn between_words(code: u32) -> (between: bool)
    ensures
        between == spec_between_words(code),
{
    code == 0x20 || code == 0x09
}

/// Whether a query lists a setting with this text and these tags.
fn lists(query: &[u32], text: &[u32], tags: &[Vec<u32>]) -> (listed: bool)
    ensures
        listed == spec_lists(query@, text@, spec_tags(tags@)),
{
    let mut at: usize = 0;
    while at < query.len()
        invariant
            at <= query@.len(),
            at == 0 || at == query@.len() || spec_between_words(query@[at - 1])
                || spec_between_words(query@[at as int]),
            forall|start: int, end: int| #[trigger]
                spec_word_at(query@, start, end) && start < at ==> spec_finds(
                    query@.subrange(start, end),
                    text@,
                    spec_tags(tags@),
                ),
        decreases query@.len() - at,
    {
        if between_words(query[at]) {
            at += 1;
        } else {
            let start = at;
            while at < query.len() && !between_words(query[at])
                invariant
                    start <= at <= query@.len(),
                    start < at || !spec_between_words(query@[start as int]),
                    forall|k: int| start <= k < at ==> !spec_between_words(#[trigger] query@[k]),
                decreases query@.len() - at,
            {
                at += 1;
            }
            assert(spec_word_at(query@, start as int, at as int));
            if !finds(slice_subrange(query, start, at), text, tags) {
                return false;
            }
        }
    }
    true
}

/// Whether a word finds a setting with this text and these tags.
fn finds(word: &[u32], text: &[u32], tags: &[Vec<u32>]) -> (found: bool)
    ensures
        found == spec_finds(word@, text@, spec_tags(tags@)),
{
    if !word.is_empty() && word[0] == 0x40 {
        let mut t: usize = 0;
        while t < tags.len()
            invariant
                t <= tags@.len(),
                word@.len() > 0 && word@[0] == 0x40,
                forall|i: int|
                    0 <= i < t ==> !spec_begins_with(#[trigger] spec_tags(tags@)[i], word@),
            decreases tags@.len() - t,
        {
            let tag = tags[t].as_slice();
            if word.len() <= tag.len() && stands_at(tag, word, 0) {
                assert(spec_begins_with(spec_tags(tags@)[t as int], word@));
                return true;
            }
            t += 1;
        }
        return false;
    }
    if word.len() > text.len() {
        return false;
    }
    let last = text.len() - word.len();
    let mut at: usize = 0;
    while at <= last
        invariant
            word@.len() + last == text.len(),
            word@.len() == 0 || word@[0] != 0x40,
            at <= last + 1,
            forall|i: int| 0 <= i < at ==> !spec_stands_at(text@, word@, i),
        decreases last + 1 - at,
    {
        if stands_at(text, word, at) {
            assert(spec_stands_at(text@, word@, at as int));
            return true;
        }
        if at == last {
            return false;
        }
        at += 1;
    }
    false
}

/// Whether the word stands in the text from place `at` on, where the text is
/// long enough for it.
fn stands_at(text: &[u32], word: &[u32], at: usize) -> (stands: bool)
    requires
        at + word@.len() <= text@.len(),
    ensures
        stands == (text@.subrange(at as int, at + word@.len()) == word@),
{
    let mut k: usize = 0;
    while k < word.len()
        invariant
            k <= word@.len(),
            at + word@.len() <= text.len(),
            forall|i: int| 0 <= i < k ==> text@[at + i] == #[trigger] word@[i],
        decreases word@.len() - k,
    {
        if text[at + k] != word[k] {
            return false;
        }
        k += 1;
    }
    assert(text@.subrange(at as int, at + word@.len()) =~= word@);
    true
}

/// Decides which scope file a setting is set in: the editor writes a set
/// there directly, whichever scope is being edited. `permitted` holds, for
/// each scope file of the editor, the broadest first, whether it may hold the
/// setting; `edited` is the place of the edited one, which may be past the
/// end. The answer is a place into `permitted`.
///
/// A scope that may hold only the empty set counts as one that may hold the
/// setting. A reset is not routed by this function where the edited file sets
/// the key: it removes the key there, also when that file may not hold it.
///
/// SE-7: the edited scope when it may hold the setting; else the nearest
/// before it, which is broader, that may; else the nearest after it; and
/// none exactly when no scope may hold the setting. SE-8: the function has
/// no precondition and never panics.
pub fn nearest_scope(permitted: &[bool], edited: usize) -> (scope: Option<usize>)
    ensures
        scope matches Some(at) ==> spec_nearest_scope(permitted@, edited as int) == Some(at as int),
        scope is None ==> spec_nearest_scope(permitted@, edited as int) is None,
        // SE-7. The scope answered may hold the setting, and none is
        // answered only when no scope may.
        scope matches Some(at) ==> at < permitted@.len() && permitted@[at as int],
        scope is None ==> forall|i: int| 0 <= i < permitted@.len() ==> !#[trigger] permitted@[i],
        // The edited scope stays when it may hold the setting.
        edited < permitted@.len() && permitted@[edited as int] ==> scope == Some(edited),
        // A broader scope is answered only when none between it and the
        // edited one may hold the setting.
        scope matches Some(at) ==> at < edited ==> forall|i: int|
            at < i <= edited && i < permitted@.len() ==> !#[trigger] permitted@[i],
        // A narrower scope is answered only when no scope before it may hold
        // the setting: neither one between, nor the edited one, nor a
        // broader one.
        scope matches Some(at) ==> at > edited ==> forall|i: int|
            0 <= i < at ==> !#[trigger] permitted@[i],
{
    if edited < permitted.len() && permitted[edited] {
        return Some(edited);
    }
    let mut end = if edited < permitted.len() {
        edited
    } else {
        permitted.len()
    };
    proof {
        lemma_past_the_end(permitted@, edited as int);
    }
    while end > 0
        invariant
            end <= permitted@.len(),
            end <= edited,
            spec_last_before(permitted@, edited as int) == spec_last_before(permitted@, end as int),
            forall|i: int| end <= i <= edited && i < permitted@.len() ==> !#[trigger] permitted@[i],
        decreases end,
    {
        end -= 1;
        if permitted[end] {
            return Some(end);
        }
    }
    if edited >= permitted.len() {
        return None;
    }
    let mut start = edited + 1;
    while start < permitted.len()
        invariant
            edited < start <= permitted@.len(),
            spec_last_before(permitted@, edited as int) is None,
            spec_first_from(permitted@, edited + 1) == spec_first_from(permitted@, start as int),
            forall|i: int| 0 <= i < start ==> !#[trigger] permitted@[i],
        decreases permitted@.len() - start,
    {
        if permitted[start] {
            return Some(start);
        }
        start += 1;
    }
    None
}

/// Every scope before an `edited` past the end is before the end, and none is
/// from there on.
proof fn lemma_past_the_end(permitted: Seq<bool>, edited: int)
    ensures
        edited >= permitted.len() ==> spec_last_before(permitted, edited) == spec_last_before(
            permitted,
            permitted.len() as int,
        ),
    decreases edited,
{
    if edited > permitted.len() {
        lemma_past_the_end(permitted, edited - 1);
    }
}

/// A place pushed onto a list is in it, beside what was.
proof fn lemma_push_contains(listed: Seq<usize>, place: usize)
    ensures
        forall|p: usize| #[trigger]
            listed.push(place).contains(p) <==> listed.contains(p) || p == place,
{
    let longer = listed.push(place);
    assert forall|p: usize| #[trigger] longer.contains(p) <==> listed.contains(p) || p == place by {
        if listed.contains(p) {
            let k = choose|k: int| 0 <= k < listed.len() && listed[k] == p;
            assert(longer[k] == p);
        }
        assert(longer[listed.len() as int] == place);
    }
}

/// A query without a word lists every setting, each at its own place.
proof fn lemma_all_places(query: Seq<u32>, entries: Seq<SettingEntry>, listed: Seq<usize>)
    requires
        forall|k: int| 0 <= k < query.len() ==> spec_between_words(#[trigger] query[k]),
        spec_listed(query, entries, listed),
        entries.len() <= usize::MAX,
    ensures
        listed.len() == entries.len(),
        forall|k: int| 0 <= k < listed.len() ==> (#[trigger] listed[k]) == k,
{
    let every = Seq::new(entries.len(), |k: int| k as usize);
    assert forall|place: usize| #[trigger]
        every.contains(place) <==> place < entries.len() && spec_lists(
            query,
            entries[place as int].text@,
            spec_tags(entries[place as int].tags@),
        ) by {
        if place < entries.len() {
            assert(every[place as int] == place);
        }
    }
    lemma_se1_the_list_is_the_only_one(query, entries, listed, every);
}

/// The only word of a query without spaces and tabs is the query.
proof fn lemma_one_word(query: Seq<u32>, text: Seq<u32>, tags: Seq<Seq<u32>>)
    requires
        query.len() > 0,
        forall|k: int| 0 <= k < query.len() ==> !spec_between_words(#[trigger] query[k]),
    ensures
        spec_lists(query, text, tags) == spec_finds(query, text, tags),
{
    assert(spec_word_at(query, 0, query.len() as int));
    assert(query.subrange(0, query.len() as int) == query);
}

/// A filter finds a setting exactly when one of its tags is the filter and
/// what follows it.
proof fn lemma_filter_finds(word: Seq<u32>, entry: SettingEntry)
    requires
        word.len() > 0,
        word[0] == 0x40,
    ensures
        spec_finds(word, entry.text@, spec_tags(entry.tags@)) <==> exists|t: int, rest: Seq<u32>|
            0 <= t < entry.tags@.len() && (#[trigger] entry.tags@[t])@ == #[trigger] (word + rest),
{
    let tags = spec_tags(entry.tags@);
    if spec_finds(word, entry.text@, tags) {
        let t = choose|t: int| 0 <= t < tags.len() && spec_begins_with(#[trigger] tags[t], word);
        let tag = entry.tags@[t]@;
        assert(tag == word + tag.subrange(word.len() as int, tag.len() as int));
    }
    if exists|t: int, rest: Seq<u32>|
        0 <= t < entry.tags@.len() && (#[trigger] entry.tags@[t])@ == #[trigger] (word + rest) {
        let (t, rest) = choose|t: int, rest: Seq<u32>|
            0 <= t < entry.tags@.len() && (#[trigger] entry.tags@[t])@ == #[trigger] (word + rest);
        assert(tags[t].subrange(0, word.len() as int) == word);
    }
}

/// A word that is no filter finds a setting exactly when its text is the word
/// with something, or nothing, on either side.
proof fn lemma_text_finds(word: Seq<u32>, entry: SettingEntry)
    requires
        word.len() > 0,
        word[0] != 0x40,
    ensures
        spec_finds(word, entry.text@, spec_tags(entry.tags@)) <==> exists|
            before: Seq<u32>,
            after: Seq<u32>,
        |
            entry.text@ == #[trigger] (before + word + after),
{
    let text = entry.text@;
    if spec_finds(word, text, spec_tags(entry.tags@)) {
        let at = choose|at: int| spec_stands_at(text, word, at);
        assert(text == text.subrange(0, at) + word + text.subrange(
            at + word.len(),
            text.len() as int,
        ));
    }
    if exists|before: Seq<u32>, after: Seq<u32>| text == #[trigger] (before + word + after) {
        let (before, after) = choose|before: Seq<u32>, after: Seq<u32>|
            text == #[trigger] (before + word + after);
        assert(text.subrange(before.len() as int, (before.len() + word.len()) as int) == word);
        assert(spec_stands_at(text, word, before.len() as int));
    }
}

/// Of two rising lists of the same places, the first is the second's beginning.
proof fn lemma_rising_lists_agree(one: Seq<usize>, other: Seq<usize>, count: int)
    requires
        0 <= count <= one.len(),
        forall|j: int, k: int| 0 <= j < k < one.len() ==> (#[trigger] one[j]) < (#[trigger] one[k]),
        forall|j: int, k: int|
            0 <= j < k < other.len() ==> (#[trigger] other[j]) < (#[trigger] other[k]),
        forall|place: usize|
            #![trigger one.contains(place)]
            #![trigger other.contains(place)]
            one.contains(place) <==> other.contains(place),
    ensures
        count <= other.len(),
        forall|k: int| 0 <= k < count ==> #[trigger] one[k] == other[k],
    decreases count,
{
    if count > 0 {
        let last = count - 1;
        lemma_rising_lists_agree(one, other, last);
        assert(one.contains(one[last]));
        let m = choose|m: int| 0 <= m < other.len() && other[m] == one[last];
        if m < last {
            assert(one[m] == other[m]);
        }
        if last < other.len() {
            assert(other.contains(other[last]));
        }
    }
}

/// The code points of a text, for the examples below.
pub closed spec fn spec_codes(text: Seq<char>) -> Seq<u32> {
    Seq::new(text.len(), |i: int| text[i] as u32)
}

/// Whether a query lists the example setting: its text is
/// `color theme dark`, and its tags are `@modified` and `@scope:room`.
pub closed spec fn spec_example_listed(query: Seq<char>) -> bool {
    spec_lists(
        spec_codes(query),
        spec_codes("color theme dark"@),
        seq![spec_codes("@modified"@), spec_codes("@scope:room"@)],
    )
}

/// SE-1. One list: two lists of the same settings under the same query are
/// the same list, so the contract leaves nothing of the answer open.
pub proof fn lemma_se1_the_list_is_the_only_one(
    query: Seq<u32>,
    entries: Seq<SettingEntry>,
    one: Seq<usize>,
    other: Seq<usize>,
)
    requires
        spec_listed(query, entries, one),
        spec_listed(query, entries, other),
    ensures
        one == other,
{
    lemma_rising_lists_agree(one, other, one.len() as int);
    lemma_rising_lists_agree(other, one, other.len() as int);
}

/// A query cut at one code point between words lists what both parts list.
proof fn lemma_cut(
    first: Seq<u32>,
    code: u32,
    second: Seq<u32>,
    text: Seq<u32>,
    tags: Seq<Seq<u32>>,
)
    requires
        spec_between_words(code),
    ensures
        spec_lists(first.push(code) + second, text, tags) <==> spec_lists(first, text, tags)
            && spec_lists(second, text, tags),
{
    let whole = first.push(code) + second;
    let skip = first.len() + 1;
    assert(whole[first.len() as int] == code);
    assert forall|start: int, end: int| #[trigger] spec_word_at(first, start, end) implies {
        &&& spec_word_at(whole, start, end)
        &&& whole.subrange(start, end) == first.subrange(start, end)
    } by {
        assert forall|k: int| start <= k < end implies !spec_between_words(
            #[trigger] whole[k],
        ) by {}
    }
    assert forall|start: int, end: int| #[trigger] spec_word_at(whole, start, end) implies {
        ||| spec_word_at(first, start, end) && whole.subrange(start, end) == first.subrange(
            start,
            end,
        )
        ||| spec_word_at(second, start - skip, end - skip) && whole.subrange(start, end)
            == second.subrange(start - skip, end - skip)
    } by {
        if start <= first.len() {
            assert forall|k: int| start <= k < end implies !spec_between_words(
                #[trigger] first[k],
            ) by {
                assert(whole[k] == first[k]);
            }
            assert(spec_word_at(first, start, end));
        } else {
            assert forall|k: int| start - skip <= k < end - skip implies !spec_between_words(
                #[trigger] second[k],
            ) by {
                assert(whole[k + skip] == second[k]);
            }
        }
    }
    if spec_lists(whole, text, tags) {
        assert forall|start: int, end: int| #[trigger]
            spec_word_at(second, start, end) implies spec_finds(
            second.subrange(start, end),
            text,
            tags,
        ) by {
            assert(spec_word_at(whole, start + skip, end + skip));
        }
    }
}

/// SE-2 and SE-3. A query cut at a space or a tab lists what both of its
/// parts list. With SE-4's, SE-5's and SE-6's clauses, which say what a query
/// of one word and of none lists, this gives the answer for every query.
pub proof fn lemma_se2_a_cut_query_lists_what_both_parts_list(
    first: Seq<u32>,
    second: Seq<u32>,
    text: Seq<u32>,
    tags: Seq<Seq<u32>>,
)
    ensures
        spec_lists(first.push(0x20u32) + second, text, tags) <==> spec_lists(first, text, tags)
            && spec_lists(second, text, tags),
        spec_lists(first.push(0x09u32) + second, text, tags) <==> spec_lists(first, text, tags)
            && spec_lists(second, text, tags),
{
    lemma_cut(first, 0x20, second, text, tags);
    lemma_cut(first, 0x09, second, text, tags);
}

/// What a word finds, it finds without its last code point.
proof fn lemma_shorter_finds(word: Seq<u32>, code: u32, text: Seq<u32>, tags: Seq<Seq<u32>>)
    requires
        word.len() > 0,
        spec_finds(word.push(code), text, tags),
    ensures
        spec_finds(word, text, tags),
{
    let longer = word.push(code);
    if word[0] == 0x40 {
        let t = choose|t: int| 0 <= t < tags.len() && spec_begins_with(#[trigger] tags[t], longer);
        assert(tags[t].subrange(0, word.len() as int) == longer.subrange(0, word.len() as int));
        assert(longer.subrange(0, word.len() as int) == word);
    } else {
        let at = choose|at: int| spec_stands_at(text, longer, at);
        assert(text.subrange(at, at + word.len()) == longer.subrange(0, word.len() as int));
        assert(longer.subrange(0, word.len() as int) == word);
        assert(spec_stands_at(text, word, at));
    }
}

/// SE-6. Typing on at the end of a query never adds a setting to the list:
/// what a query lists, it lists without its last code point.
pub proof fn lemma_se6_typing_on_only_narrows(
    query: Seq<u32>,
    code: u32,
    text: Seq<u32>,
    tags: Seq<Seq<u32>>,
)
    ensures
        spec_lists(query.push(code), text, tags) ==> spec_lists(query, text, tags),
{
    let longer = query.push(code);
    let len = query.len() as int;
    if spec_lists(longer, text, tags) {
        assert forall|start: int, end: int| #[trigger]
            spec_word_at(query, start, end) implies spec_finds(
            query.subrange(start, end),
            text,
            tags,
        ) by {
            let word = query.subrange(start, end);
            if end < len || spec_between_words(code) {
                assert(spec_word_at(longer, start, end));
                assert(longer.subrange(start, end) == word);
            } else {
                assert(spec_word_at(longer, start, len + 1));
                assert(longer.subrange(start, len + 1) == word.push(code));
                lemma_shorter_finds(word, code, text, tags);
            }
        }
    }
}

/// What a query of one word lists of a setting, in characters.
proof fn lemma_one_word_codes(query: Seq<char>, text: Seq<char>, tags: Seq<Seq<u32>>)
    requires
        query.len() > 0,
        forall|k: int| 0 <= k < query.len() ==> (#[trigger] query[k]) != ' ' && query[k] != '\t',
    ensures
        spec_lists(spec_codes(query), spec_codes(text), tags) == spec_finds(
            spec_codes(query),
            spec_codes(text),
            tags,
        ),
{
    let codes = spec_codes(query);
    lemma_one_word(codes, spec_codes(text), tags);
}

/// A word stands in a text exactly where its characters do.
proof fn lemma_stands_codes(text: Seq<char>, word: Seq<char>, at: int)
    ensures
        spec_stands_at(spec_codes(text), spec_codes(word), at) <==> 0 <= at && at + word.len()
            <= text.len() && forall|k: int|
            0 <= k < word.len() ==> text[at + k] == #[trigger] word[k],
{
    let (t, w) = (spec_codes(text), spec_codes(word));
    if spec_stands_at(t, w, at) {
        assert forall|k: int| 0 <= k < word.len() implies text[at + k] == #[trigger] word[k] by {
            assert(t.subrange(at, at + w.len())[k] == w[k]);
        }
    }
    if 0 <= at && at + word.len() <= text.len() && forall|k: int|
        0 <= k < word.len() ==> text[at + k] == #[trigger] word[k] {
        assert forall|k: int| 0 <= k < w.len() implies #[trigger] t.subrange(at, at + w.len())[k]
            == w[k] by {}
        assert(t.subrange(at, at + w.len()) == w);
    }
}

/// A tag begins with a word exactly when the word's characters stand at its
/// beginning.
proof fn lemma_begins_codes(tag: Seq<char>, word: Seq<char>)
    ensures
        spec_begins_with(spec_codes(tag), spec_codes(word)) <==> word.len() <= tag.len() && forall|
            k: int,
        |
            0 <= k < word.len() ==> tag[k] == #[trigger] word[k],
{
    lemma_stands_codes(tag, word, 0);
}

/// A word that is no filter, over the example setting: where it stands, if
/// anywhere.
proof fn lemma_example_word(word: Seq<char>)
    requires
        word.len() > 0,
        word[0] != '@',
        forall|k: int| 0 <= k < word.len() ==> (#[trigger] word[k]) != ' ' && word[k] != '\t',
    ensures
        spec_example_listed(word) <==> exists|at: int| #[trigger]
            spec_stands_at(spec_codes("color theme dark"@), spec_codes(word), at),
{
    lemma_one_word_codes(
        word,
        "color theme dark"@,
        seq![spec_codes("@modified"@), spec_codes("@scope:room"@)],
    );
}

/// A filter, over the example setting: one of the two tags begins with it.
proof fn lemma_example_filter(word: Seq<char>)
    requires
        word.len() > 0,
        word[0] == '@',
        forall|k: int| 0 <= k < word.len() ==> (#[trigger] word[k]) != ' ' && word[k] != '\t',
    ensures
        spec_example_listed(word) <==> spec_begins_with(spec_codes("@modified"@), spec_codes(word))
            || spec_begins_with(spec_codes("@scope:room"@), spec_codes(word)),
{
    let tags = seq![spec_codes("@modified"@), spec_codes("@scope:room"@)];
    lemma_one_word_codes(word, "color theme dark"@, tags);
}

/// The example setting under a query cut at a space or a tab.
proof fn lemma_example_cut(query: Seq<char>, first: Seq<char>, part: char, second: Seq<char>)
    requires
        query == first.push(part) + second,
        part == ' ' || part == '\t',
    ensures
        spec_example_listed(query) <==> spec_example_listed(first) && spec_example_listed(second),
{
    assert(spec_codes(query) == spec_codes(first).push(part as u32) + spec_codes(second));
    lemma_cut(
        spec_codes(first),
        part as u32,
        spec_codes(second),
        spec_codes("color theme dark"@),
        seq![spec_codes("@modified"@), spec_codes("@scope:room"@)],
    );
}

/// SE-2, SE-3 and SE-5 in queries written out, over a setting whose text is
/// `color theme dark`.
pub proof fn lemma_se5_words_in_values()
    ensures
        spec_example_listed(""@),
        // Nor does a query of spaces and tabs hold a word.
        spec_example_listed(" \t "@),
        // A word anywhere in the text: at its start, at its end, inside a
        // word of the text, and the text's every code point.
        spec_example_listed("color"@),
        spec_example_listed("dark"@),
        spec_example_listed("hem"@),
        spec_example_listed("k"@),
        // Not in the text: another word, one longer than the text's, one
        // whose code points stand in it with others between them, and one
        // the text holds only with a space inside it.
        !spec_example_listed("light"@),
        !spec_example_listed("darker"@),
        !spec_example_listed("clr"@),
        !spec_example_listed("themedark"@),
        // Every word, in any order, however they are parted.
        spec_example_listed("dark color"@),
        spec_example_listed("  dark\t\tcolor "@),
        spec_example_listed("dark dark"@),
        !spec_example_listed("dark light"@),
        !spec_example_listed("light dark"@),
        // A no-break space and a line's end part no words.
        !spec_example_listed("dark\u{a0}color"@),
        !spec_example_listed("dark\ncolor"@),
        // A setting without a text is found by no word, and listed without
        // one.
        spec_lists(spec_codes(""@), spec_codes(""@), Seq::empty()),
        !spec_lists(spec_codes("a"@), spec_codes(""@), Seq::empty()),
{
    reveal_strlit("");
    reveal_strlit("\tcolor ");
    reveal_strlit(" \t ");
    reveal_strlit("  dark\t\tcolor ");
    reveal_strlit(" dark\t\tcolor ");
    reveal_strlit("a");
    reveal_strlit("clr");
    reveal_strlit("color");
    reveal_strlit("color ");
    reveal_strlit("color theme dark");
    reveal_strlit("dark");
    reveal_strlit("dark\t\tcolor ");
    reveal_strlit("dark\ncolor");
    reveal_strlit("dark color");
    reveal_strlit("dark dark");
    reveal_strlit("dark light");
    reveal_strlit("darker");
    reveal_strlit("dark\u{a0}color");
    reveal_strlit("hem");
    reveal_strlit("k");
    reveal_strlit("light");
    reveal_strlit("light dark");
    reveal_strlit("themedark");
    let text = spec_codes("color theme dark"@);
    lemma_example_word("color"@);
    lemma_stands_codes("color theme dark"@, "color"@, 0);
    lemma_example_word("dark"@);
    lemma_stands_codes("color theme dark"@, "dark"@, 12);
    lemma_example_word("hem"@);
    lemma_stands_codes("color theme dark"@, "hem"@, 7);
    lemma_example_word("k"@);
    lemma_stands_codes("color theme dark"@, "k"@, 15);
    lemma_example_word("light"@);
    assert forall|at: int| !#[trigger] spec_stands_at(text, spec_codes("light"@), at) by {
        lemma_stands_codes("color theme dark"@, "light"@, at);
        if spec_stands_at(text, spec_codes("light"@), at) {
            assert("color theme dark"@[at + 1] == "light"@[1]);
        }
    }
    lemma_example_word("darker"@);
    assert forall|at: int| !#[trigger] spec_stands_at(text, spec_codes("darker"@), at) by {
        lemma_stands_codes("color theme dark"@, "darker"@, at);
        if spec_stands_at(text, spec_codes("darker"@), at) {
            assert("color theme dark"@[at] == "darker"@[0]);
        }
    }
    lemma_example_word("clr"@);
    assert forall|at: int| !#[trigger] spec_stands_at(text, spec_codes("clr"@), at) by {
        lemma_stands_codes("color theme dark"@, "clr"@, at);
        if spec_stands_at(text, spec_codes("clr"@), at) {
            assert("color theme dark"@[at] == "clr"@[0] && "color theme dark"@[at + 1]
                == "clr"@[1]);
        }
    }
    lemma_example_word("themedark"@);
    assert forall|at: int| !#[trigger] spec_stands_at(text, spec_codes("themedark"@), at) by {
        lemma_stands_codes("color theme dark"@, "themedark"@, at);
        if spec_stands_at(text, spec_codes("themedark"@), at) {
            assert("color theme dark"@[at] == "themedark"@[0] && "color theme dark"@[at + 5]
                == "themedark"@[5]);
        }
    }
    lemma_example_word("dark\u{a0}color"@);
    assert forall|at: int| !#[trigger] spec_stands_at(text, spec_codes("dark\u{a0}color"@), at) by {
        lemma_stands_codes("color theme dark"@, "dark\u{a0}color"@, at);
        if spec_stands_at(text, spec_codes("dark\u{a0}color"@), at) {
            assert("color theme dark"@[at] == "dark\u{a0}color"@[0]);
        }
    }
    lemma_example_word("dark\ncolor"@);
    assert forall|at: int| !#[trigger] spec_stands_at(text, spec_codes("dark\ncolor"@), at) by {
        lemma_stands_codes("color theme dark"@, "dark\ncolor"@, at);
        if spec_stands_at(text, spec_codes("dark\ncolor"@), at) {
            assert("color theme dark"@[at] == "dark\ncolor"@[0]);
        }
    }
    assert("dark color"@ == "dark"@.push(' ') + "color"@);
    lemma_example_cut("dark color"@, "dark"@, ' ', "color"@);
    assert("color "@ == "color"@.push(' ') + ""@);
    lemma_example_cut("color "@, "color"@, ' ', ""@);
    assert("\tcolor "@ == ""@.push('\t') + "color "@);
    lemma_example_cut("\tcolor "@, ""@, '\t', "color "@);
    assert("dark\t\tcolor "@ == "dark"@.push('\t') + "\tcolor "@);
    lemma_example_cut("dark\t\tcolor "@, "dark"@, '\t', "\tcolor "@);
    assert(" dark\t\tcolor "@ == ""@.push(' ') + "dark\t\tcolor "@);
    lemma_example_cut(" dark\t\tcolor "@, ""@, ' ', "dark\t\tcolor "@);
    assert("  dark\t\tcolor "@ == ""@.push(' ') + " dark\t\tcolor "@);
    lemma_example_cut("  dark\t\tcolor "@, ""@, ' ', " dark\t\tcolor "@);
    assert("dark dark"@ == "dark"@.push(' ') + "dark"@);
    lemma_example_cut("dark dark"@, "dark"@, ' ', "dark"@);
    assert("dark light"@ == "dark"@.push(' ') + "light"@);
    lemma_example_cut("dark light"@, "dark"@, ' ', "light"@);
    assert("light dark"@ == "light"@.push(' ') + "dark"@);
    lemma_example_cut("light dark"@, "light"@, ' ', "dark"@);
    lemma_one_word_codes("a"@, ""@, Seq::empty());
}

/// The filters that begin one of the example setting's tags.
proof fn lemma_example_filters_that_find()
    ensures
        spec_example_listed("@modified"@),
        spec_example_listed("@mod"@),
        spec_example_listed("@"@),
        spec_example_listed("@scope:r"@),
        spec_example_listed("@scope"@),
{
    reveal_strlit("@");
    reveal_strlit("@mod");
    reveal_strlit("@modified");
    reveal_strlit("@scope");
    reveal_strlit("@scope:r");
    reveal_strlit("@scope:room");
    lemma_example_filter("@modified"@);
    lemma_example_filter("@mod"@);
    lemma_begins_codes("@modified"@, "@mod"@);
    lemma_example_filter("@"@);
    lemma_begins_codes("@modified"@, "@"@);
    lemma_example_filter("@scope:r"@);
    lemma_begins_codes("@scope:room"@, "@scope:r"@);
    lemma_example_filter("@scope"@);
    lemma_begins_codes("@scope:room"@, "@scope"@);
}

/// The filters that begin neither of the example setting's tags.
proof fn lemma_example_filters_that_do_not()
    ensures
        !spec_example_listed("@modified2"@),
        !spec_example_listed("@tag:ui"@),
        !spec_example_listed("@room"@),
        !spec_example_listed("@dark"@),
        !spec_example_listed("@tag"@),
{
    reveal_strlit("@dark");
    reveal_strlit("@modified");
    reveal_strlit("@modified2");
    reveal_strlit("@room");
    reveal_strlit("@scope:room");
    reveal_strlit("@tag");
    reveal_strlit("@tag:ui");
    lemma_example_filter("@modified2"@);
    lemma_begins_codes("@modified"@, "@modified2"@);
    lemma_begins_codes("@scope:room"@, "@modified2"@);
    assert("@scope:room"@[1] != "@modified2"@[1]);
    lemma_example_filter("@tag:ui"@);
    lemma_begins_codes("@modified"@, "@tag:ui"@);
    lemma_begins_codes("@scope:room"@, "@tag:ui"@);
    assert("@scope:room"@[1] != "@tag:ui"@[1]);
    lemma_example_filter("@room"@);
    lemma_begins_codes("@modified"@, "@room"@);
    lemma_begins_codes("@scope:room"@, "@room"@);
    assert("@scope:room"@[1] != "@room"@[1]);
    lemma_example_filter("@dark"@);
    lemma_begins_codes("@modified"@, "@dark"@);
    lemma_begins_codes("@scope:room"@, "@dark"@);
    assert("@scope:room"@[1] != "@dark"@[1]);
    lemma_example_filter("@tag"@);
    lemma_begins_codes("@modified"@, "@tag"@);
    lemma_begins_codes("@scope:room"@, "@tag"@);
    assert("@scope:room"@[1] != "@tag"@[1]);
}

/// The words without `@` of SE-4's queries, over the example setting.
proof fn lemma_example_plain_words()
    ensures
        spec_example_listed("dark"@),
        !spec_example_listed("light"@),
        !spec_example_listed("modified"@),
{
    reveal_strlit("color theme dark");
    reveal_strlit("dark");
    reveal_strlit("light");
    reveal_strlit("modified");
    let text = spec_codes("color theme dark"@);
    lemma_example_word("dark"@);
    lemma_stands_codes("color theme dark"@, "dark"@, 12);
    lemma_example_word("light"@);
    assert forall|at: int| !#[trigger] spec_stands_at(text, spec_codes("light"@), at) by {
        lemma_stands_codes("color theme dark"@, "light"@, at);
        if spec_stands_at(text, spec_codes("light"@), at) {
            assert("color theme dark"@[at + 1] == "light"@[1]);
        }
    }
    lemma_example_word("modified"@);
    assert forall|at: int| !#[trigger] spec_stands_at(text, spec_codes("modified"@), at) by {
        lemma_stands_codes("color theme dark"@, "modified"@, at);
        if spec_stands_at(text, spec_codes("modified"@), at) {
            assert("color theme dark"@[at] == "modified"@[0]);
        }
    }
}

/// SE-4's queries of two words, over the example setting.
proof fn lemma_example_queries_with_filters()
    ensures
        spec_example_listed("@mod dark"@),
        spec_example_listed("dark @mod"@),
        spec_example_listed("@mod\t@scope"@),
        !spec_example_listed("@mod light"@),
        !spec_example_listed("@tag dark"@),
{
    reveal_strlit("@mod");
    reveal_strlit("@mod\t@scope");
    reveal_strlit("@mod dark");
    reveal_strlit("@mod light");
    reveal_strlit("@scope");
    reveal_strlit("@tag");
    reveal_strlit("@tag dark");
    reveal_strlit("dark");
    reveal_strlit("dark @mod");
    reveal_strlit("light");
    lemma_example_filters_that_find();
    lemma_example_filters_that_do_not();
    lemma_example_plain_words();
    assert("@mod dark"@ == "@mod"@.push(' ') + "dark"@);
    lemma_example_cut("@mod dark"@, "@mod"@, ' ', "dark"@);
    assert("dark @mod"@ == "dark"@.push(' ') + "@mod"@);
    lemma_example_cut("dark @mod"@, "dark"@, ' ', "@mod"@);
    assert("@mod\t@scope"@ == "@mod"@.push('\t') + "@scope"@);
    lemma_example_cut("@mod\t@scope"@, "@mod"@, '\t', "@scope"@);
    assert("@mod light"@ == "@mod"@.push(' ') + "light"@);
    lemma_example_cut("@mod light"@, "@mod"@, ' ', "light"@);
    assert("@tag dark"@ == "@tag"@.push(' ') + "dark"@);
    lemma_example_cut("@tag dark"@, "@tag"@, ' ', "dark"@);
}

/// SE-4's queries over other settings than the example.
proof fn lemma_filters_over_other_settings()
    ensures
        !spec_lists(spec_codes("@b"@), spec_codes(""@), seq![spec_codes("@a@b"@)]),
        !spec_lists(spec_codes("@b"@), spec_codes("a@b"@), Seq::empty()),
        spec_lists(spec_codes("a@b"@), spec_codes("a@b"@), Seq::empty()),
        !spec_lists(spec_codes("a@b"@), spec_codes(""@), seq![spec_codes("a@b"@)]),
        !spec_lists(spec_codes("@"@), spec_codes("@"@), Seq::empty()),
{
    reveal_strlit("");
    reveal_strlit("@");
    reveal_strlit("@a@b");
    reveal_strlit("@b");
    reveal_strlit("a@b");
    let none = Seq::<Seq<u32>>::empty();
    assert(!spec_lists(spec_codes("@b"@), spec_codes(""@), seq![spec_codes("@a@b"@)])) by {
        let tags = seq![spec_codes("@a@b"@)];
        lemma_one_word_codes("@b"@, ""@, tags);
        lemma_begins_codes("@a@b"@, "@b"@);
        assert("@a@b"@[1] != "@b"@[1]);
    }
    assert(spec_lists(spec_codes("a@b"@), spec_codes("a@b"@), none)) by {
        lemma_one_word_codes("a@b"@, "a@b"@, none);
        lemma_stands_codes("a@b"@, "a@b"@, 0);
    }
    assert(!spec_lists(spec_codes("a@b"@), spec_codes(""@), seq![spec_codes("a@b"@)])) by {
        lemma_one_word_codes("a@b"@, ""@, seq![spec_codes("a@b"@)]);
    }
    assert(!spec_lists(spec_codes("@"@), spec_codes("@"@), none)) by {
        lemma_one_word_codes("@"@, "@"@, none);
    }
}

/// SE-4 in queries written out, over a setting whose tags are `@modified` and
/// `@scope:room`, and which SE-5's example gives its text.
pub proof fn lemma_se4_filters_in_values()
    ensures
        spec_example_listed("@modified"@),
        // A tag's beginning is enough, of either tag, and so is `@` alone.
        spec_example_listed("@mod"@),
        spec_example_listed("@"@),
        spec_example_listed("@scope:r"@),
        // Not the beginning of a tag: more than the tag, another tag, and
        // what stands inside a tag or at its end.
        !spec_example_listed("@modified2"@),
        !spec_example_listed("@tag:ui"@),
        !spec_example_listed("@room"@),
        !spec_lists(spec_codes("@b"@), spec_codes(""@), seq![spec_codes("@a@b"@)]),
        // A filter does not read the text, and a word without `@` first does
        // not read the tags.
        !spec_example_listed("@dark"@),
        !spec_example_listed("modified"@),
        !spec_lists(spec_codes("@b"@), spec_codes("a@b"@), Seq::empty()),
        spec_lists(spec_codes("a@b"@), spec_codes("a@b"@), Seq::empty()),
        !spec_lists(spec_codes("a@b"@), spec_codes(""@), seq![spec_codes("a@b"@)]),
        // Without a tag, no filter finds the setting.
        !spec_lists(spec_codes("@"@), spec_codes("@"@), Seq::empty()),
        // A filter with a word, in either order, and two filters that two
        // tags meet.
        spec_example_listed("@mod dark"@),
        spec_example_listed("dark @mod"@),
        spec_example_listed("@mod\t@scope"@),
        !spec_example_listed("@mod light"@),
        !spec_example_listed("@tag dark"@),
{
    lemma_example_filters_that_find();
    lemma_example_filters_that_do_not();
    lemma_example_plain_words();
    lemma_example_queries_with_filters();
    lemma_filters_over_other_settings();
}

/// SE-7 in scopes written out, the broadest first.
pub proof fn lemma_se7_scopes_in_values()
    ensures
        spec_nearest_scope(seq![true, true, true], 1) == Some(1int),
        // The nearest broader one, not the broadest.
        spec_nearest_scope(seq![true, true, false], 2) == Some(1int),
        spec_nearest_scope(seq![true, true, false, false], 3) == Some(1int),
        // A broader one before a narrower one, even when the narrower one is
        // nearer.
        spec_nearest_scope(seq![true, false, true], 1) == Some(0int),
        spec_nearest_scope(seq![true, false, false, true], 2) == Some(0int),
        // No broader one may: the nearest narrower one, not the narrowest.
        spec_nearest_scope(seq![false, false, true, true], 1) == Some(2int),
        spec_nearest_scope(seq![false, true], 0) == Some(1int),
        // The edited scope past the end: every scope is broader.
        spec_nearest_scope(seq![true, true], 2) == Some(1int),
        spec_nearest_scope(seq![true, true, false], 9) == Some(1int),
        // None may, and none there.
        spec_nearest_scope(seq![false, false], 0) is None,
        spec_nearest_scope(seq![false, false], 5) is None,
        spec_nearest_scope(Seq::<bool>::empty(), 0) is None,
{
    reveal_with_fuel(spec_last_before, 10);
    reveal_with_fuel(spec_first_from, 5);
}

} // verus!
