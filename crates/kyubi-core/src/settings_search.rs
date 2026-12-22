// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings editor's search and its way to a scope that may hold a
//! setting (D150).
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
//! texts and the tags and passes them as code points (EX-3).
//!
//! [`nearest_scope`] says which scope file the editor goes to for a setting:
//! the edited one when it may hold the setting, and otherwise the nearest
//! that may, broader ones first.
use vstd::prelude::*;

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

/// SE-7. The scope to go to for a setting: the edited one if it may hold the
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
    let _ = (query, entries);
    Vec::new()
}

/// Decides which scope file the editor goes to for a setting. `permitted`
/// holds, for each scope file of the editor, the broadest first, whether it
/// may hold the setting; `edited` is the place of the edited one, which may
/// be past the end. The answer is a place into `permitted`.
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
    let _ = (permitted, edited);
    None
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
}

} // verus!
