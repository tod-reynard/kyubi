// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The log viewer's query: which records of the in-memory log ring the
//! viewer lists, and the two edits of the query text its quick keys make
//! (D108, [plans/log-viewer.md](../../../docs/plans/log-viewer.md)).
//!
//! Component 46, properties LV-1 to LV-16, *The log viewer's query*, of
//! [verification.md](../../../docs/verification.md). The query is close to
//! Android Studio Logcat's: terms split on ASCII whitespace; `level:`,
//! `name:`, `target:`, `acct:`, `age:`, `since:` and `has:` are keyed terms;
//! a `-` before a term negates it; anything else is a bare word, matched
//! against the event name and the target.
//!
//! The shell keeps the text the user typed, calls [`parse`] when it changes,
//! shows the [`Malformed`] terms in its status line and asks [`keeps`] about
//! each record of the ring, with one clock reading for the pass. A record
//! reaches the core only as its [`Shape`]: its sequence number, time, level,
//! target, event name, the names of its span fields and fields, and its
//! account's `acct-id`. No other value of a record is in it, so no query can
//! test a value the viewer hides (LV-13). The keys `1` to `5` replace the text
//! with [`with_level`], and `a` with [`with_account`].
#![expect(
    clippy::byte_char_slices,
    reason = "Verus gives a byte-string literal no value in a specification, and an array of byte literals has one"
)]
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]
use crate::settings::bytes_eq;
use vstd::prelude::*;
use vstd::slice::{slice_subrange, slice_to_vec};

verus! {

// The spec model.
/// LV-1. Whether a byte is ASCII whitespace as Rust's
/// `u8::is_ascii_whitespace` reads it: space, tab, line feed, form feed and
/// carriage return. The vertical tab (0x0B) is not.
pub closed spec fn spec_is_space(b: u8) -> bool {
    b == 0x20u8 || b == 0x09u8 || b == 0x0au8 || b == 0x0cu8 || b == 0x0du8
}

/// LV-1. The terms of a query text: its maximal runs of bytes that are not
/// ASCII whitespace, in the text's order. Read from the end: a byte that is
/// not whitespace extends the last term when the byte before it is not
/// whitespace either, and starts a new term otherwise.
pub closed spec fn spec_words(text: Seq<u8>) -> Seq<Seq<u8>>
    decreases text.len(),
{
    if text.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_words(text.drop_last());
        let b = text.last();
        if spec_is_space(b) {
            before
        } else if text.len() >= 2 && !spec_is_space(text[text.len() - 2]) && before.len() > 0 {
            before.update(before.len() - 1, before.last().push(b))
        } else {
            before.push(seq![b])
        }
    }
}

/// LV-14 and LV-15. Terms joined into a query text, one space between two.
pub closed spec fn spec_join(words: Seq<Seq<u8>>) -> Seq<u8>
    decreases words.len(),
{
    if words.len() == 0 {
        Seq::empty()
    } else if words.len() == 1 {
        words[0]
    } else {
        spec_join(words.drop_last()) + seq![0x20u8] + words.last()
    }
}

/// A byte with an ASCII capital turned into its small letter.
pub closed spec fn spec_lower(b: u8) -> u8 {
    if 0x41u8 <= b <= 0x5au8 {
        (b + 0x20) as u8
    } else {
        b
    }
}

/// Bytes with their ASCII capitals turned into small letters: the form in
/// which keys, level names, names, targets, account tags and bare words are
/// compared.
pub closed spec fn spec_folded(s: Seq<u8>) -> Seq<u8> {
    Seq::new(s.len(), |k: int| spec_lower(s[k]))
}

/// LV-2. The word that names a key, in small letters.
pub closed spec fn spec_key_word(key: Key) -> Seq<u8> {
    match key {
        Key::Level => seq![b'l', b'e', b'v', b'e', b'l'],
        Key::Name => seq![b'n', b'a', b'm', b'e'],
        Key::Target => seq![b't', b'a', b'r', b'g', b'e', b't'],
        Key::Acct => seq![b'a', b'c', b'c', b't'],
        Key::Age => seq![b'a', b'g', b'e'],
        Key::Since => seq![b's', b'i', b'n', b'c', b'e'],
        Key::Has => seq![b'h', b'a', b's'],
    }
}

/// LV-2. The key a word names, its ASCII letters compared without their
/// case; `None` for any other word.
pub closed spec fn spec_key_named(k: Seq<u8>) -> Option<Key> {
    let f = spec_folded(k);
    if f == spec_key_word(Key::Level) {
        Some(Key::Level)
    } else if f == spec_key_word(Key::Name) {
        Some(Key::Name)
    } else if f == spec_key_word(Key::Target) {
        Some(Key::Target)
    } else if f == spec_key_word(Key::Acct) {
        Some(Key::Acct)
    } else if f == spec_key_word(Key::Age) {
        Some(Key::Age)
    } else if f == spec_key_word(Key::Since) {
        Some(Key::Since)
    } else if f == spec_key_word(Key::Has) {
        Some(Key::Has)
    } else {
        None
    }
}

/// LV-2. Where the first `:` of a term stands, or the term's length when it
/// has none.
pub closed spec fn spec_first_colon(s: Seq<u8>) -> int
    decreases s.len(),
{
    if s.len() == 0 {
        0
    } else if s[0] == b':' {
        0
    } else {
        1 + spec_first_colon(s.drop_first())
    }
}

/// LV-2. A term proper split into its key and its value: the text before
/// its first `:` names a key, and the value is everything after that `:`.
/// `None` when the term has no `:` or the text before the first one names no
/// key, which makes it a bare word.
pub closed spec fn spec_split_key(proper: Seq<u8>) -> Option<(Key, Seq<u8>)> {
    let p = spec_first_colon(proper);
    if p < proper.len() {
        match spec_key_named(proper.subrange(0, p)) {
            Some(key) => Some((key, proper.subrange(p + 1, proper.len() as int))),
            None => None,
        }
    } else {
        None
    }
}

/// LV-2. Whether a term is negated: it starts with `-`.
pub closed spec fn spec_negated(word: Seq<u8>) -> bool {
    word.len() > 0 && word[0] == b'-'
}

/// LV-2. A term without the `-` that negates it.
pub closed spec fn spec_proper(word: Seq<u8>) -> Seq<u8> {
    if spec_negated(word) {
        word.drop_first()
    } else {
        word
    }
}

/// LV-2 and LV-14. A level's name in a query, in small letters.
pub closed spec fn spec_level_name(level: Level) -> Seq<u8> {
    match level {
        Level::Error => seq![b'e', b'r', b'r', b'o', b'r'],
        Level::Warn => seq![b'w', b'a', b'r', b'n'],
        Level::Info => seq![b'i', b'n', b'f', b'o'],
        Level::Debug => seq![b'd', b'e', b'b', b'u', b'g'],
        Level::Trace => seq![b't', b'r', b'a', b'c', b'e'],
    }
}

/// LV-2. The level a value names, its ASCII letters compared without their
/// case; `None` for any other value.
pub closed spec fn spec_level_named(value: Seq<u8>) -> Option<Level> {
    let f = spec_folded(value);
    if f == spec_level_name(Level::Error) {
        Some(Level::Error)
    } else if f == spec_level_name(Level::Warn) {
        Some(Level::Warn)
    } else if f == spec_level_name(Level::Info) {
        Some(Level::Info)
    } else if f == spec_level_name(Level::Debug) {
        Some(Level::Debug)
    } else if f == spec_level_name(Level::Trace) {
        Some(Level::Trace)
    } else {
        None
    }
}

/// LV-5. How severe a level is: 0 for `error`, the most severe, to 4 for
/// `trace`.
pub closed spec fn spec_severity(level: Level) -> int {
    match level {
        Level::Error => 0,
        Level::Warn => 1,
        Level::Info => 2,
        Level::Debug => 3,
        Level::Trace => 4,
    }
}

/// LV-2. Whether a byte is an ASCII digit.
pub closed spec fn spec_is_digit(b: u8) -> bool {
    0x30u8 <= b <= 0x39u8
}

/// LV-2. How many ASCII digits a value starts with.
pub closed spec fn spec_leading_digits(s: Seq<u8>) -> int
    decreases s.len(),
{
    if s.len() == 0 || !spec_is_digit(s[0]) {
        0
    } else {
        1 + spec_leading_digits(s.drop_first())
    }
}

/// LV-2. The number ASCII digits write in decimal, leading zeros allowed.
pub closed spec fn spec_number(digits: Seq<u8>) -> nat
    decreases digits.len(),
{
    if digits.len() == 0 {
        0
    } else {
        (spec_number(digits.drop_last()) * 10 + (digits.last() - 0x30u8)) as nat
    }
}

/// LV-2. The milliseconds in one of `age:`'s units: `s`, `m` and `h`, in
/// small letters only.
pub closed spec fn spec_unit_ms(b: u8) -> Option<nat> {
    if b == b's' {
        Some(1000nat)
    } else if b == b'm' {
        Some(60_000nat)
    } else if b == b'h' {
        Some(3_600_000nat)
    } else {
        None
    }
}

/// LV-2. An `age:` value: one or more digits, then exactly one unit, read in
/// milliseconds. No digit first is `NotANumber`; anything but one unit after
/// the digits is `BadUnit`; an age whose milliseconds exceed `u64::MAX` is
/// `TooLarge`.
pub closed spec fn spec_age(value: Seq<u8>) -> Result<TestModel, Problem> {
    let d = spec_leading_digits(value);
    if d == 0 {
        Err(Problem::NotANumber)
    } else if d + 1 != value.len() {
        Err(Problem::BadUnit)
    } else {
        match spec_unit_ms(value[d]) {
            None => Err(Problem::BadUnit),
            Some(unit) => {
                let ms = spec_number(value.subrange(0, d)) * unit;
                if ms > u64::MAX {
                    Err(Problem::TooLarge)
                } else {
                    Ok(TestModel::Age(ms as u64))
                }
            },
        }
    }
}

/// LV-2. A `since:` value: digits only. Anything else is `NotANumber`, and a
/// number above `u64::MAX` is `TooLarge`.
pub closed spec fn spec_since(value: Seq<u8>) -> Result<TestModel, Problem> {
    let d = spec_leading_digits(value);
    if d == 0 || d != value.len() {
        Err(Problem::NotANumber)
    } else if spec_number(value) > u64::MAX {
        Err(Problem::TooLarge)
    } else {
        Ok(TestModel::Since(spec_number(value) as u64))
    }
}

/// LV-2. The value `none` of `acct:`.
pub closed spec fn spec_none_word() -> Seq<u8> {
    seq![b'n', b'o', b'n', b'e']
}

/// LV-2. What a keyed term with a value that is not empty tests, or why it
/// is malformed.
pub closed spec fn spec_value(key: Key, value: Seq<u8>) -> Result<TestModel, Problem> {
    match key {
        Key::Level => match spec_level_named(value) {
            Some(level) => Ok(TestModel::Level(level)),
            None => Err(Problem::UnknownLevel),
        },
        Key::Name => Ok(TestModel::Name(value)),
        Key::Target => Ok(TestModel::Target(value)),
        Key::Acct => if spec_folded(value) == spec_none_word() {
            Ok(TestModel::NoAccount)
        } else {
            Ok(TestModel::Account(value))
        },
        Key::Age => spec_age(value),
        Key::Since => spec_since(value),
        Key::Has => Ok(TestModel::Has(value)),
    }
}

/// LV-2. How one term of the text reads: negated or not, and what it tests,
/// or why it is malformed. A `-` alone is `LoneMinus`, a key with nothing
/// after its `:` is `EmptyValue`, and a term proper that is no keyed term is
/// a bare word.
pub closed spec fn spec_term(word: Seq<u8>) -> Result<TermModel, Problem> {
    let negated = spec_negated(word);
    let proper = spec_proper(word);
    if proper.len() == 0 {
        Err(Problem::LoneMinus)
    } else {
        match spec_split_key(proper) {
            None => Ok(TermModel { negated, test: TestModel::Word(proper) }),
            Some((key, value)) => if value.len() == 0 {
                Err(Problem::EmptyValue)
            } else {
                match spec_value(key, value) {
                    Ok(test) => Ok(TermModel { negated, test }),
                    Err(problem) => Err(problem),
                }
            },
        }
    }
}

/// LV-3. The well-formed terms among the first `n` terms, in order.
pub closed spec fn spec_query_of(words: Seq<Seq<u8>>, n: int) -> Seq<TermModel>
    decreases n,
{
    if n <= 0 {
        Seq::empty()
    } else {
        let before = spec_query_of(words, n - 1);
        match spec_term(words[n - 1]) {
            Ok(term) => before.push(term),
            Err(_) => before,
        }
    }
}

/// LV-3. The malformed terms among the first `n` terms, each with its place,
/// its text and why, in order.
pub closed spec fn spec_malformed_of(words: Seq<Seq<u8>>, n: int) -> Seq<MalformedModel>
    decreases n,
{
    if n <= 0 {
        Seq::empty()
    } else {
        let before = spec_malformed_of(words, n - 1);
        match spec_term(words[n - 1]) {
            Ok(_) => before,
            Err(problem) => before.push(
                MalformedModel { term: n - 1, text: words[n - 1], problem },
            ),
        }
    }
}

/// LV-3. The query a text parses to: its well-formed terms, in order.
pub closed spec fn spec_query(text: Seq<u8>) -> Seq<TermModel> {
    spec_query_of(spec_words(text), spec_words(text).len() as int)
}

/// LV-3. The malformed terms of a text, in order.
pub closed spec fn spec_malformed(text: Seq<u8>) -> Seq<MalformedModel> {
    spec_malformed_of(spec_words(text), spec_words(text).len() as int)
}

/// LV-6, LV-7. Whether `s` starts with `p`, ASCII letters compared without
/// their case.
pub closed spec fn spec_starts_folded(s: Seq<u8>, p: Seq<u8>) -> bool {
    p.len() <= s.len() && spec_folded(s.subrange(0, p.len() as int)) == spec_folded(p)
}

/// LV-10. Whether `w` occurs somewhere in `s`, ASCII letters compared
/// without their case.
pub closed spec fn spec_contains_folded(s: Seq<u8>, w: Seq<u8>) -> bool {
    exists|at: int|
        0 <= at && at + w.len() <= s.len() && (#[trigger] spec_folded(s.subrange(at, at + w.len())))
            == spec_folded(w)
}

/// LV-7. The text every `acct-id` starts with: `acct-`.
pub closed spec fn spec_acct_dash() -> Seq<u8> {
    seq![b'a', b'c', b'c', b't', b'-']
}

/// LV-9. Whether one of `names` is exactly `f`.
pub closed spec fn spec_named(names: Seq<Vec<u8>>, f: Seq<u8>) -> bool {
    exists|i: int| 0 <= i < names.len() && (#[trigger] names[i])@ == f
}

/// LV-7. The record's `acct-id`: its account when that starts with `acct-`,
/// letters of either case. A value that is no `acct-id` counts as no
/// account, so no tag can probe it.
pub closed spec fn spec_acct_id(s: Shape) -> Option<Seq<u8>> {
    match s.account {
        Some(a) => if spec_starts_folded(a@, spec_acct_dash()) {
            Some(a@)
        } else {
            None
        },
        None => None,
    }
}

/// LV-7. Whether an `acct-id` has the tag `t`: a tag that starts with
/// `acct-` is a prefix of the whole `acct-id`, any other tag a prefix of
/// what follows its `acct-`; letters of either case.
pub closed spec fn spec_has_tag(a: Seq<u8>, t: Seq<u8>) -> bool {
    if spec_starts_folded(t, spec_acct_dash()) {
        spec_starts_folded(a, t)
    } else {
        spec_starts_folded(a, spec_acct_dash() + t)
    }
}

/// LV-5 to LV-10. Whether one test holds for a record of shape `s` at the
/// time `now` (Unix milliseconds): `level:` at that level or more severe;
/// `name:` and `target:` as a prefix; `acct:` the record's `acct-id` has the
/// tag, and no record outside an account matches any tag; `acct:none` no
/// account; `age:` no older than the age; `since:` a later sequence number;
/// `has:` a span field or field of exactly that name; a bare word somewhere
/// in the event name or the target.
pub closed spec fn spec_test(test: TestModel, s: Shape, now: u64) -> bool {
    match test {
        TestModel::Level(level) => spec_severity(s.level) <= spec_severity(level),
        TestModel::Name(p) => spec_starts_folded(s.name@, p),
        TestModel::Target(p) => spec_starts_folded(s.target@, p),
        TestModel::Account(t) => match spec_acct_id(s) {
            Some(a) => spec_has_tag(a, t),
            None => false,
        },
        TestModel::NoAccount => spec_acct_id(s) is None,
        TestModel::Age(ms) => s.time_ms as int + ms as int >= now as int,
        TestModel::Since(n) => s.seq > n,
        TestModel::Has(f) => spec_named(s.span_fields@, f) || spec_named(s.fields@, f),
        TestModel::Word(w) => spec_contains_folded(s.name@, w) || spec_contains_folded(
            s.target@,
            w,
        ),
    }
}

/// LV-11. The group a keyed test belongs to: its key, with `acct:none` among
/// the `acct:` terms. `None` for a bare word, which belongs to no group.
pub closed spec fn spec_group(test: TestModel) -> Option<Key> {
    match test {
        TestModel::Level(_) => Some(Key::Level),
        TestModel::Name(_) => Some(Key::Name),
        TestModel::Target(_) => Some(Key::Target),
        TestModel::Account(_) => Some(Key::Acct),
        TestModel::NoAccount => Some(Key::Acct),
        TestModel::Age(_) => Some(Key::Age),
        TestModel::Since(_) => Some(Key::Since),
        TestModel::Has(_) => Some(Key::Has),
        TestModel::Word(_) => None,
    }
}

/// LV-11. Whether some term of `q` that is not negated is of the group of
/// key `g` and holds for the record.
pub closed spec fn spec_group_holds(q: Seq<TermModel>, g: Key, s: Shape, now: u64) -> bool {
    exists|j: int|
        0 <= j < q.len() && !(#[trigger] q[j]).negated && spec_group(q[j].test) == Some(g)
            && spec_test(q[j].test, s, now)
}

/// LV-4, LV-11 and LV-12. Whether a query keeps a record: every bare word
/// that is not negated holds; for every key that has a term that is not
/// negated, one such term of the key holds; and no negated term holds. So
/// the keyed terms of one key are joined by or, and everything else by and;
/// an empty query keeps every record.
pub closed spec fn spec_keeps(q: Seq<TermModel>, s: Shape, now: u64) -> bool {
    &&& forall|i: int|
        0 <= i < q.len() && !(#[trigger] q[i]).negated ==> match spec_group(q[i].test) {
            Some(g) => spec_group_holds(q, g, s, now),
            None => spec_test(q[i].test, s, now),
        }
    &&& forall|i: int|
        0 <= i < q.len() && (#[trigger] q[i]).negated ==> !spec_test(q[i].test, s, now)
}

/// LV-14 and LV-15. The key of a term that is not negated, when it is a
/// keyed term, whether its value is well formed or not.
pub closed spec fn spec_positive_key(word: Seq<u8>) -> Option<Key> {
    if spec_negated(word) {
        None
    } else {
        match spec_split_key(word) {
            Some((key, _)) => Some(key),
            None => None,
        }
    }
}

/// LV-14 and LV-15. The terms of a text without those that are not negated
/// and have the key `key`, the others in their order.
pub closed spec fn spec_without(words: Seq<Seq<u8>>, key: Key) -> Seq<Seq<u8>>
    decreases words.len(),
{
    if words.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_without(words.drop_last(), key);
        if spec_positive_key(words.last()) == Some(key) {
            before
        } else {
            before.push(words.last())
        }
    }
}

/// LV-14 and LV-15, second statement. A parsed query without the terms that
/// are not negated and are of group `key`, the others in their order.
pub closed spec fn spec_drop_positive(q: Seq<TermModel>, key: Key) -> Seq<TermModel>
    decreases q.len(),
{
    if q.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_drop_positive(q.drop_last(), key);
        if !q.last().negated && spec_group(q.last().test) == Some(key) {
            before
        } else {
            before.push(q.last())
        }
    }
}

/// LV-14. The term `level:<l>` with the level's name in small letters.
pub closed spec fn spec_level_word(level: Level) -> Seq<u8> {
    spec_key_word(Key::Level) + seq![b':'] + spec_level_name(level)
}

/// LV-14. The text `with_level` makes: every term but the `level:` terms
/// that are not negated, in order, then `level:<l>`, one space between two.
pub closed spec fn spec_with_level(text: Seq<u8>, level: Level) -> Seq<u8> {
    spec_join(spec_without(spec_words(text), Key::Level).push(spec_level_word(level)))
}

/// LV-15. The text `with_account` makes: every term but the `acct:` terms
/// that are not negated, in order, then `acct:<tag>`, one space between two.
pub closed spec fn spec_with_account(text: Seq<u8>, tag: Seq<u8>) -> Seq<u8> {
    spec_join(
        spec_without(spec_words(text), Key::Acct).push(spec_key_word(Key::Acct) + seq![b':'] + tag),
    )
}

/// A query of one term that is not negated, for the second statements.
pub closed spec fn spec_only(test: TestModel) -> Seq<TermModel> {
    seq![TermModel { negated: false, test }]
}

/// Second statements of LV-6, LV-7 and LV-10: whether two bytes are the
/// same letter, or the same byte, told apart from [`spec_lower`] by writing
/// both directions out.
pub closed spec fn spec_same_letter(a: u8, b: u8) -> bool {
    a == b || (0x41u8 <= a <= 0x5au8 && b as int == a as int + 32) || (0x41u8 <= b <= 0x5au8
        && a as int == b as int + 32)
}

/// Second statements of LV-6 and LV-7: whether `s` starts with `p`, byte by
/// byte, letters of either case.
pub closed spec fn spec_starts_letters(s: Seq<u8>, p: Seq<u8>) -> bool {
    p.len() <= s.len() && forall|k: int|
        0 <= k < p.len() ==> spec_same_letter(s[k], #[trigger] p[k])
}

/// The second statement of LV-10: whether `w` stands at some place of `s`,
/// byte by byte, letters of either case.
pub closed spec fn spec_occurs_letters(s: Seq<u8>, w: Seq<u8>) -> bool {
    exists|at: int|
        0 <= at && at + w.len() <= s.len() && spec_starts_letters(
            #[trigger] s.subrange(at, at + w.len()),
            w,
        )
}

/// Second statements of LV-11: a query of two terms that are not negated.
pub closed spec fn spec_both(a: TestModel, b: TestModel) -> Seq<TermModel> {
    seq![TermModel { negated: false, test: a }, TermModel { negated: false, test: b }]
}

/// The second statement of LV-1: the bytes of a text that are not
/// whitespace, in order.
pub closed spec fn spec_unspaced(text: Seq<u8>) -> Seq<u8>
    decreases text.len(),
{
    if text.len() == 0 {
        Seq::empty()
    } else if spec_is_space(text[0]) {
        spec_unspaced(text.drop_first())
    } else {
        seq![text[0]] + spec_unspaced(text.drop_first())
    }
}

/// The second statement of LV-1: whether `w` stands somewhere in `text`
/// between whitespace or the text's ends.
pub closed spec fn spec_stands_alone(text: Seq<u8>, w: Seq<u8>) -> bool {
    exists|at: int|
        0 <= at && at + w.len() <= text.len() && (#[trigger] text.subrange(at, at + w.len())) == w
            && (at == 0 || spec_is_space(text[at - 1])) && (at + w.len() == text.len()
            || spec_is_space(text[at + w.len()]))
}

/// The second statement of LV-1: terms written one after the other.
pub closed spec fn spec_flat(words: Seq<Seq<u8>>) -> Seq<u8>
    decreases words.len(),
{
    if words.len() == 0 {
        Seq::empty()
    } else {
        words[0] + spec_flat(words.drop_first())
    }
}

// Private specification helpers of the proofs.
/// No byte of `w` is ASCII whitespace.
spec fn spec_no_space(w: Seq<u8>) -> bool {
    forall|k: int| 0 <= k < w.len() ==> !spec_is_space(#[trigger] w[k])
}

/// A term as the split makes it: not empty, and no whitespace.
spec fn spec_good_word(w: Seq<u8>) -> bool {
    w.len() > 0 && spec_no_space(w)
}

/// Every term of `ws` is one the split could make.
spec fn spec_good_words(ws: Seq<Seq<u8>>) -> bool {
    forall|i: int| 0 <= i < ws.len() ==> spec_good_word(#[trigger] ws[i])
}

/// `spec_no_space` written as a recursion, so that `compute` can decide it.
spec fn spec_spaceless(w: Seq<u8>) -> bool
    decreases w.len(),
{
    if w.len() == 0 {
        true
    } else {
        !spec_is_space(w.last()) && spec_spaceless(w.drop_last())
    }
}

/// No byte of `w` is a `:`, as a recursion `compute` can decide.
spec fn spec_colonless(w: Seq<u8>) -> bool
    decreases w.len(),
{
    if w.len() == 0 {
        true
    } else {
        w.last() != b':' && spec_colonless(w.drop_last())
    }
}

/// The bytes of a list of byte vectors.
spec fn spec_views(ws: Seq<Vec<u8>>) -> Seq<Seq<u8>> {
    ws.map_values(|w: Vec<u8>| w@)
}

/// A parsed term or its problem, as a spec value.
spec fn spec_term_view(r: Result<Term, Problem>) -> Result<TermModel, Problem> {
    match r {
        Ok(t) => Ok(t@),
        Err(p) => Err(p),
    }
}

/// A parsed test or its problem, as a spec value.
spec fn spec_test_view(r: Result<Test, Problem>) -> Result<TestModel, Problem> {
    match r {
        Ok(t) => Ok(t@),
        Err(p) => Err(p),
    }
}

/// `w` stands in `text` at `at`, between whitespace or the text's ends.
spec fn spec_run_at(text: Seq<u8>, w: Seq<u8>, at: int) -> bool {
    &&& 0 <= at
    &&& at + w.len() <= text.len()
    &&& text.subrange(at, at + w.len()) == w
    &&& (at == 0 || spec_is_space(text[at - 1]))
    &&& (at + w.len() == text.len() || spec_is_space(text[at + w.len()]))
}

/// The terms `ws` of `text` stand at the places `starts`, in order, and the
/// last one ends the text when the text does not end in whitespace.
spec fn spec_runs(text: Seq<u8>, ws: Seq<Seq<u8>>, starts: Seq<int>) -> bool {
    &&& starts.len() == ws.len()
    &&& spec_good_words(ws)
    &&& forall|i: int| 0 <= i < starts.len() ==> spec_run_at(text, ws[i], #[trigger] starts[i])
    &&& forall|i: int|
        #![trigger starts[i]]
        0 <= i < starts.len() - 1 ==> starts[i] + ws[i].len() < starts[i + 1]
    &&& (text.len() > 0 && !spec_is_space(text.last())) ==> (starts.len() > 0 && starts.last()
        + ws.last().len() == text.len())
}

/// Whether a term holds in the query `q` that holds it.
spec fn spec_holds_in(q: Seq<TermModel>, x: TermModel, s: Shape, now: u64) -> bool {
    if x.negated {
        !spec_test(x.test, s, now)
    } else {
        match spec_group(x.test) {
            Some(g) => spec_group_holds(q, g, s, now),
            None => spec_test(x.test, s, now),
        }
    }
}

/// Whether `w` occurs in `s` at `at` or later, letters of either case, as a
/// recursion `compute` can decide.
spec fn spec_found_from(s: Seq<u8>, w: Seq<u8>, at: int) -> bool
    decreases s.len() + 1 - at,
{
    if at < 0 || at + w.len() > s.len() {
        false
    } else {
        spec_folded(s.subrange(at, at + w.len())) == spec_folded(w) || spec_found_from(s, w, at + 1)
    }
}

/// A record's level. `Error` is the most severe, `Trace` the least.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// `error`.
    Error,
    /// `warn`.
    Warn,
    /// `info`.
    Info,
    /// `debug`.
    Debug,
    /// `trace`.
    Trace,
}

/// The key of a keyed term.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// `level:`, a record's level or a more severe one.
    Level,
    /// `name:`, a prefix of the event name.
    Name,
    /// `target:`, a prefix of the target.
    Target,
    /// `acct:`, the account's tag, or `none`.
    Acct,
    /// `age:`, how old a record may be.
    Age,
    /// `since:`, a sequence number the record comes after.
    Since,
    /// `has:`, a span field's or field's name.
    Has,
}

/// Why a term of the text was ignored.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// A `-` with nothing after it.
    LoneMinus,
    /// A key with nothing after its `:`.
    EmptyValue,
    /// `level:` with a value that names no level.
    UnknownLevel,
    /// `age:` that does not start with a digit, or `since:` that is not
    /// digits only.
    NotANumber,
    /// `age:` whose digits are not followed by exactly one of `s`, `m` and
    /// `h`.
    BadUnit,
    /// A number, or an age in milliseconds, above `u64::MAX`.
    TooLarge,
}

/// What a term tests, as a spec value: values are the bytes the user typed.
pub ghost enum TestModel {
    /// `level:`.
    Level(Level),
    /// `name:`, with its prefix.
    Name(Seq<u8>),
    /// `target:`, with its prefix.
    Target(Seq<u8>),
    /// `acct:`, with its tag.
    Account(Seq<u8>),
    /// `acct:none`.
    NoAccount,
    /// `age:`, in milliseconds.
    Age(u64),
    /// `since:`, with its sequence number.
    Since(u64),
    /// `has:`, with its field name.
    Has(Seq<u8>),
    /// A bare word.
    Word(Seq<u8>),
}

/// A well-formed term, as a spec value.
pub ghost struct TermModel {
    /// Whether a `-` negates it.
    pub negated: bool,
    /// What it tests.
    pub test: TestModel,
}

/// A malformed term, as a spec value.
pub ghost struct MalformedModel {
    /// Its place among the text's terms, from 0.
    pub term: int,
    /// Its text.
    pub text: Seq<u8>,
    /// Why it was ignored.
    pub problem: Problem,
}

/// A record's shape: everything [`keeps`] may read of it. It holds no
/// field value but the account's `acct-id`, which is kyubi's own local name
/// for an account and no Matrix identifier (D108).
pub struct Shape {
    /// The ring's sequence number, from 1.
    pub seq: u64,
    /// When it was recorded, in Unix milliseconds (UTC).
    pub time_ms: u64,
    /// Its level.
    pub level: Level,
    /// Its target, the module path that emitted it.
    pub target: Vec<u8>,
    /// Its event name.
    pub name: Vec<u8>,
    /// The names of its span fields, outermost first.
    pub span_fields: Vec<Vec<u8>>,
    /// The names of its own fields.
    pub fields: Vec<Vec<u8>>,
    /// The value of the account span's `acct` field, an `acct-id`; `None`
    /// outside an account span. A value that does not start with `acct-`
    /// is read as no account (LV-7).
    pub account: Option<Vec<u8>>,
}

/// What a well-formed term tests.
pub enum Test {
    /// `level:`.
    Level(Level),
    /// `name:`, with its prefix as typed.
    Name(Vec<u8>),
    /// `target:`, with its prefix as typed.
    Target(Vec<u8>),
    /// `acct:`, with its tag as typed.
    Account(Vec<u8>),
    /// `acct:none`.
    NoAccount,
    /// `age:`, in milliseconds.
    Age(u64),
    /// `since:`, with its sequence number.
    Since(u64),
    /// `has:`, with its field name.
    Has(Vec<u8>),
    /// A bare word, as typed.
    Word(Vec<u8>),
}

/// A well-formed term of a query.
pub struct Term {
    /// Whether a `-` negates it.
    pub negated: bool,
    /// What it tests.
    pub test: Test,
}

/// A parsed query: its well-formed terms, in the text's order. Only
/// [`parse`] makes one.
pub struct Query {
    terms: Vec<Term>,
}

/// A term of the text that was ignored, and why.
pub struct Malformed {
    /// Its place among the text's terms, from 0.
    pub term: usize,
    /// Its text, for the status line.
    pub text: Vec<u8>,
    /// Why it was ignored.
    pub problem: Problem,
}

/// What [`parse`] makes of a text.
pub struct Parsed {
    /// The query of its well-formed terms.
    pub query: Query,
    /// Its malformed terms, in order.
    pub malformed: Vec<Malformed>,
}

impl View for Test {
    type V = TestModel;

    closed spec fn view(&self) -> TestModel {
        match self {
            Test::Level(level) => TestModel::Level(*level),
            Test::Name(p) => TestModel::Name(p@),
            Test::Target(p) => TestModel::Target(p@),
            Test::Account(t) => TestModel::Account(t@),
            Test::NoAccount => TestModel::NoAccount,
            Test::Age(ms) => TestModel::Age(*ms),
            Test::Since(n) => TestModel::Since(*n),
            Test::Has(f) => TestModel::Has(f@),
            Test::Word(w) => TestModel::Word(w@),
        }
    }
}

impl View for Term {
    type V = TermModel;

    closed spec fn view(&self) -> TermModel {
        TermModel { negated: self.negated, test: self.test@ }
    }
}

impl View for Query {
    type V = Seq<TermModel>;

    closed spec fn view(&self) -> Seq<TermModel> {
        self.terms@.map_values(|term: Term| term@)
    }
}

impl View for Malformed {
    type V = MalformedModel;

    closed spec fn view(&self) -> MalformedModel {
        MalformedModel { term: self.term as int, text: self.text@, problem: self.problem }
    }
}

// The exec helpers.
/// Whether a byte is ASCII whitespace.
fn is_space(b: u8) -> (space: bool)
    ensures
        space == spec_is_space(b),
{
    matches!(b, 0x09 | 0x0a | 0x0c | 0x0d | 0x20)
}

/// Whether a byte is an ASCII digit.
fn is_digit(b: u8) -> (digit: bool)
    ensures
        digit == spec_is_digit(b),
{
    matches!(b, 0x30..=0x39)
}

/// A byte with an ASCII capital made small.
fn lower(b: u8) -> (small: u8)
    ensures
        small == spec_lower(b),
{
    match b {
        0x41..=0x5a => b + 0x20,
        _ => b,
    }
}

/// Whether two byte strings are equal, letters of either case.
fn eq_folded(a: &[u8], b: &[u8]) -> (same: bool)
    ensures
        same == (spec_folded(a@) == spec_folded(b@)),
{
    if a.len() != b.len() {
        proof {
            assert(spec_folded(a@).len() != spec_folded(b@).len());
        }
        return false;
    }
    let mut k: usize = 0;
    while k < a.len()
        invariant
            a@.len() == b@.len(),
            k <= a@.len(),
            forall|j: int| 0 <= j < k ==> spec_lower(#[trigger] a@[j]) == spec_lower(b@[j]),
        decreases a@.len() - k,
    {
        if lower(a[k]) != lower(b[k]) {
            proof {
                assert(spec_folded(a@)[k as int] != spec_folded(b@)[k as int]);
            }
            return false;
        }
        k += 1;
    }
    proof {
        assert(spec_folded(a@) =~= spec_folded(b@));
    }
    true
}

/// Whether a byte string, its capitals made small, is `lit`.
fn eq_lit(a: &[u8], lit: &[u8]) -> (same: bool)
    ensures
        same == (spec_folded(a@) == lit@),
{
    if a.len() != lit.len() {
        return false;
    }
    let mut k: usize = 0;
    while k < a.len()
        invariant
            a@.len() == lit@.len(),
            k <= a@.len(),
            forall|j: int| 0 <= j < k ==> spec_lower(#[trigger] a@[j]) == lit@[j],
        decreases a@.len() - k,
    {
        if lower(a[k]) != lit[k] {
            proof {
                assert(spec_folded(a@)[k as int] != lit@[k as int]);
            }
            return false;
        }
        k += 1;
    }
    proof {
        assert(spec_folded(a@) =~= lit@);
    }
    true
}

/// Whether `s` starts with `p`, letters of either case.
fn starts_folded(s: &[u8], p: &[u8]) -> (starts: bool)
    ensures
        starts == spec_starts_folded(s@, p@),
{
    if p.len() > s.len() {
        return false;
    }
    eq_folded(slice_subrange(s, 0, p.len()), p)
}

/// Whether `w` occurs somewhere in `s`, letters of either case.
fn contains_folded(s: &[u8], w: &[u8]) -> (found: bool)
    ensures
        found == spec_contains_folded(s@, w@),
{
    if w.len() > s.len() {
        return false;
    }
    if w.is_empty() {
        proof {
            let at: int = 0;
            assert(spec_folded(s@.subrange(at, at + w@.len())) =~= spec_folded(w@));
        }
        return true;
    }
    let n = s.len();
    let last = n - w.len();
    let mut at: usize = 0;
    while at <= last
        invariant
            w@.len() >= 1,
            n == s@.len(),
            last == s@.len() - w@.len(),
            at <= last + 1,
            forall|a: int|
                0 <= a < at ==> #[trigger] spec_folded(s@.subrange(a, a + w@.len())) != spec_folded(
                    w@,
                ),
        decreases last + 1 - at,
    {
        if eq_folded(slice_subrange(s, at, at + w.len()), w) {
            return true;
        }
        at += 1;
    }
    false
}

/// Where the first `:` of `s` stands, or its length.
fn first_colon(s: &[u8]) -> (p: usize)
    ensures
        p == spec_first_colon(s@),
{
    let mut i: usize = 0;
    while i < s.len() && s[i] != b':'
        invariant
            i <= s@.len(),
            forall|k: int| 0 <= k < i ==> s@[k] != b':',
        decreases s@.len() - i,
    {
        i += 1;
    }
    proof {
        lemma_first_colon(s@);
    }
    i
}

/// The key a word names, letters of either case.
fn key_named(k: &[u8]) -> (key: Option<Key>)
    ensures
        key == spec_key_named(k@),
{
    let level: [u8; 5] = [b'l', b'e', b'v', b'e', b'l'];
    let name: [u8; 4] = [b'n', b'a', b'm', b'e'];
    let target: [u8; 6] = [b't', b'a', b'r', b'g', b'e', b't'];
    let acct: [u8; 4] = [b'a', b'c', b'c', b't'];
    let age: [u8; 3] = [b'a', b'g', b'e'];
    let since: [u8; 5] = [b's', b'i', b'n', b'c', b'e'];
    let has: [u8; 3] = [b'h', b'a', b's'];
    if eq_lit(k, level.as_slice()) {
        Some(Key::Level)
    } else if eq_lit(k, name.as_slice()) {
        Some(Key::Name)
    } else if eq_lit(k, target.as_slice()) {
        Some(Key::Target)
    } else if eq_lit(k, acct.as_slice()) {
        Some(Key::Acct)
    } else if eq_lit(k, age.as_slice()) {
        Some(Key::Age)
    } else if eq_lit(k, since.as_slice()) {
        Some(Key::Since)
    } else if eq_lit(k, has.as_slice()) {
        Some(Key::Has)
    } else {
        None
    }
}

/// A term proper split into its key and the place of its first `:`.
fn split_key(proper: &[u8]) -> (split: Option<(Key, usize)>)
    ensures
        match split {
            Some((key, p)) => p < proper@.len() && spec_split_key(proper@) == Some(
                (key, proper@.subrange(p + 1, proper@.len() as int)),
            ),
            None => spec_split_key(proper@) is None,
        },
{
    let p = first_colon(proper);
    if p >= proper.len() {
        return None;
    }
    let mut split = None;
    if let Some(key) = key_named(slice_subrange(proper, 0, p)) {
        split = Some((key, p));
    }
    split
}

/// The level a value names, letters of either case.
fn level_named(value: &[u8]) -> (level: Option<Level>)
    ensures
        level == spec_level_named(value@),
{
    let error: [u8; 5] = [b'e', b'r', b'r', b'o', b'r'];
    let warn: [u8; 4] = [b'w', b'a', b'r', b'n'];
    let info: [u8; 4] = [b'i', b'n', b'f', b'o'];
    let debug: [u8; 5] = [b'd', b'e', b'b', b'u', b'g'];
    let trace: [u8; 5] = [b't', b'r', b'a', b'c', b'e'];
    if eq_lit(value, error.as_slice()) {
        Some(Level::Error)
    } else if eq_lit(value, warn.as_slice()) {
        Some(Level::Warn)
    } else if eq_lit(value, info.as_slice()) {
        Some(Level::Info)
    } else if eq_lit(value, debug.as_slice()) {
        Some(Level::Debug)
    } else if eq_lit(value, trace.as_slice()) {
        Some(Level::Trace)
    } else {
        None
    }
}

/// How many ASCII digits `s` starts with.
fn leading_digits(s: &[u8]) -> (d: usize)
    ensures
        d == spec_leading_digits(s@),
        d <= s@.len(),
        forall|k: int| 0 <= k < d ==> spec_is_digit(#[trigger] s@[k]),
{
    let mut i: usize = 0;
    proof {
        assert(s@.subrange(0, s@.len() as int) =~= s@);
    }
    while i < s.len() && is_digit(s[i])
        invariant
            i <= s@.len(),
            forall|k: int| 0 <= k < i ==> spec_is_digit(#[trigger] s@[k]),
            spec_leading_digits(s@) == i + spec_leading_digits(
                s@.subrange(i as int, s@.len() as int),
            ),
        decreases s@.len() - i,
    {
        proof {
            let rest = s@.subrange(i as int, s@.len() as int);
            assert(rest[0] == s@[i as int]);
            assert(rest.drop_first() =~= s@.subrange(i + 1, s@.len() as int));
        }
        i += 1;
    }
    proof {
        let rest = s@.subrange(i as int, s@.len() as int);
        if i < s@.len() {
            assert(rest[0] == s@[i as int]);
        }
    }
    i
}

/// The number the first `d` bytes of `s`, all digits, write; `None` when it
/// exceeds `u64::MAX`.
fn number(s: &[u8], d: usize) -> (n: Option<u64>)
    requires
        d <= s@.len(),
        forall|k: int| 0 <= k < d ==> spec_is_digit(#[trigger] s@[k]),
    ensures
        n matches Some(v) ==> v as nat == spec_number(s@.subrange(0, d as int)),
        n is None ==> spec_number(s@.subrange(0, d as int)) > u64::MAX,
{
    let mut v: u64 = 0;
    let mut big = false;
    let mut i: usize = 0;
    proof {
        assert(s@.subrange(0, 0).len() == 0);
    }
    while i < d
        invariant
            i <= d <= s@.len(),
            forall|k: int| 0 <= k < d ==> spec_is_digit(#[trigger] s@[k]),
            !big ==> v as nat == spec_number(s@.subrange(0, i as int)),
            big ==> spec_number(s@.subrange(0, i as int)) > u64::MAX,
        decreases d - i,
    {
        proof {
            let prefix = s@.subrange(0, i + 1);
            assert(prefix.drop_last() =~= s@.subrange(0, i as int));
            assert(prefix.last() == s@[i as int]);
            assert(spec_is_digit(s@[i as int]));
        }
        let digit = s[i] - b'0';
        if !big {
            if let Some(tenfold) = v.checked_mul(10) {
                if let Some(next) = tenfold.checked_add(u64::from(digit)) {
                    v = next;
                } else {
                    big = true;
                }
            } else {
                big = true;
            }
        }
        i += 1;
    }
    if big {
        None
    } else {
        Some(v)
    }
}

/// The milliseconds in one of `age:`'s units.
fn unit_ms(b: u8) -> (ms: Option<u64>)
    ensures
        ms matches Some(u) ==> (spec_unit_ms(b) == Some(u as nat) && u >= 1000),
        ms is None ==> spec_unit_ms(b) is None,
{
    match b {
        b's' => Some(1000),
        b'm' => Some(60_000),
        b'h' => Some(3_600_000),
        _ => None,
    }
}

/// An `age:` value read.
fn age(value: &[u8]) -> (test: Result<Test, Problem>)
    ensures
        spec_test_view(test) == spec_age(value@),
{
    let digits = leading_digits(value);
    if digits == 0 {
        return Err(Problem::NotANumber);
    }
    if value.len() - 1 != digits {
        return Err(Problem::BadUnit);
    }
    let Some(unit) = unit_ms(value[digits]) else {
        return Err(Problem::BadUnit);
    };
    let Some(n) = number(value, digits) else {
        proof {
            lemma_mul_grows(spec_number(value@.subrange(0, digits as int)), unit as nat);
        }
        return Err(Problem::TooLarge);
    };
    let Some(ms) = n.checked_mul(unit) else {
        return Err(Problem::TooLarge);
    };
    Ok(Test::Age(ms))
}

/// A `since:` value read.
fn since(value: &[u8]) -> (test: Result<Test, Problem>)
    ensures
        spec_test_view(test) == spec_since(value@),
{
    let digits = leading_digits(value);
    if digits == 0 || digits != value.len() {
        return Err(Problem::NotANumber);
    }
    proof {
        assert(value@.subrange(0, digits as int) =~= value@);
    }
    let Some(n) = number(value, digits) else {
        return Err(Problem::TooLarge);
    };
    Ok(Test::Since(n))
}

/// What a keyed term with a value that is not empty tests.
fn value_test(key: Key, value: &[u8]) -> (test: Result<Test, Problem>)
    ensures
        spec_test_view(test) == spec_value(key, value@),
{
    match key {
        Key::Level => {
            if let Some(level) = level_named(value) {
                Ok(Test::Level(level))
            } else {
                Err(Problem::UnknownLevel)
            }
        },
        Key::Name => Ok(Test::Name(slice_to_vec(value))),
        Key::Target => Ok(Test::Target(slice_to_vec(value))),
        Key::Acct => {
            let none: [u8; 4] = [b'n', b'o', b'n', b'e'];
            if eq_lit(value, none.as_slice()) {
                Ok(Test::NoAccount)
            } else {
                Ok(Test::Account(slice_to_vec(value)))
            }
        },
        Key::Age => age(value),
        Key::Since => since(value),
        Key::Has => Ok(Test::Has(slice_to_vec(value))),
    }
}

/// How one term of the text reads.
fn parse_term(word: &[u8]) -> (term: Result<Term, Problem>)
    ensures
        spec_term_view(term) == spec_term(word@),
{
    let negated = !word.is_empty() && word[0] == b'-';
    let proper = if negated {
        slice_subrange(word, 1, word.len())
    } else {
        word
    };
    proof {
        if negated {
            assert(proper@ =~= word@.drop_first());
        }
    }
    if proper.is_empty() {
        return Err(Problem::LoneMinus);
    }
    if let Some((key, p)) = split_key(proper) {
        let value = slice_subrange(proper, p + 1, proper.len());
        if value.is_empty() {
            Err(Problem::EmptyValue)
        } else {
            match value_test(key, value) {
                Ok(test) => Ok(Term { negated, test }),
                Err(problem) => Err(problem),
            }
        }
    } else {
        Ok(Term { negated, test: Test::Word(slice_to_vec(proper)) })
    }
}

/// The terms of a text, as `spec_words` has them.
fn split(text: &[u8]) -> (words: Vec<Vec<u8>>)
    ensures
        spec_views(words@) == spec_words(text@),
{
    let mut words: Vec<Vec<u8>> = Vec::new();
    let mut cur: Vec<u8> = Vec::new();
    let mut i: usize = 0;
    proof {
        assert(text@.subrange(0, 0) =~= Seq::<u8>::empty());
        assert(spec_views(words@) =~= Seq::<Seq<u8>>::empty());
    }
    while i < text.len()
        invariant
            i <= text@.len(),
            cur@.len() > 0 <==> (i > 0 && !spec_is_space(text@[i - 1])),
            cur@.len() == 0 ==> spec_views(words@) == spec_words(text@.subrange(0, i as int)),
            cur@.len() > 0 ==> spec_views(words@).push(cur@) == spec_words(
                text@.subrange(0, i as int),
            ),
        decreases text@.len() - i,
    {
        let b = text[i];
        let ghost before = spec_views(words@);
        let ghost now = cur@;
        proof {
            let head = text@.subrange(0, i as int);
            assert(text@.subrange(0, i + 1) =~= head.push(b));
            lemma_words_step(head, b);
            if i > 0 {
                assert(head.last() == text@[i - 1]);
            }
        }
        if is_space(b) {
            if !cur.is_empty() {
                words.push(cur);
                cur = Vec::new();
                proof {
                    assert(spec_views(words@) =~= before.push(now));
                }
            }
        } else {
            cur.push(b);
            proof {
                if now.len() > 0 {
                    assert(before.push(now).update(before.len() as int, now.push(b))
                        =~= before.push(cur@));
                } else {
                    assert(cur@ =~= seq![b]);
                }
            }
        }
        i += 1;
    }
    proof {
        assert(text@.subrange(0, text@.len() as int) =~= text@);
    }
    if !cur.is_empty() {
        let ghost before = spec_views(words@);
        let ghost now = cur@;
        words.push(cur);
        proof {
            assert(spec_views(words@) =~= before.push(now));
        }
    }
    words
}

/// The key of a term that is not negated, when it is a keyed term.
fn positive_key(word: &[u8]) -> (key: Option<Key>)
    ensures
        key == spec_positive_key(word@),
{
    if !word.is_empty() && word[0] == b'-' {
        return None;
    }
    let mut key = None;
    if let Some((k, _)) = split_key(word) {
        key = Some(k);
    }
    key
}

/// Whether two keys are the same.
fn same_key(a: Key, b: Key) -> (same: bool)
    ensures
        same == (a == b),
{
    matches!(
        (a, b),
        (Key::Level, Key::Level) | (Key::Name, Key::Name) | (Key::Target, Key::Target) | (
            Key::Acct,
            Key::Acct,
        ) | (Key::Age, Key::Age) | (Key::Since, Key::Since) | (Key::Has, Key::Has)
    )
}

/// Whether a key that may be missing is `k`.
fn is_key(a: Option<Key>, k: Key) -> (same: bool)
    ensures
        same == (a == Some(k)),
{
    match a {
        Some(x) => same_key(x, k),
        None => false,
    }
}

/// The text's terms without those that are not negated and have the key
/// `key`, then `last`, joined with one space between two.
fn rebuild(text: &[u8], key: Key, last: &[u8]) -> (out: Vec<u8>)
    ensures
        out@ == spec_join(spec_without(spec_words(text@), key).push(last@)),
{
    let words = split(text);
    let ghost ws = spec_words(text@);
    let mut out: Vec<u8> = Vec::new();
    let mut any = false;
    let ghost mut kept: Seq<Seq<u8>> = Seq::empty();
    let mut i: usize = 0;
    proof {
        assert(ws.take(0) =~= Seq::<Seq<u8>>::empty());
    }
    while i < words.len()
        invariant
            spec_views(words@) == ws,
            i <= words@.len(),
            kept == spec_without(ws.take(i as int), key),
            out@ == spec_join(kept),
            any == (kept.len() > 0),
        decreases words@.len() - i,
    {
        let word = words[i].as_slice();
        proof {
            assert(word@ == ws[i as int]);
            assert(ws.take(i + 1).drop_last() =~= ws.take(i as int));
            assert(ws.take(i + 1).last() == ws[i as int]);
        }
        if !is_key(positive_key(word), key) {
            proof {
                lemma_join_push(kept, word@);
            }
            let ghost joined = out@;
            if any {
                out.push(b' ');
            }
            let mut copy = slice_to_vec(word);
            out.append(&mut copy);
            proof {
                if kept.len() > 0 {
                    assert(out@ =~= joined + seq![0x20u8] + word@);
                } else {
                    assert(out@ =~= word@);
                }
                kept = kept.push(word@);
            }
            any = true;
        }
        i += 1;
    }
    proof {
        assert(ws.take(ws.len() as int) =~= ws);
        lemma_join_push(kept, last@);
    }
    let ghost joined = out@;
    if any {
        out.push(b' ');
    }
    let mut copy = slice_to_vec(last);
    out.append(&mut copy);
    proof {
        if kept.len() > 0 {
            assert(out@ =~= joined + seq![0x20u8] + last@);
        } else {
            assert(out@ =~= last@);
        }
    }
    out
}

/// A keyed term: `key`, a `:` and `value`.
fn keyed(key: &[u8], value: &[u8]) -> (word: Vec<u8>)
    ensures
        word@ == key@ + seq![b':'] + value@,
{
    let mut word = slice_to_vec(key);
    word.push(b':');
    let mut rest = slice_to_vec(value);
    word.append(&mut rest);
    proof {
        assert(word@ =~= key@ + seq![b':'] + value@);
    }
    word
}

/// The term `level:<l>`.
fn level_word(level: Level) -> (word: Vec<u8>)
    ensures
        word@ == spec_level_word(level),
{
    let key: [u8; 5] = [b'l', b'e', b'v', b'e', b'l'];
    match level {
        Level::Error => {
            let name: [u8; 5] = [b'e', b'r', b'r', b'o', b'r'];
            keyed(key.as_slice(), name.as_slice())
        },
        Level::Warn => {
            let name: [u8; 4] = [b'w', b'a', b'r', b'n'];
            keyed(key.as_slice(), name.as_slice())
        },
        Level::Info => {
            let name: [u8; 4] = [b'i', b'n', b'f', b'o'];
            keyed(key.as_slice(), name.as_slice())
        },
        Level::Debug => {
            let name: [u8; 5] = [b'd', b'e', b'b', b'u', b'g'];
            keyed(key.as_slice(), name.as_slice())
        },
        Level::Trace => {
            let name: [u8; 5] = [b't', b'r', b'a', b'c', b'e'];
            keyed(key.as_slice(), name.as_slice())
        },
    }
}

/// Whether some byte of `s` is ASCII whitespace.
fn has_space(s: &[u8]) -> (found: bool)
    ensures
        found == exists|k: int| 0 <= k < s@.len() && spec_is_space(#[trigger] s@[k]),
{
    let mut i: usize = 0;
    while i < s.len()
        invariant
            i <= s@.len(),
            forall|k: int| 0 <= k < i ==> !spec_is_space(#[trigger] s@[k]),
        decreases s@.len() - i,
    {
        if is_space(s[i]) {
            return true;
        }
        i += 1;
    }
    false
}

/// How severe a level is.
fn severity(level: Level) -> (rank: u8)
    ensures
        rank as int == spec_severity(level),
{
    match level {
        Level::Error => 0,
        Level::Warn => 1,
        Level::Info => 2,
        Level::Debug => 3,
        Level::Trace => 4,
    }
}

/// The group of a test.
fn group(test: &Test) -> (key: Option<Key>)
    ensures
        key == spec_group(test@),
{
    match test {
        Test::Level(_) => Some(Key::Level),
        Test::Name(_) => Some(Key::Name),
        Test::Target(_) => Some(Key::Target),
        Test::Account(_) | Test::NoAccount => Some(Key::Acct),
        Test::Age(_) => Some(Key::Age),
        Test::Since(_) => Some(Key::Since),
        Test::Has(_) => Some(Key::Has),
        Test::Word(_) => None,
    }
}

/// Whether one of `names` is exactly `f`.
fn named(names: &[Vec<u8>], f: &[u8]) -> (found: bool)
    ensures
        found == spec_named(names@, f@),
{
    let mut i: usize = 0;
    while i < names.len()
        invariant
            i <= names@.len(),
            forall|j: int| 0 <= j < i ==> (#[trigger] names@[j])@ != f@,
        decreases names@.len() - i,
    {
        if bytes_eq(names[i].as_slice(), f) {
            proof {
                assert(names@[i as int]@ == f@);
            }
            return true;
        }
        i += 1;
    }
    false
}

/// Whether an account's value is an `acct-id`.
fn in_acct(a: &[u8]) -> (is: bool)
    ensures
        is == spec_starts_folded(a@, spec_acct_dash()),
{
    let dash: [u8; 5] = [b'a', b'c', b'c', b't', b'-'];
    starts_folded(a, dash.as_slice())
}

/// Whether an `acct-id` has the tag `t`.
fn has_tag(a: &[u8], t: &[u8]) -> (has: bool)
    ensures
        has == spec_has_tag(a@, t@),
{
    let dash: [u8; 5] = [b'a', b'c', b'c', b't', b'-'];
    if starts_folded(t, dash.as_slice()) {
        return starts_folded(a, t);
    }
    let mut full = slice_to_vec(dash.as_slice());
    let mut rest = slice_to_vec(t);
    full.append(&mut rest);
    starts_folded(a, full.as_slice())
}

/// Whether one test holds for a record.
fn test_holds(test: &Test, shape: &Shape, now: u64) -> (holds: bool)
    ensures
        holds == spec_test(test@, *shape, now),
{
    match test {
        Test::Level(level) => severity(shape.level) <= severity(*level),
        Test::Name(p) => starts_folded(shape.name.as_slice(), p.as_slice()),
        Test::Target(p) => starts_folded(shape.target.as_slice(), p.as_slice()),
        Test::Account(t) => {
            if let Some(a) = &shape.account {
                in_acct(a.as_slice()) && has_tag(a.as_slice(), t.as_slice())
            } else {
                false
            }
        },
        Test::NoAccount => {
            if let Some(a) = &shape.account {
                !in_acct(a.as_slice())
            } else {
                true
            }
        },
        Test::Age(ms) => now <= shape.time_ms || now - shape.time_ms <= *ms,
        Test::Since(n) => shape.seq > *n,
        Test::Has(f) => named(shape.span_fields.as_slice(), f.as_slice()) || named(
            shape.fields.as_slice(),
            f.as_slice(),
        ),
        Test::Word(w) => contains_folded(shape.name.as_slice(), w.as_slice()) || contains_folded(
            shape.target.as_slice(),
            w.as_slice(),
        ),
    }
}

/// Whether some term of the query that is not negated is of group `g` and
/// holds for the record.
fn group_holds(
    terms: &[Term],
    _q: Ghost<Seq<TermModel>>,
    g: Key,
    shape: &Shape,
    now: u64,
) -> (holds: bool)
    requires
        _q@.len() == terms@.len(),
        forall|j: int| 0 <= j < terms@.len() ==> _q@[j] == (#[trigger] terms@[j])@,
    ensures
        holds == spec_group_holds(_q@, g, *shape, now),
{
    let mut j: usize = 0;
    while j < terms.len()
        invariant
            _q@.len() == terms@.len(),
            forall|k: int| 0 <= k < terms@.len() ==> _q@[k] == (#[trigger] terms@[k])@,
            j <= terms@.len(),
            forall|k: int|
                0 <= k < j ==> !(!(#[trigger] _q@[k]).negated && spec_group(_q@[k].test) == Some(g)
                    && spec_test(_q@[k].test, *shape, now)),
        decreases terms@.len() - j,
    {
        let term = &terms[j];
        proof {
            assert(_q@[j as int] == terms@[j as int]@);
        }
        if !term.negated && is_key(group(&term.test), g) && test_holds(&term.test, shape, now) {
            return true;
        }
        j += 1;
    }
    false
}

/// Parses a query text. LV-1 to LV-3: the text splits on ASCII whitespace
/// into terms; each well-formed term goes into the query, in order, and each
/// malformed one is reported with its place, its text and why, and is
/// otherwise ignored. LV-16: every text parses, and nothing panics.
pub fn parse(text: &[u8]) -> (parsed: Parsed)
    ensures
        parsed.query@ == spec_query(text@),
        parsed.malformed@.map_values(|m: Malformed| m@) == spec_malformed(text@),
        // LV-1 and LV-4 in literal terms: a text of whitespace only has no
        // term, so its query is empty and nothing is reported.
        (forall|k: int| 0 <= k < text@.len() ==> spec_is_space(#[trigger] text@[k])) ==> (
        parsed.query@.len() == 0 && parsed.malformed@.len() == 0),
{
    let words = split(text);
    let ghost ws = spec_words(text@);
    let mut terms: Vec<Term> = Vec::new();
    let mut malformed: Vec<Malformed> = Vec::new();
    let mut i: usize = 0;
    proof {
        assert(terms@.map_values(|term: Term| term@) =~= spec_query_of(ws, 0));
        assert(malformed@.map_values(|m: Malformed| m@) =~= spec_malformed_of(ws, 0));
    }
    while i < words.len()
        invariant
            spec_views(words@) == ws,
            ws == spec_words(text@),
            i <= words@.len(),
            terms@.map_values(|term: Term| term@) == spec_query_of(ws, i as int),
            malformed@.map_values(|m: Malformed| m@) == spec_malformed_of(ws, i as int),
        decreases words@.len() - i,
    {
        let word = words[i].as_slice();
        let ghost kept = terms@.map_values(|term: Term| term@);
        let ghost reported = malformed@.map_values(|m: Malformed| m@);
        proof {
            assert(word@ == ws[i as int]);
        }
        match parse_term(word) {
            Ok(term) => {
                let ghost model = term@;
                terms.push(term);
                proof {
                    assert(terms@.map_values(|term: Term| term@) =~= kept.push(model));
                    assert(malformed@.map_values(|m: Malformed| m@) =~= reported);
                }
            },
            Err(problem) => {
                let bad = Malformed { term: i, text: slice_to_vec(word), problem };
                let ghost model = bad@;
                malformed.push(bad);
                proof {
                    assert(malformed@.map_values(|m: Malformed| m@) =~= reported.push(model));
                    assert(terms@.map_values(|term: Term| term@) =~= kept);
                }
            },
        }
        i += 1;
    }
    proof {
        if forall|k: int| 0 <= k < text@.len() ==> spec_is_space(#[trigger] text@[k]) {
            lemma_all_space_no_words(text@);
        }
    }
    Parsed { query: Query { terms }, malformed }
}

/// Whether a query keeps a record of shape `shape`, at the time `now_ms`
/// (Unix milliseconds, the shell's clock, read once per pass). LV-4: an
/// empty query keeps every record. LV-5 to LV-10: each term's test. LV-11:
/// keyed terms of one key are joined by or, and the keys and the bare words
/// by and. LV-12: a record that a negated term holds for is never kept.
/// LV-13: it reads the shape and the time, nothing else.
pub fn keeps(query: &Query, shape: &Shape, now_ms: u64) -> (kept: bool)
    ensures
        kept == spec_keeps(query@, *shape, now_ms),
        // LV-4 in literal terms.
        query@.len() == 0 ==> kept,
{
    let terms = query.terms.as_slice();
    let ghost q = query@;
    proof {
        assert(q.len() == terms@.len());
        assert forall|j: int| 0 <= j < terms@.len() implies q[j] == (#[trigger] terms@[j])@ by {}
    }
    let mut i: usize = 0;
    while i < terms.len()
        invariant
            q == query@,
            q.len() == terms@.len(),
            forall|j: int| 0 <= j < terms@.len() ==> q[j] == (#[trigger] terms@[j])@,
            i <= terms@.len(),
            forall|j: int|
                0 <= j < i && !(#[trigger] q[j]).negated ==> match spec_group(q[j].test) {
                    Some(g) => spec_group_holds(q, g, *shape, now_ms),
                    None => spec_test(q[j].test, *shape, now_ms),
                },
            forall|j: int|
                0 <= j < i && (#[trigger] q[j]).negated ==> !spec_test(q[j].test, *shape, now_ms),
        decreases terms@.len() - i,
    {
        let term = &terms[i];
        proof {
            assert(q[i as int] == terms@[i as int]@);
        }
        let holds = if term.negated {
            !test_holds(&term.test, shape, now_ms)
        } else if let Some(g) = group(&term.test) {
            group_holds(terms, Ghost(q), g, shape, now_ms)
        } else {
            test_holds(&term.test, shape, now_ms)
        };
        if !holds {
            return false;
        }
        i += 1;
    }
    true
}

/// The text with its level set: LV-14. Every `level:` term that is not
/// negated, well formed or not, is taken out, `level:<l>` is added at the
/// end, and the other terms stay in their order, one space between two.
pub fn with_level(text: &[u8], level: Level) -> (edited: Vec<u8>)
    ensures
        edited@ == spec_with_level(text@, level),
        // LV-14, second statement, in parsed terms: the query of the result
        // is the text's without its `level:` terms that are not negated,
        // then `level:<l>`.
        spec_query(edited@) == spec_drop_positive(spec_query(text@), Key::Level).push(
            TermModel { negated: false, test: TestModel::Level(level) },
        ),
{
    let word = level_word(level);
    proof {
        lemma_level_word(level);
        lemma_edit_query(text@, Key::Level, word@);
    }
    rebuild(text, Key::Level, word.as_slice())
}

/// The text with its account set: LV-15. Every `acct:` term that is not
/// negated, well formed or not, is taken out, `acct:<tag>` is added at the
/// end, and the other terms stay in their order, one space between two.
/// `None`, and no text, when the tag is empty or holds ASCII whitespace,
/// which would not make one term.
pub fn with_account(text: &[u8], tag: &[u8]) -> (edited: Option<Vec<u8>>)
    ensures
        edited is None <==> (tag@.len() == 0 || exists|k: int|
            0 <= k < tag@.len() && spec_is_space(#[trigger] tag@[k])),
        edited matches Some(out) ==> out@ == spec_with_account(text@, tag@),
        // LV-15, second statement, in parsed terms: the query of the result
        // is the text's without its `acct:` terms that are not negated, then
        // the tag's term (`acct:none` for the tag `none`).
        edited matches Some(out) ==> spec_query(out@) == spec_drop_positive(
            spec_query(text@),
            Key::Acct,
        ).push(
            TermModel {
                negated: false,
                test: if spec_folded(tag@) == spec_none_word() {
                    TestModel::NoAccount
                } else {
                    TestModel::Account(tag@)
                },
            },
        ),
{
    if tag.is_empty() || has_space(tag) {
        return None;
    }
    let acct: [u8; 4] = [b'a', b'c', b'c', b't'];
    let word = keyed(acct.as_slice(), tag);
    proof {
        lemma_acct_word(tag@);
        lemma_edit_query(text@, Key::Acct, word@);
    }
    Some(rebuild(text, Key::Acct, word.as_slice()))
}

// The property lemmas. Each states a rule apart from the spec function the
// exec contracts name (D77); the verus-prover writes their proofs.
/// LV-1, second statement: the terms are the text's runs of bytes that are
/// not whitespace. Each is not empty and holds no whitespace, each stands in
/// the text between whitespace or the text's ends, and together, in order,
/// they are the text's bytes that are not whitespace.
pub proof fn lemma_lv1_terms_are_the_runs(text: Seq<u8>)
    ensures
        forall|i: int|
            0 <= i < spec_words(text).len() ==> (#[trigger] spec_words(text)[i]).len() > 0,
        forall|i: int, k: int|
            0 <= i < spec_words(text).len() && 0 <= k < spec_words(text)[i].len()
                ==> !spec_is_space(#[trigger] spec_words(text)[i][k]),
        forall|i: int|
            0 <= i < spec_words(text).len() ==> spec_stands_alone(
                text,
                #[trigger] spec_words(text)[i],
            ),
        spec_flat(spec_words(text)) == spec_unspaced(text),
{
    let starts = lemma_runs(text);
    let ws = spec_words(text);
    assert forall|i: int| 0 <= i < ws.len() implies (#[trigger] ws[i]).len() > 0 by {
        assert(spec_good_word(ws[i]));
    }
    assert forall|i: int, k: int| 0 <= i < ws.len() && 0 <= k < ws[i].len() implies !spec_is_space(
        #[trigger] ws[i][k],
    ) by {
        assert(spec_good_word(ws[i]));
    }
    assert forall|i: int| 0 <= i < ws.len() implies spec_stands_alone(text, #[trigger] ws[i]) by {
        assert(spec_run_at(text, ws[i], starts[i]));
        assert(text.subrange(starts[i], starts[i] + ws[i].len()) == ws[i]);
    }
    lemma_flat_unspaced(text);
}

/// LV-1, second statement: terms that are not empty and hold no whitespace,
/// joined with one space between two, split back into themselves. The edits
/// of LV-14 and LV-15 rest on it.
pub proof fn lemma_lv1_join_splits_back(words: Seq<Seq<u8>>)
    requires
        forall|i: int| 0 <= i < words.len() ==> (#[trigger] words[i]).len() > 0,
        forall|i: int, k: int|
            0 <= i < words.len() && 0 <= k < words[i].len() ==> !spec_is_space(
                #[trigger] words[i][k],
            ),
    ensures
        spec_words(spec_join(words)) == words,
{
    assert forall|i: int| 0 <= i < words.len() implies spec_good_word(#[trigger] words[i]) by {
        assert forall|k: int| 0 <= k < words[i].len() implies !spec_is_space(
            #[trigger] words[i][k],
        ) by {}
    }
    lemma_join_back(words);
}

/// LV-1, worked examples: whitespace alone has no term; runs of whitespace
/// of any kind, at the ends too, separate terms, the form feed among them;
/// a vertical tab is not whitespace.
pub proof fn lemma_lv1_examples()
    ensures
        spec_words(seq![0x20u8, 0x09u8]) == Seq::<Seq<u8>>::empty(),
        spec_words(seq![b'a', 0x0cu8, b'b']) == seq![seq![b'a'], seq![b'b']],
        spec_words(seq![0x20u8, b'a', 0x09u8, 0x0du8, b'b', b'c', 0x0au8]) == seq![
            seq![b'a'],
            seq![b'b', b'c'],
        ],
        spec_words(seq![b'a', 0x0bu8, b'b']) == seq![seq![b'a', 0x0bu8, b'b']],
{
    assert(spec_words(seq![0x20u8, 0x09u8]) == Seq::<Seq<u8>>::empty()) by (compute);
    assert(spec_words(seq![b'a', 0x0cu8, b'b']) == seq![seq![b'a'], seq![b'b']]) by (compute);
    assert(spec_words(seq![0x20u8, b'a', 0x09u8, 0x0du8, b'b', b'c', 0x0au8]) == seq![
        seq![b'a'],
        seq![b'b', b'c'],
    ]) by (compute);
    assert(spec_words(seq![b'a', 0x0bu8, b'b']) == seq![seq![b'a', 0x0bu8, b'b']]) by (compute);
}

/// LV-2, worked examples of terms that are not numbers: a `-` alone, the
/// five level names, and the rest.
pub proof fn lemma_lv2_terms_in_values()
    ensures
        spec_term(seq![b'-']) == Err::<TermModel, Problem>(Problem::LoneMinus),
        // The five level names, each its level.
        spec_term(seq![b'l', b'e', b'v', b'e', b'l', b':', b'e', b'r', b'r', b'o', b'r']) == Ok::<
            TermModel,
            Problem,
        >(TermModel { negated: false, test: TestModel::Level(Level::Error) }),
        spec_term(seq![b'l', b'e', b'v', b'e', b'l', b':', b'w', b'a', b'r', b'n']) == Ok::<
            TermModel,
            Problem,
        >(TermModel { negated: false, test: TestModel::Level(Level::Warn) }),
        spec_term(seq![b'l', b'e', b'v', b'e', b'l', b':', b'i', b'n', b'f', b'o']) == Ok::<
            TermModel,
            Problem,
        >(TermModel { negated: false, test: TestModel::Level(Level::Info) }),
        spec_term(seq![b'l', b'e', b'v', b'e', b'l', b':', b'd', b'e', b'b', b'u', b'g']) == Ok::<
            TermModel,
            Problem,
        >(TermModel { negated: false, test: TestModel::Level(Level::Debug) }),
        spec_term(seq![b'l', b'e', b'v', b'e', b'l', b':', b't', b'r', b'a', b'c', b'e']) == Ok::<
            TermModel,
            Problem,
        >(TermModel { negated: false, test: TestModel::Level(Level::Trace) }),
        // An unknown key makes a bare word, not a report.
        spec_term(seq![b'n', b'm', b'a', b'e', b':', b'n', b'e', b't', b'.']) == Ok::<
            TermModel,
            Problem,
        >(
            TermModel {
                negated: false,
                test: TestModel::Word(seq![b'n', b'm', b'a', b'e', b':', b'n', b'e', b't', b'.']),
            },
        ),
        // Keys and level names in either case.
        spec_term(seq![b'L', b'E', b'V', b'E', b'L', b':', b'W', b'a', b'r', b'n']) == Ok::<
            TermModel,
            Problem,
        >(TermModel { negated: false, test: TestModel::Level(Level::Warn) }),
        // Only the five level names.
        spec_term(
            seq![b'l', b'e', b'v', b'e', b'l', b':', b'w', b'a', b'r', b'n', b'i', b'n', b'g'],
        ) == Err::<TermModel, Problem>(Problem::UnknownLevel),
        // Negation.
        spec_term(seq![b'-', b'n', b'a', b'm', b'e', b':', b'a']) == Ok::<TermModel, Problem>(
            TermModel { negated: true, test: TestModel::Name(seq![b'a']) },
        ),
        // An empty value.
        spec_term(seq![b'n', b'a', b'm', b'e', b':']) == Err::<TermModel, Problem>(
            Problem::EmptyValue,
        ),
        // Text before a `:` that names no key is a bare word, `::` included.
        spec_term(seq![b'x', b':', b'y']) == Ok::<TermModel, Problem>(
            TermModel { negated: false, test: TestModel::Word(seq![b'x', b':', b'y']) },
        ),
        spec_term(seq![b'a', b':', b':', b'b']) == Ok::<TermModel, Problem>(
            TermModel { negated: false, test: TestModel::Word(seq![b'a', b':', b':', b'b']) },
        ),
        // The value runs to the end, `:` included.
        spec_term(seq![b't', b'a', b'r', b'g', b'e', b't', b':', b'a', b':', b':', b'b']) == Ok::<
            TermModel,
            Problem,
        >(TermModel { negated: false, test: TestModel::Target(seq![b'a', b':', b':', b'b']) }),
        // A second `-` belongs to a negated bare word.
        spec_term(seq![b'-', b'-', b'x']) == Ok::<TermModel, Problem>(
            TermModel { negated: true, test: TestModel::Word(seq![b'-', b'x']) },
        ),
        // `none` in either case, and any other tag as typed.
        spec_term(seq![b'a', b'c', b'c', b't', b':', b'N', b'O', b'N', b'E']) == Ok::<
            TermModel,
            Problem,
        >(TermModel { negated: false, test: TestModel::NoAccount }),
        spec_term(seq![b'a', b'c', b'c', b't', b':', b'3', b'F']) == Ok::<TermModel, Problem>(
            TermModel { negated: false, test: TestModel::Account(seq![b'3', b'F']) },
        ),
        // A field name as typed.
        spec_term(seq![b'h', b'a', b's', b':', b'E', b'r', b'r']) == Ok::<TermModel, Problem>(
            TermModel { negated: false, test: TestModel::Has(seq![b'E', b'r', b'r']) },
        ),
{
    assert(spec_term(seq![b'-']) == Err::<TermModel, Problem>(Problem::LoneMinus)) by (compute);
    assert(spec_term(seq![b'l', b'e', b'v', b'e', b'l', b':', b'e', b'r', b'r', b'o', b'r'])
        == Ok::<TermModel, Problem>(
        TermModel { negated: false, test: TestModel::Level(Level::Error) },
    )) by (compute);
    assert(spec_term(seq![b'l', b'e', b'v', b'e', b'l', b':', b'w', b'a', b'r', b'n']) == Ok::<
        TermModel,
        Problem,
    >(TermModel { negated: false, test: TestModel::Level(Level::Warn) })) by (compute);
    assert(spec_term(seq![b'l', b'e', b'v', b'e', b'l', b':', b'i', b'n', b'f', b'o']) == Ok::<
        TermModel,
        Problem,
    >(TermModel { negated: false, test: TestModel::Level(Level::Info) })) by (compute);
    assert(spec_term(seq![b'l', b'e', b'v', b'e', b'l', b':', b'd', b'e', b'b', b'u', b'g'])
        == Ok::<TermModel, Problem>(
        TermModel { negated: false, test: TestModel::Level(Level::Debug) },
    )) by (compute);
    assert(spec_term(seq![b'l', b'e', b'v', b'e', b'l', b':', b't', b'r', b'a', b'c', b'e'])
        == Ok::<TermModel, Problem>(
        TermModel { negated: false, test: TestModel::Level(Level::Trace) },
    )) by (compute);
    assert(spec_term(seq![b'n', b'm', b'a', b'e', b':', b'n', b'e', b't', b'.']) == Ok::<
        TermModel,
        Problem,
    >(
        TermModel {
            negated: false,
            test: TestModel::Word(seq![b'n', b'm', b'a', b'e', b':', b'n', b'e', b't', b'.']),
        },
    )) by (compute);
    assert(spec_term(seq![b'L', b'E', b'V', b'E', b'L', b':', b'W', b'a', b'r', b'n']) == Ok::<
        TermModel,
        Problem,
    >(TermModel { negated: false, test: TestModel::Level(Level::Warn) })) by (compute);
    assert(spec_term(
        seq![b'l', b'e', b'v', b'e', b'l', b':', b'w', b'a', b'r', b'n', b'i', b'n', b'g'],
    ) == Err::<TermModel, Problem>(Problem::UnknownLevel)) by (compute);
    assert(spec_term(seq![b'-', b'n', b'a', b'm', b'e', b':', b'a']) == Ok::<TermModel, Problem>(
        TermModel { negated: true, test: TestModel::Name(seq![b'a']) },
    )) by (compute);
    assert(spec_term(seq![b'n', b'a', b'm', b'e', b':']) == Err::<TermModel, Problem>(
        Problem::EmptyValue,
    )) by (compute);
    assert(spec_term(seq![b'x', b':', b'y']) == Ok::<TermModel, Problem>(
        TermModel { negated: false, test: TestModel::Word(seq![b'x', b':', b'y']) },
    )) by (compute);
    assert(spec_term(seq![b'a', b':', b':', b'b']) == Ok::<TermModel, Problem>(
        TermModel { negated: false, test: TestModel::Word(seq![b'a', b':', b':', b'b']) },
    )) by (compute);
    assert(spec_term(seq![b't', b'a', b'r', b'g', b'e', b't', b':', b'a', b':', b':', b'b'])
        == Ok::<TermModel, Problem>(
        TermModel { negated: false, test: TestModel::Target(seq![b'a', b':', b':', b'b']) },
    )) by (compute);
    assert(spec_term(seq![b'-', b'-', b'x']) == Ok::<TermModel, Problem>(
        TermModel { negated: true, test: TestModel::Word(seq![b'-', b'x']) },
    )) by (compute);
    assert(spec_term(seq![b'a', b'c', b'c', b't', b':', b'N', b'O', b'N', b'E']) == Ok::<
        TermModel,
        Problem,
    >(TermModel { negated: false, test: TestModel::NoAccount })) by (compute);
    assert(spec_term(seq![b'a', b'c', b'c', b't', b':', b'3', b'F']) == Ok::<TermModel, Problem>(
        TermModel { negated: false, test: TestModel::Account(seq![b'3', b'F']) },
    )) by (compute);
    assert(spec_term(seq![b'h', b'a', b's', b':', b'E', b'r', b'r']) == Ok::<TermModel, Problem>(
        TermModel { negated: false, test: TestModel::Has(seq![b'E', b'r', b'r']) },
    )) by (compute);
}

/// LV-2, worked examples of `age:` and `since:`, the largest values
/// included.
pub proof fn lemma_lv2_numbers_in_values()
    ensures
        spec_term(seq![b'a', b'g', b'e', b':', b'5', b'm']) == Ok::<TermModel, Problem>(
            TermModel { negated: false, test: TestModel::Age(300_000) },
        ),
        spec_term(seq![b'a', b'g', b'e', b':', b'0', b'5', b's']) == Ok::<TermModel, Problem>(
            TermModel { negated: false, test: TestModel::Age(5_000) },
        ),
        spec_term(seq![b'a', b'g', b'e', b':', b'5']) == Err::<TermModel, Problem>(
            Problem::BadUnit,
        ),
        spec_term(seq![b'a', b'g', b'e', b':', b'5', b'M']) == Err::<TermModel, Problem>(
            Problem::BadUnit,
        ),
        spec_term(seq![b'a', b'g', b'e', b':', b'5', b'm', b'm']) == Err::<TermModel, Problem>(
            Problem::BadUnit,
        ),
        spec_term(seq![b'a', b'g', b'e', b':', b'm']) == Err::<TermModel, Problem>(
            Problem::NotANumber,
        ),
        spec_term(seq![b'a', b'g', b'e', b':', b'x', b'5', b'm']) == Err::<TermModel, Problem>(
            Problem::NotANumber,
        ),
        spec_term(
            seq![
                b'a',
                b'g',
                b'e',
                b':',
                b'5',
                b'1',
                b'2',
                b'4',
                b'0',
                b'9',
                b'5',
                b'5',
                b'7',
                b'6',
                b'0',
                b'3',
                b'0',
                b'h',
            ],
        ) == Ok::<TermModel, Problem>(
            TermModel { negated: false, test: TestModel::Age(18_446_744_073_708_000_000) },
        ),
        spec_term(
            seq![
                b'a',
                b'g',
                b'e',
                b':',
                b'5',
                b'1',
                b'2',
                b'4',
                b'0',
                b'9',
                b'5',
                b'5',
                b'7',
                b'6',
                b'0',
                b'3',
                b'1',
                b'h',
            ],
        ) == Err::<TermModel, Problem>(Problem::TooLarge),
        spec_term(seq![b's', b'i', b'n', b'c', b'e', b':', b'7']) == Ok::<TermModel, Problem>(
            TermModel { negated: false, test: TestModel::Since(7) },
        ),
        spec_term(seq![b's', b'i', b'n', b'c', b'e', b':', b'7', b'a']) == Err::<
            TermModel,
            Problem,
        >(Problem::NotANumber),
        spec_term(
            seq![
                b's',
                b'i',
                b'n',
                b'c',
                b'e',
                b':',
                b'1',
                b'8',
                b'4',
                b'4',
                b'6',
                b'7',
                b'4',
                b'4',
                b'0',
                b'7',
                b'3',
                b'7',
                b'0',
                b'9',
                b'5',
                b'5',
                b'1',
                b'6',
                b'1',
                b'5',
            ],
        ) == Ok::<TermModel, Problem>(
            TermModel { negated: false, test: TestModel::Since(u64::MAX) },
        ),
        spec_term(
            seq![
                b's',
                b'i',
                b'n',
                b'c',
                b'e',
                b':',
                b'1',
                b'8',
                b'4',
                b'4',
                b'6',
                b'7',
                b'4',
                b'4',
                b'0',
                b'7',
                b'3',
                b'7',
                b'0',
                b'9',
                b'5',
                b'5',
                b'1',
                b'6',
                b'1',
                b'6',
            ],
        ) == Err::<TermModel, Problem>(Problem::TooLarge),
{
    assert(spec_term(seq![b'a', b'g', b'e', b':', b'5', b'm']) == Ok::<TermModel, Problem>(
        TermModel { negated: false, test: TestModel::Age(300_000) },
    )) by (compute);
    assert(spec_term(seq![b'a', b'g', b'e', b':', b'0', b'5', b's']) == Ok::<TermModel, Problem>(
        TermModel { negated: false, test: TestModel::Age(5_000) },
    )) by (compute);
    assert(spec_term(seq![b'a', b'g', b'e', b':', b'5']) == Err::<TermModel, Problem>(
        Problem::BadUnit,
    )) by (compute);
    assert(spec_term(seq![b'a', b'g', b'e', b':', b'5', b'M']) == Err::<TermModel, Problem>(
        Problem::BadUnit,
    )) by (compute);
    assert(spec_term(seq![b'a', b'g', b'e', b':', b'5', b'm', b'm']) == Err::<TermModel, Problem>(
        Problem::BadUnit,
    )) by (compute);
    assert(spec_term(seq![b'a', b'g', b'e', b':', b'm']) == Err::<TermModel, Problem>(
        Problem::NotANumber,
    )) by (compute);
    assert(spec_term(seq![b'a', b'g', b'e', b':', b'x', b'5', b'm']) == Err::<TermModel, Problem>(
        Problem::NotANumber,
    )) by (compute);
    assert(spec_term(
        seq![
            b'a',
            b'g',
            b'e',
            b':',
            b'5',
            b'1',
            b'2',
            b'4',
            b'0',
            b'9',
            b'5',
            b'5',
            b'7',
            b'6',
            b'0',
            b'3',
            b'0',
            b'h',
        ],
    ) == Ok::<TermModel, Problem>(
        TermModel { negated: false, test: TestModel::Age(18_446_744_073_708_000_000) },
    )) by (compute);
    assert(spec_term(
        seq![
            b'a',
            b'g',
            b'e',
            b':',
            b'5',
            b'1',
            b'2',
            b'4',
            b'0',
            b'9',
            b'5',
            b'5',
            b'7',
            b'6',
            b'0',
            b'3',
            b'1',
            b'h',
        ],
    ) == Err::<TermModel, Problem>(Problem::TooLarge)) by (compute);
    assert(spec_term(seq![b's', b'i', b'n', b'c', b'e', b':', b'7']) == Ok::<TermModel, Problem>(
        TermModel { negated: false, test: TestModel::Since(7) },
    )) by (compute);
    assert(spec_term(seq![b's', b'i', b'n', b'c', b'e', b':', b'7', b'a']) == Err::<
        TermModel,
        Problem,
    >(Problem::NotANumber)) by (compute);
    assert(spec_term(
        seq![
            b's',
            b'i',
            b'n',
            b'c',
            b'e',
            b':',
            b'1',
            b'8',
            b'4',
            b'4',
            b'6',
            b'7',
            b'4',
            b'4',
            b'0',
            b'7',
            b'3',
            b'7',
            b'0',
            b'9',
            b'5',
            b'5',
            b'1',
            b'6',
            b'1',
            b'5',
        ],
    ) == Ok::<TermModel, Problem>(TermModel { negated: false, test: TestModel::Since(u64::MAX) }))
        by (compute);
    assert(spec_term(
        seq![
            b's',
            b'i',
            b'n',
            b'c',
            b'e',
            b':',
            b'1',
            b'8',
            b'4',
            b'4',
            b'6',
            b'7',
            b'4',
            b'4',
            b'0',
            b'7',
            b'3',
            b'7',
            b'0',
            b'9',
            b'5',
            b'5',
            b'1',
            b'6',
            b'1',
            b'6',
        ],
    ) == Err::<TermModel, Problem>(Problem::TooLarge)) by (compute);
}

/// LV-3, second statement: every term of the text is either in the query or
/// reported, never both; each report names its term's place and text and
/// the term's problem, in order; and every term of the query comes from a
/// term of the text.
pub proof fn lemma_lv3_each_term_kept_or_reported(text: Seq<u8>)
    ensures
        spec_query(text).len() + spec_malformed(text).len() == spec_words(text).len(),
        forall|j: int|
            0 <= j < spec_malformed(text).len() ==> 0 <= (#[trigger] spec_malformed(text)[j]).term
                < spec_words(text).len() && spec_malformed(text)[j].text == spec_words(
                text,
            )[spec_malformed(text)[j].term] && spec_term(
                spec_words(text)[spec_malformed(text)[j].term],
            ) == Err::<TermModel, Problem>(spec_malformed(text)[j].problem),
        forall|j: int, k: int|
            0 <= j < k < spec_malformed(text).len() ==> (#[trigger] spec_malformed(text)[j]).term
                < (#[trigger] spec_malformed(text)[k]).term,
        forall|i: int|
            0 <= i < spec_words(text).len() && (#[trigger] spec_term(spec_words(text)[i])) is Err
                ==> exists|j: int|
                0 <= j < spec_malformed(text).len() && (#[trigger] spec_malformed(text)[j]).term
                    == i,
        forall|t: TermModel| #[trigger]
            spec_query(text).contains(t) ==> exists|i: int|
                0 <= i < spec_words(text).len() && (#[trigger] spec_term(spec_words(text)[i]))
                    == Ok::<TermModel, Problem>(t),
{
    let ws = spec_words(text);
    lemma_lv3_of(ws, ws.len() as int);
}

/// LV-3, worked examples: `level:x y -` keeps the bare word `y` and
/// reports `level:x` and `-`; `x level:y z` keeps `x` and `z` and reports
/// `level:y` as term 1.
pub proof fn lemma_lv3_example()
    ensures
        spec_query(seq![b'l', b'e', b'v', b'e', b'l', b':', b'x', 0x20u8, b'y', 0x20u8, b'-'])
            == seq![TermModel { negated: false, test: TestModel::Word(seq![b'y']) }],
        spec_malformed(seq![b'l', b'e', b'v', b'e', b'l', b':', b'x', 0x20u8, b'y', 0x20u8, b'-'])
            == seq![
            MalformedModel {
                term: 0,
                text: seq![b'l', b'e', b'v', b'e', b'l', b':', b'x'],
                problem: Problem::UnknownLevel,
            },
            MalformedModel { term: 2, text: seq![b'-'], problem: Problem::LoneMinus },
        ],
        // `x level:y z` keeps both bare words around the malformed term.
        spec_query(seq![b'x', 0x20u8, b'l', b'e', b'v', b'e', b'l', b':', b'y', 0x20u8, b'z'])
            == seq![
            TermModel { negated: false, test: TestModel::Word(seq![b'x']) },
            TermModel { negated: false, test: TestModel::Word(seq![b'z']) },
        ],
        spec_malformed(seq![b'x', 0x20u8, b'l', b'e', b'v', b'e', b'l', b':', b'y', 0x20u8, b'z'])
            == seq![
            MalformedModel {
                term: 1,
                text: seq![b'l', b'e', b'v', b'e', b'l', b':', b'y'],
                problem: Problem::UnknownLevel,
            },
        ],
{
    assert(spec_query(seq![b'l', b'e', b'v', b'e', b'l', b':', b'x', 0x20u8, b'y', 0x20u8, b'-'])
        == seq![TermModel { negated: false, test: TestModel::Word(seq![b'y']) }]) by (compute);
    assert(spec_malformed(
        seq![b'l', b'e', b'v', b'e', b'l', b':', b'x', 0x20u8, b'y', 0x20u8, b'-'],
    ) == seq![
        MalformedModel {
            term: 0,
            text: seq![b'l', b'e', b'v', b'e', b'l', b':', b'x'],
            problem: Problem::UnknownLevel,
        },
        MalformedModel { term: 2, text: seq![b'-'], problem: Problem::LoneMinus },
    ]) by (compute);
    assert(spec_query(seq![b'x', 0x20u8, b'l', b'e', b'v', b'e', b'l', b':', b'y', 0x20u8, b'z'])
        == seq![
        TermModel { negated: false, test: TestModel::Word(seq![b'x']) },
        TermModel { negated: false, test: TestModel::Word(seq![b'z']) },
    ]) by (compute);
    assert(spec_malformed(
        seq![b'x', 0x20u8, b'l', b'e', b'v', b'e', b'l', b':', b'y', 0x20u8, b'z'],
    ) == seq![
        MalformedModel {
            term: 1,
            text: seq![b'l', b'e', b'v', b'e', b'l', b':', b'y'],
            problem: Problem::UnknownLevel,
        },
    ]) by (compute);
}

/// LV-4, second statement: a text whose terms are all malformed, or that has
/// none, keeps every record.
pub proof fn lemma_lv4_no_term_keeps_everything(text: Seq<u8>, s: Shape, now: u64)
    requires
        forall|i: int|
            0 <= i < spec_words(text).len() ==> (#[trigger] spec_term(spec_words(text)[i])) is Err,
    ensures
        spec_query(text).len() == 0,
        spec_keeps(spec_query(text), s, now),
{
    let ws = spec_words(text);
    lemma_lv3_of(ws, ws.len() as int);
    let q = spec_query(text);
    if q.len() > 0 {
        assert(q.contains(q[0]));
        let i = choose|i: int|
            0 <= i < ws.len() && (#[trigger] spec_term(ws[i])) == Ok::<TermModel, Problem>(q[0]);
        assert(spec_term(ws[i]) is Err);
    }
}

/// LV-5, second statement, level by level: `level:<l>` keeps exactly the
/// records at `l` or more severe.
pub proof fn lemma_lv5_level_keeps_at_or_above(s: Shape, now: u64)
    ensures
        spec_keeps(spec_only(TestModel::Level(Level::Error)), s, now) <==> s.level == Level::Error,
        spec_keeps(spec_only(TestModel::Level(Level::Warn)), s, now) <==> (s.level == Level::Error
            || s.level == Level::Warn),
        spec_keeps(spec_only(TestModel::Level(Level::Info)), s, now) <==> (s.level != Level::Debug
            && s.level != Level::Trace),
        spec_keeps(spec_only(TestModel::Level(Level::Debug)), s, now) <==> s.level != Level::Trace,
        spec_keeps(spec_only(TestModel::Level(Level::Trace)), s, now),
{
    lemma_only(TestModel::Level(Level::Error), s, now);
    lemma_only(TestModel::Level(Level::Warn), s, now);
    lemma_only(TestModel::Level(Level::Info), s, now);
    lemma_only(TestModel::Level(Level::Debug), s, now);
    lemma_only(TestModel::Level(Level::Trace), s, now);
}

/// LV-6, second statement: `name:<p>` and `target:<p>` keep exactly the
/// records whose name, or target, starts with `p`, letters of either case.
pub proof fn lemma_lv6_prefixes(s: Shape, now: u64, p: Seq<u8>)
    ensures
        spec_keeps(spec_only(TestModel::Name(p)), s, now) <==> spec_starts_letters(s.name@, p),
        spec_keeps(spec_only(TestModel::Target(p)), s, now) <==> spec_starts_letters(s.target@, p),
{
    lemma_only(TestModel::Name(p), s, now);
    lemma_only(TestModel::Target(p), s, now);
    lemma_starts(s.name@, p);
    lemma_starts(s.target@, p);
}

/// LV-6 and LV-10, worked examples on a record named `ab.cd` with the target
/// `x::y`.
pub proof fn lemma_lv6_lv10_examples(s: Shape, now: u64)
    requires
        s.name@ == seq![b'a', b'b', b'.', b'c', b'd'],
        s.target@ == seq![b'x', b':', b':', b'y'],
    ensures
        spec_keeps(spec_only(TestModel::Name(seq![b'A', b'B'])), s, now),
        !spec_keeps(spec_only(TestModel::Name(seq![b'b'])), s, now),
        !spec_keeps(spec_only(TestModel::Name(seq![b'a', b'b', b'.', b'c', b'd', b'e'])), s, now),
        spec_keeps(spec_only(TestModel::Target(seq![b'X', b':', b':'])), s, now),
        !spec_keeps(spec_only(TestModel::Target(seq![b'y'])), s, now),
        spec_keeps(spec_only(TestModel::Word(seq![b'B', b'.', b'C'])), s, now),
        spec_keeps(spec_only(TestModel::Word(seq![b':', b'y'])), s, now),
        !spec_keeps(spec_only(TestModel::Word(seq![b'a', b'x'])), s, now),
        !spec_keeps(spec_only(TestModel::Word(seq![b'd', b'x'])), s, now),
        !spec_keeps(spec_only(TestModel::Word(seq![b'a', b'd'])), s, now),
{
    lemma_only(TestModel::Name(seq![b'A', b'B']), s, now);
    assert(spec_starts_folded(seq![b'a', b'b', b'.', b'c', b'd'], seq![b'A', b'B'])) by (compute);
    lemma_only(TestModel::Name(seq![b'b']), s, now);
    assert(!spec_starts_folded(seq![b'a', b'b', b'.', b'c', b'd'], seq![b'b'])) by (compute);
    lemma_only(TestModel::Name(seq![b'a', b'b', b'.', b'c', b'd', b'e']), s, now);
    assert(!spec_starts_folded(
        seq![b'a', b'b', b'.', b'c', b'd'],
        seq![b'a', b'b', b'.', b'c', b'd', b'e'],
    )) by (compute);
    lemma_only(TestModel::Target(seq![b'X', b':', b':']), s, now);
    assert(spec_starts_folded(seq![b'x', b':', b':', b'y'], seq![b'X', b':', b':'])) by (compute);
    lemma_only(TestModel::Target(seq![b'y']), s, now);
    assert(!spec_starts_folded(seq![b'x', b':', b':', b'y'], seq![b'y'])) by (compute);
    lemma_only(TestModel::Word(seq![b'B', b'.', b'C']), s, now);
    lemma_contains_found(s.name@, seq![b'B', b'.', b'C']);
    assert(spec_found_from(seq![b'a', b'b', b'.', b'c', b'd'], seq![b'B', b'.', b'C'], 0))
        by (compute);
    lemma_only(TestModel::Word(seq![b':', b'y']), s, now);
    lemma_contains_found(s.target@, seq![b':', b'y']);
    assert(spec_found_from(seq![b'x', b':', b':', b'y'], seq![b':', b'y'], 0)) by (compute);
    lemma_only(TestModel::Word(seq![b'a', b'x']), s, now);
    lemma_contains_found(s.name@, seq![b'a', b'x']);
    lemma_contains_found(s.target@, seq![b'a', b'x']);
    assert(!spec_found_from(seq![b'a', b'b', b'.', b'c', b'd'], seq![b'a', b'x'], 0)) by (compute);
    assert(!spec_found_from(seq![b'x', b':', b':', b'y'], seq![b'a', b'x'], 0)) by (compute);
    lemma_only(TestModel::Word(seq![b'd', b'x']), s, now);
    lemma_contains_found(s.name@, seq![b'd', b'x']);
    lemma_contains_found(s.target@, seq![b'd', b'x']);
    assert(!spec_found_from(seq![b'a', b'b', b'.', b'c', b'd'], seq![b'd', b'x'], 0)) by (compute);
    assert(!spec_found_from(seq![b'x', b':', b':', b'y'], seq![b'd', b'x'], 0)) by (compute);
    lemma_only(TestModel::Word(seq![b'a', b'd']), s, now);
    lemma_contains_found(s.name@, seq![b'a', b'd']);
    lemma_contains_found(s.target@, seq![b'a', b'd']);
    assert(!spec_found_from(seq![b'a', b'b', b'.', b'c', b'd'], seq![b'a', b'd'], 0)) by (compute);
    assert(!spec_found_from(seq![b'x', b':', b':', b'y'], seq![b'a', b'd'], 0)) by (compute);
}

/// LV-7, second statement: `acct:<t>` keeps exactly the records in an
/// account whose `acct-id` (an account that starts with `acct-`) starts
/// with `t` when `t` starts with `acct-`, and with `acct-` and `t`
/// otherwise, letters of either case; `acct:none` keeps exactly the
/// records with no `acct-id`.
pub proof fn lemma_lv7_accounts(s: Shape, now: u64, t: Seq<u8>)
    ensures
        spec_keeps(spec_only(TestModel::Account(t)), s, now) <==> (s.account matches Some(a)
            && spec_starts_letters(a@, seq![b'a', b'c', b'c', b't', b'-'])
            && if spec_starts_letters(t, seq![b'a', b'c', b'c', b't', b'-']) {
            spec_starts_letters(a@, t)
        } else {
            spec_starts_letters(a@, seq![b'a', b'c', b'c', b't', b'-'] + t)
        }),
        spec_keeps(spec_only(TestModel::NoAccount), s, now) <==> !(s.account matches Some(a)
            && spec_starts_letters(a@, seq![b'a', b'c', b'c', b't', b'-'])),
{
    lemma_only(TestModel::Account(t), s, now);
    lemma_only(TestModel::NoAccount, s, now);
    let dash = seq![b'a', b'c', b'c', b't', b'-'];
    assert(spec_acct_dash() == dash);
    lemma_starts(t, dash);
    if let Some(a) = s.account {
        lemma_starts(a@, dash);
        lemma_starts(a@, t);
        lemma_starts(a@, dash + t);
    }
}

/// LV-7, worked examples: a record in the account `acct-3F2a`, one in no
/// account, and one whose `acct` value is no `acct-id`. A tag that every
/// `acct-id` starts with matches none of them.
pub proof fn lemma_lv7_examples(inside: Shape, outside: Shape, stranger: Shape, now: u64)
    requires
        inside.account matches Some(a) && a@ == seq![
            b'a',
            b'c',
            b'c',
            b't',
            b'-',
            b'3',
            b'F',
            b'2',
            b'a',
        ],
        outside.account is None,
        stranger.account matches Some(a) && a@ == seq![b'x', b'y', b'-', b'3', b'f'],
    ensures
        spec_keeps(spec_only(TestModel::Account(seq![b'3', b'f', b'2', b'a'])), inside, now),
        spec_keeps(
            spec_only(TestModel::Account(seq![b'A', b'C', b'C', b'T', b'-', b'3', b'f'])),
            inside,
            now,
        ),
        spec_keeps(spec_only(TestModel::Account(seq![b'a', b'c', b'c', b't', b'-'])), inside, now),
        !spec_keeps(spec_only(TestModel::Account(seq![b'a'])), inside, now),
        !spec_keeps(spec_only(TestModel::Account(seq![b'a', b'c', b'c'])), inside, now),
        !spec_keeps(spec_only(TestModel::Account(seq![b'2', b'a'])), inside, now),
        !spec_keeps(spec_only(TestModel::NoAccount), inside, now),
        !spec_keeps(spec_only(TestModel::Account(seq![b'3', b'f'])), outside, now),
        spec_keeps(spec_only(TestModel::NoAccount), outside, now),
        spec_keeps(
            seq![TermModel { negated: true, test: TestModel::Account(seq![b'3', b'f']) }],
            outside,
            now,
        ),
        !spec_keeps(spec_only(TestModel::Account(seq![b'x'])), stranger, now),
        !spec_keeps(spec_only(TestModel::Account(seq![b'3', b'f'])), stranger, now),
        spec_keeps(spec_only(TestModel::NoAccount), stranger, now),
{
    assert(spec_starts_folded(
        seq![b'a', b'c', b'c', b't', b'-', b'3', b'F', b'2', b'a'],
        spec_acct_dash(),
    )) by (compute);
    assert(!spec_starts_folded(seq![b'x', b'y', b'-', b'3', b'f'], spec_acct_dash())) by (compute);
    assert(spec_has_tag(
        seq![b'a', b'c', b'c', b't', b'-', b'3', b'F', b'2', b'a'],
        seq![b'3', b'f', b'2', b'a'],
    )) by (compute);
    assert(spec_has_tag(
        seq![b'a', b'c', b'c', b't', b'-', b'3', b'F', b'2', b'a'],
        seq![b'A', b'C', b'C', b'T', b'-', b'3', b'f'],
    )) by (compute);
    assert(spec_has_tag(
        seq![b'a', b'c', b'c', b't', b'-', b'3', b'F', b'2', b'a'],
        seq![b'a', b'c', b'c', b't', b'-'],
    )) by (compute);
    assert(!spec_has_tag(seq![b'a', b'c', b'c', b't', b'-', b'3', b'F', b'2', b'a'], seq![b'a']))
        by (compute);
    assert(!spec_has_tag(
        seq![b'a', b'c', b'c', b't', b'-', b'3', b'F', b'2', b'a'],
        seq![b'a', b'c', b'c'],
    )) by (compute);
    assert(!spec_has_tag(
        seq![b'a', b'c', b'c', b't', b'-', b'3', b'F', b'2', b'a'],
        seq![b'2', b'a'],
    )) by (compute);
    lemma_only(TestModel::Account(seq![b'3', b'f', b'2', b'a']), inside, now);
    lemma_only(TestModel::Account(seq![b'A', b'C', b'C', b'T', b'-', b'3', b'f']), inside, now);
    lemma_only(TestModel::Account(seq![b'a', b'c', b'c', b't', b'-']), inside, now);
    lemma_only(TestModel::Account(seq![b'a']), inside, now);
    lemma_only(TestModel::Account(seq![b'a', b'c', b'c']), inside, now);
    lemma_only(TestModel::Account(seq![b'2', b'a']), inside, now);
    lemma_only(TestModel::NoAccount, inside, now);
    lemma_only(TestModel::Account(seq![b'3', b'f']), outside, now);
    lemma_only(TestModel::NoAccount, outside, now);
    lemma_keeps_one(
        TermModel { negated: true, test: TestModel::Account(seq![b'3', b'f']) },
        outside,
        now,
    );
    lemma_only(TestModel::Account(seq![b'x']), stranger, now);
    lemma_only(TestModel::Account(seq![b'3', b'f']), stranger, now);
    lemma_only(TestModel::NoAccount, stranger, now);
}

/// LV-8, worked examples: a record of time 1000 and sequence number 5, the
/// clock at 6000 or behind the record; and a record at the end of time,
/// which no age overflows.
pub proof fn lemma_lv8_examples(s: Shape, last: Shape)
    requires
        s.time_ms == 1000,
        s.seq == 5,
        last.time_ms == u64::MAX,
    ensures
        spec_keeps(spec_only(TestModel::Age(5000)), s, 6000),
        !spec_keeps(spec_only(TestModel::Age(4999)), s, 6000),
        spec_keeps(spec_only(TestModel::Age(0)), s, 500),
        spec_keeps(spec_only(TestModel::Age(u64::MAX)), last, u64::MAX),
        spec_keeps(spec_only(TestModel::Age(0)), last, u64::MAX),
        spec_keeps(spec_only(TestModel::Since(4)), s, 6000),
        !spec_keeps(spec_only(TestModel::Since(5)), s, 6000),
{
    lemma_only(TestModel::Age(5000), s, 6000);
    lemma_only(TestModel::Age(4999), s, 6000);
    lemma_only(TestModel::Age(0), s, 500);
    lemma_only(TestModel::Age(u64::MAX), last, u64::MAX);
    lemma_only(TestModel::Age(0), last, u64::MAX);
    lemma_only(TestModel::Since(4), s, 6000);
    lemma_only(TestModel::Since(5), s, 6000);
}

/// LV-8, second statement in values: `age:` keeps a record exactly when it
/// is no older than the age, and `since:` exactly when it comes later.
pub proof fn lemma_lv8_age_and_since(s: Shape, now: u64, ms: u64, n: u64)
    ensures
        spec_keeps(spec_only(TestModel::Age(ms)), s, now) <==> now - s.time_ms <= ms,
        spec_keeps(spec_only(TestModel::Since(n)), s, now) <==> n < s.seq,
{
    lemma_only(TestModel::Age(ms), s, now);
    lemma_only(TestModel::Since(n), s, now);
}

/// LV-9, worked examples: a record with the span field `acct` and the field
/// `Error`. Names are compared exactly, case included, and whole.
pub proof fn lemma_lv9_examples(s: Shape, now: u64)
    requires
        s.span_fields@.len() == 1,
        s.span_fields@[0]@ == seq![b'a', b'c', b'c', b't'],
        s.fields@.len() == 1,
        s.fields@[0]@ == seq![b'E', b'r', b'r', b'o', b'r'],
    ensures
        spec_keeps(spec_only(TestModel::Has(seq![b'a', b'c', b'c', b't'])), s, now),
        spec_keeps(spec_only(TestModel::Has(seq![b'E', b'r', b'r', b'o', b'r'])), s, now),
        !spec_keeps(spec_only(TestModel::Has(seq![b'e', b'r', b'r', b'o', b'r'])), s, now),
        !spec_keeps(spec_only(TestModel::Has(seq![b'E', b'r', b'r'])), s, now),
{
    lemma_only(TestModel::Has(seq![b'a', b'c', b'c', b't']), s, now);
    lemma_only(TestModel::Has(seq![b'E', b'r', b'r', b'o', b'r']), s, now);
    lemma_only(TestModel::Has(seq![b'e', b'r', b'r', b'o', b'r']), s, now);
    lemma_only(TestModel::Has(seq![b'E', b'r', b'r']), s, now);
    assert(s.span_fields@[0]@ == seq![b'a', b'c', b'c', b't']);
    assert(s.fields@[0]@ == seq![b'E', b'r', b'r', b'o', b'r']);
    assert(s.span_fields@[0]@.len() == 4);
    assert(s.fields@[0]@.len() == 5);
    assert(seq![b'E', b'r', b'r'].len() == 3);
    assert(seq![b'E', b'r', b'r', b'o', b'r'][0] != seq![b'e', b'r', b'r', b'o', b'r'][0]);
}

/// LV-10, second statement: a bare word keeps exactly the records where it
/// stands, byte by byte and letters of either case, at some place of the
/// event name or of the target.
pub proof fn lemma_lv10_a_word_by_bytes(s: Shape, now: u64, w: Seq<u8>)
    ensures
        spec_keeps(spec_only(TestModel::Word(w)), s, now) <==> (spec_occurs_letters(s.name@, w)
            || spec_occurs_letters(s.target@, w)),
{
    lemma_only(TestModel::Word(w), s, now);
    lemma_contains_letters(s.name@, w);
    lemma_contains_letters(s.target@, w);
}

/// LV-11, second statement in literal cases: the empty query keeps every
/// record; one term keeps by its test, or by its test's failing when
/// negated; two keyed terms of one key keep when either holds; two terms of
/// different keys, or two bare words, or a key and a bare word, when both
/// hold.
pub proof fn lemma_lv11_combinations(a: TermModel, b: TermModel, s: Shape, now: u64)
    ensures
        spec_keeps(Seq::empty(), s, now),
        spec_keeps(seq![a], s, now) <==> (spec_test(a.test, s, now) != a.negated),
        !a.negated && !b.negated && spec_group(a.test) is Some && spec_group(a.test) == spec_group(
            b.test,
        ) ==> (spec_keeps(seq![a, b], s, now) <==> (spec_test(a.test, s, now) || spec_test(
            b.test,
            s,
            now,
        ))),
        !a.negated && !b.negated && (spec_group(a.test) is None || spec_group(a.test) != spec_group(
            b.test,
        )) ==> (spec_keeps(seq![a, b], s, now) <==> (spec_test(a.test, s, now) && spec_test(
            b.test,
            s,
            now,
        ))),
        !a.negated && b.negated ==> (spec_keeps(seq![a, b], s, now) <==> (spec_test(a.test, s, now)
            && !spec_test(b.test, s, now))),
{
    lemma_keeps_one(a, s, now);
    lemma_keeps_two(seq![a, b], a, b, s, now);
}

/// LV-11, second statement written out by key, apart from `spec_group`: two
/// terms of one key keep when either holds, `acct:none` with a tag
/// included; two bare words, and two terms of different keys or a key and a
/// bare word, when both hold.
pub proof fn lemma_lv11_groups_written_out(
    s: Shape,
    now: u64,
    l: Level,
    m: Level,
    p: Seq<u8>,
    p2: Seq<u8>,
    r: Seq<u8>,
    r2: Seq<u8>,
    t: Seq<u8>,
    t2: Seq<u8>,
    ms: u64,
    ms2: u64,
    n: u64,
    n2: u64,
    f: Seq<u8>,
    f2: Seq<u8>,
    w: Seq<u8>,
    w2: Seq<u8>,
)
    ensures
// Two terms of one key: either.

        spec_keeps(spec_both(TestModel::Level(l), TestModel::Level(m)), s, now) <==> (spec_test(
            TestModel::Level(l),
            s,
            now,
        ) || spec_test(TestModel::Level(m), s, now)),
        spec_keeps(spec_both(TestModel::Name(p), TestModel::Name(p2)), s, now) <==> (spec_test(
            TestModel::Name(p),
            s,
            now,
        ) || spec_test(TestModel::Name(p2), s, now)),
        spec_keeps(spec_both(TestModel::Target(r), TestModel::Target(r2)), s, now) <==> (spec_test(
            TestModel::Target(r),
            s,
            now,
        ) || spec_test(TestModel::Target(r2), s, now)),
        spec_keeps(spec_both(TestModel::Account(t), TestModel::Account(t2)), s, now) <==> (
        spec_test(TestModel::Account(t), s, now) || spec_test(TestModel::Account(t2), s, now)),
        spec_keeps(spec_both(TestModel::Age(ms), TestModel::Age(ms2)), s, now) <==> (spec_test(
            TestModel::Age(ms),
            s,
            now,
        ) || spec_test(TestModel::Age(ms2), s, now)),
        spec_keeps(spec_both(TestModel::Since(n), TestModel::Since(n2)), s, now) <==> (spec_test(
            TestModel::Since(n),
            s,
            now,
        ) || spec_test(TestModel::Since(n2), s, now)),
        spec_keeps(spec_both(TestModel::Has(f), TestModel::Has(f2)), s, now) <==> (spec_test(
            TestModel::Has(f),
            s,
            now,
        ) || spec_test(TestModel::Has(f2), s, now)),
        spec_keeps(spec_both(TestModel::Account(t), TestModel::NoAccount), s, now) <==> (spec_test(
            TestModel::Account(t),
            s,
            now,
        ) || spec_test(TestModel::NoAccount, s, now)),
        // Two bare words: both.
        spec_keeps(spec_both(TestModel::Word(w), TestModel::Word(w2)), s, now) <==> (spec_test(
            TestModel::Word(w),
            s,
            now,
        ) && spec_test(TestModel::Word(w2), s, now)),
        // Two terms of different keys, or a key and a bare word: both.
        spec_keeps(spec_both(TestModel::Level(l), TestModel::Name(p)), s, now) <==> (spec_test(
            TestModel::Level(l),
            s,
            now,
        ) && spec_test(TestModel::Name(p), s, now)),
        spec_keeps(spec_both(TestModel::Level(l), TestModel::Target(r)), s, now) <==> (spec_test(
            TestModel::Level(l),
            s,
            now,
        ) && spec_test(TestModel::Target(r), s, now)),
        spec_keeps(spec_both(TestModel::Level(l), TestModel::Account(t)), s, now) <==> (spec_test(
            TestModel::Level(l),
            s,
            now,
        ) && spec_test(TestModel::Account(t), s, now)),
        spec_keeps(spec_both(TestModel::Level(l), TestModel::Age(ms)), s, now) <==> (spec_test(
            TestModel::Level(l),
            s,
            now,
        ) && spec_test(TestModel::Age(ms), s, now)),
        spec_keeps(spec_both(TestModel::Level(l), TestModel::Since(n)), s, now) <==> (spec_test(
            TestModel::Level(l),
            s,
            now,
        ) && spec_test(TestModel::Since(n), s, now)),
        spec_keeps(spec_both(TestModel::Level(l), TestModel::Has(f)), s, now) <==> (spec_test(
            TestModel::Level(l),
            s,
            now,
        ) && spec_test(TestModel::Has(f), s, now)),
        spec_keeps(spec_both(TestModel::Level(l), TestModel::Word(w)), s, now) <==> (spec_test(
            TestModel::Level(l),
            s,
            now,
        ) && spec_test(TestModel::Word(w), s, now)),
        spec_keeps(spec_both(TestModel::Name(p), TestModel::Target(r)), s, now) <==> (spec_test(
            TestModel::Name(p),
            s,
            now,
        ) && spec_test(TestModel::Target(r), s, now)),
        spec_keeps(spec_both(TestModel::Name(p), TestModel::Account(t)), s, now) <==> (spec_test(
            TestModel::Name(p),
            s,
            now,
        ) && spec_test(TestModel::Account(t), s, now)),
        spec_keeps(spec_both(TestModel::Name(p), TestModel::Age(ms)), s, now) <==> (spec_test(
            TestModel::Name(p),
            s,
            now,
        ) && spec_test(TestModel::Age(ms), s, now)),
        spec_keeps(spec_both(TestModel::Name(p), TestModel::Since(n)), s, now) <==> (spec_test(
            TestModel::Name(p),
            s,
            now,
        ) && spec_test(TestModel::Since(n), s, now)),
        spec_keeps(spec_both(TestModel::Name(p), TestModel::Has(f)), s, now) <==> (spec_test(
            TestModel::Name(p),
            s,
            now,
        ) && spec_test(TestModel::Has(f), s, now)),
        spec_keeps(spec_both(TestModel::Name(p), TestModel::Word(w)), s, now) <==> (spec_test(
            TestModel::Name(p),
            s,
            now,
        ) && spec_test(TestModel::Word(w), s, now)),
        spec_keeps(spec_both(TestModel::Target(r), TestModel::Account(t)), s, now) <==> (spec_test(
            TestModel::Target(r),
            s,
            now,
        ) && spec_test(TestModel::Account(t), s, now)),
        spec_keeps(spec_both(TestModel::Target(r), TestModel::Age(ms)), s, now) <==> (spec_test(
            TestModel::Target(r),
            s,
            now,
        ) && spec_test(TestModel::Age(ms), s, now)),
        spec_keeps(spec_both(TestModel::Target(r), TestModel::Since(n)), s, now) <==> (spec_test(
            TestModel::Target(r),
            s,
            now,
        ) && spec_test(TestModel::Since(n), s, now)),
        spec_keeps(spec_both(TestModel::Target(r), TestModel::Has(f)), s, now) <==> (spec_test(
            TestModel::Target(r),
            s,
            now,
        ) && spec_test(TestModel::Has(f), s, now)),
        spec_keeps(spec_both(TestModel::Target(r), TestModel::Word(w)), s, now) <==> (spec_test(
            TestModel::Target(r),
            s,
            now,
        ) && spec_test(TestModel::Word(w), s, now)),
        spec_keeps(spec_both(TestModel::Account(t), TestModel::Age(ms)), s, now) <==> (spec_test(
            TestModel::Account(t),
            s,
            now,
        ) && spec_test(TestModel::Age(ms), s, now)),
        spec_keeps(spec_both(TestModel::Account(t), TestModel::Since(n)), s, now) <==> (spec_test(
            TestModel::Account(t),
            s,
            now,
        ) && spec_test(TestModel::Since(n), s, now)),
        spec_keeps(spec_both(TestModel::Account(t), TestModel::Has(f)), s, now) <==> (spec_test(
            TestModel::Account(t),
            s,
            now,
        ) && spec_test(TestModel::Has(f), s, now)),
        spec_keeps(spec_both(TestModel::Account(t), TestModel::Word(w)), s, now) <==> (spec_test(
            TestModel::Account(t),
            s,
            now,
        ) && spec_test(TestModel::Word(w), s, now)),
        spec_keeps(spec_both(TestModel::Age(ms), TestModel::Since(n)), s, now) <==> (spec_test(
            TestModel::Age(ms),
            s,
            now,
        ) && spec_test(TestModel::Since(n), s, now)),
        spec_keeps(spec_both(TestModel::Age(ms), TestModel::Has(f)), s, now) <==> (spec_test(
            TestModel::Age(ms),
            s,
            now,
        ) && spec_test(TestModel::Has(f), s, now)),
        spec_keeps(spec_both(TestModel::Age(ms), TestModel::Word(w)), s, now) <==> (spec_test(
            TestModel::Age(ms),
            s,
            now,
        ) && spec_test(TestModel::Word(w), s, now)),
        spec_keeps(spec_both(TestModel::Since(n), TestModel::Has(f)), s, now) <==> (spec_test(
            TestModel::Since(n),
            s,
            now,
        ) && spec_test(TestModel::Has(f), s, now)),
        spec_keeps(spec_both(TestModel::Since(n), TestModel::Word(w)), s, now) <==> (spec_test(
            TestModel::Since(n),
            s,
            now,
        ) && spec_test(TestModel::Word(w), s, now)),
        spec_keeps(spec_both(TestModel::Has(f), TestModel::Word(w)), s, now) <==> (spec_test(
            TestModel::Has(f),
            s,
            now,
        ) && spec_test(TestModel::Word(w), s, now)),
        spec_keeps(spec_both(TestModel::NoAccount, TestModel::Has(f)), s, now) <==> (spec_test(
            TestModel::NoAccount,
            s,
            now,
        ) && spec_test(TestModel::Has(f), s, now)),
{
}

/// LV-11, second statement as a relation: the order of the terms, and a
/// term repeated, do not matter.
pub proof fn lemma_lv11_order_does_not_matter(
    q: Seq<TermModel>,
    r: Seq<TermModel>,
    s: Shape,
    now: u64,
)
    requires
        forall|t: TermModel| (#[trigger] q.contains(t)) <==> r.contains(t),
    ensures
        spec_keeps(q, s, now) == spec_keeps(r, s, now),
{
    lemma_keeps_same_items(q, r, s, now);
    lemma_keeps_same_items(r, q, s, now);
}

/// LV-11, second statement as a relation: a term that is not negated, put
/// anywhere in a query, narrows it by its test when it is a bare word or its
/// key is new to the query, and never narrows it when it is a keyed term
/// whose key is there already.
pub proof fn lemma_lv11_a_positive_term(q: Seq<TermModel>, t: TermModel, i: int, s: Shape, now: u64)
    requires
        !t.negated,
        0 <= i <= q.len(),
    ensures
        (spec_group(t.test) is None || forall|j: int|
            0 <= j < q.len() && !(#[trigger] q[j]).negated ==> spec_group(q[j].test) != spec_group(
                t.test,
            )) ==> (spec_keeps(q.insert(i, t), s, now) <==> (spec_keeps(q, s, now) && spec_test(
            t.test,
            s,
            now,
        ))),
        (spec_group(t.test) is Some && exists|j: int|
            0 <= j < q.len() && !(#[trigger] q[j]).negated && spec_group(q[j].test) == spec_group(
                t.test,
            )) ==> (spec_keeps(q, s, now) ==> spec_keeps(q.insert(i, t), s, now)),
{
    let p = q.push(t);
    lemma_insert_items(q, t, i);
    lemma_keeps_same_items(q.insert(i, t), p, s, now);
    lemma_keeps_same_items(p, q.insert(i, t), s, now);
    lemma_keeps_by_terms(q, s, now);
    lemma_keeps_by_terms(p, s, now);
    assert(p[q.len() as int] == t);
    assert forall|k: int| 0 <= k < q.len() implies #[trigger] p[k] == q[k] by {}
    assert forall|g: Key| #[trigger]
        spec_group_holds(p, g, s, now) == (spec_group_holds(q, g, s, now) || (spec_group(t.test)
            == Some(g) && spec_test(t.test, s, now))) by {
        lemma_group_holds_push(q, t, g, s, now);
    }
    if spec_group(t.test) is None || forall|j: int|
        0 <= j < q.len() && !(#[trigger] q[j]).negated ==> spec_group(q[j].test) != spec_group(
            t.test,
        ) {
        if let Some(g) = spec_group(t.test) {
            if spec_group_holds(q, g, s, now) {
                let j = choose|j: int|
                    0 <= j < q.len() && !(#[trigger] q[j]).negated && spec_group(q[j].test) == Some(
                        g,
                    ) && spec_test(q[j].test, s, now);
                assert(spec_group(q[j].test) != spec_group(t.test));
            }
        }
        assert forall|k: int| 0 <= k < q.len() implies spec_holds_in(p, #[trigger] q[k], s, now)
            == spec_holds_in(q, q[k], s, now) by {}
        if spec_keeps(p, s, now) {
            assert(spec_holds_in(p, p[q.len() as int], s, now));
            assert forall|k: int| 0 <= k < q.len() implies spec_holds_in(
                q,
                #[trigger] q[k],
                s,
                now,
            ) by {
                assert(spec_holds_in(p, p[k], s, now));
            }
        }
        if spec_keeps(q, s, now) && spec_test(t.test, s, now) {
            assert forall|k: int| 0 <= k < p.len() implies spec_holds_in(
                p,
                #[trigger] p[k],
                s,
                now,
            ) by {
                if k < q.len() {
                    assert(spec_holds_in(q, q[k], s, now));
                }
            }
        }
    }
    if spec_group(t.test) is Some && exists|j: int|
        0 <= j < q.len() && !(#[trigger] q[j]).negated && spec_group(q[j].test) == spec_group(
            t.test,
        ) {
        if spec_keeps(q, s, now) {
            let j = choose|j: int|
                0 <= j < q.len() && !(#[trigger] q[j]).negated && spec_group(q[j].test)
                    == spec_group(t.test);
            assert(spec_holds_in(q, q[j], s, now));
            assert forall|k: int| 0 <= k < p.len() implies spec_holds_in(
                p,
                #[trigger] p[k],
                s,
                now,
            ) by {
                if k < q.len() {
                    assert(spec_holds_in(q, q[k], s, now));
                }
            }
        }
    }
}

/// LV-12: a negated term, put anywhere in any query, never widens it: the
/// query keeps exactly the records it kept before for which the term's test
/// fails.
pub proof fn lemma_lv12_a_negated_term_never_widens(
    q: Seq<TermModel>,
    t: TermModel,
    i: int,
    s: Shape,
    now: u64,
)
    requires
        t.negated,
        0 <= i <= q.len(),
    ensures
        spec_keeps(q.insert(i, t), s, now) ==> spec_keeps(q, s, now),
        spec_keeps(q.insert(i, t), s, now) <==> (spec_keeps(q, s, now) && !spec_test(
            t.test,
            s,
            now,
        )),
{
    let p = q.push(t);
    lemma_insert_items(q, t, i);
    lemma_keeps_same_items(q.insert(i, t), p, s, now);
    lemma_keeps_same_items(p, q.insert(i, t), s, now);
    lemma_keeps_by_terms(q, s, now);
    lemma_keeps_by_terms(p, s, now);
    assert(p[q.len() as int] == t);
    assert forall|k: int| 0 <= k < q.len() implies #[trigger] p[k] == q[k] by {}
    assert forall|g: Key| #[trigger]
        spec_group_holds(p, g, s, now) == spec_group_holds(q, g, s, now) by {
        lemma_group_holds_push(q, t, g, s, now);
    }
    assert forall|k: int| 0 <= k < q.len() implies spec_holds_in(p, #[trigger] q[k], s, now)
        == spec_holds_in(q, q[k], s, now) by {}
    if spec_keeps(p, s, now) {
        assert(spec_holds_in(p, p[q.len() as int], s, now));
        assert forall|k: int| 0 <= k < q.len() implies spec_holds_in(
            q,
            #[trigger] q[k],
            s,
            now,
        ) by {
            assert(spec_holds_in(p, p[k], s, now));
        }
    }
    if spec_keeps(q, s, now) && !spec_test(t.test, s, now) {
        assert forall|k: int| 0 <= k < p.len() implies spec_holds_in(
            p,
            #[trigger] p[k],
            s,
            now,
        ) by {
            if k < q.len() {
                assert(spec_holds_in(q, q[k], s, now));
            }
        }
    }
}

/// LV-13: the account is read only by `acct:` terms. Two records of one
/// shape but their accounts are kept alike by every query without one.
pub proof fn lemma_lv13_the_account_only_through_acct(
    q: Seq<TermModel>,
    s: Shape,
    other: Shape,
    now: u64,
)
    requires
        s.seq == other.seq,
        s.time_ms == other.time_ms,
        s.level == other.level,
        s.target@ == other.target@,
        s.name@ == other.name@,
        s.span_fields@.map_values(|f: Vec<u8>| f@) == other.span_fields@.map_values(
            |f: Vec<u8>| f@,
        ),
        s.fields@.map_values(|f: Vec<u8>| f@) == other.fields@.map_values(|f: Vec<u8>| f@),
        forall|i: int| 0 <= i < q.len() ==> spec_group((#[trigger] q[i]).test) != Some(Key::Acct),
    ensures
        spec_keeps(q, s, now) == spec_keeps(q, other, now),
{
    assert forall|x: TestModel| spec_group(x) != Some(Key::Acct) implies #[trigger] spec_test(
        x,
        s,
        now,
    ) == spec_test(x, other, now) by {
        if let TestModel::Has(f) = x {
            lemma_named_same(s.span_fields@, other.span_fields@, f);
            lemma_named_same(s.fields@, other.fields@, f);
        }
    }
    assert forall|g: Key| #[trigger]
        spec_group_holds(q, g, s, now) == spec_group_holds(q, g, other, now) by {
        if spec_group_holds(q, g, s, now) {
            let j = choose|j: int|
                0 <= j < q.len() && !(#[trigger] q[j]).negated && spec_group(q[j].test) == Some(g)
                    && spec_test(q[j].test, s, now);
            assert(spec_test(q[j].test, other, now));
        }
        if spec_group_holds(q, g, other, now) {
            let j = choose|j: int|
                0 <= j < q.len() && !(#[trigger] q[j]).negated && spec_group(q[j].test) == Some(g)
                    && spec_test(q[j].test, other, now);
            assert(spec_test(q[j].test, s, now));
        }
    }
    assert forall|k: int| 0 <= k < q.len() implies spec_holds_in(q, #[trigger] q[k], s, now)
        == spec_holds_in(q, q[k], other, now) by {
        assert(spec_test(q[k].test, s, now) == spec_test(q[k].test, other, now));
    }
    lemma_keeps_by_terms(q, s, now);
    lemma_keeps_by_terms(q, other, now);
}

/// LV-13 and LV-10: a bare word reads the event name and the target, and
/// nothing else of the record.
pub proof fn lemma_lv13_a_word_reads_name_and_target(
    w: Seq<u8>,
    s: Shape,
    other: Shape,
    now: u64,
    then: u64,
)
    requires
        s.target@ == other.target@,
        s.name@ == other.name@,
    ensures
        spec_keeps(spec_only(TestModel::Word(w)), s, now) == spec_keeps(
            spec_only(TestModel::Word(w)),
            other,
            then,
        ),
{
}

/// LV-14, second statement as a relation: setting the level twice is
/// setting it once, to the second level.
pub proof fn lemma_lv14_the_second_level_replaces_the_first(
    text: Seq<u8>,
    first: Level,
    second: Level,
)
    ensures
        spec_with_level(spec_with_level(text, first), second) == spec_with_level(text, second),
{
    let ws = spec_words(text);
    let kept = spec_without(ws, Key::Level);
    lemma_level_word(first);
    lemma_edit_query(text, Key::Level, spec_level_word(first));
    lemma_without_push_drops(kept, spec_level_word(first), Key::Level);
    lemma_without_twice(ws, Key::Level);
}

/// LV-14, worked examples: `level:x a` set to `error` is `a level:error`,
/// and the empty text set to each level is that level's one term.
pub proof fn lemma_lv14_example()
    ensures
        spec_with_level(seq![b'l', b'e', b'v', b'e', b'l', b':', b'x', 0x20u8, b'a'], Level::Error)
            == seq![b'a', 0x20u8, b'l', b'e', b'v', b'e', b'l', b':', b'e', b'r', b'r', b'o', b'r'],
        spec_with_level(Seq::empty(), Level::Error) == seq![
            b'l',
            b'e',
            b'v',
            b'e',
            b'l',
            b':',
            b'e',
            b'r',
            b'r',
            b'o',
            b'r',
        ],
        spec_with_level(Seq::empty(), Level::Warn) == seq![
            b'l',
            b'e',
            b'v',
            b'e',
            b'l',
            b':',
            b'w',
            b'a',
            b'r',
            b'n',
        ],
        spec_with_level(Seq::empty(), Level::Info) == seq![
            b'l',
            b'e',
            b'v',
            b'e',
            b'l',
            b':',
            b'i',
            b'n',
            b'f',
            b'o',
        ],
        spec_with_level(Seq::empty(), Level::Debug) == seq![
            b'l',
            b'e',
            b'v',
            b'e',
            b'l',
            b':',
            b'd',
            b'e',
            b'b',
            b'u',
            b'g',
        ],
        spec_with_level(Seq::empty(), Level::Trace) == seq![
            b'l',
            b'e',
            b'v',
            b'e',
            b'l',
            b':',
            b't',
            b'r',
            b'a',
            b'c',
            b'e',
        ],
{
    assert(spec_with_level(
        seq![b'l', b'e', b'v', b'e', b'l', b':', b'x', 0x20u8, b'a'],
        Level::Error,
    ) == seq![b'a', 0x20u8, b'l', b'e', b'v', b'e', b'l', b':', b'e', b'r', b'r', b'o', b'r'])
        by (compute);
    assert(spec_with_level(Seq::empty(), Level::Error) == seq![
        b'l',
        b'e',
        b'v',
        b'e',
        b'l',
        b':',
        b'e',
        b'r',
        b'r',
        b'o',
        b'r',
    ]) by (compute);
    assert(spec_with_level(Seq::empty(), Level::Warn) == seq![
        b'l',
        b'e',
        b'v',
        b'e',
        b'l',
        b':',
        b'w',
        b'a',
        b'r',
        b'n',
    ]) by (compute);
    assert(spec_with_level(Seq::empty(), Level::Info) == seq![
        b'l',
        b'e',
        b'v',
        b'e',
        b'l',
        b':',
        b'i',
        b'n',
        b'f',
        b'o',
    ]) by (compute);
    assert(spec_with_level(Seq::empty(), Level::Debug) == seq![
        b'l',
        b'e',
        b'v',
        b'e',
        b'l',
        b':',
        b'd',
        b'e',
        b'b',
        b'u',
        b'g',
    ]) by (compute);
    assert(spec_with_level(Seq::empty(), Level::Trace) == seq![
        b'l',
        b'e',
        b'v',
        b'e',
        b'l',
        b':',
        b't',
        b'r',
        b'a',
        b'c',
        b'e',
    ]) by (compute);
}

/// LV-15, second statement as a relation: setting the account twice is
/// setting it once, to the second tag.
pub proof fn lemma_lv15_the_second_account_replaces_the_first(
    text: Seq<u8>,
    first: Seq<u8>,
    second: Seq<u8>,
)
    requires
        first.len() > 0,
        forall|k: int| 0 <= k < first.len() ==> !spec_is_space(#[trigger] first[k]),
    ensures
        spec_with_account(spec_with_account(text, first), second) == spec_with_account(
            text,
            second,
        ),
{
    let ws = spec_words(text);
    let kept = spec_without(ws, Key::Acct);
    let word = spec_key_word(Key::Acct) + seq![b':'] + first;
    lemma_acct_word(first);
    lemma_edit_query(text, Key::Acct, word);
    lemma_without_push_drops(kept, word, Key::Acct);
    lemma_without_twice(ws, Key::Acct);
}

/// LV-15, worked example: `-acct:b acct:c` set to `3f` is `-acct:b acct:3f`;
/// the negated term stays.
pub proof fn lemma_lv15_example()
    ensures
        spec_with_account(
            seq![
                b'-',
                b'a',
                b'c',
                b'c',
                b't',
                b':',
                b'b',
                0x20u8,
                b'a',
                b'c',
                b'c',
                b't',
                b':',
                b'c',
            ],
            seq![b'3', b'f'],
        ) == seq![
            b'-',
            b'a',
            b'c',
            b'c',
            b't',
            b':',
            b'b',
            0x20u8,
            b'a',
            b'c',
            b'c',
            b't',
            b':',
            b'3',
            b'f',
        ],
{
    assert(spec_with_account(
        seq![b'-', b'a', b'c', b'c', b't', b':', b'b', 0x20u8, b'a', b'c', b'c', b't', b':', b'c'],
        seq![b'3', b'f'],
    ) == seq![
        b'-',
        b'a',
        b'c',
        b'c',
        b't',
        b':',
        b'b',
        0x20u8,
        b'a',
        b'c',
        b'c',
        b't',
        b':',
        b'3',
        b'f',
    ]) by (compute);
}

// Private lemmas of the proofs.
/// One step of `spec_words`: what a byte appended to a text does to its
/// terms.
proof fn lemma_words_step(text: Seq<u8>, b: u8)
    ensures
        spec_words(text.push(b)) == if spec_is_space(b) {
            spec_words(text)
        } else if text.len() >= 1 && !spec_is_space(text.last()) && spec_words(text).len() > 0 {
            spec_words(text).update(spec_words(text).len() - 1, spec_words(text).last().push(b))
        } else {
            spec_words(text).push(seq![b])
        },
{
    let t = text.push(b);
    assert(t.drop_last() =~= text);
    assert(t.last() == b);
    if t.len() >= 2 {
        assert(t[t.len() - 2] == text.last());
    }
}

/// A run stays a run when a byte that does not touch it is appended.
proof fn lemma_run_kept(t: Seq<u8>, b: u8, w: Seq<u8>, at: int)
    requires
        spec_run_at(t, w, at),
        at + w.len() < t.len() || spec_is_space(b),
    ensures
        spec_run_at(t.push(b), w, at),
{
    let text = t.push(b);
    assert(text.subrange(at, at + w.len()) =~= t.subrange(at, at + w.len()));
    if at > 0 {
        assert(text[at - 1] == t[at - 1]);
    }
    if at + w.len() < t.len() {
        assert(text[at + w.len()] == t[at + w.len()]);
    } else {
        assert(text[at + w.len()] == b);
    }
}

/// The run that ends a text grows by the byte appended to it.
proof fn lemma_run_extended(t: Seq<u8>, b: u8, w: Seq<u8>, at: int)
    requires
        spec_run_at(t, w, at),
        at + w.len() == t.len(),
    ensures
        spec_run_at(t.push(b), w.push(b), at),
{
    let text = t.push(b);
    assert forall|k: int| 0 <= k < w.len() + 1 implies text.subrange(at, at + w.len() + 1)[k]
        == w.push(b)[k] by {
        if k < w.len() {
            assert(t.subrange(at, at + w.len())[k] == w[k]);
        }
    }
    assert(text.subrange(at, at + w.len() + 1) =~= w.push(b));
    if at > 0 {
        assert(text[at - 1] == t[at - 1]);
    }
}

/// `spec_runs` after a whitespace byte.
proof fn lemma_runs_space(t: Seq<u8>, b: u8, w0: Seq<Seq<u8>>, s0: Seq<int>)
    requires
        spec_runs(t, w0, s0),
        spec_is_space(b),
    ensures
        spec_runs(t.push(b), w0, s0),
{
    assert forall|i: int| 0 <= i < s0.len() implies spec_run_at(
        t.push(b),
        w0[i],
        #[trigger] s0[i],
    ) by {
        lemma_run_kept(t, b, w0[i], s0[i]);
    }
    assert(t.push(b).last() == b);
}

/// `spec_runs` after a byte that extends the last term.
proof fn lemma_runs_extend(t: Seq<u8>, b: u8, w0: Seq<Seq<u8>>, s0: Seq<int>)
    requires
        spec_runs(t, w0, s0),
        !spec_is_space(b),
        t.len() >= 1,
        !spec_is_space(t.last()),
        w0.len() > 0,
    ensures
        spec_runs(t.push(b), w0.update(w0.len() - 1, w0.last().push(b)), s0),
{
    let text = t.push(b);
    let last = w0.len() - 1;
    let w = w0.update(last, w0.last().push(b));
    assert(s0[last] + w0[last].len() == t.len());
    assert forall|i: int| 0 <= i < s0.len() implies spec_run_at(text, w[i], #[trigger] s0[i]) by {
        if i < last {
            assert(spec_run_at(t, w0[i + 1], s0[i + 1]));
            assert(s0[i] + w0[i].len() < s0[i + 1]);
            lemma_run_kept(t, b, w0[i], s0[i]);
        } else {
            lemma_run_extended(t, b, w0[i], s0[i]);
        }
    }
    assert forall|i: int| 0 <= i < w.len() implies spec_good_word(#[trigger] w[i]) by {
        assert(spec_good_word(w0[i]));
        if i == last {
            assert forall|k: int| 0 <= k < w[i].len() implies !spec_is_space(
                #[trigger] w[i][k],
            ) by {
                if k < w0[i].len() {
                    assert(w[i][k] == w0[i][k]);
                }
            }
        }
    }
    assert forall|i: int| #![trigger s0[i]] 0 <= i < s0.len() - 1 implies s0[i] + w[i].len() < s0[i
        + 1] by {
        assert(w[i] == w0[i]);
    }
    assert(text.last() == b);
    assert(w.last() == w0[last].push(b));
}

/// The last run of a text that ends in whitespace ends before the text does.
proof fn lemma_last_run_ended(t: Seq<u8>, w0: Seq<Seq<u8>>, s0: Seq<int>)
    requires
        spec_runs(t, w0, s0),
        s0.len() > 0,
        t.len() > 0 ==> spec_is_space(t.last()),
    ensures
        t.len() > 0,
        s0.last() + w0.last().len() < t.len(),
{
    let at = s0[s0.len() - 1];
    let w = w0[s0.len() - 1];
    assert(spec_run_at(t, w, at));
    assert(spec_good_word(w));
    if at + w.len() == t.len() {
        assert(t.subrange(at, at + w.len())[w.len() - 1] == t[t.len() - 1]);
        assert(w[w.len() - 1] == t.last());
    }
}

/// A byte appended after whitespace, or to nothing, is a run of its own.
proof fn lemma_run_new(t: Seq<u8>, b: u8)
    requires
        t.len() > 0 ==> spec_is_space(t.last()),
    ensures
        spec_run_at(t.push(b), seq![b], t.len() as int),
{
    let text = t.push(b);
    assert(text.subrange(t.len() as int, (t.len() + 1) as int) =~= seq![b]);
    if t.len() > 0 {
        assert(text[t.len() - 1] == t.last());
    }
}

/// Whether the term at `i` ends before the next one begins.
spec fn spec_apart(ws: Seq<Seq<u8>>, starts: Seq<int>, i: int) -> bool {
    starts[i] + ws[i].len() < starts[i + 1]
}

/// What `spec_runs` says of one term.
proof fn lemma_runs_at(t: Seq<u8>, w0: Seq<Seq<u8>>, s0: Seq<int>, i: int)
    requires
        spec_runs(t, w0, s0),
        0 <= i < s0.len(),
    ensures
        spec_run_at(t, w0[i], s0[i]),
        spec_good_word(w0[i]),
        s0[i] + w0[i].len() <= t.len(),
        i < s0.len() - 1 ==> spec_apart(w0, s0, i) && s0[i + 1] <= t.len(),
{
    if i < s0.len() - 1 {
        assert(spec_run_at(t, w0[i + 1], s0[i + 1]));
    }
}

/// `spec_runs` after a byte that starts a new term. `spec_runs` stays hidden
/// until its parts are proved: its clause on neighbouring terms leads from
/// each place to the next without end.
proof fn lemma_runs_new(t: Seq<u8>, b: u8, w0: Seq<Seq<u8>>, s0: Seq<int>)
    requires
        spec_runs(t, w0, s0),
        !spec_is_space(b),
        !(t.len() >= 1 && !spec_is_space(t.last()) && w0.len() > 0),
    ensures
        spec_runs(t.push(b), w0.push(seq![b]), s0.push(t.len() as int)),
{
    hide(spec_runs);
    hide(spec_run_at);
    hide(spec_good_word);
    let text = t.push(b);
    let n = s0.len();
    let w = w0.push(seq![b]);
    let s = s0.push(t.len() as int);
    assert(w0.len() == n && (t.len() > 0 && n == 0 ==> spec_is_space(t.last()))) by {
        reveal(spec_runs);
    }
    if n > 0 {
        lemma_runs_at(t, w0, s0, 0);
        assert(t.len() > 0) by {
            reveal(spec_run_at);
            reveal(spec_good_word);
        }
        lemma_last_run_ended(t, w0, s0);
    }
    lemma_run_new(t, b);
    assert(spec_good_word(seq![b])) by {
        reveal(spec_good_word);
    }
    assert forall|i: int| 0 <= i < n + 1 implies spec_run_at(text, w[i], #[trigger] s[i])
        && spec_good_word(w[i]) && (i < n ==> spec_apart(w, s, i)) by {
        if i < n {
            lemma_runs_at(t, w0, s0, i);
            lemma_run_kept(t, b, w0[i], s0[i]);
        }
    }
    assert(spec_runs(text, w, s)) by {
        lemma_runs_of(text, w, s);
    }
}

/// `spec_runs` from its parts, for a text whose last term ends it.
proof fn lemma_runs_of(text: Seq<u8>, ws: Seq<Seq<u8>>, starts: Seq<int>)
    requires
        starts.len() == ws.len(),
        starts.len() > 0,
        forall|i: int|
            0 <= i < starts.len() ==> spec_run_at(text, ws[i], #[trigger] starts[i])
                && spec_good_word(ws[i]) && (i < starts.len() - 1 ==> spec_apart(ws, starts, i)),
        starts.last() + ws.last().len() == text.len(),
    ensures
        spec_runs(text, ws, starts),
{
    assert forall|i: int| 0 <= i < ws.len() implies spec_good_word(#[trigger] ws[i]) by {
        assert(spec_run_at(text, ws[i], starts[i]));
    }
}

/// Where each term of a text stands in it.
proof fn lemma_runs(text: Seq<u8>) -> (starts: Seq<int>)
    ensures
        spec_runs(text, spec_words(text), starts),
    decreases text.len(),
{
    if text.len() == 0 {
        assert(spec_words(text) == Seq::<Seq<u8>>::empty());
        Seq::empty()
    } else {
        let t = text.drop_last();
        let b = text.last();
        assert(t.push(b) =~= text);
        let s0 = lemma_runs(t);
        lemma_words_step(t, b);
        let w0 = spec_words(t);
        if spec_is_space(b) {
            lemma_runs_space(t, b, w0, s0);
            s0
        } else if t.len() >= 1 && !spec_is_space(t.last()) && w0.len() > 0 {
            lemma_runs_extend(t, b, w0, s0);
            s0
        } else {
            lemma_runs_new(t, b, w0, s0);
            s0.push(t.len() as int)
        }
    }
}

/// The terms of a text are not empty and hold no whitespace.
proof fn lemma_words_good(text: Seq<u8>)
    ensures
        spec_good_words(spec_words(text)),
{
    lemma_runs(text);
}

/// `spec_flat` of a list with one more term.
proof fn lemma_flat_push(ws: Seq<Seq<u8>>, w: Seq<u8>)
    ensures
        spec_flat(ws.push(w)) == spec_flat(ws) + w,
    decreases ws.len(),
{
    if ws.len() == 0 {
        assert(ws.push(w).drop_first() =~= Seq::<Seq<u8>>::empty());
        assert(ws.push(w)[0] == w);
        assert(spec_flat(Seq::<Seq<u8>>::empty()) == Seq::<u8>::empty());
        assert(w + Seq::<u8>::empty() =~= w);
        assert(Seq::<u8>::empty() + w =~= w);
    } else {
        assert(ws.push(w)[0] == ws[0]);
        assert(ws.push(w).drop_first() =~= ws.drop_first().push(w));
        lemma_flat_push(ws.drop_first(), w);
        assert(ws[0] + (spec_flat(ws.drop_first()) + w) =~= (ws[0] + spec_flat(ws.drop_first()))
            + w);
    }
}

/// `spec_unspaced` of a text with one more byte.
proof fn lemma_unspaced_push(text: Seq<u8>, b: u8)
    ensures
        spec_unspaced(text.push(b)) == spec_unspaced(text) + (if spec_is_space(b) {
            Seq::<u8>::empty()
        } else {
            seq![b]
        }),
    decreases text.len(),
{
    let tp = text.push(b);
    if text.len() == 0 {
        assert(tp.drop_first() =~= Seq::<u8>::empty());
        assert(tp[0] == b);
        assert(spec_unspaced(Seq::<u8>::empty()) == Seq::<u8>::empty());
        assert(Seq::<u8>::empty() + Seq::<u8>::empty() =~= Seq::<u8>::empty());
        assert(seq![b] + Seq::<u8>::empty() =~= seq![b]);
        assert(Seq::<u8>::empty() + seq![b] =~= seq![b]);
    } else {
        assert(tp[0] == text[0]);
        assert(tp.drop_first() =~= text.drop_first().push(b));
        lemma_unspaced_push(text.drop_first(), b);
        let tail = if spec_is_space(b) {
            Seq::<u8>::empty()
        } else {
            seq![b]
        };
        assert(seq![text[0]] + (spec_unspaced(text.drop_first()) + tail) =~= (seq![text[0]]
            + spec_unspaced(text.drop_first())) + tail);
    }
}

/// The terms of a text, written one after the other, are its bytes that
/// are not whitespace.
proof fn lemma_flat_unspaced(text: Seq<u8>)
    ensures
        spec_flat(spec_words(text)) == spec_unspaced(text),
    decreases text.len(),
{
    if text.len() == 0 {
        assert(spec_words(text) == Seq::<Seq<u8>>::empty());
        assert(spec_flat(Seq::<Seq<u8>>::empty()) == Seq::<u8>::empty());
    } else {
        let t = text.drop_last();
        let b = text.last();
        assert(t.push(b) =~= text);
        lemma_flat_unspaced(t);
        lemma_words_step(t, b);
        lemma_unspaced_push(t, b);
        let w0 = spec_words(t);
        if spec_is_space(b) {
            assert(spec_unspaced(t) + Seq::<u8>::empty() =~= spec_unspaced(t));
        } else if t.len() >= 1 && !spec_is_space(t.last()) && w0.len() > 0 {
            let l = w0.last();
            let a = w0.drop_last();
            assert(a.push(l) =~= w0);
            assert(w0.update(w0.len() - 1, l.push(b)) =~= a.push(l.push(b)));
            lemma_flat_push(a, l);
            lemma_flat_push(a, l.push(b));
            assert(spec_flat(a) + l.push(b) =~= (spec_flat(a) + l) + seq![b]);
        } else {
            lemma_flat_push(w0, seq![b]);
        }
    }
}

/// A term appended after whitespace, a byte at a time.
proof fn lemma_words_append_prefix(x: Seq<u8>, w: Seq<u8>, k: int)
    requires
        spec_good_word(w),
        x.len() == 0 || spec_is_space(x.last()),
        1 <= k <= w.len(),
    ensures
        spec_words(x + w.take(k)) == spec_words(x).push(w.take(k)),
    decreases k,
{
    if k == 1 {
        assert(x + w.take(1) =~= x.push(w[0]));
        lemma_words_step(x, w[0]);
        assert(w.take(1) =~= seq![w[0]]);
    } else {
        lemma_words_append_prefix(x, w, k - 1);
        let t = x + w.take(k - 1);
        assert(x + w.take(k) =~= t.push(w[k - 1]));
        lemma_words_step(t, w[k - 1]);
        assert(t.last() == w[k - 2]);
        assert(w.take(k - 1).push(w[k - 1]) =~= w.take(k));
        assert(spec_words(x).push(w.take(k - 1)).update(
            spec_words(x).len() as int,
            w.take(k - 1).push(w[k - 1]),
        ) =~= spec_words(x).push(w.take(k)));
    }
}

/// Terms the split could make, joined, split back into themselves.
proof fn lemma_join_back(words: Seq<Seq<u8>>)
    requires
        spec_good_words(words),
    ensures
        spec_words(spec_join(words)) == words,
    decreases words.len(),
{
    if words.len() == 0 {
        assert(spec_words(Seq::<u8>::empty()) == Seq::<Seq<u8>>::empty());
    } else if words.len() == 1 {
        let w = words[0];
        assert(spec_good_word(w));
        assert(Seq::<u8>::empty() + w.take(w.len() as int) =~= w);
        lemma_words_append_prefix(Seq::<u8>::empty(), w, w.len() as int);
        assert(spec_words(Seq::<u8>::empty()) == Seq::<Seq<u8>>::empty());
        assert(w.take(w.len() as int) =~= w);
        assert(Seq::<Seq<u8>>::empty().push(w) =~= words);
    } else {
        let a = words.drop_last();
        let l = words.last();
        assert forall|i: int| 0 <= i < a.len() implies spec_good_word(#[trigger] a[i]) by {
            assert(a[i] == words[i]);
        }
        lemma_join_back(a);
        let x = spec_join(a) + seq![0x20u8];
        assert(spec_join(a).push(0x20u8) =~= x);
        lemma_words_step(spec_join(a), 0x20u8);
        assert(x.last() == 0x20u8);
        assert(spec_good_word(l));
        lemma_words_append_prefix(x, l, l.len() as int);
        assert(l.take(l.len() as int) =~= l);
        assert(a.push(l) =~= words);
    }
}

/// `spec_join` of a list with one more term.
proof fn lemma_join_push(ws: Seq<Seq<u8>>, w: Seq<u8>)
    ensures
        spec_join(ws.push(w)) == if ws.len() == 0 {
            w
        } else {
            spec_join(ws) + seq![0x20u8] + w
        },
{
    assert(ws.push(w).drop_last() =~= ws);
    assert(ws.push(w).last() == w);
    if ws.len() == 0 {
        assert(ws.push(w)[0] == w);
    }
}

/// A text of whitespace only has no term.
proof fn lemma_all_space_no_words(text: Seq<u8>)
    requires
        forall|k: int| 0 <= k < text.len() ==> spec_is_space(#[trigger] text[k]),
    ensures
        spec_words(text).len() == 0,
    decreases text.len(),
{
    if text.len() > 0 {
        let t = text.drop_last();
        assert(t.push(text.last()) =~= text);
        assert forall|k: int| 0 <= k < t.len() implies spec_is_space(#[trigger] t[k]) by {
            assert(t[k] == text[k]);
        }
        lemma_all_space_no_words(t);
        lemma_words_step(t, text.last());
    }
}

/// What `spec_first_colon` finds.
proof fn lemma_first_colon(s: Seq<u8>)
    ensures
        0 <= spec_first_colon(s) <= s.len(),
        spec_first_colon(s) < s.len() ==> s[spec_first_colon(s)] == b':',
        forall|k: int| 0 <= k < spec_first_colon(s) ==> s[k] != b':',
    decreases s.len(),
{
    if s.len() > 0 && s[0] != b':' {
        let d = s.drop_first();
        lemma_first_colon(d);
        if spec_first_colon(d) < d.len() {
            assert(s[1 + spec_first_colon(d)] == d[spec_first_colon(d)]);
        }
        assert forall|k: int| 0 <= k < spec_first_colon(s) implies s[k] != b':' by {
            if k > 0 {
                assert(s[k] == d[k - 1]);
            }
        }
    }
}

/// The first `:` after a prefix without one.
proof fn lemma_first_colon_prefix(pre: Seq<u8>, rest: Seq<u8>)
    requires
        forall|k: int| 0 <= k < pre.len() ==> pre[k] != b':',
    ensures
        spec_first_colon(pre + rest) == pre.len() + spec_first_colon(rest),
    decreases pre.len(),
{
    if pre.len() == 0 {
        assert(pre + rest =~= rest);
    } else {
        let d = pre.drop_first();
        assert((pre + rest)[0] == pre[0]);
        assert((pre + rest).drop_first() =~= d + rest);
        assert forall|k: int| 0 <= k < d.len() implies d[k] != b':' by {
            assert(d[k] == pre[k + 1]);
        }
        lemma_first_colon_prefix(d, rest);
    }
}

/// `spec_spaceless` is `spec_no_space`.
proof fn lemma_spaceless(w: Seq<u8>)
    requires
        spec_spaceless(w),
    ensures
        spec_no_space(w),
    decreases w.len(),
{
    if w.len() > 0 {
        lemma_spaceless(w.drop_last());
        assert forall|k: int| 0 <= k < w.len() implies !spec_is_space(#[trigger] w[k]) by {
            if k < w.len() - 1 {
                assert(w.drop_last()[k] == w[k]);
            }
        }
    }
}

/// `spec_colonless` holds no `:`.
proof fn lemma_colonless(w: Seq<u8>)
    requires
        spec_colonless(w),
    ensures
        forall|k: int| 0 <= k < w.len() ==> w[k] != b':',
    decreases w.len(),
{
    if w.len() > 0 {
        lemma_colonless(w.drop_last());
        assert forall|k: int| 0 <= k < w.len() implies w[k] != b':' by {
            if k < w.len() - 1 {
                assert(w.drop_last()[k] == w[k]);
            }
        }
    }
}

/// A product by a factor of at least one is no smaller.
proof fn lemma_mul_grows(x: nat, u: nat)
    requires
        u >= 1,
    ensures
        x * u >= x,
{
    assert(x * u >= x) by (nonlinear_arith)
        requires
            u >= 1,
    ;
}

/// `spec_query_of` reads only the first `n` terms.
proof fn lemma_of_agree(a: Seq<Seq<u8>>, b: Seq<Seq<u8>>, n: int)
    requires
        0 <= n <= a.len(),
        n <= b.len(),
        forall|i: int| 0 <= i < n ==> #[trigger] a[i] == b[i],
    ensures
        spec_query_of(a, n) == spec_query_of(b, n),
    decreases n,
{
    if n > 0 {
        lemma_of_agree(a, b, n - 1);
        assert(a[n - 1] == b[n - 1]);
    }
}

/// The query of a list of terms with one more.
proof fn lemma_query_all_push(ws: Seq<Seq<u8>>, w: Seq<u8>)
    ensures
        spec_query_of(ws.push(w), (ws.len() + 1) as int) == match spec_term(w) {
            Ok(t) => spec_query_of(ws, ws.len() as int).push(t),
            Err(_) => spec_query_of(ws, ws.len() as int),
        },
{
    assert forall|i: int| 0 <= i < ws.len() implies #[trigger] ws.push(w)[i] == ws[i] by {}
    lemma_of_agree(ws.push(w), ws, ws.len() as int);
    assert(ws.push(w)[ws.len() as int] == w);
}

/// A well-formed term is a positive term of key `key` exactly when its
/// parse is not negated and of group `key`.
proof fn lemma_term_key(w: Seq<u8>, key: Key)
    ensures
        spec_term(w) matches Ok(t) ==> ((spec_positive_key(w) == Some(key)) <==> (!t.negated
            && spec_group(t.test) == Some(key))),
{
    if let Ok(t) = spec_term(w) {
        assert(t.negated == spec_negated(w));
        if !spec_negated(w) {
            assert(spec_proper(w) == w);
            if let Some((k, v)) = spec_split_key(w) {
                assert(spec_value(k, v) == Ok::<TestModel, Problem>(t.test));
                match k {
                    Key::Age => {
                        assert(spec_age(v) == Ok::<TestModel, Problem>(t.test));
                    },
                    Key::Since => {
                        assert(spec_since(v) == Ok::<TestModel, Problem>(t.test));
                    },
                    _ => {},
                }
                assert(spec_group(t.test) == Some(k));
            }
        }
    }
}

/// Taking out a key's positive terms before or after the parse is the same.
proof fn lemma_query_without(ws: Seq<Seq<u8>>, key: Key)
    ensures
        spec_query_of(spec_without(ws, key), spec_without(ws, key).len() as int)
            == spec_drop_positive(spec_query_of(ws, ws.len() as int), key),
    decreases ws.len(),
{
    if ws.len() == 0 {
        assert(spec_without(ws, key) == Seq::<Seq<u8>>::empty());
        assert(spec_query_of(ws, 0) == Seq::<TermModel>::empty());
        assert(spec_query_of(Seq::<Seq<u8>>::empty(), 0) == Seq::<TermModel>::empty());
    } else {
        let a = ws.drop_last();
        let w = ws.last();
        assert(a.push(w) =~= ws);
        lemma_query_without(a, key);
        lemma_query_all_push(a, w);
        lemma_term_key(w, key);
        let ka = spec_without(a, key);
        let qa = spec_query_of(a, a.len() as int);
        if spec_positive_key(w) != Some(key) {
            lemma_query_all_push(ka, w);
        }
        if let Ok(t) = spec_term(w) {
            assert(qa.push(t).drop_last() =~= qa);
            assert(qa.push(t).last() == t);
        }
    }
}

/// Taking terms out keeps every term one the split could make.
proof fn lemma_without_good(ws: Seq<Seq<u8>>, key: Key)
    requires
        spec_good_words(ws),
    ensures
        spec_good_words(spec_without(ws, key)),
    decreases ws.len(),
{
    if ws.len() > 0 {
        let a = ws.drop_last();
        assert forall|i: int| 0 <= i < a.len() implies spec_good_word(#[trigger] a[i]) by {
            assert(a[i] == ws[i]);
        }
        lemma_without_good(a, key);
        let ka = spec_without(a, key);
        assert(spec_good_word(ws.last()));
        assert forall|i: int| 0 <= i < ka.push(ws.last()).len() implies spec_good_word(
            #[trigger] ka.push(ws.last())[i],
        ) by {
            if i < ka.len() {
                assert(ka.push(ws.last())[i] == ka[i]);
            }
        }
    }
}

/// A positive term of the key is taken out.
proof fn lemma_without_push_drops(ws: Seq<Seq<u8>>, w: Seq<u8>, key: Key)
    requires
        spec_positive_key(w) == Some(key),
    ensures
        spec_without(ws.push(w), key) == spec_without(ws, key),
{
    assert(ws.push(w).drop_last() =~= ws);
    assert(ws.push(w).last() == w);
}

/// Taking a key's positive terms out twice is taking them out once.
proof fn lemma_without_twice(ws: Seq<Seq<u8>>, key: Key)
    ensures
        spec_without(spec_without(ws, key), key) == spec_without(ws, key),
    decreases ws.len(),
{
    if ws.len() > 0 {
        let a = ws.drop_last();
        let w = ws.last();
        lemma_without_twice(a, key);
        let ka = spec_without(a, key);
        if spec_positive_key(w) != Some(key) {
            assert(ka.push(w).drop_last() =~= ka);
            assert(ka.push(w).last() == w);
        }
    } else {
        assert(spec_without(ws, key) == Seq::<Seq<u8>>::empty());
    }
}

/// What an edit's text splits into, and its query.
proof fn lemma_edit_query(text: Seq<u8>, key: Key, w: Seq<u8>)
    requires
        spec_good_word(w),
    ensures
        spec_words(spec_join(spec_without(spec_words(text), key).push(w))) == spec_without(
            spec_words(text),
            key,
        ).push(w),
        spec_query(spec_join(spec_without(spec_words(text), key).push(w))) == match spec_term(w) {
            Ok(t) => spec_drop_positive(spec_query(text), key).push(t),
            Err(_) => spec_drop_positive(spec_query(text), key),
        },
{
    let ws = spec_words(text);
    let kept = spec_without(ws, key);
    let all = kept.push(w);
    lemma_words_good(text);
    lemma_without_good(ws, key);
    assert forall|i: int| 0 <= i < all.len() implies spec_good_word(#[trigger] all[i]) by {
        if i < kept.len() {
            assert(all[i] == kept[i]);
        }
    }
    lemma_join_back(all);
    lemma_query_all_push(kept, w);
    lemma_query_without(ws, key);
}

/// The term `level:<l>`.
proof fn lemma_level_word(level: Level)
    ensures
        spec_good_word(spec_level_word(level)),
        spec_positive_key(spec_level_word(level)) == Some(Key::Level),
        spec_term(spec_level_word(level)) == Ok::<TermModel, Problem>(
            TermModel { negated: false, test: TestModel::Level(level) },
        ),
{
    match level {
        Level::Error => {
            assert(spec_spaceless(spec_level_word(Level::Error))) by (compute);
            assert(spec_positive_key(spec_level_word(Level::Error)) == Some(Key::Level))
                by (compute);
            assert(spec_term(spec_level_word(Level::Error)) == Ok::<TermModel, Problem>(
                TermModel { negated: false, test: TestModel::Level(Level::Error) },
            )) by (compute);
        },
        Level::Warn => {
            assert(spec_spaceless(spec_level_word(Level::Warn))) by (compute);
            assert(spec_positive_key(spec_level_word(Level::Warn)) == Some(Key::Level))
                by (compute);
            assert(spec_term(spec_level_word(Level::Warn)) == Ok::<TermModel, Problem>(
                TermModel { negated: false, test: TestModel::Level(Level::Warn) },
            )) by (compute);
        },
        Level::Info => {
            assert(spec_spaceless(spec_level_word(Level::Info))) by (compute);
            assert(spec_positive_key(spec_level_word(Level::Info)) == Some(Key::Level))
                by (compute);
            assert(spec_term(spec_level_word(Level::Info)) == Ok::<TermModel, Problem>(
                TermModel { negated: false, test: TestModel::Level(Level::Info) },
            )) by (compute);
        },
        Level::Debug => {
            assert(spec_spaceless(spec_level_word(Level::Debug))) by (compute);
            assert(spec_positive_key(spec_level_word(Level::Debug)) == Some(Key::Level))
                by (compute);
            assert(spec_term(spec_level_word(Level::Debug)) == Ok::<TermModel, Problem>(
                TermModel { negated: false, test: TestModel::Level(Level::Debug) },
            )) by (compute);
        },
        Level::Trace => {
            assert(spec_spaceless(spec_level_word(Level::Trace))) by (compute);
            assert(spec_positive_key(spec_level_word(Level::Trace)) == Some(Key::Level))
                by (compute);
            assert(spec_term(spec_level_word(Level::Trace)) == Ok::<TermModel, Problem>(
                TermModel { negated: false, test: TestModel::Level(Level::Trace) },
            )) by (compute);
        },
    }
    lemma_spaceless(spec_level_word(level));
    assert(spec_level_word(level).len() > 0);
}

/// The term `acct:<tag>` for a tag that is one term.
proof fn lemma_acct_word(tag: Seq<u8>)
    requires
        spec_good_word(tag),
    ensures
        spec_good_word(spec_key_word(Key::Acct) + seq![b':'] + tag),
        spec_positive_key(spec_key_word(Key::Acct) + seq![b':'] + tag) == Some(Key::Acct),
        spec_term(spec_key_word(Key::Acct) + seq![b':'] + tag) == Ok::<TermModel, Problem>(
            TermModel {
                negated: false,
                test: if spec_folded(tag) == spec_none_word() {
                    TestModel::NoAccount
                } else {
                    TestModel::Account(tag)
                },
            },
        ),
{
    assert(spec_colonless(spec_key_word(Key::Acct))) by (compute);
    assert(spec_spaceless(spec_key_word(Key::Acct))) by (compute);
    assert(spec_key_named(spec_key_word(Key::Acct)) == Some(Key::Acct)) by (compute);
    let a = spec_key_word(Key::Acct);
    let rest = seq![b':'] + tag;
    let w = a + seq![b':'] + tag;
    lemma_colonless(a);
    lemma_spaceless(a);
    assert(a.len() == 4);
    assert(a[0] == b'a');
    assert(w =~= a + rest);
    lemma_first_colon_prefix(a, rest);
    assert(rest[0] == b':');
    assert(spec_first_colon(rest) == 0);
    assert(spec_first_colon(w) == 4);
    assert(w.subrange(0, 4) =~= a);
    assert(w.subrange(5, w.len() as int) =~= tag);
    assert(w[0] == b'a');
    assert(!spec_negated(w));
    assert(spec_proper(w) == w);
    assert(spec_split_key(w) == Some((Key::Acct, tag)));
    assert forall|k: int| 0 <= k < w.len() implies !spec_is_space(#[trigger] w[k]) by {
        if k < 4 {
            assert(w[k] == a[k]);
        } else if k == 4 {
            assert(w[k] == b':');
        } else {
            assert(w[k] == tag[k - 5]);
        }
    }
}

/// Two bytes fold to one small letter exactly when they are the same
/// letter or byte.
proof fn lemma_same_letter(a: u8, b: u8)
    ensures
        (spec_lower(a) == spec_lower(b)) <==> spec_same_letter(a, b),
{
}

/// `spec_starts_folded` is `spec_starts_letters`.
proof fn lemma_starts(s: Seq<u8>, p: Seq<u8>)
    ensures
        spec_starts_folded(s, p) <==> spec_starts_letters(s, p),
{
    if p.len() <= s.len() {
        let a = spec_folded(s.subrange(0, p.len() as int));
        let b = spec_folded(p);
        if a == b {
            assert forall|k: int| 0 <= k < p.len() implies spec_same_letter(
                s[k],
                #[trigger] p[k],
            ) by {
                assert(a[k] == b[k]);
                lemma_same_letter(s[k], p[k]);
            }
        }
        if spec_starts_letters(s, p) {
            assert forall|k: int| 0 <= k < p.len() implies a[k] == b[k] by {
                lemma_same_letter(s[k], p[k]);
            }
            assert(a =~= b);
        }
    }
}

/// `spec_found_from` finds an occurrence at `at` or later.
proof fn lemma_found_from(s: Seq<u8>, w: Seq<u8>, at: int)
    requires
        0 <= at,
    ensures
        spec_found_from(s, w, at) <==> exists|a: int|
            at <= a && a + w.len() <= s.len() && (#[trigger] spec_folded(
                s.subrange(a, a + w.len()),
            )) == spec_folded(w),
    decreases s.len() + 1 - at,
{
    if at + w.len() <= s.len() {
        lemma_found_from(s, w, at + 1);
        if exists|a: int|
            at <= a && a + w.len() <= s.len() && (#[trigger] spec_folded(
                s.subrange(a, a + w.len()),
            )) == spec_folded(w) {
            let a = choose|a: int|
                at <= a && a + w.len() <= s.len() && (#[trigger] spec_folded(
                    s.subrange(a, a + w.len()),
                )) == spec_folded(w);
            if a > at {
                assert(at + 1 <= a);
            }
        }
    }
}

/// `spec_contains_folded` as the recursion `compute` decides.
proof fn lemma_contains_found(s: Seq<u8>, w: Seq<u8>)
    ensures
        spec_contains_folded(s, w) == spec_found_from(s, w, 0),
{
    lemma_found_from(s, w, 0);
}

/// `spec_contains_folded` is `spec_occurs_letters`.
proof fn lemma_contains_letters(s: Seq<u8>, w: Seq<u8>)
    ensures
        spec_contains_folded(s, w) <==> spec_occurs_letters(s, w),
{
    if spec_contains_folded(s, w) {
        let at = choose|at: int|
            0 <= at && at + w.len() <= s.len() && (#[trigger] spec_folded(
                s.subrange(at, at + w.len()),
            )) == spec_folded(w);
        let sub = s.subrange(at, at + w.len());
        assert(sub.subrange(0, w.len() as int) =~= sub);
        lemma_starts(sub, w);
        assert(spec_starts_letters(sub, w));
    }
    if spec_occurs_letters(s, w) {
        let at = choose|at: int|
            0 <= at && at + w.len() <= s.len() && spec_starts_letters(
                #[trigger] s.subrange(at, at + w.len()),
                w,
            );
        let sub = s.subrange(at, at + w.len());
        assert(sub.subrange(0, w.len() as int) =~= sub);
        lemma_starts(sub, w);
        assert(spec_folded(s.subrange(at, at + w.len())) == spec_folded(w));
    }
}

/// A query of one term.
proof fn lemma_keeps_one(t: TermModel, s: Shape, now: u64)
    ensures
        spec_keeps(seq![t], s, now) <==> (spec_test(t.test, s, now) != t.negated),
{
    let q = seq![t];
    assert(q.len() == 1);
    assert(q[0] == t);
    if !t.negated {
        if let Some(g) = spec_group(t.test) {
            if spec_test(t.test, s, now) {
                assert(spec_group_holds(q, g, s, now));
            }
            if spec_group_holds(q, g, s, now) {
                let j = choose|j: int|
                    0 <= j < q.len() && !(#[trigger] q[j]).negated && spec_group(q[j].test) == Some(
                        g,
                    ) && spec_test(q[j].test, s, now);
                assert(j == 0);
            }
        }
    }
}

/// A query of one term that is not negated keeps by its test.
proof fn lemma_only(test: TestModel, s: Shape, now: u64)
    ensures
        spec_keeps(spec_only(test), s, now) == spec_test(test, s, now),
{
    lemma_keeps_one(TermModel { negated: false, test }, s, now);
}

/// A query of two terms.
proof fn lemma_keeps_two(q: Seq<TermModel>, a: TermModel, b: TermModel, s: Shape, now: u64)
    requires
        q == seq![a, b],
    ensures
        forall|g: Key| #[trigger]
            spec_group_holds(q, g, s, now) <==> ((!a.negated && spec_group(a.test) == Some(g)
                && spec_test(a.test, s, now)) || (!b.negated && spec_group(b.test) == Some(g)
                && spec_test(b.test, s, now))),
        spec_keeps(q, s, now) <==> (spec_holds_in(q, a, s, now) && spec_holds_in(q, b, s, now)),
{
    assert(q.len() == 2 && q[0] == a && q[1] == b);
    assert forall|g: Key| #[trigger]
        spec_group_holds(q, g, s, now) <==> ((!a.negated && spec_group(a.test) == Some(g)
            && spec_test(a.test, s, now)) || (!b.negated && spec_group(b.test) == Some(g)
            && spec_test(b.test, s, now))) by {
        if spec_group_holds(q, g, s, now) {
            let j = choose|j: int|
                0 <= j < q.len() && !(#[trigger] q[j]).negated && spec_group(q[j].test) == Some(g)
                    && spec_test(q[j].test, s, now);
            if j != 0 {
                assert(j == 1);
            }
        }
    }
    lemma_keeps_by_terms(q, s, now);
    if spec_holds_in(q, a, s, now) && spec_holds_in(q, b, s, now) {
        assert forall|i: int| 0 <= i < q.len() implies spec_holds_in(
            q,
            #[trigger] q[i],
            s,
            now,
        ) by {
            if i != 0 {
                assert(i == 1);
            }
        }
    }
}

/// `spec_keeps` as each term holding in the query.
proof fn lemma_keeps_by_terms(q: Seq<TermModel>, s: Shape, now: u64)
    ensures
        spec_keeps(q, s, now) == (forall|i: int|
            0 <= i < q.len() ==> spec_holds_in(q, #[trigger] q[i], s, now)),
{
    if forall|i: int| 0 <= i < q.len() ==> spec_holds_in(q, #[trigger] q[i], s, now) {
        assert forall|i: int|
            0 <= i < q.len() && !(#[trigger] q[i]).negated implies match spec_group(q[i].test) {
            Some(g) => spec_group_holds(q, g, s, now),
            None => spec_test(q[i].test, s, now),
        } by {
            assert(spec_holds_in(q, q[i], s, now));
        }
        assert forall|i: int| 0 <= i < q.len() && (#[trigger] q[i]).negated implies !spec_test(
            q[i].test,
            s,
            now,
        ) by {
            assert(spec_holds_in(q, q[i], s, now));
        }
    }
}

/// A query keeps a record when another with the same terms does.
proof fn lemma_keeps_same_items(q: Seq<TermModel>, r: Seq<TermModel>, s: Shape, now: u64)
    requires
        forall|t: TermModel| (#[trigger] q.contains(t)) <==> r.contains(t),
    ensures
        spec_keeps(q, s, now) ==> spec_keeps(r, s, now),
{
    if spec_keeps(q, s, now) {
        assert forall|g: Key| spec_group_holds(q, g, s, now) implies #[trigger] spec_group_holds(
            r,
            g,
            s,
            now,
        ) by {
            let j = choose|j: int|
                0 <= j < q.len() && !(#[trigger] q[j]).negated && spec_group(q[j].test) == Some(g)
                    && spec_test(q[j].test, s, now);
            assert(q.contains(q[j]));
            assert(r.contains(q[j]));
            let i = choose|i: int| 0 <= i < r.len() && r[i] == q[j];
            assert(!r[i].negated);
        }
        assert forall|i: int|
            0 <= i < r.len() && !(#[trigger] r[i]).negated implies match spec_group(r[i].test) {
            Some(g) => spec_group_holds(r, g, s, now),
            None => spec_test(r[i].test, s, now),
        } by {
            assert(r.contains(r[i]));
            assert(q.contains(r[i]));
            let j = choose|j: int| 0 <= j < q.len() && q[j] == r[i];
            assert(!q[j].negated);
        }
        assert forall|i: int| 0 <= i < r.len() && (#[trigger] r[i]).negated implies !spec_test(
            r[i].test,
            s,
            now,
        ) by {
            assert(r.contains(r[i]));
            assert(q.contains(r[i]));
            let j = choose|j: int| 0 <= j < q.len() && q[j] == r[i];
            assert(q[j].negated);
        }
    }
}

/// A term inserted anywhere, or pushed, gives the same terms.
proof fn lemma_insert_items(q: Seq<TermModel>, t: TermModel, i: int)
    requires
        0 <= i <= q.len(),
    ensures
        forall|x: TermModel| #[trigger] q.insert(i, t).contains(x) <==> q.push(t).contains(x),
{
    let ins = q.insert(i, t);
    let p = q.push(t);
    q.insert_ensures(i, t);
    assert forall|x: TermModel| #[trigger] ins.contains(x) <==> p.contains(x) by {
        if ins.contains(x) {
            let k = choose|k: int| 0 <= k < ins.len() && ins[k] == x;
            if k < i {
                assert(p[k] == x);
            } else if k == i {
                assert(p[q.len() as int] == x);
            } else {
                assert(ins[k] == q[k - 1]);
                assert(p[k - 1] == x);
            }
        }
        if p.contains(x) {
            let k = choose|k: int| 0 <= k < p.len() && p[k] == x;
            if k == q.len() {
                assert(ins[i] == x);
            } else if k < i {
                assert(ins[k] == x);
            } else {
                assert(ins[k + 1] == q[k]);
                assert(ins[k + 1] == x);
            }
        }
    }
}

/// `spec_group_holds` of a query with one more term.
proof fn lemma_group_holds_push(q: Seq<TermModel>, t: TermModel, g: Key, s: Shape, now: u64)
    ensures
        spec_group_holds(q.push(t), g, s, now) == (spec_group_holds(q, g, s, now) || (!t.negated
            && spec_group(t.test) == Some(g) && spec_test(t.test, s, now))),
{
    let p = q.push(t);
    if spec_group_holds(p, g, s, now) {
        let j = choose|j: int|
            0 <= j < p.len() && !(#[trigger] p[j]).negated && spec_group(p[j].test) == Some(g)
                && spec_test(p[j].test, s, now);
        if j < q.len() {
            assert(p[j] == q[j]);
        }
    }
    if spec_group_holds(q, g, s, now) {
        let j = choose|j: int|
            0 <= j < q.len() && !(#[trigger] q[j]).negated && spec_group(q[j].test) == Some(g)
                && spec_test(q[j].test, s, now);
        assert(p[j] == q[j]);
    }
    if !t.negated && spec_group(t.test) == Some(g) && spec_test(t.test, s, now) {
        assert(p[q.len() as int] == t);
    }
}

/// Two lists of names with the same bytes name the same fields.
proof fn lemma_named_same(a: Seq<Vec<u8>>, b: Seq<Vec<u8>>, name: Seq<u8>)
    requires
        a.map_values(|f: Vec<u8>| f@) == b.map_values(|f: Vec<u8>| f@),
    ensures
        spec_named(a, name) == spec_named(b, name),
{
    let ma = a.map_values(|f: Vec<u8>| f@);
    let mb = b.map_values(|f: Vec<u8>| f@);
    assert(ma.len() == a.len());
    assert(mb.len() == b.len());
    if spec_named(a, name) {
        let i = choose|i: int| 0 <= i < a.len() && (#[trigger] a[i])@ == name;
        assert(ma[i] == a[i]@);
        assert(mb[i] == b[i]@);
    }
    if spec_named(b, name) {
        let i = choose|i: int| 0 <= i < b.len() && (#[trigger] b[i])@ == name;
        assert(ma[i] == a[i]@);
        assert(mb[i] == b[i]@);
    }
}

/// LV-3 over the first `n` terms of any list.
proof fn lemma_lv3_of(ws: Seq<Seq<u8>>, n: int)
    requires
        0 <= n <= ws.len(),
    ensures
        spec_query_of(ws, n).len() + spec_malformed_of(ws, n).len() == n,
        forall|j: int|
            0 <= j < spec_malformed_of(ws, n).len() ==> 0 <= (#[trigger] spec_malformed_of(
                ws,
                n,
            )[j]).term < n && spec_malformed_of(ws, n)[j].text == ws[spec_malformed_of(
                ws,
                n,
            )[j].term] && spec_term(ws[spec_malformed_of(ws, n)[j].term]) == Err::<
                TermModel,
                Problem,
            >(spec_malformed_of(ws, n)[j].problem),
        forall|j: int, k: int|
            0 <= j < k < spec_malformed_of(ws, n).len() ==> (#[trigger] spec_malformed_of(
                ws,
                n,
            )[j]).term < (#[trigger] spec_malformed_of(ws, n)[k]).term,
        forall|i: int|
            0 <= i < n && (#[trigger] spec_term(ws[i])) is Err ==> exists|j: int|
                0 <= j < spec_malformed_of(ws, n).len() && (#[trigger] spec_malformed_of(
                    ws,
                    n,
                )[j]).term == i,
        forall|t: TermModel| #[trigger]
            spec_query_of(ws, n).contains(t) ==> exists|i: int|
                0 <= i < n && (#[trigger] spec_term(ws[i])) == Ok::<TermModel, Problem>(t),
    decreases n,
{
    if n > 0 {
        lemma_lv3_of(ws, n - 1);
        let q0 = spec_query_of(ws, n - 1);
        let m0 = spec_malformed_of(ws, n - 1);
        let q = spec_query_of(ws, n);
        let m = spec_malformed_of(ws, n);
        match spec_term(ws[n - 1]) {
            Ok(t0) => {
                assert(q == q0.push(t0));
                assert(m == m0);
                assert forall|t: TermModel| #[trigger] q.contains(t) implies exists|i: int|
                    0 <= i < n && (#[trigger] spec_term(ws[i])) == Ok::<TermModel, Problem>(t) by {
                    let k = choose|k: int| 0 <= k < q.len() && q[k] == t;
                    if k < q0.len() {
                        assert(q0[k] == t);
                        assert(q0.contains(t));
                    } else {
                        assert(spec_term(ws[n - 1]) == Ok::<TermModel, Problem>(t));
                    }
                }
                assert forall|i: int|
                    0 <= i < n && (#[trigger] spec_term(ws[i])) is Err implies exists|j: int|
                    0 <= j < m.len() && (#[trigger] m[j]).term == i by {
                    assert(i < n - 1);
                }
            },
            Err(p) => {
                let entry = MalformedModel { term: n - 1, text: ws[n - 1], problem: p };
                assert(m == m0.push(entry));
                assert(q == q0);
                assert(m[m0.len() as int] == entry);
                assert forall|j: int| 0 <= j < m.len() implies 0 <= (#[trigger] m[j]).term < n
                    && m[j].text == ws[m[j].term] && spec_term(ws[m[j].term]) == Err::<
                    TermModel,
                    Problem,
                >(m[j].problem) by {
                    if j < m0.len() {
                        assert(m[j] == m0[j]);
                    }
                }
                assert forall|j: int, k: int| 0 <= j < k < m.len() implies (#[trigger] m[j]).term
                    < (#[trigger] m[k]).term by {
                    assert(m[j] == m0[j]);
                    if k < m0.len() {
                        assert(m[k] == m0[k]);
                    }
                }
                assert forall|i: int|
                    0 <= i < n && (#[trigger] spec_term(ws[i])) is Err implies exists|j: int|
                    0 <= j < m.len() && (#[trigger] m[j]).term == i by {
                    if i == n - 1 {
                        assert(m[m0.len() as int].term == i);
                    } else {
                        let j = choose|j: int| 0 <= j < m0.len() && (#[trigger] m0[j]).term == i;
                        assert(m[j] == m0[j]);
                    }
                }
            },
        }
    }
}

} // verus!
