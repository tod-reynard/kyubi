// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of a composer's modes without a field: cells of clusters and
//! mentions, undo, `.`, registers and the keys as GPUI names them. What each
//! command does to a text is `kyubi_core::vim`'s, proved there; the view
//! tests (`view_tests/vim.rs`) go through the field and the keymap.

use gpui::{Keystroke, Modifiers};
use gpui_base::input::{InlineToken, InputContent};
use kyubi_core::vim::{Key, Mode, Press, Source};

use super::modal::Modal;
use super::registers::{Register, Registers};
use super::text::Text;
use super::{key_of, keys_in, parted};

/// A composer in Normal and an account's registers, without a clipboard.
struct Bench {
    modal: Modal,
    registers: Registers,
}

/// `draft` in Normal, with the caret on its first character.
fn normal(draft: impl Into<InputContent>) -> Bench {
    let mut modal = Modal::default();
    modal.refill(draft.into(), &(0..0, false));
    let mut bench = Bench {
        modal,
        registers: Registers::default(),
    };
    bench.keys("escape");
    bench
}

impl Bench {
    /// Presses `keys`; one the modes leave to the field is typed there.
    fn keys(&mut self, keys: &str) -> &mut Self {
        for name in keys.split_whitespace() {
            let key = keys_in(name).expect("known keys")[0];
            match self.modal.press(key) {
                Press::Wait(_) | Press::Cancel => {}
                Press::NotMine => self.types(name),
                Press::Do(command) => {
                    let put = self.modal.reads(command).map(|puts| {
                        let source = self.registers.source(puts.register, None);
                        assert_ne!(source, Source::Clipboard, "it holds nothing");
                        self.registers.read(source)
                    });
                    let done = self.modal.carry(command, &put.unwrap_or_default(), false);
                    for (stores, register) in done.kept {
                        self.registers.keep(stores, register);
                    }
                }
            }
        }
        self
    }

    /// The field writes `text` at the caret.
    fn types(&mut self, text: &str) {
        let (range, _) = self.modal.selected();
        let mut held = self.modal.text().content().text().to_string();
        held.replace_range(range.clone(), text);
        let at = range.start + text.len();
        self.modal.follow(InputContent::new(held), &(at..at, false));
    }

    fn text(&self) -> &str {
        self.modal.text().content().text()
    }

    /// The draft with `|` before what the caret is on, or what is selected
    /// between two.
    fn shown(&self) -> String {
        let (range, _) = self.modal.selected();
        let mut text = self.text().to_owned();
        text.insert(range.end, '|');
        if !range.is_empty() {
            text.insert(range.start, '|');
        }
        text
    }
}

fn mention(content: InputContent, range: std::ops::Range<usize>) -> InputContent {
    let text = content
        .text()
        .get(range.clone())
        .expect("a range")
        .to_owned();
    content
        .with_token(range, InlineToken::new("one/u/1", text))
        .expect("a token")
}

#[test]
fn a_command_changes_the_draft_and_u_takes_it_back() {
    let mut bench = normal("one two three");
    assert_eq!(bench.keys("w d w").shown(), "one |three");
    assert_eq!(bench.keys("u").shown(), "one |two three");
    assert_eq!(bench.keys("ctrl-r").text(), "one three");
    assert_eq!(bench.keys("u u u").text(), "one two three");
}

/// What is typed from entering Insert to leaving it is one step, and what
/// `.` types again.
#[test]
fn typing_is_one_step_and_dot_types_it_again() {
    let mut bench = normal("a b c");
    bench.keys("c w x y z escape");
    assert_eq!(bench.shown(), "xy|z b c");
    assert_eq!(bench.keys("w .").shown(), "xyz xy|z c");
    assert_eq!(bench.keys("u").shown(), "xyz |b c");
    assert_eq!(bench.keys("u").text(), "a b c");
    assert_eq!(bench.keys("ctrl-r").text(), "xyz b c");
    // A new step ends what could be done again.
    bench.keys("x ctrl-r");
    assert_eq!(bench.text(), "xy b c");
}

/// An emoji of several code points and a mention are one character each, and
/// a mention that was deleted and put again is still one.
#[test]
fn a_mention_is_one_character_and_stays_a_mention() {
    let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
    let draft = InputContent::new(format!("{family} Ada Lee hi"));
    let at = family.len() + 1;
    let mut bench = normal(mention(draft, at..at + 7));
    assert_eq!(bench.modal.text().cells().len(), 2 + 1 + 3);
    bench.keys("x x x");
    assert_eq!(bench.text(), " hi");
    assert_eq!(bench.modal.text().content().tokens().len(), 0);
    bench.keys("$ p");
    assert_eq!(bench.text(), " hiAda Lee");
    let tokens = bench.modal.text().content().tokens();
    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0].range(), 3..10);
    // Its name is not brought to another case.
    bench.keys("g ~ ~");
    assert_eq!(bench.text(), " HIAda Lee");
    assert_eq!(bench.keys("u").modal.text().content().tokens().len(), 1);
}

/// A letter whose other case is two characters stays as it is, so that the
/// caret stays where the core put it.
#[test]
fn a_letter_keeps_its_place_in_another_case() {
    assert_eq!(normal("aße").keys("g U U").text(), "AßE");
}

#[test]
fn words_are_parted_by_script() {
    // Each `w` goes to the next of them.
    let mut bench = normal("ab漢字ひらカタ한글\u{1f98a}!");
    let mut stops = vec![0];
    for _ in 0..6 {
        bench.keys("w");
        stops.push(bench.modal.selected().0.start);
    }
    let text = bench.text();
    let starts: Vec<char> = stops
        .iter()
        .filter_map(|at| text.get(*at..)?.chars().next())
        .collect();
    assert_eq!(starts, ['a', '漢', 'ひ', 'カ', '한', '\u{1f98a}', '!']);
}

#[test]
fn registers_keep_what_their_commands_say() {
    let mut bench = normal("one two");
    bench.keys("\" a y w w d w");
    assert_eq!(bench.text(), "one ");
    // A named yank is not in `0`, and the delete is in the unnamed one.
    assert_eq!(bench.keys("\" 0 p").text(), "one ");
    assert_eq!(bench.keys("p").text(), "one two");
    assert_eq!(bench.keys("0 \" a P").text(), "one one two");
    // `_` keeps nothing: what was deleted before is still there.
    bench.keys("\" _ d d");
    assert_eq!(bench.text(), "");
    assert_eq!(bench.keys("p").text(), "two");
}

/// `ctrl-r` and a name put a register into what is typed, as part of the
/// same step.
#[test]
fn insert_takes_a_register() {
    let mut bench = normal("ab");
    bench.keys("y l A - ctrl-r 0 - escape");
    assert_eq!(bench.text(), "ab-a-");
    assert_eq!(bench.keys("u").text(), "ab");
    let mut waits = normal("");
    waits.keys("i ctrl-r");
    assert!(waits.modal.waits_for_a_character());
    waits.keys("escape");
    assert_eq!(waits.modal.mode(), Mode::Insert, "the `ctrl-r` alone goes");
}

/// What the clipboard holds is put without a name if it changed since the
/// unnamed register was last written.
#[test]
fn a_newer_clipboard_comes_before_the_unnamed_register() {
    let mut registers = Registers::default();
    assert_eq!(registers.source(None, None), Source::Unnamed);
    assert_eq!(registers.source(None, Some("theirs")), Source::Clipboard);
    let stores = kyubi_core::vim::Stores {
        named: None,
        zero: false,
        unnamed: true,
        clipboard: false,
    };
    registers.sees(stores, Some("theirs"));
    registers.keep(stores, Register::copied("mine"));
    assert_eq!(registers.source(None, Some("theirs")), Source::Unnamed);
    assert_eq!(registers.source(None, Some("newer")), Source::Clipboard);
    assert_eq!(
        registers.source(Some('a'), Some("newer")),
        Source::Named('a')
    );
}

#[test]
fn lines_go_through_the_clipboard_as_lines() {
    let lines = Register::copied("one\r\ntwo\r\n");
    assert!(lines.lines);
    assert_eq!(lines.text.content().text().as_ref(), "one\ntwo");
    assert_eq!(lines.for_clipboard(), "one\ntwo\n");
    let part = Register::copied("one\ntwo");
    assert!(!part.lines);
    assert_eq!(part.for_clipboard(), "one\ntwo");
}

/// Another part of kyubi that changes the draft makes a step of its own in
/// Normal; a draft given to the field leaves none.
#[test]
fn what_others_do_to_the_draft() {
    let mut bench = normal("ab");
    bench
        .modal
        .follow(InputContent::new("a\u{1f600}b"), &(5..5, false));
    assert_eq!(bench.shown(), "a\u{1f600}|b");
    assert_eq!(bench.keys("u").text(), "ab");
    bench
        .modal
        .refill(InputContent::new("next"), &(4..4, false));
    assert_eq!(bench.shown(), "nex|t", "the caret rests on a character");
    assert_eq!(bench.keys("u").text(), "next");
}

/// What an input method writes where keys are commands is not kept.
#[test]
fn an_input_method_writes_in_insert_alone() {
    let mut bench = normal("ab");
    bench.modal.composes();
    let composed = InputContent::new("あab");
    bench.modal.follow(composed.clone(), &(3..3, false));
    assert_eq!(bench.text(), "ab");
    bench.keys("i").modal.composes();
    bench.modal.follow(composed, &(3..3, false));
    assert_eq!(bench.text(), "あab");
}

/// A selection made with a pointer is a Visual one, and a caret set with it
/// rests on a character.
#[test]
fn a_pointer_selects_in_visual() {
    let mut bench = normal("one two");
    let same = InputContent::new("one two");
    bench.modal.follow(same.clone(), &(4..7, true));
    assert_eq!(bench.modal.mode(), Mode::Visual);
    assert_eq!(bench.keys("d").text(), "one ");
    bench.keys("u").modal.follow(same, &(7..7, false));
    assert_eq!(bench.modal.mode(), Mode::Normal);
    assert_eq!(bench.shown(), "one tw|o");
}

/// A key is what the layout types, and a chord is none of the modes'.
#[test]
fn keys_are_what_the_layout_types() {
    let stroke = |key: &str, typed: Option<&str>, modifiers: Modifiers| Keystroke {
        modifiers,
        key: key.to_owned(),
        key_char: typed.map(str::to_owned),
    };
    let none = Modifiers::default();
    let shift = Modifiers::shift();
    let altgr = Modifiers {
        control: true,
        alt: true,
        ..none
    };
    assert_eq!(key_of(&stroke("4", Some("$"), shift)), Some(Key::Char('$')));
    assert_eq!(key_of(&stroke("q", Some("@"), altgr)), Some(Key::Char('@')));
    assert_eq!(key_of(&stroke("q", None, altgr)), None);
    assert_eq!(key_of(&stroke("w", None, shift)), Some(Key::Char('W')));
    assert_eq!(
        key_of(&stroke("space", Some(" "), none)),
        Some(Key::Char(' '))
    );
    assert_eq!(key_of(&stroke("f5", None, none)), Some(Key::Other));
    assert_eq!(
        key_of(&stroke("r", None, Modifiers::control())),
        Some(Key::Redo)
    );
    assert_eq!(key_of(&stroke("x", None, Modifiers::control())), None);
    assert_eq!(key_of(&stroke("left", None, Modifiers::alt())), None);
    assert_eq!(
        keys_in("d $ escape ctrl-r space"),
        Some(vec![
            Key::Char('d'),
            Key::Char('$'),
            Key::Escape,
            Key::Redo,
            Key::Char(' ')
        ])
    );
}

/// The least of the text is replaced, at whole characters.
#[test]
fn only_what_differs_is_replaced() {
    assert_eq!(parted("one two", "one too"), (5, 6, "o"));
    assert_eq!(parted("aa", "aaa"), (2, 2, "a"));
    assert_eq!(parted("é", "è"), (0, 2, "è"));
    assert_eq!(parted("same", "same"), (4, 4, ""));
}

#[test]
fn the_keys_that_wait_are_named() {
    let mut bench = normal("a");
    assert_eq!(bench.keys("\" a 2 d 3").modal.pending_keys(), "\"a2d3");
    bench.keys("f");
    assert!(bench.modal.waits_for_a_character());
    assert_eq!(bench.modal.pending_keys(), "\"a2d3f");
    assert_eq!(bench.keys("escape").modal.pending_keys(), "");
    let cells = Text::new(InputContent::new("a\nb"));
    assert_eq!(cells.cells()[1].ch, '\n');
}
