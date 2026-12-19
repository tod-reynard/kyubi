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
use vstd::prelude::*;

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
    // A stub (D71): the verus-prover writes the body. It parses nothing,
    // which the contract refuses for any text with a term.
    let _ = text;
    Parsed { query: Query { terms: Vec::new() }, malformed: Vec::new() }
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
    // A stub (D71): the verus-prover writes the body. It keeps every record,
    // which the contract refuses for a query that a record fails.
    let _ = (&query.terms, shape, now_ms);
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
    // A stub (D71): the verus-prover writes the body. The empty text is
    // never the result, which always holds `level:<l>`.
    let _ = (text, level);
    Vec::new()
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
    // A stub (D71): the verus-prover writes the body. It refuses every tag,
    // which the contract allows only for an empty tag or one with
    // whitespace.
    let _ = (text, tag);
    None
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
}

/// LV-6, second statement: `name:<p>` and `target:<p>` keep exactly the
/// records whose name, or target, starts with `p`, letters of either case.
pub proof fn lemma_lv6_prefixes(s: Shape, now: u64, p: Seq<u8>)
    ensures
        spec_keeps(spec_only(TestModel::Name(p)), s, now) <==> spec_starts_letters(s.name@, p),
        spec_keeps(spec_only(TestModel::Target(p)), s, now) <==> spec_starts_letters(s.target@, p),
{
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
}

/// LV-8, second statement in values: `age:` keeps a record exactly when it
/// is no older than the age, and `since:` exactly when it comes later.
pub proof fn lemma_lv8_age_and_since(s: Shape, now: u64, ms: u64, n: u64)
    ensures
        spec_keeps(spec_only(TestModel::Age(ms)), s, now) <==> now - s.time_ms <= ms,
        spec_keeps(spec_only(TestModel::Since(n)), s, now) <==> n < s.seq,
{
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
}

/// LV-10, second statement: a bare word keeps exactly the records where it
/// stands, byte by byte and letters of either case, at some place of the
/// event name or of the target.
pub proof fn lemma_lv10_a_word_by_bytes(s: Shape, now: u64, w: Seq<u8>)
    ensures
        spec_keeps(spec_only(TestModel::Word(w)), s, now) <==> (spec_occurs_letters(s.name@, w)
            || spec_occurs_letters(s.target@, w)),
{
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
}

} // verus!
