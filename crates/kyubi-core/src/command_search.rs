// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command palette's list (D550): which of the offered commands it shows
//! for what is typed, and in which order.
//!
//! Component 122 of [verification.md](../../../docs/verification.md),
//! properties PA-1 to PA-7. The shell cuts what is typed into terms and each
//! command's title and finding words into words, folds the case of all of
//! them into code points (EX-3), and calls [`command_order`] with every
//! command it offers. The answer holds indices into the commands, the first
//! to show first. Where no command fits by words, the rule is component 15's:
//! KT-23 to KT-26, that of [`rank`](crate::keys::rank).
//!
//! What is typed and the titles may hold a user's names: nothing here is
//! written to a log.
use crate::keys::{Fit, fit_of, highest_first, ranked};
#[cfg(verus_only)]
use crate::keys::{
    is_subsequence, lemma_a_ranking_by_pieces, lemma_kt23_nothing_typed_fits_every_entry,
    lemma_strictly_ordered_lists_agree, marked_before, spec_alone, spec_is_fit, spec_ranked,
    spec_ranking, spec_ranks_before, spec_spelled, spec_spread, spec_step, spec_within,
};
use vstd::prelude::*;

verus! {

/// PA-1. Whether `word` starts with `term`. The whole word does.
pub closed spec fn spec_starts(term: Seq<u32>, word: Seq<u32>) -> bool {
    term.len() <= word.len() && word.take(term.len() as int) == term
}

/// PA-1. Whether `term` is `word` with a plural's `s` (`0x73`) or `es`
/// (`0x65`, `0x73`) after it, for a word of three code points or more.
pub closed spec fn spec_plural(term: Seq<u32>, word: Seq<u32>) -> bool {
    word.len() >= 3 && (term == word.push(0x73) || term == word.push(0x65).push(0x73))
}

/// PA-1. Whether `term`, of two code points or more, stands in one piece
/// somewhere in `word`.
pub closed spec fn spec_inside(term: Seq<u32>, word: Seq<u32>) -> bool {
    term.len() >= 2 && exists|at: int|
        0 <= at <= word.len() - term.len() && #[trigger] word.subrange(at, at + term.len()) == term
}

/// PA-1 and PA-2. What a term earns by one word, of the title or a hidden one:
/// 5 or 3 where the word starts with it, the whole word or not, 4 or 2 where it
/// is the word's plural, 1 where it stands inside a word of the title, and 0
/// otherwise. An empty term earns nothing.
pub closed spec fn spec_points(term: Seq<u32>, word: Seq<u32>, title: bool) -> int {
    if term.len() == 0 {
        0
    } else if spec_starts(term, word) {
        if title {
            5
        } else {
            3
        }
    } else if spec_plural(term, word) {
        if title {
            4
        } else {
            2
        }
    } else if title && spec_inside(term, word) {
        1
    } else {
        0
    }
}

/// PA-2. The most a term earns by one of the first `upto` words.
pub closed spec fn spec_best(term: Seq<u32>, words: Seq<Vec<u32>>, title: bool, upto: int) -> int
    decreases upto,
{
    if upto <= 0 {
        0
    } else {
        let before = spec_best(term, words, title, upto - 1);
        let here = spec_points(term, words[upto - 1]@, title);
        if here > before {
            here
        } else {
            before
        }
    }
}

/// PA-2. The grade of a term on a command: what it earns by its best word, of
/// the title or a hidden one; 0 where it fits none.
pub closed spec fn spec_grade(term: Seq<u32>, command: Command) -> int {
    let seen = spec_best(term, command.title@, true, command.title@.len() as int);
    let hidden = spec_best(term, command.hidden@, false, command.hidden@.len() as int);
    if seen > hidden {
        seen
    } else {
        hidden
    }
}

/// PA-3. Whether a command fits: there is a term, and each has a grade on it.
pub closed spec fn spec_fits(terms: Seq<Vec<u32>>, command: Command) -> bool {
    terms.len() > 0 && forall|t: int|
        0 <= t < terms.len() ==> spec_grade((#[trigger] terms[t])@, command) > 0
}

/// PA-3. Whether some command fits, so that the list goes by words.
pub closed spec fn spec_some_fits(terms: Seq<Vec<u32>>, commands: Seq<Command>) -> bool {
    exists|i: int| 0 <= i < commands.len() && spec_fits(terms, #[trigger] commands[i])
}

/// PA-6. The one text of each command, with nothing else that finds it, as the
/// ranking of component 15 takes them.
pub open spec fn spec_texts(commands: Seq<Command>) -> Seq<(Seq<u32>, Seq<u32>)> {
    Seq::new(commands.len(), |i: int| (commands[i].text@, Seq::empty()))
}

/// PA-3 and PA-6. Whether command `i` is listed: where some command fits, when
/// this one does; otherwise when `rank` lists its one text for what is typed
/// (KT-25).
pub closed spec fn spec_listed(
    terms: Seq<Vec<u32>>,
    typed: Seq<u32>,
    commands: Seq<Command>,
    i: usize,
) -> bool {
    &&& i < commands.len()
    &&& if spec_some_fits(terms, commands) {
        spec_fits(terms, commands[i as int])
    } else {
        spec_ranked(typed, spec_texts(commands), i as int)
    }
}

/// PA-4. The grades of the first `upto` terms on a command, added up.
pub closed spec fn spec_sum(terms: Seq<Vec<u32>>, command: Command, upto: int) -> int
    decreases upto,
{
    if upto <= 0 {
        0
    } else {
        spec_sum(terms, command, upto - 1) + spec_grade(terms[upto - 1]@, command)
    }
}

/// PA-5. Whether the words of a title from place `at` on start with the terms,
/// one after the other.
pub closed spec fn spec_phrase_at(terms: Seq<Vec<u32>>, title: Seq<Vec<u32>>, at: int) -> bool {
    &&& 0 <= at <= title.len() - terms.len()
    &&& forall|t: int|
        #![trigger terms[t]]
        0 <= t < terms.len() ==> spec_starts(terms[t]@, title[at + t]@)
}

/// PA-5. Whether a title has the terms next to each other in the order typed,
/// each at the start of its word.
pub closed spec fn spec_phrase(terms: Seq<Vec<u32>>, title: Seq<Vec<u32>>) -> bool {
    exists|at: int| spec_phrase_at(terms, title, at)
}

/// PA-4 and PA-5. The number the commands that fit are ordered by, the highest
/// first: three times the sum of the grades, and two more for a title that
/// begins with the terms as a phrase or one more for one that has the phrase
/// further on, so that the phrase decides between equal sums alone.
pub closed spec fn spec_mark(terms: Seq<Vec<u32>>, command: Command) -> int {
    if spec_phrase_at(terms, command.title@, 0) {
        3 * spec_sum(terms, command, terms.len() as int) + 2
    } else if spec_phrase(terms, command.title@) {
        3 * spec_sum(terms, command, terms.len() as int) + 1
    } else {
        3 * spec_sum(terms, command, terms.len() as int)
    }
}

/// PA-4 to PA-6. Whether command `i` stands before command `j`: where some
/// command fits, by the higher number, and of equal ones by the lower index;
/// otherwise as `rank` puts their texts (KT-26).
pub closed spec fn spec_stands_before(
    terms: Seq<Vec<u32>>,
    typed: Seq<u32>,
    commands: Seq<Command>,
    i: usize,
    j: usize,
) -> bool {
    if spec_some_fits(terms, commands) {
        let one = spec_mark(terms, commands[i as int]);
        let other = spec_mark(terms, commands[j as int]);
        one > other || (one == other && i < j)
    } else {
        spec_ranks_before(typed, spec_texts(commands), i as int, j as int)
    }
}

/// PA-3 to PA-6. Whether `order` is the palette's list: it holds exactly the
/// commands that are listed, each once, and each stands before those after it.
pub closed spec fn spec_order(
    terms: Seq<Vec<u32>>,
    typed: Seq<u32>,
    commands: Seq<Command>,
    order: Seq<usize>,
) -> bool {
    &&& forall|i: usize| #[trigger] order.contains(i) <==> spec_listed(terms, typed, commands, i)
    &&& order.no_duplicates()
    &&& forall|a: int, b: int|
        0 <= a < b < order.len() ==> spec_stands_before(
            terms,
            typed,
            commands,
            #[trigger] order[a],
            #[trigger] order[b],
        )
}

// The second statements' own words (D77). They share nothing with the
// functions above: a text is compared here code point by code point.
/// Whether the code points of `piece` stand in `text` from place `at` on.
pub open spec fn spec_stands_at(piece: Seq<u32>, text: Seq<u32>, at: int) -> bool {
    &&& 0 <= at
    &&& at + piece.len() <= text.len()
    &&& forall|k: int| 0 <= k < piece.len() ==> #[trigger] piece[k] == text[at + k]
}

/// Whether one of the words has `term` at its start.
pub open spec fn spec_has_start(words: Seq<Vec<u32>>, term: Seq<u32>) -> bool {
    exists|w: int| 0 <= w < words.len() && spec_stands_at(term, (#[trigger] words[w])@, 0)
}

/// PA-5 in other words: whether the first word has the first term at its start,
/// the second word the second term, and so on to the last term.
pub open spec fn spec_begins(words: Seq<Vec<u32>>, terms: Seq<Vec<u32>>) -> bool {
    &&& terms.len() <= words.len()
    &&& forall|t: int| 0 <= t < terms.len() ==> spec_stands_at((#[trigger] terms[t])@, words[t]@, 0)
}

/// Whether `term` starts with one of the words that have three code points or
/// more, and ends after it with `s` or with `es`.
pub open spec fn spec_has_singular(words: Seq<Vec<u32>>, term: Seq<u32>) -> bool {
    exists|w: int|
        0 <= w < words.len() && {
            let word = (#[trigger] words[w])@;
            &&& word.len() >= 3
            &&& spec_stands_at(word, term, 0)
            &&& ({
                ||| term.len() == word.len() + 1 && term[term.len() - 1] == 's' as u32
                ||| term.len() == word.len() + 2 && term[term.len() - 2] == 'e' as u32
                    && term[term.len() - 1] == 's' as u32
            })
        }
}

/// Whether one of the words has `term` anywhere, in one piece.
pub open spec fn spec_has_within(words: Seq<Vec<u32>>, term: Seq<u32>) -> bool {
    exists|w: int, at: int| 0 <= w < words.len() && #[trigger] spec_stands_at(term, words[w]@, at)
}

/// PA-3 in other words: whether a term finds a command. It is not empty, and
/// one of the command's words, seen or hidden, starts with it or is its
/// singular, or it has two code points or more and stands anywhere in a word
/// of the title.
pub open spec fn spec_finds(term: Seq<u32>, command: Command) -> bool {
    &&& term.len() > 0
    &&& {
        ||| spec_has_start(command.title@, term)
        ||| spec_has_singular(command.title@, term)
        ||| spec_has_start(command.hidden@, term)
        ||| spec_has_singular(command.hidden@, term)
        ||| term.len() >= 2 && spec_has_within(command.title@, term)
    }
}

/// PA-3 in other words: whether there are terms and every one finds a command.
pub open spec fn spec_all_find(terms: Seq<Vec<u32>>, command: Command) -> bool {
    &&& terms.len() > 0
    &&& forall|t: int| 0 <= t < terms.len() ==> spec_finds((#[trigger] terms[t])@, command)
}

/// PA-3 in other words: whether all the terms find some command.
pub open spec fn spec_found(terms: Seq<Vec<u32>>, commands: Seq<Command>) -> bool {
    exists|i: int| 0 <= i < commands.len() && spec_all_find(terms, #[trigger] commands[i])
}

/// Whether the words are these texts, for the lemmas in values.
pub open spec fn spec_words_are(words: Seq<Vec<u32>>, texts: Seq<Seq<u32>>) -> bool {
    &&& words.len() == texts.len()
    &&& forall|w: int| 0 <= w < words.len() ==> (#[trigger] words[w])@ == texts[w]
}

/// A command the palette offers.
pub struct Command {
    /// The words of its title in their order, the case folded, as code points.
    pub title: Vec<Vec<u32>>,
    /// The words that find it and are not in its title's place: its own in the
    /// table, its group's and its action's name without the module before it,
    /// folded as the title's.
    pub hidden: Vec<Vec<u32>>,
    /// The one text that scattered letters are looked for in, folded too.
    pub text: Vec<u32>,
}

/// Whether `term` is `word` with `s` or `es` after it, for a word of three code
/// points or more, code point by code point.
spec fn is_singular(word: Seq<u32>, term: Seq<u32>) -> bool {
    &&& word.len() >= 3
    &&& spec_stands_at(word, term, 0)
    &&& ({
        ||| term.len() == word.len() + 1 && term[term.len() - 1] == 0x73
        ||| term.len() == word.len() + 2 && term[term.len() - 2] == 0x65 && term[term.len() - 1]
            == 0x73
    })
}

/// The larger of two numbers.
spec fn larger(one: int, other: int) -> int {
    if one > other {
        one
    } else {
        other
    }
}

/// What the phrase adds to a command's number.
spec fn phrase_mark(terms: Seq<Vec<u32>>, title: Seq<Vec<u32>>) -> int {
    if spec_phrase_at(terms, title, 0) {
        2
    } else if spec_phrase(terms, title) {
        1
    } else {
        0
    }
}

/// The number of a command that fits: three times the sum of the grades, and
/// what the phrase adds.
spec fn word_mark(terms: Seq<Vec<u32>>, command: Command) -> int {
    3 * spec_sum(terms, command, terms.len() as int) + phrase_mark(terms, command.title@)
}

/// Whether the code points of `piece` stand in `text` from place `at` on.
fn stands_at(piece: &[u32], text: &[u32], at: usize) -> (r: bool)
    ensures
        r == spec_stands_at(piece@, text@, at as int),
{
    let end = text.len();
    if end < at || end - at < piece.len() {
        return false;
    }
    let mut k: usize = 0;
    while k < piece.len()
        invariant
            end == text@.len(),
            at + piece@.len() <= end,
            k <= piece@.len(),
            forall|n: int| 0 <= n < k ==> #[trigger] piece@[n] == text@[at + n],
        decreases piece@.len() - k,
    {
        if piece[k] != text[at + k] {
            return false;
        }
        k += 1;
    }
    true
}

/// Whether `term` stands anywhere in `word`, in one piece.
fn stands_inside(term: &[u32], word: &[u32]) -> (r: bool)
    requires
        term@.len() > 0,
    ensures
        r == exists|at: int| #[trigger] spec_stands_at(term@, word@, at),
{
    let mut at: usize = 0;
    while at < word.len()
        invariant
            term@.len() > 0,
            at <= word@.len(),
            forall|n: int| 0 <= n < at ==> !#[trigger] spec_stands_at(term@, word@, n),
        decreases word@.len() - at,
    {
        if stands_at(term, word, at) {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether `term` is `word` with a plural's `s` or `es` after it.
fn is_plural(term: &[u32], word: &[u32]) -> (r: bool)
    ensures
        r == is_singular(word@, term@),
{
    if word.len() < 3 || !stands_at(word, term, 0) {
        return false;
    }
    let more = term.len() - word.len();
    (more == 1 && term[term.len() - 1] == 0x73) || (more == 2 && term[term.len() - 2] == 0x65
        && term[term.len() - 1] == 0x73)
}

/// PA-1 and PA-2. What a term earns by one word.
fn points(term: &[u32], word: &[u32], title: bool) -> (r: u128)
    ensures
        r == spec_points(term@, word@, title),
        r <= 5,
{
    proof {
        lemma_ways_by_code_points(term@, word@);
    }
    if term.is_empty() {
        return 0;
    }
    if stands_at(term, word, 0) {
        return if title {
            5
        } else {
            3
        };
    }
    if is_plural(term, word) {
        return if title {
            4
        } else {
            2
        };
    }
    if title && term.len() >= 2 && stands_inside(term, word) {
        return 1;
    }
    0
}

/// PA-2. The most a term earns by one of the words.
fn best(term: &[u32], words: &[Vec<u32>], title: bool) -> (r: u128)
    ensures
        r == spec_best(term@, words@, title, words@.len() as int),
        r <= 5,
{
    let mut most: u128 = 0;
    let mut w: usize = 0;
    while w < words.len()
        invariant
            w <= words@.len(),
            most == spec_best(term@, words@, title, w as int),
            most <= 5,
        decreases words@.len() - w,
    {
        let here = points(term, words[w].as_slice(), title);
        if here > most {
            most = here;
        }
        w += 1;
    }
    most
}

/// PA-2. The grade of a term on a command.
fn grade(term: &[u32], command: &Command) -> (r: u128)
    ensures
        r == spec_grade(term@, *command),
        r <= 5,
{
    let seen = best(term, command.title.as_slice(), true);
    let hidden = best(term, command.hidden.as_slice(), false);
    if seen > hidden {
        seen
    } else {
        hidden
    }
}

/// PA-3 and PA-4. The sum of the grades of the terms on a command, where it
/// fits.
fn fitting_sum(terms: &[Vec<u32>], command: &Command) -> (r: Option<u128>)
    ensures
        r is Some <==> spec_fits(terms@, *command),
        r matches Some(sum) ==> sum == spec_sum(terms@, *command, terms@.len() as int) && sum <= 5
            * usize::MAX,
{
    if terms.is_empty() {
        return None;
    }
    let mut sum: u128 = 0;
    let mut t: usize = 0;
    while t < terms.len()
        invariant
            t <= terms@.len(),
            sum == spec_sum(terms@, *command, t as int),
            sum <= 5 * t,
            forall|n: int| 0 <= n < t ==> spec_grade((#[trigger] terms@[n])@, *command) > 0,
        decreases terms@.len() - t,
    {
        let here = grade(terms[t].as_slice(), command);
        if here == 0 {
            return None;
        }
        sum += here;
        t += 1;
    }
    Some(sum)
}

/// PA-5. Whether the words of a title from place `at` on start with the terms.
fn phrase_at(terms: &[Vec<u32>], title: &[Vec<u32>], at: usize) -> (r: bool)
    ensures
        r == spec_phrase_at(terms@, title@, at as int),
{
    let end = title.len();
    if end < at || end - at < terms.len() {
        return false;
    }
    let mut t: usize = 0;
    while t < terms.len()
        invariant
            end == title@.len(),
            at + terms@.len() <= end,
            t <= terms@.len(),
            forall|n: int|
                #![trigger terms@[n]]
                0 <= n < t ==> spec_starts(terms@[n]@, title@[at + n]@),
        decreases terms@.len() - t,
    {
        proof {
            lemma_ways_by_code_points(terms@[t as int]@, title@[at + t]@);
        }
        if !stands_at(terms[t].as_slice(), title[at + t].as_slice(), 0) {
            return false;
        }
        t += 1;
    }
    true
}

/// PA-5. What the phrase adds to a command's number.
fn phrase_points(terms: &[Vec<u32>], title: &[Vec<u32>]) -> (r: u128)
    requires
        terms@.len() > 0,
    ensures
        r == phrase_mark(terms@, title@),
        r <= 2,
{
    if phrase_at(terms, title, 0) {
        return 2;
    }
    let mut at: usize = 0;
    while at < title.len()
        invariant
            terms@.len() > 0,
            at <= title@.len(),
            !spec_phrase_at(terms@, title@, 0),
            forall|n: int| 0 <= n < at ==> !#[trigger] spec_phrase_at(terms@, title@, n),
        decreases title@.len() - at,
    {
        if phrase_at(terms, title, at) {
            return 1;
        }
        at += 1;
    }
    0
}

/// PA-3 to PA-5. The number of each command that fits, and none for the others.
fn word_marks(terms: &[Vec<u32>], commands: &[Command]) -> (marks: Vec<Option<u128>>)
    ensures
        marks@.len() == commands@.len() <= usize::MAX,
        forall|i: int|
            0 <= i < commands@.len() ==> ((#[trigger] marks@[i]) is Some <==> spec_fits(
                terms@,
                commands@[i],
            )),
        forall|i: int|
            0 <= i < commands@.len() && (#[trigger] marks@[i]) is Some ==> marks@[i]->0
                == word_mark(terms@, commands@[i]),
{
    let mut marks: Vec<Option<u128>> = Vec::with_capacity(commands.len());
    let mut i: usize = 0;
    while i < commands.len()
        invariant
            i <= commands@.len(),
            marks@.len() == i,
            forall|k: int|
                0 <= k < i ==> ((#[trigger] marks@[k]) is Some <==> spec_fits(
                    terms@,
                    commands@[k],
                )),
            forall|k: int|
                0 <= k < i && (#[trigger] marks@[k]) is Some ==> marks@[k]->0 == word_mark(
                    terms@,
                    commands@[k],
                ),
        decreases commands@.len() - i,
    {
        let command = &commands[i];
        if let Some(sum) = fitting_sum(terms, command) {
            marks.push(Some(3 * sum + phrase_points(terms, command.title.as_slice())));
        } else {
            marks.push(None);
        }
        i += 1;
    }
    marks
}

/// PA-6. How the one text of each command fits what is typed.
fn text_fits(typed: &[u32], commands: &[Command]) -> (fits: Vec<Fit>)
    ensures
        fits@.len() == commands@.len(),
        forall|i: int|
            0 <= i < fits@.len() ==> spec_is_fit(
                #[trigger] fits@[i],
                typed@,
                spec_texts(commands@)[i],
            ),
{
    let mut fits: Vec<Fit> = Vec::with_capacity(commands.len());
    let mut i: usize = 0;
    while i < commands.len()
        invariant
            i <= commands@.len(),
            fits@.len() == i,
            forall|k: int|
                0 <= k < i ==> spec_is_fit(#[trigger] fits@[k], typed@, spec_texts(commands@)[k]),
        decreases commands@.len() - i,
    {
        let nothing: &[u32] = &[];
        assert(nothing@ =~= Seq::empty());
        fits.push(fit_of(typed, commands[i].text.as_slice(), nothing));
        i += 1;
    }
    fits
}

/// Whether there is a mark among them.
fn has_mark(marks: &[Option<u128>]) -> (r: bool)
    ensures
        r == exists|i: int| 0 <= i < marks@.len() && (#[trigger] marks@[i]) is Some,
{
    let mut i: usize = 0;
    while i < marks.len()
        invariant
            i <= marks@.len(),
            forall|k: int| 0 <= k < i ==> (#[trigger] marks@[k]) is None,
        decreases marks@.len() - i,
    {
        if marks[i].is_some() {
            return true;
        }
        i += 1;
    }
    false
}

/// Decides which commands the palette lists for what is typed, and in which
/// order. The answer holds indices into `commands`, the first to show first.
///
/// `terms` are the words of what is typed and `typed` is the whole of it, both
/// with the case folded as in the commands.
///
/// - PA-1: a term fits a word in one of three ways: the word starts with it,
///   the whole word or not; it is the word with `s` or `es` after it, for a
///   word of three code points or more; or it has two code points or more and
///   stands inside the word. An empty term fits no word.
/// - PA-2: the grade of a term on a command is that of its best word: 5 and 4
///   for the first two ways in the title, 3 and 2 in a hidden word, 1 inside a
///   word of the title, and 0 for none. Inside a hidden word is none.
/// - PA-3: a command fits when there is a term and each has a grade above 0 on
///   it. Where some command fits, the answer holds exactly those that do, each
///   once.
/// - PA-4: they stand by the sum of the terms' grades, the highest first.
/// - PA-5: of equal sums, first the titles whose words from the first on start
///   with the terms, one after the other in the order typed; then the titles
///   that have the terms so further on; then the lower index.
/// - PA-6: where no command fits, the answer is what `rank` answers for `typed`
///   over the commands' texts (KT-23 to KT-26): every command by index when
///   nothing is typed, and those that have the letters loosely only when none
///   has them better. A caller that wants this for what is typed, as for an
///   action's name with `::`, passes no terms.
/// - PA-7: the arguments leave one answer. The function has no precondition
///   and never panics.
pub fn command_order(terms: &[Vec<u32>], typed: &[u32], commands: &[Command]) -> (r: Vec<usize>)
    ensures
        spec_order(terms@, typed@, commands@, r@),
        // PA-3. Indices of commands, each once.
        forall|a: int| 0 <= a < r@.len() ==> (#[trigger] r@[a]) < commands@.len(),
        forall|a: int, b: int| 0 <= a < b < r@.len() ==> #[trigger] r@[a] != #[trigger] r@[b],
        // PA-3. Where the terms find a command, those that they all find,
        spec_found(terms@, commands@) ==> forall|i: usize|
            i < commands@.len() ==> (#[trigger] r@.contains(i) <==> spec_all_find(
                terms@,
                commands@[i as int],
            )),
        // PA-6. and otherwise those whose text has what is typed, scattered or
        // not, in a piece of at most twice its length; where there is none,
        // those whose text has it at all.
        !spec_found(terms@, commands@) ==> forall|i: usize|
            i < commands@.len() ==> (#[trigger] r@.contains(i) <==> spec_within(
                typed@,
                commands@[i as int].text@,
                2 * typed@.len(),
            ) || is_subsequence(typed@, commands@[i as int].text@) && forall|j: int|
                0 <= j < commands@.len() ==> !spec_within(
                    typed@,
                    (#[trigger] commands@[j]).text@,
                    2 * typed@.len(),
                )),
        // PA-6. With nothing typed, every command as given.
        terms@.len() == 0 && typed@.len() == 0 ==> r@ == Seq::new(
            commands@.len(),
            |i: int| i as usize,
        ),
        // PA-4 and PA-5. A title that begins with the terms, be it one or more,
        // comes before every other command.
        spec_found(terms@, commands@) ==> forall|a: int, b: int|
            0 <= a < b < r@.len() && spec_begins(commands@[#[trigger] r@[b] as int].title@, terms@)
                ==> spec_begins(commands@[#[trigger] r@[a] as int].title@, terms@),
        // PA-4. One term: a title with a word that starts with it, or whose
        // plural it is, comes before every command that it finds by a hidden
        // word or inside a word.
        terms@.len() == 1 && terms@[0]@.len() > 0 ==> forall|a: int, b: int|
            0 <= a < b < r@.len() && {
                let title = commands@[#[trigger] r@[b] as int].title@;
                spec_has_start(title, terms@[0]@) || spec_has_singular(title, terms@[0]@)
            } ==> {
                let title = commands@[#[trigger] r@[a] as int].title@;
                spec_has_start(title, terms@[0]@) || spec_has_singular(title, terms@[0]@)
            },
{
    let marks = word_marks(terms, commands);
    let some_fits = has_mark(marks.as_slice());
    proof {
        if some_fits {
            let i = choose|i: int| 0 <= i < marks@.len() && (#[trigger] marks@[i]) is Some;
            assert(spec_fits(terms@, commands@[i]));
        }
        if spec_some_fits(terms@, commands@) {
            let i = choose|i: int|
                0 <= i < commands@.len() && spec_fits(terms@, #[trigger] commands@[i]);
            assert(marks@[i] is Some);
        }
    }
    if !some_fits {
        let fits = text_fits(typed, commands);
        let order = ranked(fits.as_slice(), Ghost(typed@), Ghost(spec_texts(commands@)));
        proof {
            lemma_the_order_in_other_words(terms@, typed@, commands@, order@);
        }
        return order;
    }
    let order = highest_first(marks.as_slice());
    proof {
        lemma_marked_order(terms@, typed@, commands@, marks@, order@);
        lemma_the_order_in_other_words(terms@, typed@, commands@, order@);
    }
    order
}

/// PA-1 in code points: the three ways a term fits a word.
proof fn lemma_ways_by_code_points(term: Seq<u32>, word: Seq<u32>)
    ensures
        spec_starts(term, word) <==> spec_stands_at(term, word, 0),
        spec_plural(term, word) <==> is_singular(word, term),
        spec_inside(term, word) <==> term.len() >= 2 && exists|at: int| #[trigger]
            spec_stands_at(term, word, at),
{
    if spec_starts(term, word) {
        assert forall|k: int| 0 <= k < term.len() implies #[trigger] term[k] == word[0 + k] by {
            assert(word.take(term.len() as int)[k] == word[k]);
        }
    }
    if spec_stands_at(term, word, 0) {
        assert(word.take(term.len() as int) =~= term);
    }
    if is_singular(word, term) {
        if term.len() == word.len() + 1 {
            assert(term =~= word.push(0x73));
        } else {
            assert(term =~= word.push(0x65).push(0x73));
        }
    }
    assert forall|at: int| 0 <= at <= word.len() - term.len() implies (#[trigger] word.subrange(
        at,
        at + term.len(),
    ) == term <==> spec_stands_at(term, word, at)) by {
        let piece = word.subrange(at, at + term.len());
        if piece == term {
            assert forall|k: int| 0 <= k < term.len() implies #[trigger] term[k] == word[at
                + k] by {
                assert(piece[k] == word[at + k]);
            }
        }
        if spec_stands_at(term, word, at) {
            assert(piece =~= term);
        }
    }
    if term.len() >= 2 && exists|at: int| #[trigger] spec_stands_at(term, word, at) {
        let at = choose|at: int| #[trigger] spec_stands_at(term, word, at);
        assert(word.subrange(at, at + term.len()) == term);
    }
}

/// PA-2. The best of the first `upto` words is what one of them earns, or 0,
/// and none earns more.
proof fn lemma_best_is_the_most(term: Seq<u32>, words: Seq<Vec<u32>>, title: bool, upto: int)
    requires
        0 <= upto <= words.len(),
    ensures
        0 <= spec_best(term, words, title, upto) <= 5,
        forall|w: int|
            0 <= w < upto ==> spec_points(term, (#[trigger] words[w])@, title) <= spec_best(
                term,
                words,
                title,
                upto,
            ),
        spec_best(term, words, title, upto) > 0 ==> exists|w: int|
            0 <= w < upto && spec_points(term, (#[trigger] words[w])@, title) == spec_best(
                term,
                words,
                title,
                upto,
            ),
    decreases upto,
{
    if upto > 0 {
        lemma_best_is_the_most(term, words, title, upto - 1);
    }
}

/// PA-2. The best of all the words, way by way.
proof fn lemma_best_way_by_way(term: Seq<u32>, words: Seq<Vec<u32>>, title: bool)
    ensures
        spec_best(term, words, title, words.len() as int) == if term.len() == 0 {
            0int
        } else if spec_has_start(words, term) {
            if title {
                5
            } else {
                3
            }
        } else if spec_has_singular(words, term) {
            if title {
                4
            } else {
                2
            }
        } else if title && term.len() >= 2 && spec_has_within(words, term) {
            1
        } else {
            0
        },
{
    let most = spec_best(term, words, title, words.len() as int);
    lemma_best_is_the_most(term, words, title, words.len() as int);
    assert forall|w: int| 0 <= w < words.len() implies {
        &&& spec_starts(term, (#[trigger] words[w])@) <==> spec_stands_at(term, words[w]@, 0)
        &&& spec_plural(term, words[w]@) <==> is_singular(words[w]@, term)
        &&& spec_inside(term, words[w]@) <==> term.len() >= 2 && exists|at: int| #[trigger]
            spec_stands_at(term, words[w]@, at)
    } by {
        lemma_ways_by_code_points(term, words[w]@);
    }
    if term.len() > 0 {
        if spec_has_start(words, term) {
            let w = choose|w: int|
                0 <= w < words.len() && spec_stands_at(term, (#[trigger] words[w])@, 0);
            assert(spec_points(term, words[w]@, title) <= most);
        } else if spec_has_singular(words, term) {
            let w = choose|w: int|
                0 <= w < words.len() && is_singular((#[trigger] words[w])@, term);
            assert(is_singular(words[w]@, term));
            assert(spec_points(term, words[w]@, title) <= most);
        } else if title && term.len() >= 2 && spec_has_within(words, term) {
            let (w, at) = choose|w: int, at: int|
                0 <= w < words.len() && #[trigger] spec_stands_at(term, words[w]@, at);
            assert(spec_points(term, words[w]@, title) <= most);
        }
        if most > 0 {
            let w = choose|w: int|
                0 <= w < words.len() && spec_points(term, (#[trigger] words[w])@, title) == most;
            assert(spec_points(term, words[w]@, title) == most);
        }
    }
}

/// PA-3. A command fits exactly where all the terms find it, and some command
/// fits exactly where they find one.
proof fn lemma_fits_is_found(terms: Seq<Vec<u32>>, commands: Seq<Command>)
    ensures
        forall|i: int|
            0 <= i < commands.len() ==> (spec_fits(terms, #[trigger] commands[i])
                <==> spec_all_find(terms, commands[i])),
        spec_some_fits(terms, commands) <==> spec_found(terms, commands),
{
    assert forall|i: int| 0 <= i < commands.len() implies (spec_fits(terms, #[trigger] commands[i])
        <==> spec_all_find(terms, commands[i])) by {
        assert forall|t: int| 0 <= t < terms.len() implies (spec_grade(
            (#[trigger] terms[t])@,
            commands[i],
        ) > 0 <==> spec_finds(terms[t]@, commands[i])) by {
            lemma_pa2_a_grade_way_by_way(terms[t]@, commands[i]);
        }
    }
}

/// PA-4 and PA-5. No sum is above five for each term, and a title that begins
/// with the terms has it.
proof fn lemma_sum_at_most(terms: Seq<Vec<u32>>, command: Command, upto: int)
    requires
        0 <= upto <= terms.len(),
        forall|t: int| 0 <= t < terms.len() ==> (#[trigger] terms[t])@.len() > 0,
    ensures
        spec_sum(terms, command, upto) <= 5 * upto,
        spec_begins(command.title@, terms) ==> spec_sum(terms, command, upto) == 5 * upto,
    decreases upto,
{
    if upto > 0 {
        lemma_sum_at_most(terms, command, upto - 1);
        let term = terms[upto - 1]@;
        lemma_pa2_a_grade_way_by_way(term, command);
        if spec_begins(command.title@, terms) {
            assert(spec_stands_at(term, command.title@[upto - 1]@, 0));
            assert(spec_has_start(command.title@, term));
        }
    }
}

/// PA-5. A title begins with the terms exactly where the phrase is at its first
/// word.
proof fn lemma_begins_is_the_phrase_at_first(terms: Seq<Vec<u32>>, title: Seq<Vec<u32>>)
    ensures
        spec_begins(title, terms) <==> spec_phrase_at(terms, title, 0),
{
    assert forall|t: int| 0 <= t < terms.len() && terms.len() <= title.len() implies (spec_starts(
        (#[trigger] terms[t])@,
        title[0 + t]@,
    ) <==> spec_stands_at(terms[t]@, title[t]@, 0)) by {
        lemma_ways_by_code_points(terms[t]@, title[t]@);
    }
}

/// PA-3 to PA-5. Where some command fits, the places with a mark, the highest
/// first, are the palette's list, where each command that fits has its number
/// for a mark.
proof fn lemma_marked_order(
    terms: Seq<Vec<u32>>,
    typed: Seq<u32>,
    commands: Seq<Command>,
    marks: Seq<Option<u128>>,
    order: Seq<usize>,
)
    requires
        spec_some_fits(terms, commands),
        marks.len() == commands.len(),
        forall|i: usize|
            i < commands.len() ==> ((#[trigger] marks[i as int]) is Some <==> spec_listed(
                terms,
                typed,
                commands,
                i,
            )),
        forall|i: usize|
            i < commands.len() && (#[trigger] marks[i as int]) is Some ==> marks[i as int]->0
                == spec_mark(terms, commands[i as int]),
        forall|i: usize| #[trigger]
            order.contains(i) <==> i < marks.len() && marks[i as int] is Some,
        forall|a: int, b: int|
            0 <= a < b < order.len() ==> marked_before(
                marks,
                #[trigger] order[a],
                #[trigger] order[b],
            ),
    ensures
        spec_order(terms, typed, commands, order),
{
    assert forall|a: int, b: int| 0 <= a < b < order.len() implies spec_stands_before(
        terms,
        typed,
        commands,
        #[trigger] order[a],
        #[trigger] order[b],
    ) by {
        assert(order.contains(order[a]) && order.contains(order[b]));
        assert(marked_before(marks, order[a], order[b]));
    }
    assert forall|a: int, b: int|
        0 <= a < order.len() && 0 <= b < order.len() && a != b implies order[a] != order[b] by {
        if a < b {
            assert(marked_before(marks, order[a], order[b]));
        } else {
            assert(marked_before(marks, order[b], order[a]));
        }
    }
}

/// The clauses of [`command_order`] that say its list in other words.
proof fn lemma_the_order_in_other_words(
    terms: Seq<Vec<u32>>,
    typed: Seq<u32>,
    commands: Seq<Command>,
    order: Seq<usize>,
)
    requires
        spec_order(terms, typed, commands, order),
        commands.len() <= usize::MAX,
    ensures
        forall|a: int| 0 <= a < order.len() ==> (#[trigger] order[a]) < commands.len(),
        forall|a: int, b: int|
            0 <= a < b < order.len() ==> #[trigger] order[a] != #[trigger] order[b],
        spec_found(terms, commands) ==> forall|i: usize|
            i < commands.len() ==> (#[trigger] order.contains(i) <==> spec_all_find(
                terms,
                commands[i as int],
            )),
        !spec_found(terms, commands) ==> forall|i: usize|
            i < commands.len() ==> (#[trigger] order.contains(i) <==> spec_within(
                typed,
                commands[i as int].text@,
                2 * typed.len(),
            ) || is_subsequence(typed, commands[i as int].text@) && forall|j: int|
                0 <= j < commands.len() ==> !spec_within(
                    typed,
                    (#[trigger] commands[j]).text@,
                    2 * typed.len(),
                )),
        terms.len() == 0 && typed.len() == 0 ==> order == Seq::new(
            commands.len(),
            |i: int| i as usize,
        ),
        spec_found(terms, commands) ==> forall|a: int, b: int|
            0 <= a < b < order.len() && spec_begins(
                commands[#[trigger] order[b] as int].title@,
                terms,
            ) ==> spec_begins(commands[#[trigger] order[a] as int].title@, terms),
        terms.len() == 1 && terms[0]@.len() > 0 ==> forall|a: int, b: int|
            0 <= a < b < order.len() && {
                let title = commands[#[trigger] order[b] as int].title@;
                spec_has_start(title, terms[0]@) || spec_has_singular(title, terms[0]@)
            } ==> {
                let title = commands[#[trigger] order[a] as int].title@;
                spec_has_start(title, terms[0]@) || spec_has_singular(title, terms[0]@)
            },
{
    lemma_fits_is_found(terms, commands);
    assert forall|a: int| 0 <= a < order.len() implies spec_listed(
        terms,
        typed,
        commands,
        #[trigger] order[a],
    ) by {
        assert(order.contains(order[a]));
    }
    if terms.len() == 0 && typed.len() == 0 {
        lemma_nothing_typed_lists_all(terms, typed, commands, order);
    }
    if !spec_found(terms, commands) {
        let texts = spec_texts(commands);
        assert(spec_ranking(typed, texts, order));
        lemma_a_ranking_by_pieces(typed, texts, order);
        assert(forall|j: int|
            0 <= j < commands.len() ==> (#[trigger] commands[j]).text@ == texts[j].0);
    }
    if spec_found(terms, commands) {
        assert forall|a: int, b: int|
            0 <= a < b < order.len() && spec_begins(
                commands[#[trigger] order[b] as int].title@,
                terms,
            ) implies spec_begins(commands[#[trigger] order[a] as int].title@, terms) by {
            let first = commands[order[a] as int];
            let second = commands[order[b] as int];
            assert(spec_all_find(terms, first));
            assert(spec_stands_before(terms, typed, commands, order[a], order[b]));
            lemma_sum_at_most(terms, first, terms.len() as int);
            lemma_sum_at_most(terms, second, terms.len() as int);
            lemma_begins_is_the_phrase_at_first(terms, first.title@);
            lemma_begins_is_the_phrase_at_first(terms, second.title@);
        }
    }
    if terms.len() == 1 && terms[0]@.len() > 0 {
        let term = terms[0]@;
        assert forall|a: int, b: int|
            0 <= a < b < order.len() && {
                let title = commands[#[trigger] order[b] as int].title@;
                spec_has_start(title, term) || spec_has_singular(title, term)
            } implies {
            let title = commands[#[trigger] order[a] as int].title@;
            spec_has_start(title, term) || spec_has_singular(title, term)
        } by {
            let first = commands[order[a] as int];
            let second = commands[order[b] as int];
            assert(spec_stands_before(terms, typed, commands, order[a], order[b]));
            lemma_pa2_a_grade_way_by_way(term, first);
            lemma_pa2_a_grade_way_by_way(term, second);
            assert(spec_all_find(terms, second)) by {
                assert(spec_finds(terms[0]@, second));
            }
            assert(spec_found(terms, commands));
            reveal_with_fuel(spec_sum, 2);
        }
    }
}

/// PA-6. With nothing typed the list is every command by index.
proof fn lemma_nothing_typed_lists_all(
    terms: Seq<Vec<u32>>,
    typed: Seq<u32>,
    commands: Seq<Command>,
    order: Seq<usize>,
)
    requires
        spec_order(terms, typed, commands, order),
        commands.len() <= usize::MAX,
        terms.len() == 0,
        typed.len() == 0,
    ensures
        order == Seq::new(commands.len(), |i: int| i as usize),
{
    let all = Seq::new(commands.len(), |i: int| i as usize);
    assert(typed =~= Seq::<u32>::empty());
    assert forall|i: int| 0 <= i < commands.len() implies spec_step(
        typed,
        (#[trigger] commands[i]).text@,
        Seq::empty(),
    ) == 1 && spec_spread(typed, commands[i].text@, Seq::empty()) == 0 by {
        lemma_kt23_nothing_typed_fits_every_entry(commands[i].text@, Seq::empty());
    }
    assert forall|i: usize| #[trigger]
        all.contains(i) <==> spec_listed(terms, typed, commands, i) by {
        if i < commands.len() {
            assert(all[i as int] == i);
        }
    }
    lemma_pa7_the_order_is_the_only_one(terms, typed, commands, order, all);
}

/// PA-1 and PA-2. The grade of a term, way by way from the best: the first line
/// that holds gives it.
pub proof fn lemma_pa2_a_grade_way_by_way(term: Seq<u32>, command: Command)
    ensures
        spec_grade(term, command) == if term.len() == 0 {
            0int
        } else if spec_has_start(command.title@, term) {
            5
        } else if spec_has_singular(command.title@, term) {
            4
        } else if spec_has_start(command.hidden@, term) {
            3
        } else if spec_has_singular(command.hidden@, term) {
            2
        } else if term.len() >= 2 && spec_has_within(command.title@, term) {
            1
        } else {
            0
        },
{
    lemma_best_way_by_way(term, command.title@, true);
    lemma_best_way_by_way(term, command.hidden@, false);
}

/// PA-1. A term that stands nowhere in a word and is not its plural earns
/// nothing by it.
proof fn lemma_points_nowhere(term: Seq<u32>, word: Seq<u32>, title: bool)
    requires
        !is_singular(word, term),
        forall|at: int| !#[trigger] spec_stands_at(term, word, at),
    ensures
        spec_points(term, word, title) == 0,
{
    lemma_ways_by_code_points(term, word);
}

/// PA-1. A term with a code point, at `k`, that the word does not have earns
/// nothing by it, unless it is what a plural adds.
proof fn lemma_points_without(term: Seq<u32>, word: Seq<u32>, title: bool, k: int)
    requires
        0 <= k < term.len(),
        word.len() < 3 || k < word.len(),
        forall|n: int| 0 <= n < word.len() ==> #[trigger] word[n] != term[k],
    ensures
        spec_points(term, word, title) == 0,
{
    assert forall|at: int| !#[trigger] spec_stands_at(term, word, at) by {
        if spec_stands_at(term, word, at) {
            assert(term[k] == word[at + k]);
        }
    }
    if is_singular(word, term) {
        assert(word[k] == term[0 + k]);
    }
    lemma_points_nowhere(term, word, title);
}

/// What `logs` earns by the words of the report.
proof fn lemma_points_of_logs()
    ensures
        spec_spelled("logs").len() > 0,
        spec_points(spec_spelled("logs"), spec_spelled("open"), true) == 0,
        spec_points(spec_spelled("logs"), spec_spelled("accounts"), true) == 0,
        spec_points(spec_spelled("logs"), spec_spelled("close"), true) == 0,
        spec_points(spec_spelled("logs"), spec_spelled("this"), true) == 0,
        spec_points(spec_spelled("logs"), spec_spelled("group"), true) == 0,
        spec_points(spec_spelled("logs"), spec_spelled("the"), true) == 0,
        spec_points(spec_spelled("logs"), spec_spelled("log"), true) == 4,
        spec_points(spec_spelled("logs"), spec_spelled("log"), false) == 2,
        spec_points(spec_spelled("logs"), spec_spelled("out"), false) == 0,
        spec_points(spec_spelled("logs"), spec_spelled("layout"), false) == 0,
        spec_points(spec_spelled("logs"), spec_spelled("app"), false) == 0,
{
    reveal_strlit("logs");
    reveal_strlit("open");
    reveal_strlit("accounts");
    reveal_strlit("close");
    reveal_strlit("this");
    reveal_strlit("group");
    reveal_strlit("the");
    reveal_strlit("log");
    reveal_strlit("out");
    reveal_strlit("layout");
    reveal_strlit("app");
    let term = spec_spelled("logs");
    lemma_points_without(term, spec_spelled("open"), true, 0);
    lemma_points_without(term, spec_spelled("accounts"), true, 0);
    lemma_points_without(term, spec_spelled("close"), true, 2);
    lemma_points_without(term, spec_spelled("this"), true, 0);
    lemma_points_without(term, spec_spelled("group"), true, 0);
    lemma_points_without(term, spec_spelled("the"), true, 0);
    lemma_ways_by_code_points(term, spec_spelled("log"));
    assert(is_singular(spec_spelled("log"), term));
    lemma_points_without(term, spec_spelled("out"), false, 0);
    lemma_points_without(term, spec_spelled("layout"), false, 2);
    lemma_points_without(term, spec_spelled("app"), false, 0);
}

/// What `close` earns by the words of the two titles.
proof fn lemma_points_of_close()
    ensures
        spec_spelled("close").len() > 0,
        spec_points(spec_spelled("close"), spec_spelled("open"), true) == 0,
        spec_points(spec_spelled("close"), spec_spelled("or"), true) == 0,
        spec_points(spec_spelled("close"), spec_spelled("close"), true) == 5,
        spec_points(spec_spelled("close"), spec_spelled("the"), true) == 0,
        spec_points(spec_spelled("close"), spec_spelled("selected"), true) == 0,
        spec_points(spec_spelled("close"), spec_spelled("message"), true) == 0,
        spec_points(spec_spelled("close"), spec_spelled("s"), true) == 0,
        spec_points(spec_spelled("close"), spec_spelled("details"), true) == 0,
        spec_points(spec_spelled("close"), spec_spelled("this"), true) == 0,
        spec_points(spec_spelled("close"), spec_spelled("tab"), true) == 0,
{
    assert(spec_spelled("close").len() > 0) by {
        reveal_strlit("close");
    }
    assert(spec_points(spec_spelled("close"), spec_spelled("open"), true) == 0) by {
        reveal_strlit("close");
        reveal_strlit("open");
        lemma_points_without(spec_spelled("close"), spec_spelled("open"), true, 0);
    }
    assert(spec_points(spec_spelled("close"), spec_spelled("or"), true) == 0) by {
        reveal_strlit("close");
        reveal_strlit("or");
        lemma_points_without(spec_spelled("close"), spec_spelled("or"), true, 0);
    }
    assert(spec_points(spec_spelled("close"), spec_spelled("close"), true) == 5) by {
        reveal_strlit("close");
        let term = spec_spelled("close");
        let word = spec_spelled("close");
        lemma_ways_by_code_points(term, word);
        assert(spec_stands_at(term, word, 0));
    }
    assert(spec_points(spec_spelled("close"), spec_spelled("the"), true) == 0) by {
        reveal_strlit("close");
        reveal_strlit("the");
        lemma_points_without(spec_spelled("close"), spec_spelled("the"), true, 0);
    }
    assert(spec_points(spec_spelled("close"), spec_spelled("selected"), true) == 0) by {
        reveal_strlit("close");
        reveal_strlit("selected");
        lemma_points_without(spec_spelled("close"), spec_spelled("selected"), true, 2);
    }
    assert(spec_points(spec_spelled("close"), spec_spelled("message"), true) == 0) by {
        reveal_strlit("close");
        reveal_strlit("message");
        lemma_points_without(spec_spelled("close"), spec_spelled("message"), true, 0);
    }
    assert(spec_points(spec_spelled("close"), spec_spelled("s"), true) == 0) by {
        reveal_strlit("close");
        reveal_strlit("s");
        lemma_points_without(spec_spelled("close"), spec_spelled("s"), true, 0);
    }
    assert(spec_points(spec_spelled("close"), spec_spelled("details"), true) == 0) by {
        reveal_strlit("close");
        reveal_strlit("details");
        lemma_points_without(spec_spelled("close"), spec_spelled("details"), true, 0);
    }
    assert(spec_points(spec_spelled("close"), spec_spelled("this"), true) == 0) by {
        reveal_strlit("close");
        reveal_strlit("this");
        lemma_points_without(spec_spelled("close"), spec_spelled("this"), true, 0);
    }
    assert(spec_points(spec_spelled("close"), spec_spelled("tab"), true) == 0) by {
        reveal_strlit("close");
        reveal_strlit("tab");
        lemma_points_without(spec_spelled("close"), spec_spelled("tab"), true, 0);
    }
}

/// What `go` and `log` earn by the words of the nine commands.
proof fn lemma_points_of_go_and_log()
    ensures
        spec_spelled("go").len() > 0,
        spec_spelled("log").len() > 0,
        spec_points(spec_spelled("go"), spec_spelled("go"), true) == 5,
        spec_points(spec_spelled("go"), spec_spelled("blog"), true) == 0,
        spec_points(spec_spelled("go"), spec_spelled("log"), true) == 0,
        spec_points(spec_spelled("go"), spec_spelled("to"), true) == 0,
        spec_points(spec_spelled("go"), spec_spelled("gone"), true) == 5,
        spec_points(spec_spelled("go"), spec_spelled("logs"), true) == 0,
        spec_points(spec_spelled("log"), spec_spelled("go"), true) == 0,
        spec_points(spec_spelled("log"), spec_spelled("blog"), true) == 1,
        spec_points(spec_spelled("log"), spec_spelled("log"), true) == 5,
        spec_points(spec_spelled("log"), spec_spelled("to"), true) == 0,
        spec_points(spec_spelled("log"), spec_spelled("gone"), true) == 0,
        spec_points(spec_spelled("log"), spec_spelled("logs"), true) == 5,
        spec_points(spec_spelled("go"), spec_spelled("go"), false) == 3,
        spec_points(spec_spelled("go"), spec_spelled("log"), false) == 0,
        spec_points(spec_spelled("log"), spec_spelled("go"), false) == 0,
        spec_points(spec_spelled("log"), spec_spelled("log"), false) == 3,
{
    assert(spec_spelled("go").len() > 0) by {
        reveal_strlit("go");
    }
    assert(spec_spelled("log").len() > 0) by {
        reveal_strlit("log");
    }
    assert(spec_points(spec_spelled("go"), spec_spelled("go"), true) == 5) by {
        reveal_strlit("go");
        let term = spec_spelled("go");
        let word = spec_spelled("go");
        lemma_ways_by_code_points(term, word);
        assert(spec_stands_at(term, word, 0));
    }
    assert(spec_points(spec_spelled("go"), spec_spelled("blog"), true) == 0) by {
        reveal_strlit("go");
        reveal_strlit("blog");
        let term = spec_spelled("go");
        let word = spec_spelled("blog");
        assert forall|at: int| !#[trigger] spec_stands_at(term, word, at) by {
            if spec_stands_at(term, word, at) {
                assert(term[0] == word[at]);
                assert(term[1] == word[at + 1]);
            }
        }
        lemma_points_nowhere(term, word, true);
    }
    assert(spec_points(spec_spelled("go"), spec_spelled("log"), true) == 0) by {
        reveal_strlit("go");
        reveal_strlit("log");
        let term = spec_spelled("go");
        let word = spec_spelled("log");
        assert forall|at: int| !#[trigger] spec_stands_at(term, word, at) by {
            if spec_stands_at(term, word, at) {
                assert(term[0] == word[at]);
                assert(term[1] == word[at + 1]);
            }
        }
        lemma_points_nowhere(term, word, true);
    }
    assert(spec_points(spec_spelled("go"), spec_spelled("to"), true) == 0) by {
        reveal_strlit("go");
        reveal_strlit("to");
        lemma_points_without(spec_spelled("go"), spec_spelled("to"), true, 0);
    }
    assert(spec_points(spec_spelled("go"), spec_spelled("gone"), true) == 5) by {
        reveal_strlit("go");
        reveal_strlit("gone");
        let term = spec_spelled("go");
        let word = spec_spelled("gone");
        lemma_ways_by_code_points(term, word);
        assert(spec_stands_at(term, word, 0));
    }
    assert(spec_points(spec_spelled("go"), spec_spelled("logs"), true) == 0) by {
        reveal_strlit("go");
        reveal_strlit("logs");
        let term = spec_spelled("go");
        let word = spec_spelled("logs");
        assert forall|at: int| !#[trigger] spec_stands_at(term, word, at) by {
            if spec_stands_at(term, word, at) {
                assert(term[0] == word[at]);
                assert(term[1] == word[at + 1]);
            }
        }
        lemma_points_nowhere(term, word, true);
    }
    assert(spec_points(spec_spelled("log"), spec_spelled("go"), true) == 0) by {
        reveal_strlit("log");
        reveal_strlit("go");
        lemma_points_without(spec_spelled("log"), spec_spelled("go"), true, 0);
    }
    assert(spec_points(spec_spelled("log"), spec_spelled("blog"), true) == 1) by {
        reveal_strlit("log");
        reveal_strlit("blog");
        let term = spec_spelled("log");
        let word = spec_spelled("blog");
        lemma_ways_by_code_points(term, word);
        assert(term[0] != word[0]);
        assert(spec_stands_at(term, word, 1));
    }
    assert(spec_points(spec_spelled("log"), spec_spelled("log"), true) == 5) by {
        reveal_strlit("log");
        let term = spec_spelled("log");
        let word = spec_spelled("log");
        lemma_ways_by_code_points(term, word);
        assert(spec_stands_at(term, word, 0));
    }
    assert(spec_points(spec_spelled("log"), spec_spelled("to"), true) == 0) by {
        reveal_strlit("log");
        reveal_strlit("to");
        lemma_points_without(spec_spelled("log"), spec_spelled("to"), true, 0);
    }
    assert(spec_points(spec_spelled("log"), spec_spelled("gone"), true) == 0) by {
        reveal_strlit("log");
        reveal_strlit("gone");
        lemma_points_without(spec_spelled("log"), spec_spelled("gone"), true, 0);
    }
    assert(spec_points(spec_spelled("log"), spec_spelled("logs"), true) == 5) by {
        reveal_strlit("log");
        reveal_strlit("logs");
        let term = spec_spelled("log");
        let word = spec_spelled("logs");
        lemma_ways_by_code_points(term, word);
        assert(spec_stands_at(term, word, 0));
    }
    assert(spec_points(spec_spelled("go"), spec_spelled("go"), false) == 3) by {
        reveal_strlit("go");
        let term = spec_spelled("go");
        let word = spec_spelled("go");
        lemma_ways_by_code_points(term, word);
        assert(spec_stands_at(term, word, 0));
    }
    assert(spec_points(spec_spelled("go"), spec_spelled("log"), false) == 0) by {
        reveal_strlit("go");
        reveal_strlit("log");
        let term = spec_spelled("go");
        let word = spec_spelled("log");
        assert forall|at: int| !#[trigger] spec_stands_at(term, word, at) by {
            if spec_stands_at(term, word, at) {
                assert(term[0] == word[at]);
                assert(term[1] == word[at + 1]);
            }
        }
        lemma_points_nowhere(term, word, false);
    }
    assert(spec_points(spec_spelled("log"), spec_spelled("go"), false) == 0) by {
        reveal_strlit("log");
        reveal_strlit("go");
        lemma_points_without(spec_spelled("log"), spec_spelled("go"), false, 0);
    }
    assert(spec_points(spec_spelled("log"), spec_spelled("log"), false) == 3) by {
        reveal_strlit("log");
        let term = spec_spelled("log");
        let word = spec_spelled("log");
        lemma_ways_by_code_points(term, word);
        assert(spec_stands_at(term, word, 0));
    }
}

/// PA-2 to PA-5. Two terms on a title of two words without hidden ones: when it
/// fits, and its number.
proof fn lemma_title_of_two(terms: Seq<Vec<u32>>, command: Command)
    requires
        terms.len() == 2,
        terms[0]@.len() > 0,
        terms[1]@.len() > 0,
        command.title@.len() == 2,
        command.hidden@.len() == 0,
    ensures
        ({
            let earns = |t: int, w: int| spec_points(terms[t]@, command.title@[w]@, true);
            let one = larger(earns(0, 0), earns(0, 1));
            let other = larger(earns(1, 0), earns(1, 1));
            &&& spec_fits(terms, command) <==> one > 0 && other > 0
            &&& word_mark(terms, command) == 3 * (one + other) + if earns(0, 0) == 5 && earns(1, 1)
                == 5 {
                2int
            } else {
                0
            }
        }),
{
    reveal_with_fuel(spec_best, 3);
    reveal_with_fuel(spec_sum, 3);
    assert forall|at: int| #[trigger] spec_phrase_at(terms, command.title@, at) implies at == 0
        && spec_starts(terms[0]@, command.title@[0]@) && spec_starts(
        terms[1]@,
        command.title@[1]@,
    ) by {
        assert(spec_starts(terms[0]@, command.title@[at]@));
        assert(spec_starts(terms[1]@, command.title@[at + 1]@));
    }
}

/// PA-2 to PA-5. The same of a title of three words.
proof fn lemma_title_of_three(terms: Seq<Vec<u32>>, command: Command)
    requires
        terms.len() == 2,
        terms[0]@.len() > 0,
        terms[1]@.len() > 0,
        command.title@.len() == 3,
        command.hidden@.len() == 0,
    ensures
        ({
            let earns = |t: int, w: int| spec_points(terms[t]@, command.title@[w]@, true);
            let one = larger(larger(earns(0, 0), earns(0, 1)), earns(0, 2));
            let other = larger(larger(earns(1, 0), earns(1, 1)), earns(1, 2));
            &&& spec_fits(terms, command) <==> one > 0 && other > 0
            &&& word_mark(terms, command) == 3 * (one + other) + if earns(0, 0) == 5 && earns(1, 1)
                == 5 {
                2int
            } else if earns(0, 1) == 5 && earns(1, 2) == 5 {
                1
            } else {
                0
            }
        }),
{
    reveal_with_fuel(spec_best, 4);
    reveal_with_fuel(spec_sum, 3);
    assert forall|at: int| #[trigger] spec_phrase_at(terms, command.title@, at) implies 0 <= at <= 1
        && spec_starts(terms[0]@, command.title@[at]@) && spec_starts(
        terms[1]@,
        command.title@[at + 1]@,
    ) by {
        assert(spec_starts(terms[0]@, command.title@[at]@));
        assert(spec_starts(terms[1]@, command.title@[at + 1]@));
    }
    if spec_starts(terms[0]@, command.title@[1]@) && spec_starts(terms[1]@, command.title@[2]@) {
        assert(spec_phrase_at(terms, command.title@, 1));
    }
}

/// PA-2 to PA-5. Two terms on a title of one word, with two hidden words that
/// start with them or with none: when it fits, and its number.
proof fn lemma_title_of_one(terms: Seq<Vec<u32>>, command: Command)
    requires
        terms.len() == 2,
        command.title@.len() == 1,
        command.hidden@.len() == 0 || command.hidden@.len() == 2,
    ensures
        ({
            let earns = |t: int, w: int| spec_points(terms[t]@, command.hidden@[w]@, false);
            let seen = |t: int| spec_points(terms[t]@, command.title@[0]@, true);
            let none = command.hidden@.len() == 0;
            let one = larger(
                seen(0),
                if none {
                    0
                } else {
                    larger(earns(0, 0), earns(0, 1))
                },
            );
            let other = larger(
                seen(1),
                if none {
                    0
                } else {
                    larger(earns(1, 0), earns(1, 1))
                },
            );
            &&& spec_fits(terms, command) <==> one > 0 && other > 0
            &&& word_mark(terms, command) == 3 * (one + other)
        }),
{
    reveal_with_fuel(spec_best, 3);
    reveal_with_fuel(spec_sum, 3);
}

/// PA-1 to PA-4, the owner's report of 2026-12-23: `logs` lists "Open the log",
/// whose title has its singular, before "Open accounts", which is found by
/// `log` as a hidden word, and leaves out "Close this group", whatever its one
/// text holds.
pub proof fn lemma_pa4_the_report_in_values(
    terms: Seq<Vec<u32>>,
    typed: Seq<u32>,
    commands: Seq<Command>,
    order: Seq<usize>,
)
    requires
        spec_words_are(terms, seq![spec_spelled("logs")]),
        commands.len() == 3,
        spec_words_are(commands[0].title@, seq![spec_spelled("open"), spec_spelled("accounts")]),
        spec_words_are(commands[0].hidden@, seq![spec_spelled("log"), spec_spelled("out")]),
        spec_words_are(
            commands[1].title@,
            seq![spec_spelled("close"), spec_spelled("this"), spec_spelled("group")],
        ),
        spec_words_are(commands[1].hidden@, seq![spec_spelled("layout")]),
        spec_words_are(
            commands[2].title@,
            seq![spec_spelled("open"), spec_spelled("the"), spec_spelled("log")],
        ),
        spec_words_are(commands[2].hidden@, seq![spec_spelled("app")]),
        spec_order(terms, typed, commands, order),
    ensures
        order == seq![2usize, 0],
{
    lemma_points_of_logs();
    reveal_with_fuel(spec_best, 4);
    reveal_with_fuel(spec_sum, 2);
    let term = terms[0]@;
    assert(term == spec_spelled("logs"));
    assert(spec_grade(term, commands[0]) == 2);
    assert(spec_grade(term, commands[1]) == 0);
    assert(spec_grade(term, commands[2]) == 4);
    assert(spec_fits(terms, commands[0]));
    assert(!spec_fits(terms, commands[1]));
    assert(spec_fits(terms, commands[2]));
    let list = seq![2usize, 0];
    assert forall|i: usize| #[trigger]
        list.contains(i) <==> spec_listed(terms, typed, commands, i) by {
        assert(list[0] == 2);
        assert(list[1] == 0);
    }
    lemma_pa7_the_order_is_the_only_one(terms, typed, commands, order, list);
}

/// PA-5 in values, a finding of the audit: `close` lists "Close this tab", which
/// begins with it, before "Open or close the selected message's details", which
/// has the same grade and the lower index.
pub proof fn lemma_pa5_the_title_that_begins_so_in_values(
    terms: Seq<Vec<u32>>,
    typed: Seq<u32>,
    commands: Seq<Command>,
    order: Seq<usize>,
)
    requires
        spec_words_are(terms, seq![spec_spelled("close")]),
        commands.len() == 2,
        spec_words_are(
            commands[0].title@,
            seq![
                spec_spelled("open"),
                spec_spelled("or"),
                spec_spelled("close"),
                spec_spelled("the"),
                spec_spelled("selected"),
                spec_spelled("message"),
                spec_spelled("s"),
                spec_spelled("details"),
            ],
        ),
        spec_words_are(
            commands[1].title@,
            seq![spec_spelled("close"), spec_spelled("this"), spec_spelled("tab")],
        ),
        spec_order(terms, typed, commands, order),
    ensures
        order == seq![1usize, 0],
{
    lemma_points_of_close();
    reveal_with_fuel(spec_best, 9);
    reveal_with_fuel(spec_sum, 2);
    let term = terms[0]@;
    assert(term == spec_spelled("close"));
    assert(spec_best(term, commands[0].title@, true, 8) == 5);
    assert(spec_best(term, commands[1].title@, true, 3) == 5);
    lemma_best_is_the_most(term, commands[0].hidden@, false, commands[0].hidden@.len() as int);
    lemma_best_is_the_most(term, commands[1].hidden@, false, commands[1].hidden@.len() as int);
    assert(spec_fits(terms, commands[0]));
    assert(spec_fits(terms, commands[1]));
    assert(!spec_starts(term, commands[0].title@[0]@));
    assert(!spec_phrase_at(terms, commands[0].title@, 0)) by {
        assert(terms[0]@ == term);
    }
    assert(spec_phrase_at(terms, commands[1].title@, 0));
    let list = seq![1usize, 0];
    assert forall|i: usize| #[trigger]
        list.contains(i) <==> spec_listed(terms, typed, commands, i) by {
        assert(list[0] == 1);
        assert(list[1] == 0);
    }
    lemma_pa7_the_order_is_the_only_one(terms, typed, commands, order, list);
}

/// The number of a command, by its sum and what the phrase adds.
proof fn lemma_number_by_words(terms: Seq<Vec<u32>>)
    ensures
        forall|command: Command| #[trigger] spec_mark(terms, command) == word_mark(terms, command),
{
}

/// PA-4 and PA-5. The nine commands of the two terms, by the numbers that
/// [`lemma_pa5_two_terms_in_values`] finds.
proof fn lemma_nine_commands_by_number(
    terms: Seq<Vec<u32>>,
    typed: Seq<u32>,
    commands: Seq<Command>,
    order: Seq<usize>,
)
    requires
        commands.len() == 9,
        forall|i: int| 0 <= i < 9 ==> (spec_fits(terms, #[trigger] commands[i]) <==> i < 8),
        word_mark(terms, commands[0]) == 18,
        word_mark(terms, commands[1]) == 30,
        word_mark(terms, commands[2]) == 30,
        word_mark(terms, commands[3]) == 31,
        word_mark(terms, commands[4]) == 30,
        word_mark(terms, commands[5]) == 32,
        word_mark(terms, commands[6]) == 32,
        word_mark(terms, commands[7]) == 18,
        spec_order(terms, typed, commands, order),
    ensures
        order == seq![5usize, 6, 3, 1, 2, 4, 0, 7],
{
    hide(spec_sum);
    hide(spec_mark);
    hide(word_mark);
    lemma_number_by_words(terms);
    assert(spec_fits(terms, commands[0]));
    let list = seq![5usize, 6, 3, 1, 2, 4, 0, 7];
    assert forall|i: usize| #[trigger]
        list.contains(i) <==> spec_listed(terms, typed, commands, i) by {
        assert(list[0] == 5);
        assert(list[1] == 6);
        assert(list[2] == 3);
        assert(list[3] == 1);
        assert(list[4] == 2);
        assert(list[5] == 4);
        assert(list[6] == 0);
        assert(list[7] == 7);
    }
    lemma_pa7_the_order_is_the_only_one(terms, typed, commands, order, list);
}

/// PA-4 and PA-5 in values: `go log` typed over nine commands, all but 7 without
/// hidden words. The sums are 6 for 0 "go blog" and for 7 "to", which has "go"
/// and "log" hidden, and 10 for 1 "log go", 2 "go to log", 3 "to go log", 4 "log
/// gone", 5 "gone logs" and 6 "go log". 8 "go" has no word for the second term.
/// 5 and 6 begin with the two as a phrase, and the whole words of 6 gain it
/// nothing; 3 has the phrase further on. A phrase in hidden words is none.
pub proof fn lemma_pa5_two_terms_in_values(
    terms: Seq<Vec<u32>>,
    typed: Seq<u32>,
    commands: Seq<Command>,
    order: Seq<usize>,
)
    requires
        spec_words_are(terms, seq![spec_spelled("go"), spec_spelled("log")]),
        commands.len() == 9,
        spec_words_are(commands[0].title@, seq![spec_spelled("go"), spec_spelled("blog")]),
        spec_words_are(commands[1].title@, seq![spec_spelled("log"), spec_spelled("go")]),
        spec_words_are(
            commands[2].title@,
            seq![spec_spelled("go"), spec_spelled("to"), spec_spelled("log")],
        ),
        spec_words_are(
            commands[3].title@,
            seq![spec_spelled("to"), spec_spelled("go"), spec_spelled("log")],
        ),
        spec_words_are(commands[4].title@, seq![spec_spelled("log"), spec_spelled("gone")]),
        spec_words_are(commands[5].title@, seq![spec_spelled("gone"), spec_spelled("logs")]),
        spec_words_are(commands[6].title@, seq![spec_spelled("go"), spec_spelled("log")]),
        spec_words_are(commands[7].title@, seq![spec_spelled("to")]),
        spec_words_are(commands[8].title@, seq![spec_spelled("go")]),
        spec_words_are(commands[7].hidden@, seq![spec_spelled("go"), spec_spelled("log")]),
        forall|i: int|
            0 <= i < 9 && i != 7 ==> (#[trigger] commands[i]).hidden@ == Seq::<Vec<u32>>::empty(),
        spec_order(terms, typed, commands, order),
    ensures
        order == seq![5usize, 6, 3, 1, 2, 4, 0, 7],
{
    hide(spec_spelled);
    hide(spec_points);
    lemma_points_of_go_and_log();
    assert(terms[0]@ == spec_spelled("go") && terms[1]@ == spec_spelled("log"));
    lemma_title_of_two(terms, commands[0]);
    lemma_title_of_two(terms, commands[1]);
    lemma_title_of_three(terms, commands[2]);
    lemma_title_of_three(terms, commands[3]);
    lemma_title_of_two(terms, commands[4]);
    lemma_title_of_two(terms, commands[5]);
    lemma_title_of_two(terms, commands[6]);
    lemma_title_of_one(terms, commands[7]);
    lemma_title_of_one(terms, commands[8]);
    lemma_nine_commands_by_number(terms, typed, commands, order);
}

/// PA-6. Where the terms find no command, or there are none, the palette lists
/// what `rank` lists for the whole text typed: `ranked` is any list that `rank`
/// may answer (KT-25, KT-26) for the commands' texts.
pub proof fn lemma_pa6_the_last_resort_is_rank(
    terms: Seq<Vec<u32>>,
    typed: Seq<u32>,
    commands: Seq<Command>,
    order: Seq<usize>,
    texts: Seq<Vec<u32>>,
    ranked: Seq<usize>,
)
    requires
        !spec_found(terms, commands),
        spec_order(terms, typed, commands, order),
        texts.len() == commands.len(),
        forall|i: int| 0 <= i < texts.len() ==> (#[trigger] texts[i])@ == commands[i].text@,
        spec_ranking(typed, spec_alone(texts), ranked),
    ensures
        order == ranked,
{
    lemma_fits_is_found(terms, commands);
    assert(spec_alone(texts) =~= spec_texts(commands));
    lemma_pa7_the_order_is_the_only_one(terms, typed, commands, order, ranked);
}

/// PA-7. The arguments leave one answer.
pub proof fn lemma_pa7_the_order_is_the_only_one(
    terms: Seq<Vec<u32>>,
    typed: Seq<u32>,
    commands: Seq<Command>,
    one: Seq<usize>,
    other: Seq<usize>,
)
    requires
        spec_order(terms, typed, commands, one),
        spec_order(terms, typed, commands, other),
    ensures
        one == other,
{
    let before = |i: usize, j: usize| spec_stands_before(terms, typed, commands, i, j);
    assert forall|i: int, j: int| 0 <= i < j < one.len() implies before(
        #[trigger] one[i],
        #[trigger] one[j],
    ) by {}
    assert forall|i: int, j: int| 0 <= i < j < other.len() implies before(
        #[trigger] other[i],
        #[trigger] other[j],
    ) by {}
    lemma_strictly_ordered_lists_agree(one, other, before);
}

} // verus!
