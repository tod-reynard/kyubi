// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a key means where others may be pending: the bodies behind
//! [`press`](super::press) and the counts (component 123, VI-1 to VI-4).
//!
//! Each function carries out the specification function of the same name.
use vstd::prelude::*;

#[cfg(verus_only)]
use super::*;
use super::{
    Act, COUNT_MAX, Command, Find, InsertAt, Key, Mode, Motion, Object, Operator, Pending, Press,
    Stage, Target, no_keys,
};

verus! {

/// VI-2 and VI-21. A count with one digit more.
pub(super) fn digit(count: Option<u32>, d: u32) -> (r: u32)
    requires
        d <= 9,
    ensures
        Some(r) == spec_digit(count, d as int),
{
    match count {
        None => d,
        // Below a thousand no digit leads past the greatest count.
        Some(n) => if n < 1_000 {
            n * 10 + d
        } else {
            COUNT_MAX
        },
    }
}

/// VI-2. A count that is not above the greatest.
fn capped(n: u32) -> (r: u32)
    ensures
        r == spec_min(n as int, COUNT_MAX as int),
{
    if n < COUNT_MAX {
        n
    } else {
        COUNT_MAX
    }
}

/// VI-2. The product of the two counts of a command.
fn product(a: Option<u32>, b: Option<u32>) -> (r: Option<u32>)
    ensures
        r == spec_product(a, b),
{
    match (a, b) {
        (None, None) => None,
        (Some(n), None) | (None, Some(n)) => Some(capped(n)),
        (Some(n), Some(m)) => {
            if n == 0 || m == 0 {
                assert(n * m == 0) by (nonlinear_arith)
                    requires
                        n == 0 || m == 0,
                ;
                return Some(0);
            }
            let n0 = capped(n);
            let m0 = capped(m);
            proof {
                assert(n0 * m0 <= 9_999 * 9_999) by (nonlinear_arith)
                    requires
                        n0 <= 9_999,
                        m0 <= 9_999,
                ;
                if n > 9_999 || m > 9_999 {
                    assert(n * m >= 9_999 && n0 * m0 >= 9_999) by (nonlinear_arith)
                        requires
                            n >= 1,
                            m >= 1,
                            n0 >= 1,
                            m0 >= 1,
                            n >= 9_999 && n0 == 9_999 || m >= 9_999 && m0 == 9_999,
                    ;
                }
            }
            Some(capped(n0 * m0))
        },
    }
}

/// VI-2. The digit a character is.
fn digit_key(c: char) -> (r: Option<u32>)
    ensures
        r matches Some(d) ==> d <= 9 && spec_digit_key(c) == Some(d as int),
        r is None ==> spec_digit_key(c) is None,
{
    match c {
        '0' => Some(0),
        '1' => Some(1),
        '2' => Some(2),
        '3' => Some(3),
        '4' => Some(4),
        '5' => Some(5),
        '6' => Some(6),
        '7' => Some(7),
        '8' => Some(8),
        '9' => Some(9),
        _ => None,
    }
}

/// VI-1. What a character moves by, where it is no digit of a count.
fn motion_key(c: char) -> (r: Option<Motion>)
    ensures
        r == spec_motion_key(c),
{
    match c {
        'h' => Some(Motion::Left),
        'l' | ' ' => Some(Motion::Right),
        'j' => Some(Motion::Down),
        'k' => Some(Motion::Up),
        '0' => Some(Motion::LineStart),
        '^' => Some(Motion::FirstText),
        '$' => Some(Motion::LineEnd),
        'G' => Some(Motion::TextEnd),
        'w' => Some(Motion::Word { big: false }),
        'W' => Some(Motion::Word { big: true }),
        'e' => Some(Motion::WordEnd { big: false }),
        'E' => Some(Motion::WordEnd { big: true }),
        'b' => Some(Motion::WordBack { big: false }),
        'B' => Some(Motion::WordBack { big: true }),
        '}' => Some(Motion::ParaNext),
        '{' => Some(Motion::ParaBack),
        '%' => Some(Motion::Match),
        ';' => Some(Motion::FindAgain { back: false }),
        ',' => Some(Motion::FindAgain { back: true }),
        _ => None,
    }
}

/// VI-1. What a character names behind `i` or `a`.
fn object_key(c: char) -> (r: Option<Object>)
    ensures
        r == spec_object_key(c),
{
    match c {
        'w' => Some(Object::Word { big: false }),
        'W' => Some(Object::Word { big: true }),
        '"' | '\'' | '`' => Some(Object::Quote(c)),
        '(' | ')' | 'b' => Some(Object::Bracket('(')),
        '[' | ']' => Some(Object::Bracket('[')),
        '{' | '}' | 'B' => Some(Object::Bracket('{')),
        '<' | '>' => Some(Object::Bracket('<')),
        _ => None,
    }
}

/// VI-1. The operators that are one key.
fn operator_key(c: char) -> (r: Option<Operator>)
    ensures
        r == spec_operator_key(c),
{
    match c {
        'd' => Some(Operator::Delete),
        'c' => Some(Operator::Change),
        'y' => Some(Operator::Yank),
        '>' => Some(Operator::Indent),
        '<' => Some(Operator::Outdent),
        _ => None,
    }
}

/// VI-1. The operators behind `g`; in Visual the same keys alone.
fn case_key(c: char) -> (r: Option<Operator>)
    ensures
        r == spec_case_key(c),
{
    match c {
        '~' => Some(Operator::Swap),
        'u' => Some(Operator::Lower),
        'U' => Some(Operator::Upper),
        _ => None,
    }
}

/// VI-1. The keys that need another key behind them, but for `"`, `r`, `i`
/// and `a`.
fn stage_key(c: char) -> (r: Option<Stage>)
    ensures
        r == spec_stage_key(c),
{
    match c {
        'g' => Some(Stage::G),
        'f' => Some(Stage::Find { back: false, till: false }),
        'F' => Some(Stage::Find { back: true, till: false }),
        't' => Some(Stage::Find { back: false, till: true }),
        'T' => Some(Stage::Find { back: true, till: true }),
        _ => None,
    }
}

/// VI-1. The other keys of Normal that are a command.
fn normal_key(c: char) -> (r: Option<Act>)
    ensures
        r == spec_normal_key(c),
{
    match c {
        'i' => Some(Act::Insert(InsertAt::Caret)),
        'a' => Some(Act::Insert(InsertAt::After)),
        'I' => Some(Act::Insert(InsertAt::FirstText)),
        'A' => Some(Act::Insert(InsertAt::LineEnd)),
        'o' => Some(Act::Insert(InsertAt::Below)),
        'O' => Some(Act::Insert(InsertAt::Above)),
        'x' => Some(Act::Operate(Operator::Delete, Target::Motion(Motion::Right))),
        'X' => Some(Act::Operate(Operator::Delete, Target::Motion(Motion::Left))),
        's' => Some(Act::Operate(Operator::Change, Target::Motion(Motion::Right))),
        'S' => Some(Act::Operate(Operator::Change, Target::Lines)),
        'D' => Some(Act::Operate(Operator::Delete, Target::Motion(Motion::LineEnd))),
        'C' => Some(Act::Operate(Operator::Change, Target::Motion(Motion::LineEnd))),
        'Y' => Some(Act::Operate(Operator::Yank, Target::Lines)),
        'p' => Some(Act::Put { before: false }),
        'P' => Some(Act::Put { before: true }),
        'J' => Some(Act::Join),
        '~' => Some(Act::SwapCase),
        'u' => Some(Act::Undo),
        '.' => Some(Act::Repeat),
        'v' => Some(Act::Visual { lines: false }),
        'V' => Some(Act::Visual { lines: true }),
        'R' => Some(Act::Overtype),
        _ => None,
    }
}

/// VI-1. The other keys of Visual that are a command.
fn visual_key(c: char) -> (r: Option<Act>)
    ensures
        r == spec_visual_key(c),
{
    match c {
        'v' => Some(Act::Visual { lines: false }),
        'V' => Some(Act::Visual { lines: true }),
        'o' => Some(Act::SwapEnds),
        'x' => Some(Act::Operate(Operator::Delete, Target::Selection)),
        's' => Some(Act::Operate(Operator::Change, Target::Selection)),
        '~' => Some(Act::Operate(Operator::Swap, Target::Selection)),
        'u' => Some(Act::Operate(Operator::Lower, Target::Selection)),
        'U' => Some(Act::Operate(Operator::Upper, Target::Selection)),
        'p' => Some(Act::Put { before: false }),
        'P' => Some(Act::Put { before: true }),
        'J' => Some(Act::Join),
        _ => None,
    }
}

/// VI-1. The registers a key can name.
fn register_key(c: char) -> (r: bool)
    ensures
        r == spec_register_key(c),
{
    matches!(c, 'a'..='z' | '"' | '0' | '+' | '*' | '_')
}

/// VI-1. Whether nothing is pending.
fn idle(p: Pending) -> (r: bool)
    ensures
        r == (p == spec_no_keys()),
{
    matches!(
        p,
        Pending { count: None, register: None, op: None, op_count: None, stage: Stage::Start }
    )
}

/// VI-1. A command with the counts and the register that were given.
fn does(p: Pending, act: Act) -> (r: Press)
    ensures
        r == spec_does(p, act),
{
    Press::Do(Command { count: product(p.count, p.op_count), register: p.register, act })
}

/// VI-1. A motion moves the caret, or is what the pending operator acts on.
fn moves(p: Pending, m: Motion) -> (r: Press)
    ensures
        r == spec_moves(p, m),
{
    match p.op {
        None => does(p, Act::Move(m)),
        Some(op) => does(p, Act::Operate(op, Target::Motion(m))),
    }
}

/// Whether two operators are the same.
pub(super) fn same(a: Operator, b: Operator) -> (r: bool)
    ensures
        r == (a == b),
{
    matches!(
        (a, b),
        (Operator::Delete, Operator::Delete)
        | (Operator::Change, Operator::Change)
        | (Operator::Yank, Operator::Yank)
        | (Operator::Indent, Operator::Indent)
        | (Operator::Outdent, Operator::Outdent)
        | (Operator::Swap, Operator::Swap)
        | (Operator::Lower, Operator::Lower)
        | (Operator::Upper, Operator::Upper)
    )
}

/// VI-1. An operator, in Visual and where another may wait.
fn operates(p: Pending, visual: bool, op: Operator) -> (r: Press)
    ensures
        r == spec_operates(p, visual, op),
{
    if visual {
        does(p, Act::Operate(op, Target::Selection))
    } else {
        match p.op {
            None => Press::Wait(Pending { op: Some(op), stage: Stage::Start, ..p }),
            Some(old) => if same(old, op) {
                does(p, Act::Operate(op, Target::Lines))
            } else {
                Press::Cancel
            },
        }
    }
}

/// VI-1. The same keys, waiting for one more.
fn waits(p: Pending, stage: Stage) -> (r: Press)
    ensures
        r == spec_waits(p, stage),
{
    Press::Wait(Pending { stage, ..p })
}

/// VI-1. A character that is no digit, motion or operator, with no operator
/// before it.
fn press_plain(p: Pending, visual: bool, c: char) -> (r: Press)
    ensures
        r == spec_press_plain(p, visual, c),
{
    let act = if visual {
        visual_key(c)
    } else {
        normal_key(c)
    };
    if c == '"' {
        waits(p, Stage::Register)
    } else if c == 'r' {
        waits(p, Stage::Replace)
    } else if visual && (c == 'i' || c == 'a') {
        waits(p, Stage::Object { around: c == 'a' })
    } else if c == ':' && idle(p) {
        does(p, Act::Palette)
    } else if c == '/' && !visual && idle(p) {
        does(p, Act::Search)
    } else {
        match act {
            Some(act) => does(p, act),
            None => Press::Cancel,
        }
    }
}

/// VI-1. A character where a command, a count, a motion or an operator may
/// stand.
fn press_char(p: Pending, visual: bool, c: char) -> (r: Press)
    ensures
        r == spec_press_char(p, visual, c),
{
    let count = match p.op {
        None => p.count,
        Some(_) => p.op_count,
    };
    let digit = if c == '0' && count.is_none() {
        None
    } else {
        digit_key(c)
    };
    if let Some(d) = digit {
        let more = Some(self::digit(count, d));
        return match p.op {
            None => Press::Wait(Pending { count: more, ..p }),
            Some(_) => Press::Wait(Pending { op_count: more, ..p }),
        };
    }
    if let Some(m) = motion_key(c) {
        return moves(p, m);
    }
    if let Some(op) = operator_key(c) {
        return operates(p, visual, op);
    }
    if let Some(stage) = stage_key(c) {
        return waits(p, stage);
    }
    match p.op {
        None => press_plain(p, visual, c),
        Some(op) => {
            if c == 'i' || c == 'a' {
                return waits(p, Stage::Object { around: c == 'a' });
            }
            match case_key(c) {
                Some(again) => if same(again, op) {
                    does(p, Act::Operate(op, Target::Lines))
                } else {
                    Press::Cancel
                },
                None => Press::Cancel,
            }
        },
    }
}

/// VI-1. A key where a command, a count, a motion or an operator may stand.
fn press_start(p: Pending, visual: bool, k: Key) -> (r: Press)
    ensures
        r == spec_press_start(p, visual, k),
{
    match k {
        Key::Char(c) => press_char(p, visual, c),
        Key::Left | Key::Backspace => moves(p, Motion::Left),
        Key::Right => moves(p, Motion::Right),
        Key::Up => moves(p, Motion::Up),
        Key::Down => moves(p, Motion::Down),
        Key::Home => moves(p, Motion::LineStart),
        Key::End => moves(p, Motion::LineEnd),
        Key::Delete => press_char(p, visual, 'x'),
        Key::Enter => if !visual && idle(p) {
            does(p, Act::Send)
        } else {
            Press::Cancel
        },
        Key::Redo => if !visual && p.op.is_none() {
            does(p, Act::Redo)
        } else {
            Press::Cancel
        },
        Key::Escape | Key::Other => Press::Cancel,
    }
}

/// VI-1. A key in Insert.
fn press_insert(p: Pending, k: Key) -> (r: Press)
    ensures
        r == spec_press_insert(p, k),
{
    match (p.stage, k) {
        (Stage::Register, Key::Char(c)) => if register_key(c) {
            does(Pending { register: Some(c), ..no_keys() }, Act::Put { before: true })
        } else {
            Press::Cancel
        },
        (Stage::Register, _) => Press::Cancel,
        (_, Key::Escape) => does(no_keys(), Act::Escape),
        (_, Key::Redo) => waits(no_keys(), Stage::Register),
        _ => Press::NotMine,
    }
}

/// VI-1. A key in Replace, which has no pending keys.
fn press_replace(k: Key) -> (r: Press)
    ensures
        r == spec_press_replace(k),
{
    match k {
        Key::Escape => does(no_keys(), Act::Escape),
        Key::Char(c) => does(no_keys(), Act::ReplaceWith(c)),
        Key::Redo => Press::Cancel,
        _ => Press::NotMine,
    }
}

/// VI-1. A character behind `g`, `"`, `f`, `r`, `i` and their like.
fn press_behind(p: Pending, visual: bool, c: char) -> (r: Press)
    requires
        !(p.stage is Start),
    ensures
        r == spec_press(
            p,
            if visual {
                Mode::Visual
            } else {
                Mode::Normal
            },
            Key::Char(c),
        ),
{
    match p.stage {
        Stage::Start => Press::Cancel,
        Stage::Register => if register_key(c) {
            Press::Wait(Pending { register: Some(c), stage: Stage::Start, ..p })
        } else {
            Press::Cancel
        },
        Stage::G => if c == 'g' {
            moves(p, Motion::TextStart)
        } else {
            match case_key(c) {
                Some(op) => operates(p, visual, op),
                None => Press::Cancel,
            }
        },
        Stage::Find { back, till } => moves(p, Motion::Find(Find { ch: c, back, till })),
        Stage::Replace => does(p, Act::ReplaceWith(c)),
        Stage::Object { around } => match (object_key(c), p.op) {
            (None, _) => Press::Cancel,
            (Some(object), Some(op)) => does(
                p,
                Act::Operate(op, Target::Object { object, around }),
            ),
            (Some(object), None) => does(p, Act::Select { object, around }),
        },
    }
}

/// VI-1. What a key does.
pub(super) fn press(p: Pending, mode: Mode, k: Key) -> (r: Press)
    ensures
        r == spec_press(p, mode, k),
{
    let visual = match mode {
        Mode::Insert => {
            return press_insert(p, k);
        },
        Mode::Replace => {
            return press_replace(k);
        },
        Mode::Normal => false,
        Mode::Visual | Mode::VisualLine => true,
    };
    match (p.stage, k) {
        (_, Key::Escape) => if idle(p) {
            does(p, Act::Escape)
        } else {
            Press::Cancel
        },
        (Stage::Start, _) => press_start(p, visual, k),
        (_, Key::Char(c)) => press_behind(p, visual, c),
        (Stage::Replace, Key::Enter) => if visual {
            Press::Cancel
        } else {
            does(p, Act::ReplaceWith('\n'))
        },
        _ => Press::Cancel,
    }
}

} // verus!
