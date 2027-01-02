// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pasting formatted text into a composer as Markdown
//! ([ui-and-keyboard.md, Composer](../../../../docs/ui-and-keyboard.md#composer),
//! D1331).
//!
//! A text field's own paste knows only text, so the panel sees `Paste`
//! first, behind the question about another account's text
//! (`paste_check.rs`) and the files (`pasted.rs`). Whether formatting can go
//! in, which of the two is put in and how far blocks stand from the text
//! around them is the core's (`kyubi_core::rich_paste`, component 223); the
//! Markdown is made in [`crate::edit_source::pasted`]. Where the plain text
//! is the answer the field pastes it itself.

use gpui::{Context, Entity, Window};
use gpui_base::input::TextareaState;
use kyubi_core::layout::PanelId;
use kyubi_core::rich_paste::{
    Beside, Found, PasteInto, PutIn, line_gaps, looks_for_formatting, puts_in,
};
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::markdown::{Mark, marks};

use super::paste_check::held;
use super::{Workspace, slash};
use crate::clipboard;
use crate::edit_source::pasted::{self, Pasted};

/// What stands for the paste in a draft that is asked where it would go.
const PROBE: &str = "x";

impl Workspace {
    /// A paste into the composer of `panel`, which has the keys. Whether the
    /// clipboard's formatted text was put in as Markdown: otherwise the paste
    /// is the field's.
    pub(super) fn paste_formatted(
        &self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(at) = self.messages_at(panel) else {
            return false;
        };
        let Some(composer) = self.composer_at(at).filter(|c| c.read(cx).is_editable()) else {
            return false;
        };
        let target = at.thread.map_or(LookupFor::Room, |_| LookupFor::Thread);
        let (before, after) = around(&composer, cx);
        let into = PasteInto {
            plain: self.plain_paste,
            composer: true,
            markdown: self.features.composer_markdown(at.account, at.room, target),
            command: !self.is_editing(panel.raw()) && is_command(&before, &after),
            code: is_code(&before, &after),
        };
        if !looks_for_formatting(into) {
            return false;
        }
        let (found, pasted) = found(cx);
        if puts_in(into, found) == PutIn::Text {
            return false;
        }
        let sides = (beside(before.chars().rev()), beside(after.chars()));
        let (above, below) = line_gaps(pasted.blocks, sides.0, sides.1);
        let text = format!(
            "{}{}{}",
            "\n".repeat(usize::from(above)),
            pasted.markdown,
            "\n".repeat(usize::from(below))
        );
        composer.update(cx, |state, cx| state.replace(text, window, cx));
        true
    }
}

/// What the clipboard's HTML is as Markdown. It is asked for only where
/// there is a text too, whose question (D351) was asked.
fn found(cx: &mut gpui::App) -> (Found, Pasted) {
    let nothing = |found| (found, Pasted::default());
    let Some(text) = held(cx) else {
        return nothing(Found::Nothing);
    };
    let Some(html) = clipboard::html(&text, cx) else {
        return nothing(Found::Nothing);
    };
    // Another program can copy between the two reads.
    if held(cx).as_ref() != Some(&text) {
        return nothing(Found::Refused);
    }
    pasted::read(&html)
}

/// The draft before and behind what a paste replaces.
fn around(composer: &Entity<TextareaState>, cx: &gpui::App) -> (String, String) {
    let state = composer.read(cx);
    let (text, range) = (state.value(), state.selected_range());
    let part = |part: Option<&str>| part.unwrap_or_default().to_owned();
    (part(text.get(..range.start)), part(text.get(range.end..)))
}

/// Whether a text put between the two is an argument of a slash command, or
/// a part of its name.
fn is_command(before: &str, after: &str) -> bool {
    slash::split(&format!("{before}{PROBE}{after}").into()).is_err()
}

/// Whether a text put between the two stands in code.
fn is_code(before: &str, after: &str) -> bool {
    // Code is marked by one of these, or by the indent of a line.
    let indented = before
        .rsplit('\n')
        .next()
        .is_some_and(|line| line.starts_with([' ', '\t']));
    if !indented && !before.contains(['`', '~', '<']) {
        return false;
    }
    let at = before.len();
    marks(&format!("{before}{PROBE}{after}"))
        .iter()
        .any(|(range, mark)| *mark == Mark::Code && range.contains(&at))
}

/// What stands on one side of the caret, `chars` going away from it.
fn beside(chars: impl Iterator<Item = char>) -> Beside {
    let mut beside = Beside {
        text: false,
        ends: 0,
    };
    for c in chars {
        match c {
            '\n' => beside.ends += 1,
            // A line end of two characters is one.
            '\r' => {}
            _ => {
                beside.text = true;
                break;
            }
        }
    }
    beside
}

#[cfg(test)]
mod tests {
    use super::{beside, is_code, is_command};

    #[test]
    fn what_stands_beside_the_caret() {
        for (text, has, ends) in [
            ("", false, 0),
            ("\n\n", false, 2),
            ("\r\n\r\nword", true, 2),
            ("word\n", true, 0),
            (" \n", true, 0),
            ("\nword", true, 1),
        ] {
            let found = beside(text.chars());
            assert_eq!((found.text, found.ends), (has, ends), "{text:?}");
        }
    }

    #[test]
    fn code_is_where_markdown_would_be_text() {
        for (before, after, code) in [
            ("", "", false),
            ("run `ls ", "`", true),
            ("run `ls` ", "", false),
            ("```\nlet a;\n", "", true),
            ("```\n", "\n```", true),
            ("```\na\n```\n", "", false),
            ("~~~\n", "", true),
            ("a `tick and ", "", false),
            ("text\n\n    indented ", "", true),
        ] {
            assert_eq!(is_code(before, after), code, "{before:?} {after:?}");
        }
    }

    #[test]
    fn a_command_is_one_wherever_the_caret_is() {
        for (before, after, command) in [
            ("/me ", "", true),
            ("/m", "e waves", true),
            ("//me ", "", false),
            ("say /me ", "", false),
            ("", "", false),
        ] {
            assert_eq!(is_command(before, after), command, "{before:?} {after:?}");
        }
    }
}
