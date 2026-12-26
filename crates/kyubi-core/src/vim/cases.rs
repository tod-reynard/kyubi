// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules of Vim keys in values: rows of keys pressed in small texts, with
//! the text and the caret they leave (component 123, the second statement of
//! VI-1, VI-2, VI-6 to VI-12 and VI-14 to VI-18).
//!
//! The answers are the design's, and those Vim 9.1 gave to the same keys on
//! 2026-12-23, but for the differences the design lists. The functions are left
//! out of verusfmt, which would give each character a line of its own.
use vstd::prelude::*;

#[cfg(verus_only)]
use super::*;

verus! {

/// A character as the examples have it: blanks, brackets, quotation marks and
/// full stops, and else letters of one kind.
pub closed spec fn spec_cell_of(ch: char) -> Cell {
    Cell {
        ch,
        class: match ch {
            ' ' | '\n' => 0,
            '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '"' | '.' => 1,
            _ => 2,
        },
    }
}

/// A text.
pub closed spec fn spec_text(chars: Seq<char>) -> Seq<Cell> {
    Seq::new(chars.len(), |i: int| spec_cell_of(chars[i]))
}

/// The command that a row of characters is in a mode, or `escape` where it is
/// none.
pub closed spec fn spec_command(mode: Mode, keys: Seq<char>) -> Command {
    let press = spec_read(
        spec_no_keys(),
        mode,
        Seq::new(keys.len(), |i: int| Key::Char(keys[i])),
        0,
    );
    match press {
        Press::Do(c) => c,
        _ => Command { count: None, register: None, act: Act::Escape },
    }
}

/// Whether a row of characters is a command with this count and no register.
pub closed spec fn spec_says(mode: Mode, keys: Seq<char>, count: Option<u32>, act: Act) -> bool {
    spec_command(mode, keys) == Command { count, register: None, act }
}

/// A selection with the caret at its second end.
pub closed spec fn spec_between(mode: Mode, anchor: usize, caret: usize) -> Place {
    Place { mode, caret, anchor, goal: None }
}

/// Whether a row of keys, pressed at `place` with a register that holds
/// `reg`, leaves this text with the caret at `caret`.
pub closed spec fn spec_leaves(
    text: Seq<char>,
    place: Place,
    keys: Seq<char>,
    reg: (Seq<char>, bool),
    after: Seq<char>,
    caret: int,
) -> bool {
    let t = spec_text(text);
    let c = spec_command(place.mode, keys);
    let done = spec_apply(t, place, c, None, spec_text(reg.0), reg.1, false);
    let left = match done.edit {
        None => t,
        Some(edit) => spec_after(t, spec_text(reg.0), edit),
    };
    left == Seq::new(after.len(), |i: int| Cell { ch: after[i], class: left[i].class })
        && done.place.caret == caret
}

/// The same with nothing in the register.
pub closed spec fn spec_edits(
    text: Seq<char>,
    place: Place,
    keys: Seq<char>,
    after: Seq<char>,
    caret: int,
) -> bool {
    spec_leaves(text, place, keys, (Seq::<char>::empty(), false), after, caret)
}

/// Whether a row of keys pressed in Normal leaves the text and moves the
/// caret from `at` to `caret`.
pub closed spec fn spec_leads(text: Seq<char>, at: int, keys: Seq<char>, caret: int) -> bool {
    spec_edits(text, spec_normal(at), keys, text, caret)
}

/// Whether `ctrl-r` and the name of a register that holds `reg`, pressed in
/// Insert with the caret at `at`, leaves this text and stays in Insert with
/// the caret at `caret`.
pub closed spec fn spec_inserts(
    text: Seq<char>,
    at: int,
    reg: (Seq<char>, bool),
    after: Seq<char>,
    caret: int,
) -> bool {
    let t = spec_text(text);
    let c = Command { count: None, register: Some('a'), act: Act::Put { before: true } };
    let done = spec_apply(t, spec_insert(at), c, None, spec_text(reg.0), reg.1, false);
    let left = match done.edit {
        None => t,
        Some(edit) => spec_after(t, spec_text(reg.0), edit),
    };
    left == Seq::new(after.len(), |i: int| Cell { ch: after[i], class: left[i].class })
        && done.place == spec_insert(caret) && done.yank == None::<Span>
}

/// What a row of keys yanks.
pub closed spec fn spec_yanks(text: Seq<char>, place: Place, keys: Seq<char>) -> Option<Span> {
    let c = spec_command(place.mode, keys);
    spec_apply(spec_text(text), place, c, None, Seq::<Cell>::empty(), false, false).yank
}

/// VI-1, in keys: what the rows of the design's table come to.
#[verusfmt::skip]
proof fn lemma_vi1_keys_in_values() {
    // Motions.
    assert(spec_says(Mode::Normal, seq!['h'], None, Act::Move(Motion::Left))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['l'], None, Act::Move(Motion::Right))) by (compute_only);
    assert(spec_says(Mode::Normal, seq![' '], None, Act::Move(Motion::Right))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['0'], None, Act::Move(Motion::LineStart))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['g', 'g'], None, Act::Move(Motion::TextStart))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['G'], None, Act::Move(Motion::TextEnd))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['W'], None, Act::Move(Motion::Word { big: true }))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['f', 'x'], None, Act::Move(Motion::Find(Find { ch: 'x', back: false, till: false })))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['T', '0'], None, Act::Move(Motion::Find(Find { ch: '0', back: true, till: true })))) by (compute_only);
    assert(spec_says(Mode::Normal, seq![','], None, Act::Move(Motion::FindAgain { back: true }))) by (compute_only);
    // An operator with a motion, with itself, and with an object.
    assert(spec_says(Mode::Normal, seq!['d', 'w'], None, Act::Operate(Operator::Delete, Target::Motion(Motion::Word { big: false })))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['y', 'G'], None, Act::Operate(Operator::Yank, Target::Motion(Motion::TextEnd)))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['d', '0'], None, Act::Operate(Operator::Delete, Target::Motion(Motion::LineStart)))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['c', 't', 'x'], None, Act::Operate(Operator::Change, Target::Motion(Motion::Find(Find { ch: 'x', back: false, till: true }))))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['>', '>'], None, Act::Operate(Operator::Indent, Target::Lines))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['g', '~', '~'], None, Act::Operate(Operator::Swap, Target::Lines))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['g', 'U', 'U'], None, Act::Operate(Operator::Upper, Target::Lines))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['g', 'u', 'g', 'u'], None, Act::Operate(Operator::Lower, Target::Lines))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['g', 'u', 'w'], None, Act::Operate(Operator::Lower, Target::Motion(Motion::Word { big: false })))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['d', 'i', 'w'], None, Act::Operate(Operator::Delete, Target::Object { object: Object::Word { big: false }, around: false }))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['c', 'a', '"'], None, Act::Operate(Operator::Change, Target::Object { object: Object::Quote('"'), around: true }))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['y', 'i', 'b'], None, Act::Operate(Operator::Yank, Target::Object { object: Object::Bracket('('), around: false }))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['<', 'a', '}'], None, Act::Operate(Operator::Outdent, Target::Object { object: Object::Bracket('{'), around: true }))) by (compute_only);
    // The short forms, and what is no operator.
    assert(spec_says(Mode::Normal, seq!['x'], None, Act::Operate(Operator::Delete, Target::Motion(Motion::Right)))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['X'], None, Act::Operate(Operator::Delete, Target::Motion(Motion::Left)))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['D'], None, Act::Operate(Operator::Delete, Target::Motion(Motion::LineEnd)))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['C'], None, Act::Operate(Operator::Change, Target::Motion(Motion::LineEnd)))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['s'], None, Act::Operate(Operator::Change, Target::Motion(Motion::Right)))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['S'], None, Act::Operate(Operator::Change, Target::Lines))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['Y'], None, Act::Operate(Operator::Yank, Target::Lines))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['A'], None, Act::Insert(InsertAt::LineEnd))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['O'], None, Act::Insert(InsertAt::Above))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['r', '1'], None, Act::ReplaceWith('1'))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['p'], None, Act::Put { before: false })) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['u'], None, Act::Undo)) by (compute_only);
    assert(spec_says(Mode::Normal, seq![':'], None, Act::Palette)) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['/'], None, Act::Search)) by (compute_only);
    // In Visual an operator acts at once, and other keys mean other things.
    assert(spec_says(Mode::Visual, seq!['d'], None, Act::Operate(Operator::Delete, Target::Selection))) by (compute_only);
    assert(spec_says(Mode::Visual, seq!['x'], None, Act::Operate(Operator::Delete, Target::Selection))) by (compute_only);
    assert(spec_says(Mode::Visual, seq!['s'], None, Act::Operate(Operator::Change, Target::Selection))) by (compute_only);
    assert(spec_says(Mode::Visual, seq!['u'], None, Act::Operate(Operator::Lower, Target::Selection))) by (compute_only);
    assert(spec_says(Mode::Visual, seq!['g', 'u'], None, Act::Operate(Operator::Lower, Target::Selection))) by (compute_only);
    assert(spec_says(Mode::Visual, seq!['U'], None, Act::Operate(Operator::Upper, Target::Selection))) by (compute_only);
    assert(spec_says(Mode::Visual, seq!['o'], None, Act::SwapEnds)) by (compute_only);
    assert(spec_says(Mode::Visual, seq!['a', '('], None, Act::Select { object: Object::Bracket('('), around: true })) by (compute_only);
    assert(spec_says(Mode::Visual, seq!['P'], None, Act::Put { before: true })) by (compute_only);
    assert(spec_says(Mode::Visual, seq!['w'], None, Act::Move(Motion::Word { big: false }))) by (compute_only);
    // A register's name, before the command it is for; no other character is
    // one.
    assert(spec_press(spec_no_keys(), Mode::Normal, Key::Char('"')) == Press::Wait(
        Pending { stage: Stage::Register, ..spec_no_keys() },
    )) by (compute_only);
    assert(spec_press(
        Pending { count: Some(3), stage: Stage::Register, ..spec_no_keys() },
        Mode::Normal,
        Key::Char('+'),
    ) == Press::Wait(Pending { count: Some(3), register: Some('+'), ..spec_no_keys() }));
    assert(spec_press(
        Pending { stage: Stage::Register, ..spec_no_keys() },
        Mode::Normal,
        Key::Char('A'),
    ) == Press::Cancel);
    assert(spec_press(
        Pending { count: Some(3), register: Some('+'), ..spec_no_keys() },
        Mode::Normal,
        Key::Char('p'),
    ) == Press::Do(
        Command { count: Some(3), register: Some('+'), act: Act::Put { before: false } },
    ));
    // What is not bound drops the keys; a key that waits is not a command.
    assert(spec_press(spec_no_keys(), Mode::Normal, Key::Char('q')) == Press::Cancel)
        by (compute_only);
    assert(spec_press(spec_no_keys(), Mode::Normal, Key::Char('d')) == Press::Wait(
        Pending { op: Some(Operator::Delete), ..spec_no_keys() },
    )) by (compute_only);
    assert(spec_read(
        spec_no_keys(),
        Mode::Normal,
        seq![Key::Char('d'), Key::Char('y')],
        0,
    ) == Press::Cancel) by (compute_only);
    // `enter` sends with nothing pending, and drops what is.
    assert(spec_press(spec_no_keys(), Mode::Normal, Key::Enter) == Press::Do(
        Command { count: None, register: None, act: Act::Send },
    )) by (compute_only);
    assert(spec_read(spec_no_keys(), Mode::Normal, seq![Key::Char('2'), Key::Enter], 0)
        == Press::Cancel) by (compute_only);
    // No key reaches the text field, bound or not.
    assert(spec_press(spec_no_keys(), Mode::Normal, Key::Other) == Press::Cancel)
        by (compute_only);
    assert(spec_press(spec_no_keys(), Mode::VisualLine, Key::Other) == Press::Cancel)
        by (compute_only);
    // `r enter` is a command in Normal alone.
    assert(spec_read(spec_no_keys(), Mode::Normal, seq![Key::Char('r'), Key::Enter], 0)
        == Press::Do(Command { count: None, register: None, act: Act::ReplaceWith('\n') }))
        by (compute_only);
    assert(spec_read(spec_no_keys(), Mode::Visual, seq![Key::Char('r'), Key::Enter], 0)
        == Press::Cancel) by (compute_only);
    // `ctrl-r` in Insert waits for a register's name, puts what it holds, and
    // is dropped by any other key; in Normal it does a step again, in Replace
    // nothing.
    let waiting = Pending { stage: Stage::Register, ..spec_no_keys() };
    assert(spec_press(spec_no_keys(), Mode::Insert, Key::Redo) == Press::Wait(waiting));
    assert(spec_press(waiting, Mode::Insert, Key::Char('a')) == Press::Do(
        Command { count: None, register: Some('a'), act: Act::Put { before: true } },
    ));
    assert(spec_press(waiting, Mode::Insert, Key::Char('"')) == Press::Do(
        Command { count: None, register: Some('"'), act: Act::Put { before: true } },
    ));
    assert(spec_press(waiting, Mode::Insert, Key::Char('A')) == Press::Cancel);
    assert(spec_press(waiting, Mode::Insert, Key::Escape) == Press::Cancel);
    assert(spec_press(waiting, Mode::Insert, Key::Enter) == Press::Cancel);
    assert(spec_press(waiting, Mode::Insert, Key::Redo) == Press::Cancel);
    assert(spec_press(spec_no_keys(), Mode::Normal, Key::Redo) == Press::Do(
        Command { count: None, register: None, act: Act::Redo },
    )) by (compute_only);
    assert(spec_press(spec_no_keys(), Mode::Replace, Key::Redo) == Press::Cancel)
        by (compute_only);
    // Else Insert keeps no key but `escape`, and Replace only what types.
    assert(spec_press(spec_no_keys(), Mode::Insert, Key::Char('d')) == Press::NotMine)
        by (compute_only);
    assert(spec_press(spec_no_keys(), Mode::Replace, Key::Char('d')) == Press::Do(
        Command { count: None, register: None, act: Act::ReplaceWith('d') },
    )) by (compute_only);
}

/// VI-2, in keys: counts multiply, end at 9,999, and `0` is one only behind
/// another digit.
#[verusfmt::skip]
proof fn lemma_vi2_counts_in_values() {
    assert(spec_says(Mode::Normal, seq!['3', 'w'], Some(3), Act::Move(Motion::Word { big: false }))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['2', 'd', '3', 'w'], Some(6), Act::Operate(Operator::Delete, Target::Motion(Motion::Word { big: false })))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['d', '3', 'w'], Some(3), Act::Operate(Operator::Delete, Target::Motion(Motion::Word { big: false })))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['1', '0', 'j'], Some(10), Act::Move(Motion::Down))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['d', '1', '0', 'j'], Some(10), Act::Operate(Operator::Delete, Target::Motion(Motion::Down)))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['9', '9', '9', '9', 'j'], Some(9999), Act::Move(Motion::Down))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['1', '0', '0', '0', '0', 'j'], Some(9999), Act::Move(Motion::Down))) by (compute_only);
    assert(spec_says(Mode::Normal, seq!['2', '0', '0', 'd', '5', '0', 'j'], Some(9999), Act::Operate(Operator::Delete, Target::Motion(Motion::Down)))) by (compute_only);
}

/// VI-6, in values: where motions lead.
#[verusfmt::skip]
proof fn lemma_vi6_motions_in_values() {
    // `w` stops at each kind, `W` at blanks alone.
    assert(spec_leads(seq!['a', 'b', '.', 'c', ' ', 'd'], 0, seq!['w'], 2)) by (compute_only);
    assert(spec_leads(seq!['a', 'b', '.', 'c', ' ', 'd'], 0, seq!['2', 'w'], 3)) by (compute_only);
    assert(spec_leads(seq!['a', 'b', '.', 'c', ' ', 'd'], 0, seq!['3', 'w'], 5)) by (compute_only);
    assert(spec_leads(seq!['a', 'b', '.', 'c', ' ', 'd'], 0, seq!['W'], 5)) by (compute_only);
    // An empty line is a word for `w` and `b` and not for `e`.
    assert(spec_leads(seq!['a', '\n', '\n', 'b'], 0, seq!['w'], 2)) by (compute_only);
    assert(spec_leads(seq!['a', '\n', '\n', 'b'], 3, seq!['b'], 2)) by (compute_only);
    assert(spec_leads(seq!['a', '\n', '\n', 'b'], 0, seq!['e'], 3)) by (compute_only);
    // With no word left, `w` and `e` go to the end and `b` to the start.
    assert(spec_leads(seq!['a', 'b', ' ', 'c', 'd'], 3, seq!['w'], 4)) by (compute_only);
    assert(spec_leads(seq!['a', 'b', ' ', 'c', 'd'], 4, seq!['e'], 4)) by (compute_only);
    assert(spec_leads(seq![' ', 'a', 'b'], 1, seq!['b'], 0)) by (compute_only);
    assert(spec_leads(seq!['a', 'b', ' ', 'c', 'd'], 0, seq!['9', 'e'], 4)) by (compute_only);
    // `e` goes to a word's last character, `b` to its first.
    assert(spec_leads(seq!['a', 'b', ' ', 'c', 'd'], 0, seq!['e'], 1)) by (compute_only);
    assert(spec_leads(seq!['a', 'b', ' ', 'c', 'd'], 1, seq!['e'], 4)) by (compute_only);
    assert(spec_leads(seq!['a', 'b', ' ', 'c', 'd'], 4, seq!['b'], 3)) by (compute_only);
    assert(spec_leads(seq!['a', 'b', ' ', 'c', 'd'], 3, seq!['b'], 0)) by (compute_only);
    // `h` and `l` stay in the line, and take what there is.
    assert(spec_leads(seq!['a', 'b', '\n', 'c', 'd'], 1, seq!['l'], 1)) by (compute_only);
    assert(spec_leads(seq!['a', 'b', '\n', 'c', 'd'], 3, seq!['h'], 3)) by (compute_only);
    assert(spec_leads(seq!['a', 'b', 'c', '\n', 'd'], 0, seq!['9', 'l'], 2)) by (compute_only);
    assert(spec_leads(seq!['a', 'b', '\n', 'c', 'd'], 4, seq!['h'], 3)) by (compute_only);
    // `j` and `k` keep the column as far as the line goes.
    assert(spec_leads(seq!['a', 'b', 'c', '\n', 'd', '\n', 'e', 'f', 'g'], 2, seq!['j'], 4)) by (compute_only);
    assert(spec_leads(seq!['a', 'b', 'c', '\n', 'd', '\n', 'e', 'f', 'g'], 2, seq!['2', 'j'], 8)) by (compute_only);
    assert(spec_leads(seq!['a', 'b', 'c', '\n', 'd', '\n', 'e', 'f', 'g'], 8, seq!['k'], 4)) by (compute_only);
    assert(spec_leads(seq!['a', 'b', 'c', '\n', 'd', '\n', 'e', 'f', 'g'], 7, seq!['2', 'k'], 1)) by (compute_only);
    assert(spec_leads(seq!['a', 'b', 'c', '\n', 'd', '\n', 'e', 'f', 'g'], 2, seq!['9', 'j'], 8)) by (compute_only);
    // `0`, `^` and `$`.
    assert(spec_leads(seq![' ', ' ', 'a', 'b', ' '], 4, seq!['0'], 0)) by (compute_only);
    assert(spec_leads(seq![' ', ' ', 'a', 'b', ' '], 4, seq!['^'], 2)) by (compute_only);
    assert(spec_leads(seq![' ', ' ', 'a', 'b', ' '], 0, seq!['$'], 4)) by (compute_only);
    assert(spec_leads(seq!['a', '\n', 'b', 'c'], 0, seq!['2', '$'], 3)) by (compute_only);
    // `g g` and `G`, and the line a count names.
    assert(spec_leads(seq!['a', '\n', ' ', ' ', 'b', '\n', 'c'], 0, seq!['G'], 6)) by (compute_only);
    assert(spec_leads(seq!['a', '\n', ' ', ' ', 'b', '\n', 'c'], 0, seq!['2', 'G'], 4)) by (compute_only);
    assert(spec_leads(seq!['a', '\n', ' ', ' ', 'b', '\n', 'c'], 6, seq!['g', 'g'], 0)) by (compute_only);
    assert(spec_leads(seq!['a', '\n', ' ', ' ', 'b', '\n', 'c'], 0, seq!['2', 'g', 'g'], 4)) by (compute_only);
    // `}` and `{`.
    assert(spec_leads(seq!['a', '\n', 'b', '\n', '\n', 'c'], 0, seq!['}'], 4)) by (compute_only);
    assert(spec_leads(seq!['a', '\n', 'b', '\n', '\n', 'c'], 5, seq!['{'], 4)) by (compute_only);
    assert(spec_leads(seq!['a', '\n', 'b', '\n', '\n', 'c'], 2, seq!['{'], 0)) by (compute_only);
    assert(spec_leads(seq!['a', '\n', 'b', '\n', '\n', 'c'], 5, seq!['}'], 5)) by (compute_only);
    // `f`, `F`, `t` and `T`.
    assert(spec_leads(seq!['a', '.', 'b', '.', 'c'], 0, seq!['f', '.'], 1)) by (compute_only);
    assert(spec_leads(seq!['a', '.', 'b', '.', 'c'], 0, seq!['2', 'f', '.'], 3)) by (compute_only);
    assert(spec_leads(seq!['a', '.', 'b', '.', 'c'], 0, seq!['t', '.'], 0)) by (compute_only);
    assert(spec_leads(seq!['a', '.', 'b', '.', 'c'], 0, seq!['2', 't', '.'], 2)) by (compute_only);
    assert(spec_leads(seq!['a', '.', 'b', '.', 'c'], 4, seq!['F', '.'], 3)) by (compute_only);
    assert(spec_leads(seq!['a', '.', 'b', '.', 'c'], 4, seq!['2', 'T', '.'], 2)) by (compute_only);
    assert(spec_leads(seq!['a', '.', 'b', '\n', '.'], 2, seq!['f', '.'], 2)) by (compute_only);
    // `%`: the partner of the next bracket on the line.
    assert(spec_leads(seq!['a', ' ', '(', 'b', '[', 'c', ']', ')', ' ', 'd'], 0, seq!['%'], 7)) by (compute_only);
    assert(spec_leads(seq!['a', ' ', '(', 'b', '[', 'c', ']', ')', ' ', 'd'], 7, seq!['%'], 2)) by (compute_only);
    assert(spec_leads(seq!['a', ' ', '(', 'b', '[', 'c', ']', ')', ' ', 'd'], 5, seq!['%'], 4)) by (compute_only);
    // In Visual the caret may stand on a break.
    assert(spec_edits(seq!['a', 'b', '\n', 'c'], spec_between(Mode::Visual, 0, 0), seq!['$'], seq!['a', 'b', '\n', 'c'], 2)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c'], spec_between(Mode::Visual, 0, 1), seq!['l'], seq!['a', 'b', '\n', 'c'], 2)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', 'c', '\n', 'd', '\n', 'e'], spec_between(Mode::Visual, 0, 2), seq!['j'], seq!['a', 'b', 'c', '\n', 'd', '\n', 'e'], 5)) by (compute_only);
    // `;` passes the character `t` stood before, and `,` goes the other way.
    assert(spec_motion(
        spec_text(seq!['a', '.', 'b', '.']),
        0,
        Goal::End,
        Motion::FindAgain { back: false },
        None,
        Some(Find { ch: '.', back: false, till: true }),
        false,
    ) == Some((2int, Reach::Through))) by (compute_only);
    assert(spec_motion(
        spec_text(seq!['a', '.', 'b', '.']),
        3,
        Goal::End,
        Motion::FindAgain { back: true },
        None,
        Some(Find { ch: '.', back: false, till: false }),
        false,
    ) == Some((1int, Reach::Before))) by (compute_only);
    // `$` keeps to the end of each line, and `j` finds its column again.
    assert(spec_apply(
        spec_text(seq!['a', '\n', 'b', 'c', 'd']),
        Place { goal: Some(Goal::End), ..spec_normal(0) },
        spec_command(Mode::Normal, seq!['j']),
        None,
        Seq::<Cell>::empty(),
        false,
        false,
    ).place == Place { goal: Some(Goal::End), ..spec_between(Mode::Normal, 0, 4) })
        by (compute_only);
    // `h` and `l` that cannot move keep the column too, or the line's end; if
    // they move, it is the caret's own again.
    assert(spec_apply(spec_text(seq!['a', '\n', 'b', 'c', 'd']), (Place { goal: Some(Goal::End), ..spec_normal(0) }), spec_command((Place { goal: Some(Goal::End), ..spec_normal(0) }).mode, seq!['l']), None, Seq::<Cell>::empty(), false, false).place == (Place { goal: Some(Goal::End), ..spec_normal(0) })) by (compute_only);
    assert(spec_apply(spec_text(seq!['a', 'b', 'c', '\n', 'd', '\n', 'e', 'f']), (Place { goal: Some(Goal::Column(2)), ..spec_normal(4) }), spec_command((Place { goal: Some(Goal::Column(2)), ..spec_normal(4) }).mode, seq!['l']), None, Seq::<Cell>::empty(), false, false).place == (Place { goal: Some(Goal::Column(2)), ..spec_normal(4) })) by (compute_only);
    assert(spec_apply(spec_text(seq!['a', 'b', 'c', '\n', 'd', '\n', 'e', 'f']), (Place { goal: Some(Goal::Column(2)), ..spec_normal(4) }), spec_command((Place { goal: Some(Goal::Column(2)), ..spec_normal(4) }).mode, seq!['h']), None, Seq::<Cell>::empty(), false, false).place == (Place { goal: Some(Goal::Column(2)), ..spec_normal(4) })) by (compute_only);
    assert(spec_apply(spec_text(seq!['a', 'b', 'c', '\n', '\n', 'e', 'f']), (Place { goal: Some(Goal::Column(2)), ..spec_normal(4) }), spec_command((Place { goal: Some(Goal::Column(2)), ..spec_normal(4) }).mode, seq![' ']), None, Seq::<Cell>::empty(), false, false).place == (Place { goal: Some(Goal::Column(2)), ..spec_normal(4) })) by (compute_only);
    assert(spec_apply(spec_text(seq!['a', 'b']), (Place { goal: Some(Goal::End), ..spec_between(Mode::Visual, 0, 2) }), spec_command((Place { goal: Some(Goal::End), ..spec_between(Mode::Visual, 0, 2) }).mode, seq!['l']), None, Seq::<Cell>::empty(), false, false).place == (Place { goal: Some(Goal::End), ..spec_between(Mode::Visual, 0, 2) })) by (compute_only);
    assert(spec_apply(spec_text(seq!['a', 'b', 'c']), (Place { goal: Some(Goal::End), ..spec_normal(2) }), spec_command((Place { goal: Some(Goal::End), ..spec_normal(2) }).mode, seq!['h']), None, Seq::<Cell>::empty(), false, false).place == Place { caret: 1, ..spec_normal(2) }) by (compute_only);
    assert(spec_apply(spec_text(seq!['a', 'b', 'c', '\n', 'd', 'e', '\n', 'f']), (Place { goal: Some(Goal::Column(2)), ..spec_normal(5) }), spec_command((Place { goal: Some(Goal::Column(2)), ..spec_normal(5) }).mode, seq!['h']), None, Seq::<Cell>::empty(), false, false).place == Place { caret: 4, ..spec_normal(5) }) by (compute_only);
    // `k` on the first line goes to the messages, and a count goes on there
    // with what is left of it (VI-23).
    assert(spec_apply(
        spec_text(seq!['a', 'b']),
        spec_normal(1),
        spec_command(Mode::Normal, seq!['k']),
        None,
        Seq::<Cell>::empty(),
        false,
        false,
    ) == spec_then(spec_normal(1), Then::Above { rows: 1 })) by (compute_only);
    assert(spec_apply(
        spec_text(seq!['a', 'b']),
        spec_normal(1),
        spec_command(Mode::Normal, seq!['2', 'k']),
        None,
        Seq::<Cell>::empty(),
        false,
        false,
    ) == spec_then(spec_normal(1), Then::Above { rows: 2 })) by (compute_only);
    assert(spec_apply(
        spec_text(seq!['a', '\n', 'b', '\n', 'c']),
        spec_normal(4),
        spec_command(Mode::Normal, seq!['3', 'k']),
        None,
        Seq::<Cell>::empty(),
        false,
        false,
    ) == spec_then(
        Place { caret: 0, goal: Some(Goal::Column(0)), ..spec_normal(4) },
        Then::Above { rows: 1 },
    )) by (compute_only);
    assert(spec_apply(
        spec_text(seq!['a', '\n', 'b']),
        spec_normal(2),
        spec_command(Mode::Normal, seq!['3', 'k']),
        None,
        Seq::<Cell>::empty(),
        false,
        false,
    ).then == Then::Above { rows: 2 }) by (compute_only);
    // The lines in the text come off the count before the most repeats do.
    assert(spec_apply(
        spec_text(seq!['a', '\n', 'b']),
        spec_normal(2),
        Command { count: Some(400), register: None, act: Act::Move(Motion::Up) },
        None,
        Seq::<Cell>::empty(),
        false,
        false,
    ).then == Then::Above { rows: 399 }) by (compute_only);
    assert(spec_apply(
        spec_text(seq!['a', '\n', 'b']),
        spec_normal(2),
        Command { count: Some(501), register: None, act: Act::Move(Motion::Up) },
        None,
        Seq::<Cell>::empty(),
        false,
        false,
    ).then == Then::Above { rows: 500 }) by (compute_only);
    // From the messages `j` leads to the first line, in Normal.
    assert(spec_from_above(spec_text(seq!['a', 'b', '\n', 'c', 'd']), spec_insert(4))
        == spec_normal(0)) by (compute_only);
    assert(spec_from_above(spec_text(seq!['a', 'b', '\n', 'c', 'd']), spec_normal(1))
        == spec_normal(1)) by (compute_only);
    assert(spec_from_above(spec_text(seq!['a', 'b', '\n', 'c', 'd']), spec_insert(2))
        == spec_normal(1)) by (compute_only);
    assert(spec_from_above(spec_text(seq!['\n', 'c']), spec_insert(2)) == spec_normal(0))
        by (compute_only);
    assert(spec_from_above(Seq::<Cell>::empty(), spec_insert(0)) == spec_normal(0))
        by (compute_only);
    // As far as the first line it stays in the text.
    assert(spec_apply(
        spec_text(seq!['a', '\n', 'b', '\n', 'c']),
        spec_normal(4),
        spec_command(Mode::Normal, seq!['2', 'k']),
        None,
        Seq::<Cell>::empty(),
        false,
        false,
    ) == spec_stands(Place { caret: 0, goal: Some(Goal::Column(0)), ..spec_normal(4) })) by (compute_only);
}

/// VI-7, in values: what an operator takes with a motion.
#[verusfmt::skip]
proof fn lemma_vi7_operators_in_values() {
    // `w` takes up to the next word, `e` its last character too.
    assert(spec_edits(seq!['a', 'b', ' ', 'c', 'd'], spec_normal(0), seq!['d', 'w'], seq!['c', 'd'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', ' ', 'c', 'd'], spec_normal(0), seq!['d', 'e'], seq![' ', 'c', 'd'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', ' ', 'c', 'd'], spec_normal(3), seq!['d', 'w'], seq!['a', 'b', ' '], 2)) by (compute_only);
    // `w` stays in the line where its last word ends it, and takes an empty
    // line.
    assert(spec_edits(seq!['a', 'b', '\n', 'c', 'd'], spec_normal(0), seq!['d', 'w'], seq!['\n', 'c', 'd'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', ' ', 'b', '\n', 'c'], spec_normal(0), seq!['d', '2', 'w'], seq!['\n', 'c'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', ' ', 'b', '\n', 'c'], spec_normal(0), seq!['2', 'd', 'w'], seq!['\n', 'c'], 0)) by (compute_only);
    assert(spec_edits(seq!['\n', 'b'], spec_normal(0), seq!['d', 'w'], seq!['b'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', '\n', 'b', '\n', 'c'], spec_normal(0), seq!['d', '2', 'w'], seq!['c'], 0)) by (compute_only);
    // `c w` on a word is `c e`, and stays in a word whose end the caret is on.
    assert(spec_edits(seq!['a', 'b', ' ', 'c', 'd'], spec_normal(0), seq!['c', 'w'], seq![' ', 'c', 'd'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', ' ', 'b'], spec_normal(0), seq!['c', 'w'], seq![' ', 'b'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', ' ', 'b', ' ', 'c'], spec_normal(0), seq!['c', '2', 'w'], seq![' ', 'c'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', ' ', ' ', 'c', 'd'], spec_normal(2), seq!['c', 'w'], seq!['a', 'b', 'c', 'd'], 2)) by (compute_only);
    assert(spec_edits(seq!['a', '.', 'b'], spec_normal(0), seq!['c', 'W'], Seq::<char>::empty(), 0)) by (compute_only);
    // `h l 0 b F T` take the text up to where they lead.
    assert(spec_edits(seq!['a', 'b', ' ', 'c', 'd'], spec_normal(3), seq!['d', 'h'], seq!['a', 'b', 'c', 'd'], 2)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', ' ', 'c', 'd'], spec_normal(3), seq!['d', '0'], seq!['c', 'd'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', ' ', 'c', 'd'], spec_normal(3), seq!['d', 'b'], seq!['c', 'd'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', '.', 'b', '.', 'c'], spec_normal(4), seq!['d', 'F', '.'], seq!['a', '.', 'b', 'c'], 3)) by (compute_only);
    assert(spec_edits(seq!['a', '.', 'b', '.', 'c'], spec_normal(4), seq!['d', '2', 'T', '.'], seq!['a', '.', 'c'], 2)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c'], spec_normal(1), seq!['d', 'l'], seq!['a', '\n', 'c'], 0)) by (compute_only);
    // `$ % f t` take the character there too.
    assert(spec_edits(seq!['a', 'b', ' ', 'c', 'd'], spec_normal(3), seq!['d', '$'], seq!['a', 'b', ' '], 2)) by (compute_only);
    assert(spec_edits(seq!['a', '(', 'b', ')', 'c'], spec_normal(1), seq!['d', '%'], seq!['a', 'c'], 1)) by (compute_only);
    assert(spec_edits(seq!['a', '.', 'b', '.', 'c'], spec_normal(0), seq!['d', 'f', '.'], seq!['b', '.', 'c'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', '.', 'b', '.', 'c'], spec_normal(0), seq!['d', 't', '.'], seq!['.', 'b', '.', 'c'], 0)) by (compute_only);
    // `j k g g G` take whole lines.
    assert(spec_edits(seq!['a', 'b', '\n', 'c', '\n', 'd'], spec_normal(1), seq!['d', 'j'], seq!['d'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c', '\n', 'd'], spec_normal(3), seq!['d', 'k'], seq!['d'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', '\n', 'b', '\n', 'c'], spec_normal(2), seq!['d', 'G'], seq!['a'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', '\n', 'b', '\n', 'c'], spec_normal(2), seq!['d', 'g', 'g'], seq!['c'], 0)) by (compute_only);
    // `}` stops before the empty line, or takes the text to its end.
    assert(spec_edits(seq!['a', '\n', 'b', '\n', '\n', 'c'], spec_normal(0), seq!['d', '}'], seq!['\n', 'c'], 0)) by (compute_only);
    assert(spec_edits(seq!['x', 'a', '\n', 'b', '\n', '\n', 'c'], spec_normal(1), seq!['d', '}'], seq!['x', '\n', '\n', 'c'], 0)) by (compute_only);
    assert(spec_edits(seq!['x', 'a', '\n', 'b'], spec_normal(1), seq!['d', '}'], seq!['x'], 0)) by (compute_only);
    // Whole lines instead, only for what begins where its line's text does and
    // leaves nothing but blanks behind it.
    assert(spec_edits(seq!['a', 'b', '\n', 'c', 'd', ' ', '\n', 'e', 'f'], spec_normal(0), seq!['d', '2', 'e'], seq!['e', 'f'], 0)) by (compute_only);
    assert(spec_edits(seq![' ', 'a', 'b', '\n', 'c', 'd', '\n', 'e', 'f'], spec_normal(1), seq!['d', '2', 'e'], seq!['e', 'f'], 0)) by (compute_only);
    assert(spec_edits(seq!['x', 'a', 'b', '\n', 'c', 'd', '\n', 'e', 'f'], spec_normal(1), seq!['d', '2', 'e'], seq!['x', '\n', 'e', 'f'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c', 'd', ' ', 'e', 'f'], spec_normal(0), seq!['d', '2', 'e'], seq![' ', 'e', 'f'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c', 'd', '\n', 'e', 'f'], spec_normal(0), seq!['c', '2', 'e'], seq!['\n', 'e', 'f'], 0)) by (compute_only);
}

/// VI-8, in values: what an object names.
#[verusfmt::skip]
proof fn lemma_vi8_objects_in_values() {
    // `i w` and `a w`.
    assert(spec_edits(seq!['a', 'b', ' ', 'c', 'd', ' ', 'e', 'f'], spec_normal(3), seq!['d', 'i', 'w'], seq!['a', 'b', ' ', ' ', 'e', 'f'], 3)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', ' ', 'c', 'd', ' ', 'e', 'f'], spec_normal(4), seq!['d', 'a', 'w'], seq!['a', 'b', ' ', 'e', 'f'], 3)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', ' ', 'c', 'd'], spec_normal(3), seq!['d', 'a', 'w'], seq!['a', 'b'], 1)) by (compute_only);
    assert(spec_edits(seq![' ', 'a', 'b', '\n', 'c'], spec_normal(1), seq!['d', 'a', 'w'], seq![' ', '\n', 'c'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', ' ', 'c', 'd'], spec_normal(2), seq!['d', 'a', 'w'], seq!['a', 'b'], 1)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', ' ', ' ', '\n', 'c'], spec_normal(2), seq!['d', 'a', 'w'], seq!['a', 'b', ' ', ' ', '\n', 'c'], 2)) by (compute_only);
    assert(spec_edits(seq!['a', '.', 'b', ' ', 'c'], spec_normal(0), seq!['d', 'a', 'W'], seq!['c'], 0)) by (compute_only);
    // Quotations are paired from the line's start; the caret's, or else the
    // next.
    assert(spec_edits(seq!['x', ' ', '"', 'a', 'b', '"', ' ', 'y'], spec_normal(0), seq!['d', 'i', '"'], seq!['x', ' ', '"', '"', ' ', 'y'], 3)) by (compute_only);
    assert(spec_edits(seq!['x', ' ', '"', 'a', 'b', '"', ' ', 'y'], spec_normal(4), seq!['d', 'a', '"'], seq!['x', ' ', 'y'], 2)) by (compute_only);
    assert(spec_edits(seq!['x', ' ', '"', 'a', 'b', '"'], spec_normal(3), seq!['d', 'a', '"'], seq!['x'], 0)) by (compute_only);
    assert(spec_edits(seq!['"', 'a', '"', ' ', 'b', ' ', '"', 'c', '"'], spec_normal(4), seq!['d', 'i', '"'], seq!['"', 'a', '"', ' ', 'b', ' ', '"', '"'], 7)) by (compute_only);
    // Brackets are those around the caret, with all between them.
    assert(spec_edits(seq!['(', 'a', '(', 'b', ')', 'c', ')'], spec_normal(3), seq!['d', 'i', '('], seq!['(', 'a', '(', ')', 'c', ')'], 3)) by (compute_only);
    assert(spec_edits(seq!['(', 'a', '(', 'b', ')', 'c', ')'], spec_normal(3), seq!['d', 'a', '('], seq!['(', 'a', 'c', ')'], 2)) by (compute_only);
    assert(spec_edits(seq!['(', 'a', '(', 'b', ')', 'c', ')'], spec_normal(5), seq!['d', 'i', '('], seq!['(', ')'], 1)) by (compute_only);
    assert(spec_edits(seq!['(', 'a', '(', 'b', ')', 'c', ')'], spec_normal(0), seq!['d', 'a', '('], Seq::<char>::empty(), 0)) by (compute_only);
    assert(spec_edits(seq!['a', ' ', '(', 'b', ')'], spec_normal(0), seq!['d', 'i', '('], seq!['a', ' ', '(', 'b', ')'], 0)) by (compute_only);
    assert(spec_edits(seq!['[', 'a', '\n', 'b', ']'], spec_normal(1), seq!['d', 'i', '['], seq!['[', ']'], 1)) by (compute_only);
}

/// VI-9, in values: what operators do.
#[verusfmt::skip]
proof fn lemma_vi9_operators_in_values() {
    // Deleted lines go with one break, and the caret goes to the text of the
    // line that took their place, or of the last.
    assert(spec_edits(seq!['a', '\n', ' ', ' ', 'b', '\n', 'c'], spec_normal(0), seq!['d', 'd'], seq![' ', ' ', 'b', '\n', 'c'], 2)) by (compute_only);
    assert(spec_edits(seq!['a', '\n', ' ', ' ', 'b', '\n', 'c'], spec_normal(6), seq!['d', 'd'], seq!['a', '\n', ' ', ' ', 'b'], 4)) by (compute_only);
    assert(spec_edits(seq!['a', '\n', 'b', '\n', 'c'], spec_normal(0), seq!['2', 'd', 'd'], seq!['c'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', '\n', 'b'], spec_normal(2), seq!['9', 'd', 'd'], seq!['a'], 0)) by (compute_only);
    assert(spec_edits(seq!['a'], spec_normal(0), seq!['d', 'd'], Seq::<char>::empty(), 0)) by (compute_only);
    // Changed lines leave one empty line.
    assert(spec_edits(seq!['a', '\n', 'b', '\n', 'c'], spec_normal(2), seq!['c', 'c'], seq!['a', '\n', '\n', 'c'], 2)) by (compute_only);
    assert(spec_edits(seq!['a', '\n', 'b', '\n', 'c'], spec_normal(0), seq!['2', 'c', 'c'], seq!['\n', 'c'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', '\n', 'b'], spec_normal(0), seq!['c', 'j'], Seq::<char>::empty(), 0)) by (compute_only);
    // `x`, `X`, `D`, `C`, `s`, `S`.
    assert(spec_edits(seq!['a', 'b', '\n', 'c'], spec_normal(1), seq!['x'], seq!['a', '\n', 'c'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', 'c'], spec_normal(2), seq!['X'], seq!['a', 'c'], 1)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', 'c'], spec_normal(1), seq!['D'], seq!['a'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', 'c'], spec_normal(1), seq!['C'], seq!['a'], 1)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', 'c'], spec_normal(0), seq!['2', 's'], seq!['c'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', 'c'], spec_normal(1), seq!['S'], Seq::<char>::empty(), 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', 'c'], spec_normal(0), seq!['9', 'x'], Seq::<char>::empty(), 0)) by (compute_only);
    // `>` and `<`: two blanks, and none on an empty line.
    assert(spec_edits(seq!['a', '\n', '\n', 'b'], spec_normal(0), seq!['3', '>', '>'], seq![' ', ' ', 'a', '\n', '\n', ' ', ' ', 'b'], 2)) by (compute_only);
    assert(spec_edits(seq![' ', ' ', ' ', 'a'], spec_normal(3), seq!['<', '<'], seq![' ', 'a'], 1)) by (compute_only);
    assert(spec_edits(seq![' ', 'a', '\n', 'b'], spec_normal(0), seq!['<', 'j'], seq!['a', '\n', 'b'], 0)) by (compute_only);
    assert(spec_edits(seq![' ', ' '], spec_normal(1), seq!['<', '<'], Seq::<char>::empty(), 0)) by (compute_only);
    assert(spec_edits(seq!['a', '\n', 'b'], spec_between(Mode::Visual, 0, 2), seq!['2', '>'], seq![' ', ' ', ' ', ' ', 'a', '\n', ' ', ' ', ' ', ' ', 'b'], 4)) by (compute_only);
    assert(spec_edits(seq!['a', '\n', 'b'], spec_between(Mode::VisualLine, 2, 2), seq!['>'], seq!['a', '\n', ' ', ' ', 'b'], 4)) by (compute_only);
    // A yank and another case leave the text its places.
    assert(spec_edits(seq!['a', 'b', ' ', 'c', 'd'], spec_normal(3), seq!['y', 'b'], seq!['a', 'b', ' ', 'c', 'd'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c'], spec_normal(1), seq!['y', 'y'], seq!['a', 'b', '\n', 'c'], 1)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c', 'd'], spec_normal(4), seq!['y', 'k'], seq!['a', 'b', '\n', 'c', 'd'], 1)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', ' ', 'c', 'd'], spec_normal(4), seq!['g', 'u', 'i', 'w'], seq!['a', 'b', ' ', 'c', 'd'], 3)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c', 'd'], spec_between(Mode::Visual, 1, 3), seq!['y'], seq!['a', 'b', '\n', 'c', 'd'], 1)) by (compute_only);
    // In Visual Line the caret goes to the start of the first line.
    assert(spec_edits(seq!['a', 'b', '\n', 'c', 'd'], spec_between(Mode::VisualLine, 1, 4), seq!['y'], seq!['a', 'b', '\n', 'c', 'd'], 0)) by (compute_only);
    assert(spec_edits(seq![' ', ' ', 'a', 'b', '\n', 'c', 'd'], spec_between(Mode::VisualLine, 3, 3), seq!['y'], seq![' ', ' ', 'a', 'b', '\n', 'c', 'd'], 0)) by (compute_only);
    assert(spec_edits(seq!['x', '\n', ' ', ' ', 'a', 'b', '\n', 'c', 'd'], spec_between(Mode::VisualLine, 5, 8), seq!['u'], seq!['x', '\n', ' ', ' ', 'a', 'b', '\n', 'c', 'd'], 2)) by (compute_only);
    assert(spec_edits(seq![' ', ' ', 'a', 'b', '\n', 'c', 'd'], spec_between(Mode::VisualLine, 3, 6), seq!['~'], seq![' ', ' ', 'a', 'b', '\n', 'c', 'd'], 0)) by (compute_only);
    // Another case of lines, by the operator's own key, takes it to the first
    // character of the first that is not blank; with a motion it goes back to
    // where what was taken began.
    assert(spec_edits(seq![' ', ' ', 'a', 'b', '\n', ' ', 'c', 'd'], spec_normal(3), seq!['g', '~', '~'], seq![' ', ' ', 'a', 'b', '\n', ' ', 'c', 'd'], 2)) by (compute_only);
    assert(spec_edits(seq![' ', ' ', 'a', 'b', '\n', ' ', 'c', 'd'], spec_normal(3), seq!['g', 'u', 'u'], seq![' ', ' ', 'a', 'b', '\n', ' ', 'c', 'd'], 2)) by (compute_only);
    assert(spec_edits(seq![' ', ' ', 'a', 'b', '\n', ' ', 'c', 'd'], spec_normal(7), seq!['g', 'U', 'U'], seq![' ', ' ', 'a', 'b', '\n', ' ', 'c', 'd'], 6)) by (compute_only);
    assert(spec_edits(seq![' ', ' ', 'a', 'b', '\n', ' ', 'c', 'd'], spec_normal(3), seq!['y', 'y'], seq![' ', ' ', 'a', 'b', '\n', ' ', 'c', 'd'], 3)) by (compute_only);
    assert(spec_edits(seq![' ', ' ', 'a', 'b', '\n', ' ', 'c', 'd'], spec_normal(3), seq!['g', 'u', 'j'], seq![' ', ' ', 'a', 'b', '\n', ' ', 'c', 'd'], 3)) by (compute_only);
    assert(spec_edits(seq!['\n', 'a', 'b'], spec_normal(0), seq!['g', 'u', 'u'], seq!['\n', 'a', 'b'], 0)) by (compute_only);
    // A selection, whole lines in Visual Line.
    assert(spec_edits(seq!['a', 'b', 'c', 'd'], spec_between(Mode::Visual, 1, 2), seq!['d'], seq!['a', 'd'], 1)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c', 'd', '\n', 'e'], spec_between(Mode::VisualLine, 1, 3), seq!['d'], seq!['e'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c', 'd'], spec_between(Mode::Visual, 1, 2), seq!['d'], seq!['a', 'c', 'd'], 1)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c', 'd', '\n', 'e'], spec_between(Mode::VisualLine, 4, 4), seq!['c'], seq!['a', 'b', '\n', '\n', 'e'], 3)) by (compute_only);
    // What is kept is the old cell, so a mention stays one.
    assert(spec_apply(
        spec_text(seq!['a', 'b']),
        spec_normal(0),
        spec_command(Mode::Normal, seq!['>', '>']),
        None,
        Seq::<Cell>::empty(),
        false,
        false,
    ).edit == Some(
        Change {
            from: 0,
            to: 2,
            with: seq![Piece::New(' '), Piece::New(' '), Piece::Old(0), Piece::Old(1)],
        },
    )) by (compute_only);
    assert(spec_apply(
        spec_text(seq!['a', 'b']),
        spec_normal(0),
        spec_command(Mode::Normal, seq!['g', 'U', 'U']),
        None,
        Seq::<Cell>::empty(),
        false,
        false,
    ).edit == Some(Change { from: 0, to: 2, with: seq![Piece::Upper(0), Piece::Upper(1)] }))
        by (compute_only);
}

/// VI-10, in values: what `p` and `P` leave.
#[verusfmt::skip]
proof fn lemma_vi10_puts_in_values() {
    // Characters after the caret and before it.
    assert(spec_leaves(seq!['a', 'b'], spec_normal(0), seq!['p'], (seq!['x', 'y'], false), seq!['a', 'x', 'y', 'b'], 2)) by (compute_only);
    assert(spec_leaves(seq!['a', 'b'], spec_normal(1), seq!['P'], (seq!['x', 'y'], false), seq!['a', 'x', 'y', 'b'], 2)) by (compute_only);
    assert(spec_leaves(seq!['a', 'b'], spec_normal(0), seq!['2', 'p'], (seq!['x', 'y'], false), seq!['a', 'x', 'y', 'x', 'y', 'b'], 4)) by (compute_only);
    assert(spec_leaves(Seq::<char>::empty(), spec_normal(0), seq!['p'], (seq!['x', 'y'], false), seq!['x', 'y'], 1)) by (compute_only);
    assert(spec_leaves(seq!['a', 'b'], spec_normal(0), seq!['p'], (seq!['x', '\n', 'y'], false), seq!['a', 'x', '\n', 'y', 'b'], 1)) by (compute_only);
    // Lines below the caret's line and above it.
    assert(spec_leaves(seq!['a', '\n', 'b'], spec_normal(0), seq!['p'], (seq![' ', ' ', 'x'], true), seq!['a', '\n', ' ', ' ', 'x', '\n', 'b'], 4)) by (compute_only);
    assert(spec_leaves(seq!['a', '\n', 'b'], spec_normal(2), seq!['P'], (seq![' ', ' ', 'x'], true), seq!['a', '\n', ' ', ' ', 'x', '\n', 'b'], 4)) by (compute_only);
    assert(spec_leaves(seq!['a', '\n', 'b'], spec_normal(2), seq!['p'], (seq!['x'], true), seq!['a', '\n', 'b', '\n', 'x'], 4)) by (compute_only);
    assert(spec_leaves(seq!['a', '\n', 'b'], spec_normal(0), seq!['2', 'P'], (seq!['x'], true), seq!['x', '\n', 'x', '\n', 'a', '\n', 'b'], 0)) by (compute_only);
    // In place of a selection.
    assert(spec_leaves(seq!['a', 'b', 'c'], spec_between(Mode::Visual, 1, 1), seq!['p'], (seq!['x', 'y'], false), seq!['a', 'x', 'y', 'c'], 2)) by (compute_only);
    assert(spec_leaves(seq!['a', 'b', 'c'], spec_between(Mode::Visual, 1, 1), seq!['P'], (seq!['x', 'y'], false), seq!['a', 'x', 'y', 'c'], 2)) by (compute_only);
    assert(spec_leaves(seq!['a', 'b', 'c'], spec_between(Mode::Visual, 1, 1), seq!['p'], (seq!['x'], true), seq!['a', '\n', 'x', '\n', 'c'], 2)) by (compute_only);
    assert(spec_leaves(seq!['a', '\n', 'b', '\n', 'c'], spec_between(Mode::VisualLine, 2, 2), seq!['p'], (seq!['x'], true), seq!['a', '\n', 'x', '\n', 'c'], 2)) by (compute_only);
    assert(spec_leaves(seq!['a', '\n', 'b', '\n', 'c'], spec_between(Mode::VisualLine, 2, 2), seq!['2', 'p'], (seq!['x'], true), seq!['a', '\n', 'x', '\n', 'x', '\n', 'c'], 2)) by (compute_only);
    assert(spec_leaves(seq!['a', '\n', 'b', '\n', 'c'], spec_between(Mode::VisualLine, 2, 2), seq!['p'], (seq!['x', 'y'], false), seq!['a', '\n', 'x', 'y', '\n', 'c'], 3)) by (compute_only);
    // By `ctrl-r` in Insert: at the caret, which stays behind it, and lines
    // with a break behind them.
    assert(spec_inserts(seq!['a', 'b'], 1, (seq!['x', 'y'], false), seq!['a', 'x', 'y', 'b'], 3)) by (compute_only);
    assert(spec_inserts(seq!['a', 'b'], 2, (seq!['x', 'y'], false), seq!['a', 'b', 'x', 'y'], 4)) by (compute_only);
    assert(spec_inserts(Seq::<char>::empty(), 0, (seq!['x', 'y'], false), seq!['x', 'y'], 2)) by (compute_only);
    assert(spec_inserts(seq!['a', 'b'], 1, (seq!['x', '\n', 'y'], false), seq!['a', 'x', '\n', 'y', 'b'], 4)) by (compute_only);
    assert(spec_inserts(seq!['a', 'b'], 1, (seq!['x', 'y'], true), seq!['a', 'x', 'y', '\n', 'b'], 4)) by (compute_only);
    assert(spec_inserts(seq!['a', 'b'], 2, (seq!['x', 'y'], true), seq!['a', 'b', 'x', 'y', '\n'], 5)) by (compute_only);
    assert(spec_inserts(seq!['a', 'b'], 1, (seq![' ', ' ', 'x', '\n', 'y'], true), seq!['a', ' ', ' ', 'x', '\n', 'y', '\n', 'b'], 7)) by (compute_only);
    assert(spec_inserts(seq!['a', 'b'], 1, (Seq::<char>::empty(), true), seq!['a', '\n', 'b'], 2)) by (compute_only);
    assert(spec_inserts(seq!['a', 'b'], 1, (Seq::<char>::empty(), false), seq!['a', 'b'], 1)) by (compute_only);
    // An empty register puts nothing.
    assert(spec_leaves(seq!['a', 'b'], spec_normal(0), seq!['p'], (Seq::<char>::empty(), false), seq!['a', 'b'], 0)) by (compute_only);
}

/// VI-11, in values: what `J` leaves.
#[verusfmt::skip]
proof fn lemma_vi11_joins_in_values() {
    // One space, but not after a blank, before `)`, before an empty line or at
    // the start.
    assert(spec_edits(seq!['a', 'b', '\n', 'c', 'd'], spec_normal(0), seq!['J'], seq!['a', 'b', ' ', 'c', 'd'], 2)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', ' ', ' ', 'c', 'd'], spec_normal(0), seq!['J'], seq!['a', 'b', ' ', 'c', 'd'], 2)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', ' ', '\n', 'c', 'd'], spec_normal(0), seq!['J'], seq!['a', 'b', ' ', 'c', 'd'], 3)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', ')', 'c'], spec_normal(0), seq!['J'], seq!['a', 'b', ')', 'c'], 2)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', '\n', 'c', 'd'], spec_normal(0), seq!['J'], seq!['a', 'b', '\n', 'c', 'd'], 1)) by (compute_only);
    assert(spec_edits(seq!['\n', 'a', 'b'], spec_normal(0), seq!['J'], seq!['a', 'b'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', ' ', ' ', '\n', 'c'], spec_normal(0), seq!['J'], seq!['a', 'b', '\n', 'c'], 1)) by (compute_only);
    // As many lines as the count says, or as there are.
    assert(spec_edits(seq!['a', '\n', 'b', '\n', 'c'], spec_normal(0), seq!['2', 'J'], seq!['a', ' ', 'b', '\n', 'c'], 1)) by (compute_only);
    assert(spec_edits(seq!['a', '\n', 'b', '\n', 'c'], spec_normal(0), seq!['3', 'J'], seq!['a', ' ', 'b', ' ', 'c'], 3)) by (compute_only);
    assert(spec_edits(seq!['a', '\n', 'b', '\n', 'c'], spec_normal(0), seq!['9', 'J'], seq!['a', ' ', 'b', ' ', 'c'], 3)) by (compute_only);
    assert(spec_edits(seq!['a', '\n', 'b'], spec_normal(2), seq!['J'], seq!['a', '\n', 'b'], 2)) by (compute_only);
    assert(spec_edits(seq!['a', ' ', '\n', '\n', 'b'], spec_normal(0), seq!['3', 'J'], seq!['a', ' ', 'b'], 2)) by (compute_only);
    // As many lines as are selected, and at least two.
    assert(spec_edits(seq!['a', '\n', 'b', '\n', 'c'], spec_between(Mode::VisualLine, 0, 4), seq!['J'], seq!['a', ' ', 'b', ' ', 'c'], 3)) by (compute_only);
    assert(spec_edits(seq!['a', '\n', '\n', '\n', 'b'], spec_between(Mode::VisualLine, 0, 3), seq!['J'], seq!['a', '\n', 'b'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', '\n', 'b', '\n', 'c'], spec_between(Mode::Visual, 0, 0), seq!['J'], seq!['a', ' ', 'b', '\n', 'c'], 1)) by (compute_only);
    assert(spec_edits(seq!['a', '\n', 'b', '\n', 'c'], spec_between(Mode::Visual, 0, 1), seq!['J'], seq!['a', ' ', 'b', '\n', 'c'], 1)) by (compute_only);
}

/// VI-12, in values: the other commands.
#[verusfmt::skip]
proof fn lemma_vi12_other_commands_in_values() {
    // `r` and `~`.
    assert(spec_edits(seq!['a', 'b', 'c'], spec_normal(0), seq!['r', 'x'], seq!['x', 'b', 'c'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', 'c'], spec_normal(0), seq!['2', 'r', 'x'], seq!['x', 'x', 'c'], 1)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', 'c'], spec_normal(1), seq!['3', 'r', 'x'], seq!['a', 'b', 'c'], 1)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c'], spec_normal(0), seq!['3', 'r', 'x'], seq!['a', 'b', '\n', 'c'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c', 'd'], spec_between(Mode::Visual, 0, 4), seq!['r', 'x'], seq!['x', 'x', '\n', 'x', 'x'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c', 'd'], spec_between(Mode::VisualLine, 0, 0), seq!['r', 'x'], seq!['x', 'x', '\n', 'c', 'd'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c', 'd'], spec_between(Mode::Visual, 2, 3), seq!['r', 'x'], seq!['a', 'b', '\n', 'x', 'd'], 1)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', 'c'], spec_normal(0), seq!['2', '~'], seq!['a', 'b', 'c'], 2)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c'], spec_normal(0), seq!['9', '~'], seq!['a', 'b', '\n', 'c'], 1)) by (compute_only);
    // `i a I A o O`.
    assert(spec_edits(seq![' ', ' ', 'a', 'b', '\n', 'c'], spec_normal(3), seq!['i'], seq![' ', ' ', 'a', 'b', '\n', 'c'], 3)) by (compute_only);
    assert(spec_edits(seq![' ', ' ', 'a', 'b', '\n', 'c'], spec_normal(3), seq!['a'], seq![' ', ' ', 'a', 'b', '\n', 'c'], 4)) by (compute_only);
    assert(spec_edits(seq![' ', ' ', 'a', 'b', '\n', 'c'], spec_normal(3), seq!['I'], seq![' ', ' ', 'a', 'b', '\n', 'c'], 2)) by (compute_only);
    assert(spec_edits(seq![' ', ' ', 'a', 'b', '\n', 'c'], spec_normal(2), seq!['A'], seq![' ', ' ', 'a', 'b', '\n', 'c'], 4)) by (compute_only);
    assert(spec_edits(seq![' ', ' ', 'a', 'b', '\n', 'c'], spec_normal(2), seq!['o'], seq![' ', ' ', 'a', 'b', '\n', '\n', 'c'], 5)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c'], spec_normal(3), seq!['O'], seq!['a', 'b', '\n', '\n', 'c'], 3)) by (compute_only);
    // `v`, `V`, `o` and an object in Visual.
    assert(spec_edits(seq!['a', 'b', '\n', 'c'], spec_between(Mode::Visual, 0, 2), seq!['v'], seq!['a', 'b', '\n', 'c'], 1)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', '\n', 'c'], spec_between(Mode::Visual, 0, 2), seq!['o'], seq!['a', 'b', '\n', 'c'], 0)) by (compute_only);
    assert(spec_edits(seq!['a', 'b', ' ', 'c', 'd'], spec_between(Mode::Visual, 0, 3), seq!['i', 'w'], seq!['a', 'b', ' ', 'c', 'd'], 4)) by (compute_only);
    // `escape` from Insert goes one back, but not past the line's start; in
    // Normal it is the shell's.
    assert(spec_apply(
        spec_text(seq!['a', '\n', 'b']),
        spec_insert(3),
        Command { count: None, register: None, act: Act::Escape },
        None,
        Seq::<Cell>::empty(),
        false,
        false,
    ) == spec_stands(spec_normal(2))) by (compute_only);
    assert(spec_apply(
        spec_text(seq!['a', '\n', 'b']),
        spec_insert(2),
        Command { count: None, register: None, act: Act::Escape },
        None,
        Seq::<Cell>::empty(),
        false,
        false,
    ) == spec_stands(spec_normal(2))) by (compute_only);
    assert(spec_apply(
        spec_text(seq!['a', '\n', 'b']),
        spec_normal(2),
        Command { count: None, register: None, act: Act::Escape },
        None,
        Seq::<Cell>::empty(),
        false,
        false,
    ) == spec_then(spec_normal(2), Then::Leave)) by (compute_only);
}

/// What a command does in Normal on the second character of a text of two.
pub closed spec fn spec_read_alone(act: Act, read_only: bool) -> Done {
    spec_apply(
        spec_text(seq!['a', 'b']),
        spec_normal(1),
        Command { count: None, register: None, act },
        None,
        Seq::<Cell>::empty(),
        false,
        read_only,
    )
}

/// VI-14, in values: in a text that is read alone `u`, `ctrl-r`, `.` and
/// `enter` do nothing, and `escape` and `/` are still the shell's.
#[verusfmt::skip]
proof fn lemma_vi14_read_alone_in_values() {
    assert(spec_read_alone(Act::Undo, true) == spec_stands(spec_normal(1))) by (compute_only);
    assert(spec_read_alone(Act::Redo, true) == spec_stands(spec_normal(1))) by (compute_only);
    assert(spec_read_alone(Act::Repeat, true) == spec_stands(spec_normal(1))) by (compute_only);
    assert(spec_read_alone(Act::Send, true) == spec_stands(spec_normal(1))) by (compute_only);
    assert(spec_read_alone(Act::Join, true) == spec_stands(spec_normal(1))) by (compute_only);
    assert(spec_read_alone(Act::Undo, false) == spec_then(spec_normal(1), Then::Undo)) by (compute_only);
    assert(spec_read_alone(Act::Send, false) == spec_then(spec_normal(1), Then::Send)) by (compute_only);
    assert(spec_read_alone(Act::Escape, true) == spec_then(spec_normal(1), Then::Leave)) by (compute_only);
    assert(spec_read_alone(Act::Search, true) == spec_then(spec_normal(1), Then::Search)) by (compute_only);
}

/// VI-15, in values: what is yanked, and what is not.
#[verusfmt::skip]
proof fn lemma_vi15_yanks_in_values() {
    assert(spec_yanks(seq!['(', ')'], spec_normal(0), seq!['c', 'i', '(']) == None::<Span>) by (compute_only);
    assert(spec_yanks(seq!['a', 'b', ' ', 'c', 'd'], spec_normal(0), seq!['d', 'w']) == Some(Span { from: 0, to: 3, lines: false })) by (compute_only);
    assert(spec_yanks(seq!['a', 'b', ' ', 'c', 'd'], spec_normal(0), seq!['y', 'i', 'w']) == Some(Span { from: 0, to: 2, lines: false })) by (compute_only);
    assert(spec_yanks(seq!['a', '\n', 'b', '\n', 'c'], spec_normal(2), seq!['d', 'd']) == Some(Span { from: 2, to: 3, lines: true })) by (compute_only);
    assert(spec_yanks(seq!['a', '\n', 'b', '\n', 'c'], spec_normal(0), seq!['y', 'j']) == Some(Span { from: 0, to: 3, lines: true })) by (compute_only);
    assert(spec_yanks(seq!['a', '\n', '\n', 'b'], spec_normal(2), seq!['y', 'y']) == Some(Span { from: 2, to: 2, lines: true })) by (compute_only);
    assert(spec_yanks(seq!['a', 'b'], spec_normal(0), seq!['d', 'h']) == None::<Span>) by (compute_only);
    assert(spec_yanks(seq!['a', 'b'], spec_normal(0), seq!['r', 'x']) == None::<Span>) by (compute_only);
    assert(spec_yanks(seq!['a', 'b'], spec_normal(0), seq!['>', '>']) == None::<Span>) by (compute_only);
}

/// VI-16, in values: a pointer's selection, and a caret that rests.
proof fn lemma_vi16_a_pointer_in_values() {
    assert(spec_adopt(spec_text(seq!['a', 'b', 'c']), spec_normal(0), 1, 3, false) == spec_between(
        Mode::Visual,
        1,
        2,
    )) by (compute_only);
    assert(spec_adopt(spec_text(seq!['a', 'b', 'c']), spec_normal(0), 1, 3, true) == spec_between(
        Mode::Visual,
        2,
        1,
    )) by (compute_only);
    assert(spec_adopt(spec_text(seq!['a', 'b', 'c']), spec_normal(0), 3, 3, false) == spec_normal(
        2,
    )) by (compute_only);
    assert(spec_adopt(spec_text(seq!['a', 'b', 'c']), spec_insert(0), 1, 3, false) == spec_insert(
        3,
    )) by (compute_only);
    assert(spec_selection(
        spec_text(seq!['a', 'b', '\n', 'c']),
        spec_between(Mode::VisualLine, 1, 1),
    ) == Span { from: 0, to: 2, lines: true }) by (compute_only);
}

/// VI-17, in values: a yank without a name goes to `0` and the clipboard, a
/// removed text to neither, and what a put took the place of to the unnamed
/// register alone, whatever register it reads.
#[verusfmt::skip]
proof fn lemma_vi17_registers_in_values() {
    assert(spec_stores(Command { count: None, register: None, act: Act::Operate(Operator::Yank, Target::Lines) }) == Stores { named: None, zero: true, unnamed: true, clipboard: true }) by (compute_only);
    assert(spec_stores(Command { count: None, register: Some('a'), act: Act::Operate(Operator::Yank, Target::Lines) }) == Stores { named: Some('a'), zero: false, unnamed: true, clipboard: false }) by (compute_only);
    assert(spec_stores(Command { count: None, register: Some('_'), act: Act::Operate(Operator::Yank, Target::Lines) }) == Stores { named: None, zero: false, unnamed: false, clipboard: false }) by (compute_only);
    assert(spec_stores(Command { count: None, register: Some('+'), act: Act::Operate(Operator::Yank, Target::Lines) }) == Stores { named: None, zero: false, unnamed: true, clipboard: true }) by (compute_only);
    assert(spec_stores(Command { count: None, register: None, act: Act::Operate(Operator::Delete, Target::Selection) }) == Stores { named: None, zero: false, unnamed: true, clipboard: false }) by (compute_only);
    assert(spec_stores(Command { count: None, register: Some('"'), act: Act::Operate(Operator::Change, Target::Lines) }) == Stores { named: None, zero: false, unnamed: true, clipboard: false }) by (compute_only);
    assert(spec_stores(Command { count: None, register: Some('+'), act: Act::Operate(Operator::Delete, Target::Selection) }) == Stores { named: None, zero: false, unnamed: true, clipboard: true }) by (compute_only);
    assert(spec_stores(Command { count: None, register: Some('b'), act: Act::Operate(Operator::Change, Target::Lines) }) == Stores { named: Some('b'), zero: false, unnamed: true, clipboard: false }) by (compute_only);
    assert(spec_stores(Command { count: None, register: None, act: Act::Put { before: false } }) == Stores { named: None, zero: false, unnamed: true, clipboard: false }) by (compute_only);
    assert(spec_stores(Command { count: None, register: Some('+'), act: Act::Put { before: false } }) == Stores { named: None, zero: false, unnamed: true, clipboard: false }) by (compute_only);
    assert(spec_stores(Command { count: None, register: Some('*'), act: Act::Put { before: false } }) == Stores { named: None, zero: false, unnamed: true, clipboard: false }) by (compute_only);
    assert(spec_stores(Command { count: None, register: Some('a'), act: Act::Put { before: false } }) == Stores { named: None, zero: false, unnamed: true, clipboard: false }) by (compute_only);
    assert(spec_stores(Command { count: None, register: Some('0'), act: Act::Put { before: false } }) == Stores { named: None, zero: false, unnamed: true, clipboard: false }) by (compute_only);
    assert(spec_source(None, false) == Source::Unnamed) by (compute_only);
    assert(spec_source(Some('"'), true) == Source::Unnamed) by (compute_only);
    assert(spec_source(Some('0'), true) == Source::Named('0')) by (compute_only);
}

/// VI-18, in values: what `.` does after a Visual command.
#[verusfmt::skip]
proof fn lemma_vi18_again_in_values() {
    // On as many characters of one line, and on as many lines.
    assert(spec_again(spec_text(seq!['a', 'b', 'c', 'd']), spec_between(Mode::Visual, 1, 2), spec_command(spec_between(Mode::Visual, 1, 2).mode, seq!['d'])) == Again::Do(Command { count: Some(2), register: None, act: Act::Operate(Operator::Delete, Target::Motion(Motion::Right)) })) by (compute_only);
    assert(spec_again(spec_text(seq!['a', 'b', 'c', 'd']), spec_between(Mode::Visual, 1, 2), spec_command(spec_between(Mode::Visual, 1, 2).mode, seq!['r', 'x'])) == Again::Do(Command { count: Some(2), register: None, act: Act::ReplaceWith('x') })) by (compute_only);
    assert(spec_again(spec_text(seq!['a', '\n', 'b', '\n', 'c']), spec_between(Mode::VisualLine, 0, 2), spec_command(spec_between(Mode::VisualLine, 0, 2).mode, seq!['d'])) == Again::Do(Command { count: Some(2), register: None, act: Act::Operate(Operator::Delete, Target::Lines) })) by (compute_only);
    assert(spec_again(spec_text(seq!['a', 'b', '\n', 'c']), spec_between(Mode::Visual, 0, 1), spec_command(spec_between(Mode::Visual, 0, 1).mode, seq!['>'])) == Again::Do(Command { count: Some(1), register: None, act: Act::Operate(Operator::Indent, Target::Lines) })) by (compute_only);
    assert(spec_again(spec_text(seq!['a', 'b', '\n', 'c']), spec_between(Mode::Visual, 0, 2), spec_command(spec_between(Mode::Visual, 0, 2).mode, seq!['>'])) == Again::Do(Command { count: Some(1), register: None, act: Act::Operate(Operator::Indent, Target::Lines) })) by (compute_only);
    assert(spec_again(spec_text(seq!['a', '\n', 'b', '\n', 'c']), spec_between(Mode::Visual, 0, 4), spec_command(spec_between(Mode::Visual, 0, 4).mode, seq!['J'])) == Again::Do(Command { count: Some(3), register: None, act: Act::Join })) by (compute_only);
    // Nothing over parts of several lines, and what it was after a yank.
    assert(spec_again(spec_text(seq!['a', 'b', '\n', 'c', 'd']), spec_between(Mode::Visual, 1, 3), spec_command(spec_between(Mode::Visual, 1, 3).mode, seq!['d'])) == Again::Nothing) by (compute_only);
    assert(spec_again(spec_text(seq!['a', 'b', '\n', 'c', 'd']), spec_between(Mode::Visual, 1, 2), spec_command(spec_between(Mode::Visual, 1, 2).mode, seq!['d'])) == Again::Nothing) by (compute_only);
    assert(spec_again(spec_text(seq!['a', 'b', 'c', 'd']), spec_between(Mode::Visual, 1, 2), spec_command(spec_between(Mode::Visual, 1, 2).mode, seq!['y'])) == Again::Keep) by (compute_only);
    assert(spec_again(spec_text(seq!['a', 'b']), spec_normal(0), spec_command(spec_normal(0).mode, seq!['y', 'y'])) == Again::Keep) by (compute_only);
    // In Normal the command itself, and no motion.
    assert(spec_again(spec_text(seq!['a', 'b']), spec_normal(0), spec_command(spec_normal(0).mode, seq!['2', 'x'])) == Again::Do(Command { count: Some(2), register: None, act: Act::Operate(Operator::Delete, Target::Motion(Motion::Right)) })) by (compute_only);
    assert(spec_again(spec_text(seq!['a', 'b']), spec_normal(0), spec_command(spec_normal(0).mode, seq!['w'])) == Again::Keep) by (compute_only);
    assert(spec_again(spec_text(seq!['a', 'b']), spec_normal(0), spec_command(spec_normal(0).mode, seq!['R'])) == Again::Nothing) by (compute_only);
    // `ctrl-r` in Insert is part of what is typed.
    assert(spec_again(spec_text(seq!['a', 'b']), spec_insert(1), Command { count: None, register: Some('a'), act: Act::Put { before: true } }) == Again::Keep) by (compute_only);
    // A count of its own takes the place of the command's.
    assert(spec_repeated(spec_command(Mode::Normal, seq!['2', 'x']), Some(5)) == spec_command(
        Mode::Normal,
        seq!['5', 'x'],
    )) by (compute_only);
}

} // verus!
