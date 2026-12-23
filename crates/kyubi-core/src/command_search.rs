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
//! KT-9 to KT-11, that of [`rank`](crate::keys::rank).
//!
//! What is typed and the titles may hold a user's names: nothing here is
//! written to a log.
#[cfg(verus_only)]
use crate::keys::{in_rank_order, is_ranked, is_subsequence, score};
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

/// PA-3 and PA-6. Whether command `i` is listed: where some command fits, when
/// this one does; otherwise when what is typed is a subsequence of its one
/// text (KT-9).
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
        is_subsequence(typed, commands[i as int].text@)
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

/// PA-4 to PA-6. The number the listed commands are ordered by, the highest
/// first. Where some command fits it is three times the sum of the grades, and
/// two more for a title that begins with the terms as a phrase or one more for
/// one that has the phrase further on, so that the phrase decides between equal
/// sums alone. Otherwise it is the score of `rank` (KT-11).
pub closed spec fn spec_mark(
    terms: Seq<Vec<u32>>,
    typed: Seq<u32>,
    commands: Seq<Command>,
    i: usize,
) -> int {
    let command = commands[i as int];
    if !spec_some_fits(terms, commands) {
        score(typed, command.text@)
    } else if spec_phrase_at(terms, command.title@, 0) {
        3 * spec_sum(terms, command, terms.len() as int) + 2
    } else if spec_phrase(terms, command.title@) {
        3 * spec_sum(terms, command, terms.len() as int) + 1
    } else {
        3 * spec_sum(terms, command, terms.len() as int)
    }
}

/// PA-4 to PA-6. Whether command `i` stands before command `j`: by the higher
/// number, and of equal ones by the lower index.
pub closed spec fn spec_stands_before(
    terms: Seq<Vec<u32>>,
    typed: Seq<u32>,
    commands: Seq<Command>,
    i: usize,
    j: usize,
) -> bool {
    let one = spec_mark(terms, typed, commands, i);
    let other = spec_mark(terms, typed, commands, j);
    one > other || (one == other && i < j)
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

/// The code points of a text, for the lemmas in values.
pub open spec fn spec_spelled(text: &str) -> Seq<u32> {
    text@.map_values(|c: char| c as u32)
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
///   over the commands' texts (KT-9 to KT-11): every command by index when
///   nothing is typed. A caller that wants this for what is typed, as for an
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
        // not.
        !spec_found(terms@, commands@) ==> forall|i: usize|
            i < commands@.len() ==> (#[trigger] r@.contains(i) <==> is_subsequence(
                typed@,
                commands@[i as int].text@,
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
    let _ = (terms, typed, commands);
    Vec::new()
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
}

/// PA-6. Where the terms find no command, or there are none, the palette lists
/// what `rank` lists for the whole text typed: `ranked` is any list that `rank`
/// may answer (KT-9, KT-10) for the commands' texts.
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
        in_rank_order(typed, texts, ranked),
        forall|j: int|
            0 <= j < ranked.len() ==> (#[trigger] ranked[j]) < texts.len() && is_subsequence(
                typed,
                texts[ranked[j] as int]@,
            ),
        forall|i: int|
            0 <= i < texts.len() && is_subsequence(typed, (#[trigger] texts[i])@) ==> is_ranked(
                ranked,
                i,
            ),
    ensures
        order == ranked,
{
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
}

} // verus!
