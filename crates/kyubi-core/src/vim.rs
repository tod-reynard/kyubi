// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Vim keys (D560 to D563): what a key means in a mode, and what a command
//! does to a text, its caret, its selection and the registers.
//!
//! Component 123 of [verification.md](../../../docs/verification.md). The
//! rules are in
//! [ui-and-keyboard.md, Vim keys](../../../docs/ui-and-keyboard.md#vim-keys).
//! The shell gives the text as cells, one for each cluster it draws or
//! mention, and carries out the answer; every place is an index into them.
//!
//! - [`press`] says what a key means where others may be pending, and
//!   [`apply`] what the command it completes does;
//! - [`adopt`] takes in what a pointer did, and [`selection`] says what is
//!   selected;
//! - [`stores`] and [`source`] say which registers a command writes and
//!   reads;
//! - [`again`], [`repeated`] and [`typed`] are for `.`, and [`step_made`],
//!   [`step_back`] and [`step_ahead`] for undoing;
//! - [`list_count`] and [`list_repeats`] are the counts outside text.
//!
//! The specification says every motion and every object by one notion, the
//! n-th marked place before or after another (`spec_next`, `spec_prev`), and
//! where the caret rests by the text as it is after the edit
//! (`spec_after`).
//!
//! The text is a draft or a message: nothing here is written to a log.
mod carry;
mod cases;
mod edits;
mod keys;
mod marks;
mod props;

use vstd::prelude::*;

verus! {

/// One character of the text as it is drawn: a cluster, or a mention.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    /// Its first character; a line's break is `\n`.
    pub ch: char,
    /// Its kind for the word motions (EX-3): 0 a blank or a break, 1
    /// punctuation, from 2 on the kinds of word characters.
    pub class: u8,
}

/// The mode of one text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Keys type, as in an ordinary field.
    Insert,
    /// Keys are commands.
    Normal,
    /// Keys act on the characters selected.
    Visual,
    /// Keys act on the lines selected.
    VisualLine,
    /// A character typed takes the place of the one at the caret.
    Replace,
}

/// A search for a character in the line: `f`, `t`, `F`, `T`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Find {
    /// The character.
    pub ch: char,
    /// Before the caret (`F`, `T`) and not behind it.
    pub back: bool,
    /// Stops beside the character (`t`, `T`).
    pub till: bool,
}

/// Where the caret can go.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    /// `h`.
    Left,
    /// `l`.
    Right,
    /// `k`.
    Up,
    /// `j`.
    Down,
    /// `0`.
    LineStart,
    /// `^`: the line's first character that is not blank.
    FirstText,
    /// `$`.
    LineEnd,
    /// `g g`, or the line a count names.
    TextStart,
    /// `G`, or the line a count names.
    TextEnd,
    /// `w`, and `W` with `big`.
    Word {
        /// Blanks alone part the words.
        big: bool,
    },
    /// `e`, and `E` with `big`.
    WordEnd {
        /// Blanks alone part the words.
        big: bool,
    },
    /// `b`, and `B` with `big`.
    WordBack {
        /// Blanks alone part the words.
        big: bool,
    },
    /// `}`.
    ParaNext,
    /// `{`.
    ParaBack,
    /// `%`.
    Match,
    /// `f`, `t`, `F`, `T`.
    Find(Find),
    /// `;`, and `,` with `back`.
    FindAgain {
        /// The other way than the last one.
        back: bool,
    },
}

/// What stands behind `i` or `a`. A bracket is named by the opening one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Object {
    /// `w`, and `W` with `big`.
    Word {
        /// Blanks alone part the words.
        big: bool,
    },
    /// A quotation in these marks.
    Quote(char),
    /// What a bracket and its partner hold.
    Bracket(char),
}

/// What is done to a stretch of the text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    /// `d`.
    Delete,
    /// `c`.
    Change,
    /// `y`.
    Yank,
    /// `>`.
    Indent,
    /// `<`.
    Outdent,
    /// `g ~`.
    Swap,
    /// `g u`.
    Lower,
    /// `g U`.
    Upper,
}

/// What an operator acts on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// The text up to where a motion leads.
    Motion(Motion),
    /// As many lines as the count says, from the caret's on.
    Lines,
    /// An object at the caret.
    Object {
        /// What.
        object: Object,
        /// `a` and not `i`.
        around: bool,
    },
    /// What is selected.
    Selection,
}

/// Where Insert begins.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InsertAt {
    /// `i`.
    Caret,
    /// `a`.
    After,
    /// `I`.
    FirstText,
    /// `A`.
    LineEnd,
    /// `o`: on a new line below.
    Below,
    /// `O`: on a new line above.
    Above,
}

/// What a command is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Moves the caret.
    Move(Motion),
    /// Carries out an operator.
    Operate(Operator, Target),
    /// Selects an object.
    Select {
        /// What.
        object: Object,
        /// `a` and not `i`.
        around: bool,
    },
    /// `p`, and `P` with `before`.
    Put {
        /// Before the caret, or above its line; in Visual, what it takes the
        /// place of is not kept.
        before: bool,
    },
    /// Goes to Insert.
    Insert(InsertAt),
    /// `r`; in Replace mode, a character typed.
    ReplaceWith(char),
    /// `~` outside Visual.
    SwapCase,
    /// `J`.
    Join,
    /// `u`.
    Undo,
    /// `ctrl-r`.
    Redo,
    /// `.`.
    Repeat,
    /// `v`, and `V` with `lines`.
    Visual {
        /// Whole lines.
        lines: bool,
    },
    /// `o` in Visual: the caret goes to the other end.
    SwapEnds,
    /// `R`.
    Overtype,
    /// `escape` with nothing pending.
    Escape,
    /// `enter` in Normal.
    Send,
    /// `:`.
    Palette,
    /// `/`.
    Search,
}

/// A complete command.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Command {
    /// The count, if one was given.
    pub count: Option<u32>,
    /// The register, if one was named.
    pub register: Option<char>,
    /// What to do.
    pub act: Act,
}

/// A key as the shell names it. `Redo` is `ctrl-r`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A key that types this character.
    Char(char),
    /// `escape`.
    Escape,
    /// `enter`.
    Enter,
    /// `backspace`.
    Backspace,
    /// `delete`.
    Delete,
    /// The arrow to the left.
    Left,
    /// The arrow to the right.
    Right,
    /// The arrow up.
    Up,
    /// The arrow down.
    Down,
    /// `home`.
    Home,
    /// `end`.
    End,
    /// `ctrl-r`.
    Redo,
    /// Any other key.
    Other,
}

/// What the next key is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// A command, a count, a motion or an operator.
    Start,
    /// The register's name, behind `"`.
    Register,
    /// What stands behind `g`.
    G,
    /// The character behind `f`, `t`, `F` or `T`.
    Find {
        /// Before the caret (`F`, `T`).
        back: bool,
        /// Stops beside it (`t`, `T`).
        till: bool,
    },
    /// The character behind `r`.
    Replace,
    /// The object behind `i` or `a`.
    Object {
        /// `a` and not `i`.
        around: bool,
    },
}

/// The keys of a command that is not complete.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Pending {
    /// The count before the operator.
    pub count: Option<u32>,
    /// The register named.
    pub register: Option<char>,
    /// The operator that waits for what it is to act on.
    pub op: Option<Operator>,
    /// The count behind the operator.
    pub op_count: Option<u32>,
    /// What the next key is for.
    pub stage: Stage,
}

/// What a key does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// It waits for more keys.
    Wait(Pending),
    /// What was pending is dropped, and the key with it.
    Cancel,
    /// It completes a command.
    Do(Command),
    /// The key is the text field's or nobody's.
    NotMine,
}

/// The column `j` and `k` keep.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Goal {
    /// This many characters from the line's start.
    Column(usize),
    /// The line's end, after `$`.
    End,
}

/// The mode of a text with its caret and its selection. In Visual both ends
/// stand on a character that is selected.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// The mode.
    pub mode: Mode,
    /// Where the caret stands.
    pub caret: usize,
    /// The other end of a selection.
    pub anchor: usize,
    /// The column `j` and `k` keep, if one of them or `$` was the last.
    pub goal: Option<Goal>,
}

/// A cell of the text that takes the place of a stretch: a cell of the old
/// text, as it was or in another case, a character, or a cell of the
/// register.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    /// A cell of the old text.
    Old(usize),
    /// A cell of the old text in the other case.
    Swap(usize),
    /// A cell of the old text in lower case.
    Lower(usize),
    /// A cell of the old text in upper case.
    Upper(usize),
    /// A character.
    New(char),
    /// A cell of the register.
    Put(usize),
}

/// What a command changes: the text from `from` up to `to` gives way to
/// `with`.
pub struct Edit {
    /// Where it begins.
    pub from: usize,
    /// Where it ends.
    pub to: usize,
    /// What takes its place.
    pub with: Vec<Piece>,
}

/// A stretch of the text; `lines` if it is whole lines, without the last
/// one's break.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// Where it begins.
    pub from: usize,
    /// Where it ends.
    pub to: usize,
    /// Whether it is whole lines.
    pub lines: bool,
}

/// What the shell does after a command.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Then {
    /// No more than the edit, the yank and the place say.
    Nothing,
    /// Takes a step back.
    Undo,
    /// Does a step again.
    Redo,
    /// Does what `.` is to do.
    Repeat,
    /// Sends the message.
    Send,
    /// Opens the command palette.
    Palette,
    /// Searches in the room.
    Search,
    /// `escape` with nothing left to end: what it does without Vim.
    Leave,
    /// `k` that leads over the first line.
    Above {
        /// How many lines above the first it leads, from 1 to
        /// [`REPEATS_MAX`].
        rows: u32,
    },
}

/// What a command does.
pub struct Outcome {
    /// What it changes in the text.
    pub edit: Option<Edit>,
    /// What of the text as it was goes to a register.
    pub yank: Option<Span>,
    /// The mode, the caret and the selection after the edit.
    pub place: Place,
    /// What the shell does then.
    pub then: Then,
}

/// Where a text that a command yanked or removed is kept.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Stores {
    /// The register of this name.
    pub named: Option<char>,
    /// Register `0`.
    pub zero: bool,
    /// The unnamed register.
    pub unnamed: bool,
    /// The clipboard.
    pub clipboard: bool,
}

/// Where a put reads.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The unnamed register.
    Unnamed,
    /// The register of this name.
    Named(char),
    /// The clipboard.
    Clipboard,
    /// Nothing is put.
    Nothing,
}

/// What `.` is to do from now on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Again {
    /// What it was.
    Keep,
    /// Nothing.
    Nothing,
    /// This command.
    Do(Command),
}

/// The steps that can be taken back, and those that can be done again.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Steps {
    /// How many can be taken back.
    pub back: usize,
    /// How many can be done again.
    pub ahead: usize,
}

/// The greatest count.
pub const COUNT_MAX: u32 = 9_999;

/// The most cells a put adds.
pub const PUT_MAX: usize = 65_536;

/// The spaces `>` adds.
pub const INDENT: usize = 2;

/// The most often a count in Visual moves the lines for `>` and `<`.
pub const INDENTS_MAX: usize = 20;

/// The most steps that can be taken back.
pub const STEPS_MAX: usize = 100;

/// The most often a count repeats a key in a list.
pub const REPEATS_MAX: u32 = 500;

/// The longest text a command is carried out in, in cells: 16 GiB of them. A
/// longer one is left as it is, so that no place after an edit can pass what a
/// `usize` holds.
pub const TEXT_MAX: usize = 0x7fff_ffff;

impl View for Edit {
    type V = Change;

    open spec fn view(&self) -> Change {
        Change { from: self.from as int, to: self.to as int, with: self.with@ }
    }
}

impl View for Outcome {
    type V = Done;

    open spec fn view(&self) -> Done {
        Done {
            edit: match self.edit {
                Some(edit) => Some(edit@),
                None => None,
            },
            yank: self.yank,
            place: self.place,
            then: self.then,
        }
    }
}

// ---------------------------------------------------------------------
// Keys (VI-1 to VI-4)
// ---------------------------------------------------------------------
/// VI-1. Nothing pending.
pub closed spec fn spec_no_keys() -> Pending {
    Pending { count: None, register: None, op: None, op_count: None, stage: Stage::Start }
}

/// VI-2. The smaller of two numbers.
pub closed spec fn spec_min(a: int, b: int) -> int {
    if a < b {
        a
    } else {
        b
    }
}

/// VI-2. The greater of two numbers.
pub closed spec fn spec_max(a: int, b: int) -> int {
    if a < b {
        b
    } else {
        a
    }
}

/// VI-2. The digit a character is.
pub closed spec fn spec_digit_key(c: char) -> Option<int> {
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

/// VI-2 and VI-21. A count with one digit more, at most [`COUNT_MAX`].
pub closed spec fn spec_digit(count: Option<u32>, d: int) -> Option<u32> {
    let old = match count {
        None => 0,
        Some(n) => n as int,
    };
    Some(spec_min(old * 10 + d, COUNT_MAX as int) as u32)
}

/// VI-2. The count of a command: that before the operator times that behind
/// it, where one that was not given is 1, at most [`COUNT_MAX`]; none if
/// neither was given.
pub closed spec fn spec_product(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    match (a, b) {
        (None, None) => None,
        (Some(n), None) => Some(spec_min(n as int, COUNT_MAX as int) as u32),
        (None, Some(n)) => Some(spec_min(n as int, COUNT_MAX as int) as u32),
        (Some(n), Some(m)) => Some(spec_min(n as int * m as int, COUNT_MAX as int) as u32),
    }
}

/// VI-1. What a character moves by, where it is no digit of a count.
pub closed spec fn spec_motion_key(c: char) -> Option<Motion> {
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
pub closed spec fn spec_object_key(c: char) -> Option<Object> {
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
pub closed spec fn spec_operator_key(c: char) -> Option<Operator> {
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
pub closed spec fn spec_case_key(c: char) -> Option<Operator> {
    match c {
        '~' => Some(Operator::Swap),
        'u' => Some(Operator::Lower),
        'U' => Some(Operator::Upper),
        _ => None,
    }
}

/// VI-1. The keys that need another key behind them, but for `"`, `r`, `i`
/// and `a`.
pub closed spec fn spec_stage_key(c: char) -> Option<Stage> {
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
pub closed spec fn spec_normal_key(c: char) -> Option<Act> {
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
pub closed spec fn spec_visual_key(c: char) -> Option<Act> {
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

/// VI-1. The registers a key can name: `a` to `z`, `"`, `0`, `+`, `*`, `_`.
pub closed spec fn spec_register_key(c: char) -> bool {
    'a' <= c && c <= 'z' || c == '"' || c == '0' || c == '+' || c == '*' || c == '_'
}

/// VI-1. A command with the counts and the register that were given.
pub closed spec fn spec_does(p: Pending, act: Act) -> Press {
    Press::Do(Command { count: spec_product(p.count, p.op_count), register: p.register, act })
}

/// VI-1. A motion moves the caret, or is what the pending operator acts on.
pub closed spec fn spec_moves(p: Pending, m: Motion) -> Press {
    match p.op {
        None => spec_does(p, Act::Move(m)),
        Some(op) => spec_does(p, Act::Operate(op, Target::Motion(m))),
    }
}

/// VI-1. An operator acts on the selection in Visual, waits for what it is
/// to act on in Normal, takes lines when it is pressed again, and drops
/// another operator.
pub closed spec fn spec_operates(p: Pending, visual: bool, op: Operator) -> Press {
    if visual {
        spec_does(p, Act::Operate(op, Target::Selection))
    } else {
        match p.op {
            None => Press::Wait(Pending { op: Some(op), stage: Stage::Start, ..p }),
            Some(old) => if old == op {
                spec_does(p, Act::Operate(op, Target::Lines))
            } else {
                Press::Cancel
            },
        }
    }
}

/// VI-1. The same keys, waiting for one more.
pub closed spec fn spec_waits(p: Pending, stage: Stage) -> Press {
    Press::Wait(Pending { stage, ..p })
}

/// VI-1. A character that is no digit, motion or operator, with no operator
/// before it.
pub closed spec fn spec_press_plain(p: Pending, visual: bool, c: char) -> Press {
    let act = if visual {
        spec_visual_key(c)
    } else {
        spec_normal_key(c)
    };
    if c == '"' {
        spec_waits(p, Stage::Register)
    } else if c == 'r' {
        spec_waits(p, Stage::Replace)
    } else if visual && (c == 'i' || c == 'a') {
        spec_waits(p, Stage::Object { around: c == 'a' })
    } else if c == ':' && p == spec_no_keys() {
        spec_does(p, Act::Palette)
    } else if c == '/' && !visual && p == spec_no_keys() {
        spec_does(p, Act::Search)
    } else {
        match act {
            Some(act) => spec_does(p, act),
            None => Press::Cancel,
        }
    }
}

/// VI-1. A character where a command, a count, a motion or an operator may
/// stand.
pub closed spec fn spec_press_char(p: Pending, visual: bool, c: char) -> Press {
    let count = match p.op {
        None => p.count,
        Some(_) => p.op_count,
    };
    let digit = if c == '0' && count == None::<u32> {
        None
    } else {
        spec_digit_key(c)
    };
    match digit {
        Some(d) => {
            let more = spec_digit(count, d);
            match p.op {
                None => Press::Wait(Pending { count: more, ..p }),
                Some(_) => Press::Wait(Pending { op_count: more, ..p }),
            }
        },
        None => {
            let motion = spec_motion_key(c);
            let operator = spec_operator_key(c);
            let stage = spec_stage_key(c);
            match (motion, operator, stage, p.op) {
                (Some(m), _, _, _) => spec_moves(p, m),
                (_, Some(op), _, _) => spec_operates(p, visual, op),
                (_, _, Some(stage), _) => spec_waits(p, stage),
                (_, _, _, Some(op)) => if c == 'i' || c == 'a' {
                    spec_waits(p, Stage::Object { around: c == 'a' })
                } else if spec_case_key(c) == Some(op) {
                    spec_does(p, Act::Operate(op, Target::Lines))
                } else {
                    Press::Cancel
                },
                _ => spec_press_plain(p, visual, c),
            }
        },
    }
}

/// VI-1. A key where a command, a count, a motion or an operator may stand.
pub closed spec fn spec_press_start(p: Pending, visual: bool, k: Key) -> Press {
    match k {
        Key::Char(c) => spec_press_char(p, visual, c),
        Key::Left | Key::Backspace => spec_moves(p, Motion::Left),
        Key::Right => spec_moves(p, Motion::Right),
        Key::Up => spec_moves(p, Motion::Up),
        Key::Down => spec_moves(p, Motion::Down),
        Key::Home => spec_moves(p, Motion::LineStart),
        Key::End => spec_moves(p, Motion::LineEnd),
        Key::Delete => spec_press_char(p, visual, 'x'),
        Key::Enter => if !visual && p == spec_no_keys() {
            spec_does(p, Act::Send)
        } else {
            Press::Cancel
        },
        Key::Redo => if !visual && p.op == None::<Operator> {
            spec_does(p, Act::Redo)
        } else {
            Press::Cancel
        },
        Key::Escape | Key::Other => Press::Cancel,
    }
}

/// Whether a mode types: Insert and Replace.
pub closed spec fn spec_types(mode: Mode) -> bool {
    match mode {
        Mode::Insert | Mode::Replace => true,
        _ => false,
    }
}

/// Whether a mode selects: Visual and Visual Line.
pub closed spec fn spec_selects(mode: Mode) -> bool {
    match mode {
        Mode::Visual | Mode::VisualLine => true,
        _ => false,
    }
}

/// VI-1. A key in Insert: `escape`, and `ctrl-r`, which waits for a
/// register's name and puts what it holds. Any other key behind `ctrl-r`
/// drops it, and is not typed; else a key is the text field's.
pub closed spec fn spec_press_insert(p: Pending, k: Key) -> Press {
    if p.stage == Stage::Register {
        match k {
            Key::Char(c) => if spec_register_key(c) {
                spec_does(
                    Pending { register: Some(c), ..spec_no_keys() },
                    Act::Put { before: true },
                )
            } else {
                Press::Cancel
            },
            _ => Press::Cancel,
        }
    } else {
        match k {
            Key::Escape => spec_does(spec_no_keys(), Act::Escape),
            Key::Redo => spec_waits(spec_no_keys(), Stage::Register),
            _ => Press::NotMine,
        }
    }
}

/// VI-1. A key in Replace, which has no pending keys.
pub closed spec fn spec_press_replace(k: Key) -> Press {
    match k {
        Key::Escape => spec_does(spec_no_keys(), Act::Escape),
        Key::Char(c) => spec_does(spec_no_keys(), Act::ReplaceWith(c)),
        Key::Redo => Press::Cancel,
        _ => Press::NotMine,
    }
}

/// VI-1. What a key does.
pub closed spec fn spec_press(p: Pending, mode: Mode, k: Key) -> Press {
    let visual = spec_selects(mode);
    if mode == Mode::Insert {
        spec_press_insert(p, k)
    } else if mode == Mode::Replace {
        spec_press_replace(k)
    } else if k == Key::Escape {
        if p == spec_no_keys() {
            spec_does(p, Act::Escape)
        } else {
            Press::Cancel
        }
    } else {
        match (p.stage, k) {
            (Stage::Start, _) => spec_press_start(p, visual, k),
            (Stage::Register, Key::Char(c)) => if spec_register_key(c) {
                Press::Wait(Pending { register: Some(c), stage: Stage::Start, ..p })
            } else {
                Press::Cancel
            },
            (Stage::G, Key::Char(c)) => if c == 'g' {
                spec_moves(p, Motion::TextStart)
            } else {
                let operator = spec_case_key(c);
                match operator {
                    Some(op) => spec_operates(p, visual, op),
                    None => Press::Cancel,
                }
            },
            (Stage::Find { back, till }, Key::Char(ch)) => spec_moves(
                p,
                Motion::Find(Find { ch, back, till }),
            ),
            (Stage::Replace, Key::Char(c)) => spec_does(p, Act::ReplaceWith(c)),
            (Stage::Replace, Key::Enter) => if visual {
                Press::Cancel
            } else {
                spec_does(p, Act::ReplaceWith('\n'))
            },
            (Stage::Object { around }, Key::Char(c)) => {
                let object = spec_object_key(c);
                match (object, p.op) {
                    (None, _) => Press::Cancel,
                    (Some(object), Some(op)) => spec_does(
                        p,
                        Act::Operate(op, Target::Object { object, around }),
                    ),
                    (Some(object), None) => spec_does(p, Act::Select { object, around }),
                }
            },
            _ => Press::Cancel,
        }
    }
}

/// VI-1. What a row of keys comes to when they are pressed one after the
/// other from nothing pending: what the last one does, or the first that
/// does not wait.
pub closed spec fn spec_read(p: Pending, mode: Mode, keys: Seq<Key>, at: int) -> Press
    decreases keys.len() - at,
{
    if !(0 <= at && at < keys.len()) {
        Press::Wait(p)
    } else {
        let press = spec_press(p, mode, keys[at]);
        match press {
            Press::Wait(q) => spec_read(q, mode, keys, at + 1),
            _ => press,
        }
    }
}

// ---------------------------------------------------------------------
// Places (VI-5)
// ---------------------------------------------------------------------
/// VI-5. Whether a line begins at `i`.
pub closed spec fn spec_starts(t: Seq<Cell>, i: int) -> bool {
    i <= 0 || i <= t.len() && t[i - 1].ch == '\n'
}

/// VI-5. Whether a line ends at `i`: at a break, or at the text's end.
pub closed spec fn spec_ends(t: Seq<Cell>, i: int) -> bool {
    !(0 <= i && i < t.len()) || t[i].ch == '\n'
}

/// VI-5. Whether a blank stands at `i`: no break is one.
pub closed spec fn spec_blank(t: Seq<Cell>, i: int) -> bool {
    0 <= i && i < t.len() && t[i].class == 0 && t[i].ch != '\n'
}

/// VI-5. Whether the line at `i` is empty.
pub closed spec fn spec_empty(t: Seq<Cell>, i: int) -> bool {
    spec_starts(t, i) && spec_ends(t, i)
}

/// VI-5. The kind of the character at `i` for the words: 0 for blanks and
/// breaks, and for big words 1 for all others.
pub closed spec fn spec_kind(t: Seq<Cell>, i: int, big: bool) -> int {
    if spec_ends(t, i) {
        0
    } else if big {
        spec_min(t[i].class as int, 1)
    } else {
        t[i].class as int
    }
}

/// VI-5. How often a character stands in the text from `from` up to `to`.
pub closed spec fn spec_times(t: Seq<Cell>, ch: char, from: int, to: int) -> int
    decreases to - from,
{
    if from >= to {
        0
    } else {
        spec_times(t, ch, from, to - 1) + if 0 < to && to <= t.len() && t[to - 1].ch == ch {
            1int
        } else {
            0int
        }
    }
}

/// VI-5. The bracket that closes what a bracket opens.
pub closed spec fn spec_closer(open: char) -> char {
    match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        _ => open,
    }
}

/// VI-5. What a place can be marked by. Every motion and object is said by
/// the n-th marked place after or before another.
pub ghost enum Mark {
    /// A line begins here.
    LineStart,
    /// A line ends here.
    LineEnd,
    /// No blank stands here.
    Text,
    /// No blank stands before this place.
    BehindText,
    /// This character stands here.
    Char(char),
    /// A round, square or curly bracket stands here.
    Bracket,
    /// A word begins here, or the line is empty.
    WordStart {
        /// Blanks alone part the words.
        big: bool,
    },
    /// A word's last character stands here.
    WordEnd {
        /// Blanks alone part the words.
        big: bool,
    },
    /// Characters of one kind begin or end here, or the line does.
    Edge {
        /// Blanks alone part the words.
        big: bool,
    },
    /// The empty line behind a paragraph.
    ParaNext,
    /// The empty line before a paragraph.
    ParaBack,
    /// From `from` up to and with this place, more brackets close than open.
    Closes {
        /// The opening bracket.
        open: char,
        /// Where the counting begins.
        from: int,
    },
    /// From this place up to `to`, more brackets open than close.
    Opens {
        /// The opening bracket.
        open: char,
        /// Where the counting ends.
        to: int,
    },
    /// A quotation mark stands here that ends a pair, counted from `from`.
    QuoteEnd {
        /// The quotation mark.
        quote: char,
        /// Where the counting begins.
        from: int,
    },
}

/// VI-5. Whether a place is marked.
pub closed spec fn spec_marked(t: Seq<Cell>, m: Mark, i: int) -> bool {
    match m {
        Mark::LineStart => spec_starts(t, i),
        Mark::LineEnd => spec_ends(t, i),
        Mark::Text => !spec_blank(t, i),
        Mark::BehindText => !spec_blank(t, i - 1),
        Mark::Char(ch) => i < t.len() && t[i].ch == ch,
        Mark::Bracket => i < t.len() && (t[i].ch == '(' || t[i].ch == ')' || t[i].ch == '['
            || t[i].ch == ']' || t[i].ch == '{' || t[i].ch == '}'),
        Mark::WordStart { big } => spec_empty(t, i) || spec_kind(t, i, big) != 0 && spec_kind(
            t,
            i - 1,
            big,
        ) != spec_kind(t, i, big),
        Mark::WordEnd { big } => spec_kind(t, i, big) != 0 && spec_kind(t, i + 1, big) != spec_kind(
            t,
            i,
            big,
        ),
        Mark::Edge { big } => spec_starts(t, i) || spec_ends(t, i) || spec_kind(t, i - 1, big)
            != spec_kind(t, i, big),
        Mark::ParaNext => spec_empty(t, i) && i > 0 && !spec_empty(t, i - 1),
        Mark::ParaBack => spec_empty(t, i) && i < t.len() && !spec_empty(t, i + 1),
        Mark::Closes { open, from } => spec_times(t, spec_closer(open), from, i + 1) > spec_times(
            t,
            open,
            from,
            i + 1,
        ),
        Mark::Opens { open, to } => spec_times(t, open, i, to) > spec_times(
            t,
            spec_closer(open),
            i,
            to,
        ),
        Mark::QuoteEnd { quote, from } => i < t.len() && t[i].ch == quote && spec_times(
            t,
            quote,
            from,
            i,
        ) % 2 == 1,
    }
}

/// VI-5. The n-th marked place from `from` on, `from` among them.
pub closed spec fn spec_next(t: Seq<Cell>, m: Mark, from: int, n: int) -> Option<int>
    decreases t.len() + 1 - from,
{
    if !(0 <= from && from <= t.len()) {
        None
    } else if !spec_marked(t, m, from) {
        spec_next(t, m, from + 1, n)
    } else if n <= 1 {
        Some(from)
    } else {
        spec_next(t, m, from + 1, n - 1)
    }
}

/// VI-5. The n-th marked place from `from` back, `from` among them.
pub closed spec fn spec_prev(t: Seq<Cell>, m: Mark, from: int, n: int) -> Option<int>
    decreases from + 1,
{
    if !(0 <= from && from <= t.len()) {
        None
    } else if !spec_marked(t, m, from) {
        spec_prev(t, m, from - 1, n)
    } else if n <= 1 {
        Some(from)
    } else {
        spec_prev(t, m, from - 1, n - 1)
    }
}

/// VI-5. How many places are marked from `from` up to `to`.
pub closed spec fn spec_marks(t: Seq<Cell>, m: Mark, from: int, to: int) -> int
    decreases to - from,
{
    if from >= to {
        0
    } else {
        spec_marks(t, m, from, to - 1) + if spec_marked(t, m, to - 1) {
            1int
        } else {
            0int
        }
    }
}

/// VI-5. A place, or another where there is none.
pub closed spec fn spec_or(place: Option<int>, other: int) -> int {
    match place {
        Some(i) => i,
        None => other,
    }
}

/// VI-5. Where the line at `i` begins.
pub closed spec fn spec_line_start(t: Seq<Cell>, i: int) -> int {
    spec_or(spec_prev(t, Mark::LineStart, i, 1), 0)
}

/// VI-5. Where the line at `i` ends: its break, or the text's end.
pub closed spec fn spec_line_end(t: Seq<Cell>, i: int) -> int {
    spec_or(spec_next(t, Mark::LineEnd, i, 1), t.len() as int)
}

/// VI-5. The first character of the line at `i` that is not blank, or the
/// line's end.
pub closed spec fn spec_first_text(t: Seq<Cell>, i: int) -> int {
    spec_or(spec_next(t, Mark::Text, spec_line_start(t, i), 1), t.len() as int)
}

/// VI-5. Where a caret rests that is put at `i`: there, or on the line's
/// last character where `i` is the end of a line that is not empty.
pub closed spec fn spec_rest(t: Seq<Cell>, i: int) -> int {
    let at = spec_max(0, spec_min(i, t.len() as int));
    if spec_ends(t, at) && !spec_starts(t, at) {
        at - 1
    } else {
        at
    }
}

/// VI-5. Where a caret rests at the start of the text of a line.
pub closed spec fn spec_rest_first(t: Seq<Cell>, i: int) -> int {
    spec_rest(t, spec_first_text(t, i))
}

/// VI-5. The start of the n-th line below that at `i`, or of the last.
pub closed spec fn spec_below(t: Seq<Cell>, i: int, n: int) -> int {
    if n <= 0 {
        spec_line_start(t, i)
    } else {
        spec_or(spec_next(t, Mark::LineStart, i + 1, n), spec_line_start(t, t.len() as int))
    }
}

/// VI-5. The start of the n-th line above that at `i`, or of the first.
pub closed spec fn spec_above(t: Seq<Cell>, i: int, n: int) -> int {
    spec_or(spec_prev(t, Mark::LineStart, i, n + 1), 0)
}

/// VI-23. How many lines are above the one at `i`: the breaks before it.
pub closed spec fn spec_lines_above(t: Seq<Cell>, i: int) -> int {
    spec_times(t, '\n', 0, i)
}

// ---------------------------------------------------------------------
// Motions and what they take (VI-6, VI-7)
// ---------------------------------------------------------------------
/// VI-7. What an operator takes of the text a motion passes.
pub enum Reach {
    /// Up to where it leads, and not the character there.
    Before,
    /// That character too.
    Through,
    /// Whole lines.
    Lines,
}

/// VI-2. How often a command is carried out: its count, 1 if it has none,
/// and never less than 1 or more than [`COUNT_MAX`].
pub closed spec fn spec_count(count: Option<u32>) -> int {
    match count {
        None => 1,
        Some(n) => spec_max(1, spec_min(n as int, COUNT_MAX as int)),
    }
}

/// VI-6. Where the column of a caret is in the line that starts at `start`:
/// at most the line's end.
pub closed spec fn spec_column(t: Seq<Cell>, start: int, goal: Goal) -> int {
    match goal {
        Goal::Column(column) => spec_min(start + column as int, spec_line_end(t, start)),
        Goal::End => spec_line_end(t, start),
    }
}

/// VI-6. `f`, `F`, `t` and `T`: the n-th such character on the line behind
/// the caret or before it, or the place beside it. `;` and `,` after `t` or
/// `T` begin one further on, since the caret stands beside the last one.
pub closed spec fn spec_find(t: Seq<Cell>, at: int, f: Find, n: int, again: bool) -> Option<int> {
    let skip = if again && f.till && n == 1 {
        2int
    } else {
        1int
    };
    if f.back {
        let found = spec_prev(t, Mark::Char(f.ch), at - skip, n);
        match found {
            Some(j) => if j < spec_line_start(t, at) {
                None
            } else if f.till {
                Some(j + 1)
            } else {
                Some(j)
            },
            None => None,
        }
    } else {
        let found = spec_next(t, Mark::Char(f.ch), at + skip, n);
        match found {
            Some(j) => if j >= spec_line_end(t, at) {
                None
            } else if f.till {
                Some(j - 1)
            } else {
                Some(j)
            },
            None => None,
        }
    }
}

/// VI-6. `%`: the partner of the first round, square or curly bracket at or
/// behind the caret on its line.
pub closed spec fn spec_match(t: Seq<Cell>, at: int) -> Option<int> {
    let bracket = spec_next(t, Mark::Bracket, at, 1);
    match bracket {
        Some(j) => if j >= spec_line_end(t, at) {
            None
        } else {
            match t[j].ch {
                ')' => spec_prev(t, Mark::Opens { open: '(', to: j }, j - 1, 1),
                ']' => spec_prev(t, Mark::Opens { open: '[', to: j }, j - 1, 1),
                '}' => spec_prev(t, Mark::Opens { open: '{', to: j }, j - 1, 1),
                open => spec_next(t, Mark::Closes { open, from: j + 1 }, j + 1, 1),
            }
        },
        None => None,
    }
}

/// VI-6 and VI-7. Where a motion leads from `at`, and what an operator takes
/// of it; none where it cannot be made.
pub closed spec fn spec_motion(
    t: Seq<Cell>,
    at: int,
    goal: Goal,
    m: Motion,
    count: Option<u32>,
    last: Option<Find>,
    visual: bool,
) -> Option<(int, Reach)> {
    let n = spec_count(count);
    let end = t.len() as int;
    match m {
        Motion::Left => Some((spec_max(at - n, spec_line_start(t, at)), Reach::Before)),
        Motion::Right => Some((spec_min(at + n, spec_line_end(t, at)), Reach::Before)),
        Motion::Down => if spec_line_end(t, at) < end {
            Some((spec_column(t, spec_below(t, at, n), goal), Reach::Lines))
        } else {
            None
        },
        Motion::Up => if spec_line_start(t, at) > 0 {
            Some((spec_column(t, spec_above(t, at, n), goal), Reach::Lines))
        } else {
            None
        },
        Motion::LineStart => Some((spec_line_start(t, at), Reach::Before)),
        Motion::FirstText => Some((spec_rest_first(t, at), Reach::Before)),
        Motion::LineEnd => Some((spec_line_end(t, spec_below(t, at, n - 1)), Reach::Through)),
        Motion::TextStart => Some((spec_rest_first(t, spec_below(t, 0, n - 1)), Reach::Lines)),
        Motion::TextEnd => if count == None::<u32> {
            Some((spec_rest_first(t, end), Reach::Lines))
        } else {
            Some((spec_rest_first(t, spec_below(t, 0, n - 1)), Reach::Lines))
        },
        Motion::Word { big } => if at >= end || visual && at + 1 == end {
            None
        } else {
            Some((spec_or(spec_next(t, Mark::WordStart { big }, at + 1, n), end), Reach::Before))
        },
        Motion::WordEnd { big } => Some(
            (
                spec_or(spec_next(t, Mark::WordEnd { big }, at + 1, n), spec_rest(t, end)),
                Reach::Through,
            ),
        ),
        Motion::WordBack { big } => if at <= 0 {
            None
        } else {
            Some((spec_or(spec_prev(t, Mark::WordStart { big }, at - 1, n), 0), Reach::Before))
        },
        Motion::ParaNext => {
            let empty = spec_next(t, Mark::ParaNext, at + 1, n);
            match empty {
                Some(j) => Some((j, Reach::Before)),
                None => Some((spec_rest(t, end), Reach::Through)),
            }
        },
        Motion::ParaBack => if at <= 0 {
            None
        } else {
            Some((spec_or(spec_prev(t, Mark::ParaBack, at - 1, n), 0), Reach::Before))
        },
        Motion::Match => spec_found(spec_match(t, at), false),
        Motion::Find(f) => spec_found(spec_find(t, at, f, n, false), f.back),
        Motion::FindAgain { back } => match last {
            Some(f) => spec_found(
                spec_find(t, at, Find { back: f.back != back, ..f }, n, true),
                f.back != back,
            ),
            None => None,
        },
    }
}

/// VI-7. A character found behind the caret is taken, one before it is
/// where the taking begins.
pub closed spec fn spec_found(place: Option<int>, back: bool) -> Option<(int, Reach)> {
    match place {
        Some(j) => if back {
            Some((j, Reach::Before))
        } else {
            Some((j, Reach::Through))
        },
        None => None,
    }
}

/// A stretch of the text.
pub closed spec fn spec_span(from: int, to: int, lines: bool) -> Span {
    Span { from: from as usize, to: to as usize, lines }
}

/// VI-7. Where a motion leads under an operator. `w` stays in the line where
/// its last word ends it, and takes an empty line; `c w` on a word leads to
/// the end of the n-th word, that at the caret the first.
pub closed spec fn spec_motion_under(
    t: Seq<Cell>,
    at: int,
    op: Operator,
    goal: Goal,
    m: Motion,
    count: Option<u32>,
    last: Option<Find>,
) -> Option<(int, Reach)> {
    let n = spec_count(count);
    let end = t.len() as int;
    let led = spec_motion(t, at, goal, m, count, last, false);
    match (m, led) {
        (Motion::Word { big }, Some((to, reach))) => if op == Operator::Change && spec_kind(
            t,
            at,
            big,
        ) != 0 {
            Some(
                (
                    spec_or(spec_next(t, Mark::WordEnd { big }, at, n), spec_rest(t, end)),
                    Reach::Through,
                ),
            )
        } else {
            let word = if n == 1 {
                at
            } else {
                spec_or(spec_next(t, Mark::WordStart { big }, at + 1, n - 1), end)
            };
            Some((spec_min(to, spec_max(spec_line_end(t, word), word + 1)), reach))
        },
        _ => led,
    }
}

/// VI-7. What an operator takes from `at` to where a motion leads.
///
/// Text up to the start of a later line gives up the last break, and is
/// whole lines if it begins at or before its line's first character that is
/// not blank. What a deletion takes over several lines is whole lines too,
/// if it begins there and nothing but blanks is left behind it.
pub closed spec fn spec_stretch(
    t: Seq<Cell>,
    at: int,
    op: Operator,
    to: int,
    reach: Reach,
) -> Span {
    let a = spec_min(at, to);
    let b = spec_max(at, to);
    let whole = a <= spec_first_text(t, a);
    let taken = match reach {
        Reach::Lines => b,
        Reach::Through => if spec_ends(t, b) {
            b
        } else {
            b + 1
        },
        Reach::Before => if b > spec_line_end(t, a) && spec_starts(t, b) {
            b - 1
        } else {
            b
        },
    };
    let lines = match reach {
        Reach::Lines => true,
        Reach::Through => false,
        Reach::Before => taken < b && whole,
    } || op == Operator::Delete && whole && taken > spec_line_end(t, a) && spec_ends(
        t,
        spec_or(spec_next(t, Mark::Text, taken, 1), t.len() as int),
    );
    if lines {
        spec_span(spec_line_start(t, a), spec_line_end(t, taken), true)
    } else {
        spec_span(a, taken, false)
    }
}

// ---------------------------------------------------------------------
// Objects (VI-8)
// ---------------------------------------------------------------------
/// VI-8. `i w` and `a w`: the characters of one kind around the caret, on
/// its line; around it with the blanks behind them, or else with those
/// before them unless the line begins with these. Around blanks it is they
/// and the word behind them.
pub closed spec fn spec_word_object(t: Seq<Cell>, at: int, big: bool, around: bool) -> Option<
    Span,
> {
    let edge = Mark::Edge { big };
    let end = t.len() as int;
    let from = spec_or(spec_prev(t, edge, at, 1), 0);
    let to = spec_or(spec_next(t, edge, at + 1, 1), end);
    let before = spec_or(spec_prev(t, edge, from - 1, 1), 0);
    if spec_ends(t, at) {
        if around {
            None
        } else {
            Some(spec_span(at, at, false))
        }
    } else if !around {
        Some(spec_span(from, to, false))
    } else if spec_kind(t, at, big) == 0 && spec_ends(t, to) {
        None
    } else if spec_kind(t, at, big) == 0 || spec_blank(t, to) {
        Some(spec_span(from, spec_or(spec_next(t, edge, to + 1, 1), end), false))
    } else if spec_blank(t, from - 1) && !spec_starts(t, before) {
        Some(spec_span(before, to, false))
    } else {
        Some(spec_span(from, to, false))
    }
}

/// VI-8. What an object names at `at`; none where there is none.
pub closed spec fn spec_object(t: Seq<Cell>, at: int, object: Object, around: bool) -> Option<
    Span,
> {
    match object {
        Object::Word { big } => spec_word_object(t, at, big, around),
        Object::Quote(quote) => {
            let start = spec_line_start(t, at);
            let second = spec_next(t, Mark::QuoteEnd { quote, from: start }, at, 1);
            match second {
                Some(b) => {
                    let a = spec_or(spec_prev(t, Mark::Char(quote), b - 1, 1), 0);
                    if b >= spec_line_end(t, at) {
                        None
                    } else if !around {
                        Some(spec_span(a + 1, b, false))
                    } else if spec_blank(t, b + 1) {
                        Some(
                            spec_span(
                                a,
                                spec_or(spec_next(t, Mark::Text, b + 1, 1), t.len() as int),
                                false,
                            ),
                        )
                    } else {
                        Some(
                            spec_span(
                                spec_or(spec_prev(t, Mark::BehindText, a, 1), 0),
                                b + 1,
                                false,
                            ),
                        )
                    }
                },
                None => None,
            }
        },
        Object::Bracket(open) => if spec_closer(open) == open {
            None
        } else {
            let a = if at < t.len() && t[at].ch == open {
                Some(at)
            } else {
                spec_prev(t, Mark::Opens { open, to: at }, at - 1, 1)
            };
            let b = match a {
                Some(a) => spec_next(t, Mark::Closes { open, from: a + 1 }, a + 1, 1),
                None => None,
            };
            match (a, b) {
                (Some(a), Some(b)) => if around {
                    Some(spec_span(a, b + 1, false))
                } else {
                    Some(spec_span(a + 1, b, false))
                },
                _ => None,
            }
        },
    }
}

/// VI-8 and VI-16. What is selected between two ends: in Visual both and all
/// that is between them, in Visual Line their lines.
pub closed spec fn spec_selected(t: Seq<Cell>, mode: Mode, anchor: int, caret: int) -> Span {
    let a = spec_min(anchor, caret);
    let b = spec_max(anchor, caret);
    if mode == Mode::VisualLine {
        spec_span(spec_line_start(t, a), spec_line_end(t, b), true)
    } else {
        spec_span(a, spec_min(b + 1, t.len() as int), false)
    }
}

// ---------------------------------------------------------------------
// What a command does (VI-9 to VI-12)
// ---------------------------------------------------------------------
/// VI-9. An edit in the specification's words: the text from `from` up to
/// `to` gives way to `with`.
pub ghost struct Change {
    /// Where it begins.
    pub from: int,
    /// Where it ends.
    pub to: int,
    /// What takes its place.
    pub with: Seq<Piece>,
}

/// What a command does, in the specification's words.
pub ghost struct Done {
    /// What it changes in the text.
    pub edit: Option<Change>,
    /// What it yanks.
    pub yank: Option<Span>,
    /// Where the caret and the selection are after it.
    pub place: Place,
    /// What the shell does then.
    pub then: Then,
}

/// VI-9. The cell a piece stands for. A character typed or put in is known by
/// whether it is a blank or a break and no more, and a letter in another case
/// as it was, since no rule here reads more of them.
pub closed spec fn spec_piece(t: Seq<Cell>, reg: Seq<Cell>, piece: Piece) -> Cell {
    match piece {
        Piece::Old(i) | Piece::Swap(i) | Piece::Lower(i) | Piece::Upper(i) => t[i as int],
        Piece::Put(i) => reg[i as int],
        Piece::New(ch) => Cell {
            ch,
            class: if ch == ' ' || ch == '\n' {
                0
            } else {
                1
            },
        },
    }
}

/// VI-9. The text after an edit.
pub closed spec fn spec_after(t: Seq<Cell>, reg: Seq<Cell>, edit: Change) -> Seq<Cell> {
    t.subrange(0, edit.from) + Seq::new(edit.with.len(), |k: int| spec_piece(t, reg, edit.with[k]))
        + t.subrange(edit.to, t.len() as int)
}

/// Normal mode with the caret at `at`.
pub closed spec fn spec_normal(at: int) -> Place {
    Place { mode: Mode::Normal, caret: at as usize, anchor: at as usize, goal: None }
}

/// Insert mode with the caret at `at`.
pub closed spec fn spec_insert(at: int) -> Place {
    Place { mode: Mode::Insert, caret: at as usize, anchor: at as usize, goal: None }
}

/// A command that does nothing but leave the caret and the selection at
/// `place`.
pub closed spec fn spec_stands(place: Place) -> Done {
    Done { edit: None, yank: None, place, then: Then::Nothing }
}

/// A command that is the shell's to carry out.
pub closed spec fn spec_then(place: Place, then: Then) -> Done {
    Done { edit: None, yank: None, place, then }
}

/// A command that changes the text.
pub closed spec fn spec_changes(edit: Change, yank: Option<Span>, place: Place) -> Done {
    Done { edit: Some(edit), yank, place, then: Then::Nothing }
}

/// VI-9. The cells from `from` up to `to`, as they are.
pub closed spec fn spec_olds(from: int, to: int) -> Seq<Piece> {
    Seq::new(spec_max(to - from, 0) as nat, |k: int| Piece::Old((from + k) as usize))
}

/// The same character `n` times.
pub closed spec fn spec_news(ch: char, n: int) -> Seq<Piece> {
    Seq::new(spec_max(n, 0) as nat, |k: int| Piece::New(ch))
}

/// VI-9. The cells from `from` up to `to` in another case.
pub closed spec fn spec_cased(op: Operator, from: int, to: int) -> Seq<Piece> {
    Seq::new(
        spec_max(to - from, 0) as nat,
        |k: int|
            match op {
                Operator::Lower => Piece::Lower((from + k) as usize),
                Operator::Upper => Piece::Upper((from + k) as usize),
                _ => Piece::Swap((from + k) as usize),
            },
    )
}

/// VI-9. The lines from the one that starts at `start` to the one that ends
/// at `to`, each moved by `by` blanks: `>` puts them before a line that is
/// not empty, `<` takes as many of its first blanks as there are.
pub closed spec fn spec_shifted(t: Seq<Cell>, start: int, to: int, right: bool, by: int) -> Seq<
    Piece,
>
    decreases to - start,
{
    let end = spec_line_end(t, start);
    let line = if !right {
        spec_olds(spec_min(start + by, spec_first_text(t, start)), end)
    } else if spec_empty(t, start) {
        Seq::<Piece>::empty()
    } else {
        spec_news(' ', by) + spec_olds(start, end)
    };
    if start <= end && end < to {
        line + spec_olds(end, end + 1) + spec_shifted(t, end + 1, to, right, by)
    } else {
        line
    }
}

/// VI-9. An operator carried out over a stretch. `land` is where the caret
/// goes if the text keeps its places, `times` how often lines are moved.
///
/// Deleted lines go with one break: the one after them, or for the last
/// lines the one before them.
pub closed spec fn spec_operate(
    t: Seq<Cell>,
    op: Operator,
    s: Span,
    land: int,
    times: int,
) -> Done {
    let from = s.from as int;
    let to = s.to as int;
    let yank = if from < to || s.lines {
        Some(s)
    } else {
        None
    };
    match op {
        Operator::Change => spec_changes(
            Change { from, to, with: Seq::<Piece>::empty() },
            yank,
            spec_insert(from),
        ),
        Operator::Indent | Operator::Outdent => {
            let first = spec_line_start(t, from);
            let last = spec_line_end(t, spec_max(from, to - 1));
            let edit = Change {
                from: first,
                to: last,
                with: spec_shifted(t, first, last, op == Operator::Indent, INDENT as int * times),
            };
            spec_changes(
                edit,
                None,
                spec_normal(spec_rest_first(spec_after(t, Seq::<Cell>::empty(), edit), first)),
            )
        },
        _ => if yank == None::<Span> {
            spec_stands(spec_normal(spec_rest(t, from)))
        } else if op == Operator::Yank {
            Done { edit: None, yank, place: spec_normal(spec_rest(t, land)), then: Then::Nothing }
        } else if op == Operator::Delete {
            let edit = Change {
                from: if s.lines && to == t.len() {
                    spec_max(from - 1, 0)
                } else {
                    from
                },
                to: if s.lines && to < t.len() {
                    to + 1
                } else {
                    to
                },
                with: Seq::<Piece>::empty(),
            };
            let after = spec_after(t, Seq::<Cell>::empty(), edit);
            spec_changes(
                edit,
                yank,
                spec_normal(
                    if s.lines {
                        spec_rest_first(after, edit.from)
                    } else {
                        spec_rest(after, edit.from)
                    },
                ),
            )
        } else {
            spec_changes(
                Change { from, to, with: spec_cased(op, from, to) },
                None,
                spec_normal(spec_rest(t, land)),
            )
        },
    }
}

/// VI-10. The register `n` times, each with a break before it if it holds
/// lines.
pub closed spec fn spec_copies(len: int, lines: bool, n: int) -> Seq<Piece>
    decreases n,
{
    if n <= 0 {
        Seq::<Piece>::empty()
    } else {
        spec_copies(len, lines, n - 1) + (if lines {
            spec_news('\n', 1)
        } else {
            Seq::<Piece>::empty()
        }) + Seq::new(spec_max(len, 0) as nat, |k: int| Piece::Put(k as usize))
    }
}

/// VI-10. Whether a text holds a break.
pub closed spec fn spec_broken(t: Seq<Cell>) -> bool {
    spec_line_end(t, 0) < t.len()
}

/// VI-10. `p` and `P`. Characters go after the caret or before it, lines
/// below its line or above it, and either takes the place of a selection;
/// lines put among characters part their line. As many copies are put as
/// [`PUT_MAX`] cells hold with a break for each, and none more.
///
/// The caret ends on the last character put, on the first if there is a
/// break among them, and at the first character of lines that is not blank.
///
/// In Insert, by `ctrl-r`, all goes in at the caret, lines with a break
/// behind each, and the caret stays in Insert behind what was put.
pub closed spec fn spec_put(
    t: Seq<Cell>,
    p: Place,
    reg: Seq<Cell>,
    lines: bool,
    before: bool,
    times: int,
) -> Done {
    let n = spec_min(times, (PUT_MAX as int - 1) / (reg.len() as int + 1));
    let caret = p.caret as int;
    let visual = spec_selects(p.mode);
    let typing = p.mode == Mode::Insert;
    let s = if visual {
        spec_selected(t, p.mode, p.anchor as int, caret)
    } else {
        let at = if typing {
            caret
        } else if lines && before {
            spec_line_start(t, caret)
        } else if lines {
            spec_line_end(t, caret)
        } else if before || spec_ends(t, caret) {
            caret
        } else {
            caret + 1
        };
        spec_span(at, at, false)
    };
    if n < 1 || reg.len() == 0 && !lines {
        spec_stands(p)
    } else {
        // A break stands before the lines unless they begin where a line
        // does, and one behind them unless they end where one does.
        let ahead = lines && if visual {
            !s.lines
        } else {
            !before && !typing
        };
        let behind = lines && if visual {
            !s.lines
        } else {
            before || typing
        };
        let copies = spec_copies(reg.len() as int, lines, n);
        let edit = Change {
            from: s.from as int,
            to: s.to as int,
            with: (if lines && !ahead {
                copies.subrange(1, copies.len() as int)
            } else {
                copies
            }) + (if behind {
                spec_news('\n', 1)
            } else {
                Seq::<Piece>::empty()
            }),
        };
        let after = spec_after(t, reg, edit);
        spec_changes(
            edit,
            if visual && !before && (s.from < s.to || s.lines) {
                Some(s)
            } else {
                None
            },
            if typing {
                spec_insert(edit.from + edit.with.len())
            } else {
                spec_normal(
                    if ahead {
                        spec_rest_first(after, edit.from + 1)
                    } else if lines {
                        spec_rest_first(after, edit.from)
                    } else if spec_broken(reg) {
                        spec_rest(after, edit.from)
                    } else {
                        edit.from + edit.with.len() - 1
                    },
                )
            },
        )
    }
}

/// VI-11. The edit that joins the line that ends at `edit.to` with the next,
/// and that `n - 1` times more, where `edit` is what was joined so far, and
/// the place where the last two met. `start` is where the first line begins.
pub closed spec fn spec_joined(t: Seq<Cell>, start: int, edit: Change, n: int) -> (Change, int)
    decreases n,
{
    let so_far = spec_after(t, Seq::<Cell>::empty(), edit).subrange(
        start,
        edit.from + edit.with.len(),
    );
    let text = spec_or(spec_next(t, Mark::Text, edit.to + 1, 1), t.len() as int);
    let end = spec_line_end(t, text);
    let space = text < end && t[text].ch != ')' && so_far.len() > 0 && !spec_blank(
        so_far,
        so_far.len() - 1,
    );
    let joined = Change {
        from: edit.from,
        to: end,
        with: edit.with + spec_news(
            ' ',
            if space {
                1
            } else {
                0
            },
        ) + spec_olds(text, end),
    };
    if n <= 1 || end >= t.len() {
        (joined, edit.from + edit.with.len())
    } else {
        spec_joined(t, start, joined, n - 1)
    }
}

/// VI-11. `J`: the line at `at` joined with the `n` after it, or as many as
/// there are; nothing for the last line.
pub closed spec fn spec_join(t: Seq<Cell>, p: Place, at: int, n: int) -> Done {
    let end = spec_line_end(t, at);
    let none = Change { from: end, to: end, with: Seq::<Piece>::empty() };
    if end >= t.len() {
        spec_stands(p)
    } else {
        let (edit, met) = spec_joined(t, spec_line_start(t, at), none, n);
        spec_changes(
            edit,
            None,
            spec_normal(spec_rest(spec_after(t, Seq::<Cell>::empty(), edit), met)),
        )
    }
}

/// VI-12. `r`: in Visual every character but the breaks, else as many as the
/// count says, or nothing if the line has fewer; a break takes the place of
/// them all.
pub closed spec fn spec_replace(t: Seq<Cell>, p: Place, ch: char, n: int) -> Done {
    let caret = p.caret as int;
    if spec_selects(p.mode) {
        let s = spec_selected(t, p.mode, p.anchor as int, caret);
        let edit = Change {
            from: s.from as int,
            to: s.to as int,
            with: Seq::new(
                spec_max(s.to as int - s.from as int, 0) as nat,
                |k: int|
                    if t[s.from as int + k].ch == '\n' {
                        Piece::Old((s.from as int + k) as usize)
                    } else {
                        Piece::New(ch)
                    },
            ),
        };
        spec_changes(
            edit,
            None,
            spec_normal(spec_rest(spec_after(t, Seq::<Cell>::empty(), edit), edit.from)),
        )
    } else if caret + n > spec_line_end(t, caret) {
        spec_stands(p)
    } else if ch == '\n' {
        spec_changes(
            Change { from: caret, to: caret + n, with: spec_news('\n', 1) },
            None,
            spec_normal(caret + 1),
        )
    } else {
        spec_changes(
            Change { from: caret, to: caret + n, with: spec_news(ch, n) },
            None,
            spec_normal(caret + n - 1),
        )
    }
}

/// VI-12. A character typed in Replace mode takes the place of the one at the
/// caret, and is added at the end of a line.
pub closed spec fn spec_overtype(t: Seq<Cell>, p: Place, ch: char) -> Done {
    let caret = p.caret as int;
    let to = if spec_ends(t, caret) {
        caret
    } else {
        caret + 1
    };
    spec_changes(
        Change { from: caret, to, with: spec_news(ch, 1) },
        None,
        Place { mode: Mode::Replace, ..spec_normal(caret + 1) },
    )
}

/// VI-12. The six ways into Insert.
pub closed spec fn spec_enter(t: Seq<Cell>, caret: int, at: InsertAt) -> Done {
    let start = spec_line_start(t, caret);
    let end = spec_line_end(t, caret);
    match at {
        InsertAt::Caret => spec_stands(spec_insert(caret)),
        InsertAt::After => spec_stands(spec_insert(spec_min(caret + 1, end))),
        InsertAt::FirstText => spec_stands(spec_insert(spec_first_text(t, caret))),
        InsertAt::LineEnd => spec_stands(spec_insert(end)),
        InsertAt::Below => spec_changes(
            Change { from: end, to: end, with: spec_news('\n', 1) },
            None,
            spec_insert(end + 1),
        ),
        InsertAt::Above => spec_changes(
            Change { from: start, to: start, with: spec_news('\n', 1) },
            None,
            spec_insert(start),
        ),
    }
}

/// VI-6. A motion moves the caret, which rests on a character outside
/// Visual; `j` and `k` keep the column, `$` keeps to the end, and a motion
/// that cannot be made leaves all as it was, as `h` and `l` do where they
/// leave the caret in its place.
pub closed spec fn spec_move(
    t: Seq<Cell>,
    p: Place,
    goal: Goal,
    m: Motion,
    count: Option<u32>,
    last: Option<Find>,
) -> Done {
    let visual = spec_selects(p.mode);
    let led = spec_motion(t, p.caret as int, goal, m, count, last, visual);
    match led {
        None => spec_stands(p),
        Some((to, _)) => {
            let caret = if visual {
                to
            } else {
                spec_rest(t, to)
            };
            if caret == p.caret && (m == Motion::Left || m == Motion::Right) {
                spec_stands(p)
            } else {
                spec_stands(
                    Place {
                        mode: p.mode,
                        caret: caret as usize,
                        anchor: p.anchor,
                        goal: match m {
                            Motion::Up | Motion::Down => Some(goal),
                            Motion::LineEnd => Some(Goal::End),
                            _ => None,
                        },
                    },
                )
            }
        },
    }
}

/// VI-9 to VI-12. What a command does to a text that may be changed.
pub closed spec fn spec_carry(
    t: Seq<Cell>,
    p: Place,
    c: Command,
    last: Option<Find>,
    reg: Seq<Cell>,
    reg_lines: bool,
) -> Done {
    let n = spec_count(c.count);
    let caret = p.caret as int;
    let anchor = p.anchor as int;
    let start = spec_line_start(t, caret);
    let end = spec_line_end(t, caret);
    let visual = spec_selects(p.mode);
    let goal = match p.goal {
        Some(goal) => goal,
        None => Goal::Column((caret - start) as usize),
    };
    match c.act {
        // VI-23. The caret goes as far up as there are lines, and what is
        // left of the count then leads over the first one.
        Act::Move(m) => if m == Motion::Up && p.mode == Mode::Normal && spec_lines_above(t, caret)
            < n {
            Done {
                then: Then::Above {
                    rows: spec_min(n - spec_lines_above(t, caret), REPEATS_MAX as int) as u32,
                },
                ..spec_move(t, p, goal, m, c.count, last)
            }
        } else {
            spec_move(t, p, goal, m, c.count, last)
        },
        Act::Operate(op, Target::Motion(m)) => {
            let led = spec_motion_under(t, caret, op, goal, m, c.count, last);
            match led {
                Some((to, reach)) => spec_operate(
                    t,
                    op,
                    spec_stretch(t, caret, op, to, reach),
                    spec_min(caret, to),
                    1,
                ),
                None => spec_stands(p),
            }
        },
        Act::Operate(op, Target::Lines) => spec_operate(
            t,
            op,
            spec_span(start, spec_line_end(t, spec_below(t, caret, n - 1)), true),
            // A yank leaves the caret, another case takes it to the text of
            // the first line.
            if op == Operator::Yank {
                caret
            } else {
                spec_first_text(t, caret)
            },
            1,
        ),
        Act::Operate(op, Target::Object { object, around }) => {
            let named = spec_object(t, caret, object, around);
            match named {
                Some(s) => spec_operate(t, op, s, s.from as int, 1),
                None => spec_stands(p),
            }
        },
        Act::Operate(op, Target::Selection) => {
            let s = spec_selected(t, p.mode, anchor, caret);
            spec_operate(t, op, s, s.from as int, spec_min(n, INDENTS_MAX as int))
        },
        Act::Select { object, around } => {
            let named = spec_object(t, caret, object, around);
            match named {
                Some(s) if s.from < s.to => spec_stands(
                    Place {
                        mode: Mode::Visual,
                        caret: (s.to as int - 1) as usize,
                        anchor: s.from,
                        goal: None,
                    },
                ),
                _ => spec_stands(p),
            }
        },
        Act::Put { before } => spec_put(t, p, reg, reg_lines, before, n),
        Act::Insert(at) => spec_enter(t, caret, at),
        Act::ReplaceWith(ch) => if p.mode == Mode::Replace {
            spec_overtype(t, p, ch)
        } else {
            spec_replace(t, p, ch, n)
        },
        Act::SwapCase => {
            let to = spec_min(caret + n, end);
            spec_operate(t, Operator::Swap, spec_span(caret, to, false), to, 1)
        },
        Act::Join => if visual {
            // As many as lines are selected.
            spec_join(
                t,
                p,
                spec_min(anchor, caret),
                spec_times(t, '\n', spec_min(anchor, caret), spec_max(anchor, caret)),
            )
        } else {
            spec_join(t, p, caret, n - 1)
        },
        Act::Visual { lines } => {
            let mode = if lines {
                Mode::VisualLine
            } else {
                Mode::Visual
            };
            if p.mode == mode {
                spec_stands(spec_normal(spec_rest(t, caret)))
            } else if visual {
                spec_stands(Place { mode, ..p })
            } else {
                spec_stands(Place { mode, anchor: p.caret, ..p })
            }
        },
        Act::SwapEnds => if visual {
            spec_stands(Place { caret: p.anchor, anchor: p.caret, goal: None, ..p })
        } else {
            spec_stands(p)
        },
        Act::Overtype => spec_stands(Place { mode: Mode::Replace, ..spec_normal(caret) }),
        Act::Escape => match p.mode {
            Mode::Normal => spec_then(p, Then::Leave),
            Mode::Insert | Mode::Replace => spec_stands(spec_normal(spec_max(caret - 1, start))),
            _ => spec_stands(spec_normal(spec_rest(t, caret))),
        },
        Act::Undo => spec_then(p, Then::Undo),
        Act::Redo => spec_then(p, Then::Redo),
        Act::Repeat => spec_then(p, Then::Repeat),
        Act::Send => spec_then(p, Then::Send),
        Act::Palette => spec_then(p, Then::Palette),
        Act::Search => spec_then(p, Then::Search),
    }
}

/// VI-13. A place as this text can have it: no end past the text, and in
/// Normal a caret that rests.
pub closed spec fn spec_seen(t: Seq<Cell>, place: Place) -> Place {
    let caret = spec_min(place.caret as int, t.len() as int);
    Place {
        mode: place.mode,
        caret: (if place.mode == Mode::Normal {
            spec_rest(t, caret)
        } else {
            caret
        }) as usize,
        anchor: spec_min(place.anchor as int, t.len() as int) as usize,
        goal: place.goal,
    }
}

/// VI-14. What the shell cannot do for a text that is read alone.
pub closed spec fn spec_acts(then: Then) -> bool {
    match then {
        Then::Undo | Then::Redo | Then::Repeat | Then::Send => true,
        _ => false,
    }
}

/// VI-9 to VI-14. What a command does. In a text that is read alone, a
/// command that would change it, lead to Insert or Replace, undo, redo,
/// repeat or send does nothing.
pub closed spec fn spec_apply(
    t: Seq<Cell>,
    place: Place,
    c: Command,
    last: Option<Find>,
    reg: Seq<Cell>,
    reg_lines: bool,
    read_only: bool,
) -> Done {
    let p = spec_seen(t, place);
    let done = spec_carry(t, p, c, last, reg, reg_lines);
    if t.len() > TEXT_MAX as int {
        spec_stands(p)
    } else if read_only && (done.edit != None::<Change> || spec_types(done.place.mode) || spec_acts(
        done.then,
    )) {
        spec_stands(p)
    } else {
        done
    }
}

/// VI-23. The place in a text for keys that come from above it.
pub closed spec fn spec_from_above(t: Seq<Cell>, place: Place) -> Place {
    let caret = spec_min(place.caret as int, t.len() as int);
    spec_normal(
        spec_rest(
            t,
            if spec_lines_above(t, caret) == 0 {
                caret
            } else {
                0
            },
        ),
    )
}

// ---------------------------------------------------------------------
// The pointer, registers, repeating and undoing (VI-16 to VI-21)
// ---------------------------------------------------------------------
/// VI-16. The place for what the text field holds: the caret alone, or a
/// selection from `from` up to `to` with the caret at `from` if `back`.
/// Outside Insert and Replace a selection is a Visual one, whose ends stand
/// on its first and its last character.
pub closed spec fn spec_adopt(t: Seq<Cell>, place: Place, from: int, to: int, back: bool) -> Place {
    let b = spec_min(to, t.len() as int);
    let a = spec_min(from, b);
    if spec_types(place.mode) {
        let caret = if back {
            a
        } else {
            b
        };
        Place { mode: place.mode, caret: caret as usize, anchor: caret as usize, goal: None }
    } else if a == b {
        spec_normal(spec_rest(t, a))
    } else if back {
        Place { mode: Mode::Visual, caret: a as usize, anchor: (b - 1) as usize, goal: None }
    } else {
        Place { mode: Mode::Visual, caret: (b - 1) as usize, anchor: a as usize, goal: None }
    }
}

/// VI-16. What is selected at a place: nothing outside Visual.
pub closed spec fn spec_selection(t: Seq<Cell>, place: Place) -> Span {
    let caret = spec_min(place.caret as int, t.len() as int);
    if spec_selects(place.mode) {
        spec_selected(t, place.mode, spec_min(place.anchor as int, t.len() as int), caret)
    } else {
        spec_span(caret, caret, false)
    }
}

/// VI-17. Where a text is kept that was yanked (`yank`) or removed under the
/// name of a register.
pub closed spec fn spec_kept(register: Option<char>, yank: bool) -> Stores {
    match register {
        None | Some('"') => Stores { named: None, zero: yank, unnamed: true, clipboard: yank },
        Some('_') => Stores { named: None, zero: false, unnamed: false, clipboard: false },
        Some('+') | Some('*') => Stores {
            named: None,
            zero: false,
            unnamed: true,
            clipboard: true,
        },
        Some('0') => Stores { named: None, zero: true, unnamed: true, clipboard: false },
        Some(c) => Stores { named: Some(c), zero: false, unnamed: true, clipboard: false },
    }
}

/// VI-17. Where a command keeps what it yanked or removed. What a put took the
/// place of is kept in the unnamed register alone: the register a put names is
/// the one it reads.
pub closed spec fn spec_stores(c: Command) -> Stores {
    match c.act {
        Act::Put { .. } => Stores { named: None, zero: false, unnamed: true, clipboard: false },
        Act::Operate(Operator::Yank, _) => spec_kept(c.register, true),
        _ => spec_kept(c.register, false),
    }
}

/// VI-17. Where a put reads; `newer` if the clipboard changed since the
/// unnamed register was last written.
pub closed spec fn spec_source(register: Option<char>, newer: bool) -> Source {
    match register {
        None => if newer {
            Source::Clipboard
        } else {
            Source::Unnamed
        },
        Some('"') => Source::Unnamed,
        Some('_') => Source::Nothing,
        Some('+') | Some('*') => Source::Clipboard,
        Some(c) => Source::Named(c),
    }
}

/// VI-18. What `.` does once `c` was carried out at `place`. After a Visual
/// command it is the same on as many lines, or on as many characters of one
/// line, and nothing over parts of several lines.
pub closed spec fn spec_again(t: Seq<Cell>, place: Place, c: Command) -> Again {
    let s = spec_selection(t, place);
    let caret = spec_min(place.caret as int, t.len() as int);
    let anchor = spec_min(place.anchor as int, t.len() as int);
    let lines = spec_min(
        spec_times(t, '\n', spec_min(anchor, caret), spec_max(anchor, caret)) + 1,
        COUNT_MAX as int,
    ) as u32;
    let long = s.to as int - s.from as int;
    let in_line = !s.lines && 1 <= long && long <= COUNT_MAX as int && spec_times(
        t,
        '\n',
        s.from as int,
        s.to as int,
    ) == 0;
    let visual = spec_selects(place.mode);
    match c.act {
        Act::Operate(Operator::Yank, _) => Again::Keep,
        Act::Operate(op, target) => if !visual {
            Again::Do(c)
        } else if target != Target::Selection {
            Again::Keep
        } else if s.lines || op == Operator::Indent || op == Operator::Outdent {
            Again::Do(Command { count: Some(lines), act: Act::Operate(op, Target::Lines), ..c })
        } else if in_line {
            Again::Do(
                Command {
                    count: Some(long as u32),
                    act: Act::Operate(op, Target::Motion(Motion::Right)),
                    ..c
                },
            )
        } else {
            Again::Nothing
        },
        Act::ReplaceWith(_) => if place.mode == Mode::Normal {
            Again::Do(c)
        } else if !visual {
            Again::Keep
        } else if in_line {
            Again::Do(Command { count: Some(long as u32), ..c })
        } else {
            Again::Nothing
        },
        Act::Join => if visual {
            Again::Do(Command { count: Some(lines), ..c })
        } else {
            Again::Do(c)
        },
        Act::Put { .. } => if visual {
            Again::Nothing
        } else if place.mode == Mode::Insert {
            // It is part of what is typed.
            Again::Keep
        } else {
            Again::Do(c)
        },
        Act::Insert(_) | Act::SwapCase => if visual {
            Again::Keep
        } else {
            Again::Do(c)
        },
        Act::Overtype => if visual {
            Again::Keep
        } else {
            Again::Nothing
        },
        _ => Again::Keep,
    }
}

/// VI-18. A command with the count given to `.`, if one was.
pub closed spec fn spec_repeated(c: Command, count: Option<u32>) -> Command {
    if count == None::<u32> {
        c
    } else {
        Command { count, ..c }
    }
}

/// VI-19. Whether `after` is `before` with nothing but characters added at
/// `at`.
pub closed spec fn spec_typed(before: Seq<Cell>, after: Seq<Cell>, at: int) -> bool {
    let n = after.len() - before.len();
    &&& 0 <= n
    &&& 0 <= at <= before.len()
    &&& forall|i: int| 0 <= i < at ==> (#[trigger] before[i]).ch == after[i].ch
    &&& forall|i: int| at <= i < before.len() ==> (#[trigger] before[i]).ch == after[i + n].ch
}

// ---------------------------------------------------------------------
// The functions
// ---------------------------------------------------------------------
/// VI-1. Nothing pending.
pub const fn no_keys() -> (r: Pending)
    ensures
        r == spec_no_keys(),
{
    Pending { count: None, register: None, op: None, op_count: None, stage: Stage::Start }
}

/// What a key does in a mode, where the keys before it left `p` pending.
///
/// - VI-1: the design's table, for every pending state, mode and key.
/// - VI-2: a command's count is the product of the two that can be given,
///   and at most [`COUNT_MAX`].
/// - VI-3: `escape` with something pending drops it and nothing else, and is
///   a command with nothing pending. Replace has no pending keys, and Insert
///   none but a `ctrl-r` that waits for a register's name.
/// - VI-4: outside Insert and Replace no key at all is the text field's, so
///   none can change the draft behind the modes' back. In Insert `escape`,
///   `ctrl-r` and the key behind it are not, in Replace `escape`, `ctrl-r` and
///   characters; every other key is.
pub fn press(p: Pending, mode: Mode, k: Key) -> (r: Press)
    ensures
        r == spec_press(p, mode, k),
        r is NotMine <==> {
            ||| mode == Mode::Insert && !(p.stage is Register) && !(k is Escape) && !(k is Redo)
            ||| mode == Mode::Replace && !(k is Escape) && !(k is Redo) && !(k is Char)
        },
        k is Escape ==> r is Cancel || r == Press::Do(
            Command { count: None, register: None, act: Act::Escape },
        ),
        k is Escape ==> (r is Cancel <==> if mode == Mode::Insert {
            p.stage is Register
        } else {
            mode != Mode::Replace && p != spec_no_keys()
        }),
        r matches Press::Do(c) ==> (c.count matches Some(n) ==> n <= COUNT_MAX),
        r matches Press::Wait(q) ==> mode != Mode::Replace && q != spec_no_keys(),
        mode == Mode::Insert ==> (r is Wait <==> k is Redo && !(p.stage is Register)),
        mode == Mode::Insert ==> (r matches Press::Do(c) ==> c.count is None && (c.act is Escape
            || c.act == Act::Put { before: true } && k == Key::Char(c.register->0)
            && c.register is Some)),
{
    keys::press(p, mode, k)
}

/// What a command does to the text `t`, whose caret and selection are at
/// `place`. `last` is the last `f`, `F`, `t` or `T`; `reg` is what the
/// register it puts from holds, whole lines if `reg_lines`; `read_only` is a
/// text that nothing may change.
///
/// - VI-6 to VI-12: the edit with its pieces, what is yanked, the place after
///   it and what the shell does then, for every text, place and command.
/// - VI-13: a place past the text's end is one at its end.
/// - VI-14: with `read_only` the text is never changed, the mode never
///   becomes Insert or Replace, and nothing is undone, done again or sent.
/// - VI-23: `k` in Normal with a count that is greater than the lines above
///   goes to the first line, and the shell goes on with what is left.
pub fn apply(
    t: &[Cell],
    place: Place,
    c: Command,
    last: Option<Find>,
    reg: &[Cell],
    reg_lines: bool,
    read_only: bool,
) -> (r: Outcome)
    ensures
        r@ == spec_apply(t@, place, c, last, reg@, reg_lines, read_only),
        read_only ==> r.edit is None,
        read_only && place.mode != Mode::Insert && place.mode != Mode::Replace ==> r.place.mode
            != Mode::Insert && r.place.mode != Mode::Replace,
        read_only ==> !(r.then is Undo) && !(r.then is Redo) && !(r.then is Repeat) && !(
        r.then is Send),
{
    carry::apply(t, place, c, last, reg, reg_lines, read_only)
}

/// The place in the text for keys that come from the messages above it, as
/// `j` on the newest one brings them.
///
/// VI-23: in Normal and in the text's first line, where the caret was if it
/// was in that line and else at its start.
pub fn from_above(t: &[Cell], place: Place) -> (r: Place)
    ensures
        r == spec_from_above(t@, place),
        r.mode == Mode::Normal,
        r.goal is None,
        r.caret <= t@.len(),
        forall|k: int| 0 <= k < r.caret ==> (#[trigger] t@[k]).ch != '\n',
        place.caret < t@.len() && (forall|k: int|
            0 <= k <= place.caret ==> (#[trigger] t@[k]).ch != '\n') ==> r.caret == place.caret,
        (exists|k: int| 0 <= k < place.caret && k < t@.len() && (#[trigger] t@[k]).ch == '\n')
            ==> r.caret == 0,
{
    carry::from_above(t, place)
}

/// The place for the caret and the selection that the shell found in the
/// field after a pointer or another part of Kyubi set them: `from..to`, with
/// the caret at `from` if `back`.
///
/// VI-16: Insert and Replace go on at the caret; else a selection is a Visual
/// one, and a caret alone rests in Normal.
pub fn adopt(t: &[Cell], place: Place, from: usize, to: usize, back: bool) -> (r: Place)
    ensures
        r == spec_adopt(t@, place, from as int, to as int, back),
        r.caret <= t@.len(),
        r.anchor <= t@.len(),
        r.goal is None,
        place.mode == Mode::Insert || place.mode == Mode::Replace ==> r.mode == place.mode,
        place.mode != Mode::Insert && place.mode != Mode::Replace && from < to <= t@.len() ==> {
            &&& r.mode == Mode::Visual
            &&& spec_selection(t@, r) == Span { from, to, lines: false }
            &&& r.caret == if back {
                from
            } else {
                (to - 1) as usize
            }
        },
{
    let b = if to < t.len() {
        to
    } else {
        t.len()
    };
    let a = if from < b {
        from
    } else {
        b
    };
    match place.mode {
        Mode::Insert | Mode::Replace => {
            let caret = if back {
                a
            } else {
                b
            };
            Place { mode: place.mode, caret, anchor: caret, goal: None }
        },
        _ => if a == b {
            edits::normal(marks::rest(t, a))
        } else if back {
            Place { mode: Mode::Visual, caret: a, anchor: b - 1, goal: None }
        } else {
            Place { mode: Mode::Visual, caret: b - 1, anchor: a, goal: None }
        },
    }
}

/// What is selected at a place, to be drawn and copied.
///
/// VI-16: nothing outside Visual, and always a stretch of the text.
pub fn selection(t: &[Cell], place: Place) -> (r: Span)
    ensures
        r == spec_selection(t@, place),
        r.from <= r.to <= t@.len(),
        r.lines <==> place.mode == Mode::VisualLine,
        place.mode != Mode::Visual && place.mode != Mode::VisualLine ==> r.from == r.to,
{
    let caret = marks::within(t, place.caret);
    let anchor = marks::within(t, place.anchor);
    match place.mode {
        Mode::Visual | Mode::VisualLine => marks::selected(t, place.mode, anchor, caret),
        _ => Span { from: caret, to: caret, lines: false },
    }
}

/// Where the text is kept that a command yanked or removed: what
/// [`Outcome::yank`] says of it.
///
/// VI-17: the clipboard is written only by a yank with no name, `"`, `+` or
/// `*`, or by a removal that is no put and names `+` or `*`. `_` keeps
/// nothing, and what a put took the place of goes to the unnamed register
/// alone, whatever register it names.
pub fn stores(c: Command) -> (r: Stores)
    ensures
        r == spec_stores(c),
        r.clipboard <==> !(c.act is Put) && {
            ||| c.register == Some('+')
            ||| c.register == Some('*')
            ||| (c.act matches Act::Operate(Operator::Yank, _)) && (c.register is None || c.register
                == Some('"'))
        },
        c.act is Put ==> r == (Stores {
            named: None,
            zero: false,
            unnamed: true,
            clipboard: false,
        }),
        !(c.act is Put) ==> (r.unnamed <==> c.register != Some('_')),
        r.named matches Some(name) ==> c.register == Some(name) && !(c.act is Put),
{
    let yank = match c.act {
        Act::Put { .. } => {
            return Stores { named: None, zero: false, unnamed: true, clipboard: false };
        },
        Act::Operate(Operator::Yank, _) => true,
        _ => false,
    };
    match c.register {
        None | Some('"') => Stores { named: None, zero: yank, unnamed: true, clipboard: yank },
        Some('_') => Stores { named: None, zero: false, unnamed: false, clipboard: false },
        Some('+' | '*') => Stores { named: None, zero: false, unnamed: true, clipboard: true },
        Some('0') => Stores { named: None, zero: true, unnamed: true, clipboard: false },
        Some(name) => Stores { named: Some(name), zero: false, unnamed: true, clipboard: false },
    }
}

/// Where a put reads, by the register that was named; `newer` if the
/// clipboard changed since the unnamed register was last written.
///
/// VI-17: the clipboard is read when `+` or `*` was named, or when nothing
/// was named and it is newer.
pub fn source(register: Option<char>, newer: bool) -> (r: Source)
    ensures
        r == spec_source(register, newer),
        r is Clipboard <==> register == Some('+') || register == Some('*') || register is None
            && newer,
        r is Nothing <==> register == Some('_'),
        r matches Source::Named(c) ==> register == Some(c),
{
    match register {
        None => if newer {
            Source::Clipboard
        } else {
            Source::Unnamed
        },
        Some('"') => Source::Unnamed,
        Some('_') => Source::Nothing,
        Some('+' | '*') => Source::Clipboard,
        Some(name) => Source::Named(name),
    }
}

/// What `.` does once `c` was carried out at `place` in `t`, the text before
/// it.
///
/// VI-18: the same command again; after a Visual one, the same on as many
/// lines, or on as many characters of one line. A put in Insert is part of
/// what is typed there and changes nothing.
pub fn again(t: &[Cell], place: Place, c: Command) -> (r: Again)
    ensures
        r == spec_again(t@, place, c),
        r matches Again::Do(d) ==> d.register == c.register,
        place.mode == Mode::Insert && c.act is Put ==> r is Keep,
        r matches Again::Do(d) ==> d == c || (d.count matches Some(n) && 1 <= n <= COUNT_MAX),
{
    carry::again(t, place, c)
}

/// The command `.` carries out, with the count it was given itself.
///
/// VI-18: a count of its own takes the place of the command's.
pub fn repeated(c: Command, count: Option<u32>) -> (r: Command)
    ensures
        r == spec_repeated(c, count),
        r.act == c.act && r.register == c.register,
        r.count == if count is Some {
            count
        } else {
            c.count
        },
{
    match count {
        None => c,
        Some(_) => Command { count, ..c },
    }
}

/// How many cells were typed at `at`, if typing there is all that parts
/// `after` from `before`.
///
/// VI-19: exactly when what stood before `at` and what stood behind it are
/// still there, on both sides of what was typed.
pub fn typed(before: &[Cell], after: &[Cell], at: usize) -> (r: Option<usize>)
    ensures
        r is Some <==> spec_typed(before@, after@, at as int),
        r matches Some(n) ==> after@.len() == before@.len() + n,
        r is Some ==> at <= before@.len(),
{
    if at > before.len() || after.len() < before.len() {
        return None;
    }
    let n = after.len() - before.len();
    let mut i: usize = 0;
    while i < before.len()
        invariant
            at <= before@.len(),
            n == after.len() - before.len(),
            i <= before@.len(),
            forall|k: int| 0 <= k < at && k < i ==> (#[trigger] before@[k]).ch == after@[k].ch,
            forall|k: int| at <= k < i ==> (#[trigger] before@[k]).ch == after@[k + n].ch,
        decreases before@.len() - i,
    {
        let there = if i < at {
            i
        } else {
            i + n
        };
        if before[i].ch != after[there].ch {
            return None;
        }
        i += 1;
    }
    Some(n)
}

/// The steps once one more was made, and whether the oldest is to be
/// forgotten.
///
/// VI-20: a new step ends what could be done again, and at most
/// [`STEPS_MAX`] can be taken back.
pub fn step_made(s: Steps) -> (r: (Steps, bool))
    ensures
        r.0.ahead == 0,
        s.back < STEPS_MAX ==> r.0.back == s.back + 1 && !r.1,
        s.back >= STEPS_MAX ==> r.0.back == STEPS_MAX && r.1,
{
    if s.back < STEPS_MAX {
        (Steps { back: s.back + 1, ahead: 0 }, false)
    } else {
        (Steps { back: STEPS_MAX, ahead: 0 }, true)
    }
}

/// The steps once one was taken back; none if there is none to take back.
///
/// VI-20: it can then be done again.
pub fn step_back(s: Steps) -> (r: Option<Steps>)
    ensures
        r is Some <==> s.back > 0 && s.ahead < STEPS_MAX,
        r matches Some(n) ==> n.back == s.back - 1 && n.ahead == s.ahead + 1,
        r matches Some(n) ==> n.back + n.ahead == s.back + s.ahead,
{
    if s.back > 0 && s.ahead < STEPS_MAX {
        Some(Steps { back: s.back - 1, ahead: s.ahead + 1 })
    } else {
        None
    }
}

/// The steps once one was done again; none if there is none.
///
/// VI-20: it can then be taken back.
pub fn step_ahead(s: Steps) -> (r: Option<Steps>)
    ensures
        r is Some <==> s.ahead > 0 && s.back < STEPS_MAX,
        r matches Some(n) ==> n.back == s.back + 1 && n.ahead == s.ahead - 1,
        r matches Some(n) ==> n.back + n.ahead == s.back + s.ahead,
{
    if s.ahead > 0 && s.back < STEPS_MAX {
        Some(Steps { back: s.back + 1, ahead: s.ahead - 1 })
    } else {
        None
    }
}

/// The count of a list once the digit `d` was pressed.
///
/// VI-21: a `0` that starts none is no count, and neither is what is no
/// digit; at most [`COUNT_MAX`].
pub fn list_count(count: Option<u32>, d: u32) -> (r: Option<u32>)
    ensures
        r == if d > 9 || d == 0 && count is None {
            count
        } else {
            spec_digit(count, d as int)
        },
        count is None && 1 <= d <= 9 ==> r == Some(d),
        count is None && (d == 0 || d > 9) ==> r is None,
        count matches Some(n) ==> n <= 999 && d <= 9 ==> r == Some((n * 10 + d) as u32),
        count matches Some(n) ==> n >= 1_000 && d <= 9 ==> r == Some(COUNT_MAX),
{
    if d > 9 || d == 0 && count.is_none() {
        count
    } else {
        Some(keys::digit(count, d))
    }
}

/// How often a key that moves in a list is carried out.
///
/// VI-21: as often as the count says, at least once and at most
/// [`REPEATS_MAX`] times.
pub fn list_repeats(count: Option<u32>) -> (r: u32)
    ensures
        1 <= r <= REPEATS_MAX,
        count is None ==> r == 1,
        count matches Some(n) ==> (1 <= n <= REPEATS_MAX ==> r == n) && (n > REPEATS_MAX ==> r
            == REPEATS_MAX),
{
    match count {
        None | Some(0) => 1,
        Some(n) => if n < REPEATS_MAX {
            n
        } else {
            REPEATS_MAX
        },
    }
}

} // verus!
