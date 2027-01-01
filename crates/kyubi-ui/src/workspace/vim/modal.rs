// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The modes of one composer: its draft, the caret and the keys that wait,
//! the steps `u` takes back, and what `.` does again. It reads and writes no
//! field; [`super`] gives it what the field holds and shows what it answers.
//! What a key and a command do is `kyubi_core::vim`'s.

use std::ops::Range;

use gpui_base::input::InputContent;
use kyubi_core::vim::{
    self, Act, Again, Command, Find, Key, Mode, Motion, Operator, Pending, Place, Press, Stage,
    Steps, Stores, Target, Then,
};

use super::registers::Register;
use super::text::Text;

/// What a field has selected, in bytes, and whether its caret is at the
/// start of it.
pub(super) type Selected = (Range<usize>, bool);

/// A draft and where its caret stands, by its cell.
#[derive(Clone)]
struct Snap {
    text: Text,
    caret: usize,
}

/// One command, or all that was typed from entering Insert to leaving it.
struct Step {
    before: Snap,
    after: Snap,
}

/// What `.` does.
struct Dot {
    command: Command,
    /// What was typed after a command that leads to Insert.
    typed: Text,
}

/// Insert or Replace, since it was entered.
struct Session {
    /// The draft and the caret before the command that led there.
    before: Snap,
    /// The draft and the caret as the command left them, if typing here is
    /// for `.` to do again.
    from: Option<Snap>,
}

/// What carrying a command out asks of the shell.
pub(super) struct Done {
    /// What goes to registers, and to which.
    pub(super) kept: Vec<(Stores, Register)>,
    pub(super) then: Then,
    /// Whether the draft changed.
    pub(super) changed: bool,
}

/// The modes of one composer.
pub(super) struct Modal {
    text: Text,
    place: Place,
    pending: Pending,
    /// The last `f`, `t`, `F` or `T`.
    find: Option<Find>,
    /// Those that can be taken back, the oldest first, then those that can
    /// be done again.
    steps: Vec<Step>,
    count: Steps,
    session: Option<Session>,
    dot: Option<Dot>,
    /// What the field was last seen to have selected, or was given.
    selected: Selected,
    /// Whether an input method wrote since the field was last followed.
    composing: bool,
}

impl Default for Modal {
    /// An empty draft in Insert.
    fn default() -> Self {
        let mut modal = Self {
            text: Text::default(),
            place: Place {
                mode: Mode::Insert,
                caret: 0,
                anchor: 0,
                goal: None,
            },
            pending: vim::no_keys(),
            find: None,
            steps: Vec::new(),
            count: Steps { back: 0, ahead: 0 },
            session: None,
            dot: None,
            selected: (0..0, false),
            composing: false,
        };
        modal.begin(None);
        modal
    }
}

impl Modal {
    /// `content`, which nobody writes in, in Normal at its start.
    pub(super) fn reading(content: InputContent) -> Self {
        let mut modal = Self {
            text: Text::new(content),
            session: None,
            ..Self::default()
        };
        modal.place.mode = Mode::Normal;
        modal
    }

    /// Drops the keys that wait.
    pub(super) fn forget_keys(&mut self) {
        self.pending = vim::no_keys();
    }

    pub(super) fn text(&self) -> &Text {
        &self.text
    }

    pub(super) fn mode(&self) -> Mode {
        self.place.mode
    }

    /// What the field is to have selected.
    pub(super) fn selected(&self) -> Selected {
        self.selected.clone()
    }

    pub(super) fn types(&self) -> bool {
        matches!(self.place.mode, Mode::Insert | Mode::Replace)
    }

    fn snap(&self) -> Snap {
        Snap {
            text: self.text.clone(),
            caret: self.place.caret,
        }
    }

    /// What of the text the mode selects, for the field.
    fn select(&mut self) {
        let place = self.place;
        self.selected = if matches!(place.mode, Mode::Visual | Mode::VisualLine) {
            let span = vim::selection(self.text.cells(), place);
            let back = place.caret < place.anchor;
            (self.text.bytes(span.from, span.to), back)
        } else {
            let at = self.text.byte(place.caret);
            (at..at, false)
        };
    }

    /// The bytes of the character the caret stands on, up to the end of the
    /// text.
    pub(super) fn caret_bytes(&self) -> Range<usize> {
        self.text.bytes(self.place.caret, self.place.caret + 1)
    }

    /// Whether the next key completes or drops a command.
    pub(super) fn waits(&self) -> bool {
        self.pending != vim::no_keys()
    }

    /// Whether the next key names a character: behind `f`, `r` or `"`.
    pub(super) fn waits_for_a_character(&self) -> bool {
        matches!(
            self.pending.stage,
            Stage::Find { .. } | Stage::Replace | Stage::Register
        )
    }

    /// The keys that wait, as they were pressed.
    pub(super) fn pending_keys(&self) -> String {
        let p = self.pending;
        let mut keys = String::new();
        if let Some(name) = p.register {
            keys.extend(['"', name]);
        }
        if let Some(count) = p.count {
            keys.push_str(&count.to_string());
        }
        keys.push_str(match p.op {
            None => "",
            Some(Operator::Delete) => "d",
            Some(Operator::Change) => "c",
            Some(Operator::Yank) => "y",
            Some(Operator::Indent) => ">",
            Some(Operator::Outdent) => "<",
            Some(Operator::Swap) => "g~",
            Some(Operator::Lower) => "gu",
            Some(Operator::Upper) => "gU",
        });
        if let Some(count) = p.op_count {
            keys.push_str(&count.to_string());
        }
        keys.push_str(match p.stage {
            Stage::Start => "",
            Stage::Register if self.types() => "ctrl-r",
            Stage::Register => "\"",
            Stage::G => "g",
            Stage::Find { back, till } => match (back, till) {
                (false, false) => "f",
                (true, false) => "F",
                (false, true) => "t",
                (true, true) => "T",
            },
            Stage::Replace => "r",
            Stage::Object { around: false } => "i",
            Stage::Object { around: true } => "a",
        });
        keys
    }

    /// An input method is writing in the field.
    pub(super) fn composes(&mut self) {
        self.composing = true;
    }

    /// The field was given `content`, another draft: nothing leads back to
    /// what it held before. The mode stays.
    pub(super) fn refill(&mut self, content: InputContent, selected: &Selected) {
        self.text = Text::new(content);
        self.steps.clear();
        self.count = Steps { back: 0, ahead: 0 };
        self.pending = vim::no_keys();
        self.composing = false;
        self.adopt(selected);
        self.session = None;
        if self.types() {
            self.begin(None);
        }
    }

    /// The field holds `content` with `selected`, by what was typed or by
    /// what another part of kyubi or a pointer did.
    pub(super) fn follow(&mut self, content: InputContent, selected: &Selected) {
        let composed = std::mem::take(&mut self.composing);
        if content != *self.text.content() {
            if composed && !self.types() {
                // Keys are commands here: what an input method wrote goes.
                return;
            }
            let before = self.snap();
            self.text = Text::new(content);
            self.pending = vim::no_keys();
            self.adopt(selected);
            if !self.types() {
                self.step(before);
            }
        } else if *selected != self.selected {
            self.pending = vim::no_keys();
            self.adopt(selected);
        }
    }

    /// Takes the caret and the selection of the field.
    fn adopt(&mut self, selected: &Selected) {
        let (range, back) = selected;
        let (from, to) = (self.text.cell(range.start), self.text.cell(range.end));
        self.place = vim::adopt(self.text.cells(), self.place, from, to, *back);
        if self.types() {
            // The field's own selection stays in Insert.
            self.selected = selected.clone();
        } else {
            self.select();
        }
    }

    /// Goes to Normal where the caret is, if it is not in a mode whose keys
    /// are commands.
    pub(super) fn rest(&mut self) {
        self.pending = vim::no_keys();
        if !self.types() {
            return;
        }
        self.end();
        let caret = self.place.caret;
        self.place.mode = Mode::Normal;
        self.place = vim::adopt(self.text.cells(), self.place, caret, caret, false);
        self.select();
    }

    /// Goes to Insert where the caret is, as something that leads to writing
    /// does.
    pub(super) fn write(&mut self) {
        self.pending = vim::no_keys();
        if self.place.mode == Mode::Insert {
            return;
        }
        self.end();
        self.place = Place {
            mode: Mode::Insert,
            anchor: self.place.caret,
            goal: None,
            ..self.place
        };
        // A caret at rest stands on the last character of a line that is to
        // be written on.
        let cells = self.text.cells();
        if self.place.caret + 1 == cells.len() {
            self.place.caret = cells.len();
            self.place.anchor = cells.len();
        }
        self.begin(None);
        self.select();
    }

    /// Comes from the messages above the text: to its first line, in Normal.
    pub(super) fn enter_above(&mut self) {
        self.pending = vim::no_keys();
        self.end();
        self.place = vim::from_above(self.text.cells(), self.place);
        self.select();
    }

    /// Insert or Replace begins; `before` is what was before the command
    /// that led there.
    fn begin(&mut self, before: Option<Snap>) {
        let now = self.snap();
        self.session = Some(match before {
            Some(before) => Session {
                before,
                from: Some(now),
            },
            None => Session {
                before: now,
                from: None,
            },
        });
    }

    /// Insert or Replace ended: what was typed is one step, and part of what
    /// `.` does.
    fn end(&mut self) {
        let Some(session) = self.session.take() else {
            return;
        };
        if let (Some(from), Some(dot)) = (session.from, &mut self.dot) {
            let typed = vim::typed(from.text.cells(), self.text.cells(), from.caret);
            match typed {
                Some(count) => {
                    let span = vim::Span {
                        from: from.caret,
                        to: from.caret + count,
                        lines: false,
                    };
                    dot.typed = Text::new(self.text.part(span));
                }
                // More was changed than typed there: it cannot be told.
                None => self.dot = None,
            }
        }
        self.step(session.before);
    }

    /// What was done since `before` is one step, if it changed anything.
    fn step(&mut self, before: Snap) {
        if before.text == self.text {
            return;
        }
        let (count, forget) = vim::step_made(self.count);
        self.steps.truncate(self.count.back);
        if forget && !self.steps.is_empty() {
            self.steps.remove(0);
        }
        self.steps.push(Step {
            before,
            after: self.snap(),
        });
        self.count = count;
    }

    /// Shows a step's `snap`, with the caret at rest in Normal.
    fn restore(&mut self, snap: Snap) {
        let caret = snap.caret.min(snap.text.cells().len());
        self.text = snap.text;
        self.place = Place {
            mode: Mode::Normal,
            caret,
            anchor: caret,
            goal: None,
        };
        self.place = vim::adopt(self.text.cells(), self.place, caret, caret, false);
    }

    /// Takes back as many steps as `count` says.
    fn undo(&mut self, count: u32) {
        for _ in 0..count {
            let Some(left) = vim::step_back(self.count) else {
                return;
            };
            let Some(step) = self.steps.get(left.back) else {
                return;
            };
            let snap = step.before.clone();
            self.count = left;
            self.restore(snap);
        }
    }

    /// Does as many steps again as `count` says.
    fn redo(&mut self, count: u32) {
        for _ in 0..count {
            let Some(left) = vim::step_ahead(self.count) else {
                return;
            };
            let Some(step) = self.steps.get(self.count.back) else {
                return;
            };
            let snap = step.after.clone();
            self.count = left;
            self.restore(snap);
        }
    }

    /// Takes `key`.
    pub(super) fn press(&mut self, key: Key) -> Press {
        let press = vim::press(self.pending, self.place.mode, key);
        match press {
            Press::Wait(pending) => self.pending = pending,
            Press::Cancel | Press::Do(_) => self.pending = vim::no_keys(),
            Press::NotMine => {}
        }
        press
    }

    /// What `command` puts, as the command that names its register, or
    /// `None` if it puts nothing. `.` puts what the command does that it
    /// repeats.
    pub(super) fn reads(&self, command: Command) -> Option<Command> {
        let puts = match (command.act, &self.dot) {
            (Act::Repeat, Some(dot)) => dot.command,
            _ => command,
        };
        matches!(puts.act, Act::Put { .. }).then_some(puts)
    }

    /// Carries `command` out; `put` is what the register it reads holds. A
    /// draft that is `read_only` never changes.
    pub(super) fn carry(&mut self, command: Command, put: &Register, read_only: bool) -> Done {
        let mut done = Done {
            kept: Vec::new(),
            then: Then::Nothing,
            changed: false,
        };
        let before = self.text.clone();
        let times = command.count.unwrap_or(1);
        done.then = self.once(command, put, read_only, &mut done.kept);
        match done.then {
            Then::Undo => self.undo(times),
            Then::Redo => self.redo(times),
            Then::Repeat => self.again(command.count, put, &mut done.kept),
            _ => {}
        }
        done.changed = before != self.text;
        self.select();
        done
    }

    /// Carries out what `.` stands for, as one step.
    fn again(&mut self, count: Option<u32>, put: &Register, kept: &mut Vec<(Stores, Register)>) {
        let Some(dot) = self.dot.take() else {
            return;
        };
        let before = self.snap();
        let command = vim::repeated(dot.command, count);
        let _then = self.once(command, put, false, kept);
        if self.types() {
            let caret = self.place.caret;
            self.text = self.text.with(caret, &dot.typed);
            self.place.caret = caret + dot.typed.cells().len();
            self.place.anchor = self.place.caret;
            // Not typed: the step below holds it, and `.` stays what it was.
            self.session = None;
            let leave = Command {
                count: None,
                register: None,
                act: Act::Escape,
            };
            let _then = self.once(leave, &Register::default(), false, kept);
            self.step(before);
        }
        self.dot = Some(Dot {
            command,
            typed: dot.typed,
        });
    }

    /// Carries out `command` as the core answers it.
    fn once(
        &mut self,
        command: Command,
        put: &Register,
        read_only: bool,
        kept: &mut Vec<(Stores, Register)>,
    ) -> Then {
        let (before, place) = (self.snap(), self.place);
        let cells = self.text.cells();
        let outcome = vim::apply(
            cells,
            place,
            command,
            self.find,
            put.text.cells(),
            put.lines,
            read_only,
        );
        let again = vim::again(cells, place, command);
        if let Some(span) = outcome.yank {
            let register = Register {
                text: Text::new(self.text.part(span)),
                lines: span.lines,
            };
            kept.push((vim::stores(command), register));
        }
        if let Act::Move(Motion::Find(find)) | Act::Operate(_, Target::Motion(Motion::Find(find))) =
            command.act
        {
            self.find = Some(find);
        }
        let typed = self.types();
        if let Some(edit) = &outcome.edit {
            self.text = self.text.edited(edit, &put.text);
        }
        self.place = outcome.place;
        // Two characters may have become one where the edit joined them.
        let end = self.text.cells().len();
        self.place.caret = self.place.caret.min(end);
        self.place.anchor = self.place.anchor.min(end);
        match again {
            Again::Keep => {}
            Again::Nothing => self.dot = None,
            Again::Do(command) => {
                self.dot = Some(Dot {
                    command,
                    typed: Text::default(),
                });
            }
        }
        match (typed, self.types()) {
            (false, false) => {
                if outcome.edit.is_some() {
                    self.step(before);
                }
            }
            (false, true) => self.begin(Some(before)),
            (true, false) => self.end(),
            // Part of what is typed.
            (true, true) => {}
        }
        outcome.then
    }
}
