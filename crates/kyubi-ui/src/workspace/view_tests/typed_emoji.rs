// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Emoji typed into the fields of a workspace, laid out by a platform that
//! writes down the face each part of a line is asked for in (D640).

use std::sync::Arc;

use gpui::{Focusable as _, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;

use super::{Joined, workspace};
use crate::actions;
use crate::assets::{EMOJI_FAMILIES, SANS};
use crate::emoji::faces::tests::Written;

/// A heart with its selector, whose character the text face has too, and a
/// flag, which the system's face on Windows has not.
const TYPED: &str = "I \u{2764}\u{fe0f} \u{1f1ef}\u{1f1f5}!";

/// The parts of the last line laid out that was `text`, each with its face.
fn faces_of(written: &Written, text: &str) -> Vec<(String, String)> {
    written
        .lines()
        .into_iter()
        .rfind(|parts| {
            parts
                .iter()
                .map(|(part, _)| part.as_str())
                .collect::<String>()
                == text
        })
        .unwrap_or_else(|| panic!("no line is {text:?}"))
}

/// The heart and the flag of [`TYPED`] are in emoji faces and the rest in
/// the text's.
fn assert_faces(written: &Written, field: &str) {
    let parts = faces_of(written, TYPED);
    let texts: Vec<&str> = parts.iter().map(|(part, _)| part.as_str()).collect();
    assert_eq!(
        texts,
        ["I ", "\u{2764}\u{fe0f}", " ", "\u{1f1ef}\u{1f1f5}", "!"],
        "{field}"
    );
    for (part, face) in &parts {
        let emoji = !part.is_ascii();
        let known = EMOJI_FAMILIES.contains(&face.as_str()) || face == crate::emoji::SYSTEM;
        assert_eq!(known, emoji, "{field}: {part:?} is in {face}");
        assert!(emoji || face == SANS, "{field}: {part:?} is in {face}");
    }
}

/// Emoji typed in a composer, the command palette and the emoji picker's
/// filter are laid out in an emoji face, which gives them the widths the
/// caret, the selection and the wrap go by.
#[gpui::test]
fn typed_emoji_are_laid_out_in_the_emoji_faces(cx: &mut TestAppContext) {
    let written = Arc::new(Written::default());
    let mut cx = TestAppContext::build_with_text_system(
        cx.dispatcher.clone(),
        None,
        Arc::new(crate::emoji::faces::tests::on_windows(&written)),
    );
    let handle = Arc::new(Joined {
        acct: AcctId::new_random(),
        rooms: Vec::new(),
    });
    let (workspace, cx) = workspace(&mut cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let typed = |cx: &mut VisualTestContext, field: &str| {
        written.forget();
        cx.simulate_input(TYPED);
        cx.run_until_parked();
        assert_faces(&written, field);
    };

    workspace.update_in(cx, |ws, window, cx| {
        let panel = ws.layout.focused_panel().raw();
        let composer = ws.composers.get(&panel).cloned().expect("a composer");
        let focus = composer.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    cx.run_until_parked();
    typed(cx, "the composer");

    cx.dispatch_action(actions::palette::Open);
    cx.run_until_parked();
    typed(cx, "the command palette");
}
