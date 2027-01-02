// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of spell checking in the composers (D1384 to D1386), with the
//! dictionaries that ship with Kyubi: what is marked while somebody writes,
//! the menu by mouse alone and by keys alone, the user's own words, and the
//! settings. Which stretches are words and which one is meant is the core's
//! (component 233), and its tests are there and in `kyubi-spelling`.

use std::sync::Arc;

use gpui::{Entity, Focusable as _, TestAppContext, VisualTestContext};
use gpui_base::input::TextareaState;
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::mentions::{DraftMention, DraftText, MentionTo};
use kyubi_matrix::account::room_settings::RoomSettingValues;
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_settings::groups::KeymapPreset;
use serde_json::json;

use super::{OwnWords, closed_to_words, in_turn, with_small_start};
use crate::accounts::composer;
use crate::workspace::Workspace;
use crate::workspace::context_menu::actions::{Open, Subject};
use crate::workspace::context_menu_tests::{entries, pick, right_click};
use crate::workspace::drag_tests::{press, rooms, run, status};
use crate::workspace::preset_tests::workspace_with;

/// The composer of room 1, with the keys in it, in a window whose system
/// speaks `language`.
fn writing<'a>(
    cx: &'a mut TestAppContext,
    language: &str,
) -> (Entity<Workspace>, PanelId, &'a mut VisualTestContext) {
    let (workspace, cx) = rooms(cx);
    let panel = open_room(&workspace, language, cx);
    (workspace, panel, cx)
}

fn open_room(workspace: &Entity<Workspace>, language: &str, cx: &mut VisualTestContext) -> PanelId {
    workspace.update_in(cx, |ws, window, cx| {
        ws.spelling.system = language.as_bytes().to_vec();
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        ws.focus_composer(window, cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel())
}

fn field(
    workspace: &Entity<Workspace>,
    panel: PanelId,
    cx: &mut VisualTestContext,
) -> Entity<TextareaState> {
    cx.update(|_, cx| {
        let composer = workspace.read(cx).composer_shown(panel);
        composer.expect("a composer").field
    })
}

/// Puts `text` into the composer, the caret behind it.
fn write(workspace: &Entity<Workspace>, panel: PanelId, text: &str, cx: &mut VisualTestContext) {
    let field = field(workspace, panel, cx);
    let end = text.len();
    let text = text.to_owned();
    field.update_in(cx, |state, window, cx| {
        state.set_value(text, window, cx);
        state.set_selected_range(end..end, cx);
    });
    cx.run_until_parked();
}

/// Puts the caret at `at`.
fn caret(workspace: &Entity<Workspace>, panel: PanelId, at: usize, cx: &mut VisualTestContext) {
    let field = field(workspace, panel, cx);
    field.update_in(cx, |state, _, cx| state.set_selected_range(at..at, cx));
    cx.run_until_parked();
}

fn text(workspace: &Entity<Workspace>, panel: PanelId, cx: &mut VisualTestContext) -> String {
    let field = field(workspace, panel, cx);
    cx.update(|_, cx| field.read(cx).value().to_string())
}

/// The words with a wave under them.
fn waved(workspace: &Entity<Workspace>, panel: PanelId, cx: &mut VisualTestContext) -> Vec<String> {
    let field = field(workspace, panel, cx);
    cx.update(|_, cx| {
        let state = field.read(cx);
        let text = state.value();
        let all = state.decorations().iter();
        all.filter(|one| one.style.underline.is_some_and(|line| line.wavy))
            .map(|one| text[one.range.clone()].to_owned())
            .collect()
    })
}

/// A word is marked once it is no longer being typed.
#[gpui::test]
fn words_are_marked_while_somebody_writes(cx: &mut TestAppContext) {
    let (workspace, panel, cx) = writing(cx, "en-US");
    cx.simulate_input("The wether");
    cx.run_until_parked();
    assert_eq!(waved(&workspace, panel, cx), [""; 0], "it is being typed");
    cx.simulate_input(" is nicce");
    cx.run_until_parked();
    assert_eq!(waved(&workspace, panel, cx), ["wether"]);
    // The composer is left: nothing is being typed.
    press(cx, "escape");
    assert_eq!(waved(&workspace, panel, cx), ["wether", "nicce"]);
    // Every word is checked again in what is changed.
    write(&workspace, panel, "The weather is nice ", cx);
    assert_eq!(waved(&workspace, panel, cx), [""; 0]);
}

/// What is no prose has no mark: a command, an address, code, a name.
#[gpui::test]
fn names_links_code_and_commands_are_not_marked(cx: &mut TestAppContext) {
    let (workspace, panel, cx) = writing(cx, "en-US");
    for (draft, expected) in [
        ("/me wavess slowlly ", vec![]),
        ("//wavess slowlly ", vec!["slowlly"]),
        (
            "see https://example.org/abcdefgh and wavess ",
            vec!["wavess"],
        ),
        (
            "#gardenn:example.org @mikka:example.org wavess ",
            vec!["wavess"],
        ),
        (":wavess: GitHub v1.2abc wavess ", vec!["wavess"]),
    ] {
        write(&workspace, panel, draft, cx);
        assert_eq!(waved(&workspace, panel, cx), expected, "{draft}");
    }
    let draft = DraftText {
        text: "Mikka Gardenn, `wavess` or".to_owned(),
        mentions: vec![DraftMention {
            range: 0..13,
            to: MentionTo::User(UserKey(1)),
        }],
        ..DraftText::default()
    };
    let closed = closed_to_words(&draft, false, true).expect("a message");
    assert!(closed.contains(&(0..13)), "the mention");
    let words = super::all_words(&draft.text, &closed);
    assert_eq!(words.into_iter().collect::<Vec<_>>(), ["or"]);
}

/// With the mouse alone: a right click on a marked word offers other words
/// above what the composer's menu always has, and a click on one replaces it.
#[gpui::test]
fn a_right_click_corrects_a_word(cx: &mut TestAppContext) {
    let (workspace, panel, cx) = writing(cx, "en-US");
    write(&workspace, panel, "The wether is nicce today ", cx);
    let field = field(&workspace, panel, cx);
    let over = |range, cx: &mut VisualTestContext| {
        cx.update(|_, cx| field.read(cx).range_to_bounds(&range))
            .expect("it is drawn")
            .center()
    };
    let at = over(4..10, cx);
    right_click(cx, at);
    let all = entries(&workspace, cx);
    assert_eq!(all.first(), Some(&"suggestion"), "{all:?}");
    assert!(
        all.contains(&"add_to_dictionary") && all.contains(&"emoji"),
        "{all:?}"
    );
    let first = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let all = ws.suggestions_for_menu(panel.raw()).expect("suggestions");
        assert!(
            all.len() <= 5 && all.contains(&"weather".to_owned()),
            "{all:?}"
        );
        all.first().cloned().expect("one")
    });
    pick(cx, "suggestion_1");
    assert_eq!(
        text(&workspace, panel, cx),
        format!("The {first} is nicce today ")
    );
    // One step takes it back.
    press(cx, "ctrl-z");
    assert_eq!(text(&workspace, panel, cx), "The wether is nicce today ");
    // A word that is spelled right has the menu as ever.
    let at = over(0..3, cx);
    right_click(cx, at);
    let all = entries(&workspace, cx);
    assert!(
        !all.contains(&"suggestion") && all.contains(&"emoji"),
        "{all:?}"
    );
}

/// With the keys alone: to the words, the menu of one, and its first entry.
#[gpui::test]
fn keys_find_and_correct_words(cx: &mut TestAppContext) {
    let (workspace, panel, cx) = writing(cx, "en-US");
    write(&workspace, panel, "Helllo, the wether is nice", cx);
    let at = |cx: &mut VisualTestContext| {
        let field = field(&workspace, panel, cx);
        cx.update(|window, cx| {
            let state = field.read(cx);
            assert!(state.focus_handle(cx).is_focused(window), "the keys stay");
            state.cursor()
        })
    };
    press(cx, "f7");
    assert_eq!(at(cx), 0, "around the end");
    press(cx, "f7");
    assert_eq!(at(cx), 12);
    press(cx, "shift-f7");
    assert_eq!(at(cx), 0);
    press(cx, "secondary-.");
    assert_eq!(entries(&workspace, cx).first(), Some(&"suggestion"));
    press(cx, "enter");
    assert_eq!(text(&workspace, panel, cx), "Hello, the wether is nice");
    assert_eq!(at(cx), 5, "behind the word");
    // From behind it, the key means the last one before the caret, and with
    // none there the next.
    press(cx, "secondary-.");
    press(cx, "escape");
    assert_eq!(at(cx), 5, "nothing moved");
    run(cx, composer::AddToDictionary);
    assert_eq!(waved(&workspace, panel, cx), [""; 0]);
    press(cx, "f7");
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("No misspelled words")
    );
}

/// Vim's own keys, in Normal.
#[gpui::test]
fn vims_keys_find_and_correct_words(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_with(cx, KeymapPreset::Vim);
    let panel = open_room(&workspace, "en-US", cx);
    cx.simulate_input("iHelllo the wether is nice");
    let typed = text(&workspace, panel, cx);
    if typed.starts_with('i') {
        // The composer was in Insert at once.
        write(&workspace, panel, "Helllo the wether is nice", cx);
    }
    press(cx, "escape");
    press(cx, "[ s");
    let cursor = |cx: &mut VisualTestContext| {
        let field = field(&workspace, panel, cx);
        cx.update(|_, cx| field.read(cx).cursor())
    };
    assert_eq!(cursor(cx), 11);
    press(cx, "z g");
    press(cx, "[ s");
    assert_eq!(cursor(cx), 0);
    press(cx, "z =");
    press(cx, "enter");
    assert_eq!(text(&workspace, panel, cx), "Hello the wether is nice");
}

/// A word added to the dictionary is right from then on, at the start of a
/// sentence too, and is saved with the profile; the list takes words away.
#[gpui::test]
fn the_users_own_words_are_right_and_kept(cx: &mut TestAppContext) {
    let (workspace, panel, cx) = writing(cx, "en-US");
    write(&workspace, panel, "foobarr Foobarr wether ", cx);
    assert_eq!(
        waved(&workspace, panel, cx),
        ["foobarr", "Foobarr", "wether"]
    );
    caret(&workspace, panel, 3, cx);
    press(cx, "secondary-.");
    pick(cx, "add_to_dictionary");
    assert_eq!(waved(&workspace, panel, cx), ["wether"]);
    let saved = workspace.read_with(cx, |ws, _| {
        let (file, ..) = ws.session_file().expect("a file");
        file.windows[0].own_words.clone()
    });
    assert_eq!(saved.lines(), "foobarr");
    assert_eq!(format!("{saved:?}"), "OwnWords(1)", "no word in a log");

    run(cx, composer::OpenDictionary);
    let list = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            workspace
                .read(cx)
                .own_words_dialogs
                .field(panel.raw())
                .cloned()
        })
    };
    let open = list(cx).expect("the list is open");
    assert_eq!(
        cx.update(|_, cx| open.read(cx).value().to_string()),
        "foobarr"
    );
    press(cx, "ctrl-a");
    cx.simulate_input("wether");
    press(cx, "secondary-enter");
    assert!(list(cx).is_none());
    assert_eq!(waved(&workspace, panel, cx), ["foobarr", "Foobarr"]);
    // Closed without saving, it stays as it was.
    run(cx, composer::OpenDictionary);
    cx.simulate_input("foobarr");
    press(cx, "escape");
    assert!(list(cx).is_none());
    let own = workspace.read_with(cx, |ws, _| ws.spelling.own.lines());
    assert_eq!(own, "wether");
}

/// What the settings say in the room: off, several languages at once, and
/// one that there is no dictionary for, which the menu names.
#[gpui::test]
fn the_rooms_settings_decide(cx: &mut TestAppContext) {
    let (workspace, panel, cx) = writing(cx, "en-US");
    let set = |enabled: bool, languages: &[&str], cx: &mut VisualTestContext| {
        let values = RoomSettingValues(vec![
            (crate::features::SPELLCHECK.to_owned(), Some(json!(enabled))),
            (
                crate::features::SPELLING_LANGUAGES.to_owned(),
                Some(json!(languages)),
            ),
        ]);
        workspace.update(cx, |ws, cx| {
            let account = &ws.accounts[0];
            let (handle, acct) = (Arc::clone(&account.handle), account.acct.to_string());
            let state = account.state;
            let event = AccountEvent::RoomSettings {
                room: RoomKey(1),
                values: values.clone(),
                in_thread: values,
            };
            ws.features.watch(0, RoomKey(1));
            ws.features
                .before_event(0, &acct, &handle, state, &event, cx);
            cx.notify();
        });
        cx.run_until_parked();
    };
    let draft = "The weather is wunderbar und schön, wirklich wether ";
    write(&workspace, panel, draft, cx);
    set(true, &["en-GB", "de-DE"], cx);
    assert_eq!(waved(&workspace, panel, cx), ["wether"]);
    set(true, &["de-DE"], cx);
    assert!(waved(&workspace, panel, cx).contains(&"weather".to_owned()));
    set(false, &["de-DE"], cx);
    assert_eq!(waved(&workspace, panel, cx), [""; 0]);
    press(cx, "f7");
    let said = status(&workspace, cx);
    assert_eq!(said.as_deref(), Some("Refused: spell checking is off here"));
    set(true, &["tlh"], cx);
    assert_eq!(waved(&workspace, panel, cx), [""; 0]);
    press(cx, "f7");
    let said = status(&workspace, cx);
    let none = "Refused: there is no dictionary for the languages set here";
    assert_eq!(said.as_deref(), Some(none));
    run(
        cx,
        Open {
            on: Some(Subject::Composer { panel: panel.raw() }),
            at: None,
        },
    );
    assert!(entries(&workspace, cx).contains(&"no_dictionary"));
}

/// A thread's composer checks too, and another draft's words are forgotten
/// once no composer holds them.
#[gpui::test]
fn a_threads_composer_checks_too(cx: &mut TestAppContext) {
    let (workspace, panel, cx) = writing(cx, "en-US");
    write(&workspace, panel, "wether ", cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_thread(panel, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    cx.run_until_parked();
    let thread = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    write(&workspace, thread, "nicce ", cx);
    assert_eq!(waved(&workspace, thread, cx), ["nicce"]);
    write(&workspace, panel, "", cx);
    write(&workspace, thread, "good ", cx);
    let known = workspace.read_with(cx, |ws, _| {
        let heard = ws.spelling.heard.values().flat_map(|words| words.keys());
        heard.cloned().collect::<Vec<_>>()
    });
    assert_eq!(known, ["good"]);
}

/// Of several dictionaries each has its turn, and a word that two suggest
/// stands once.
#[test]
fn suggestions_take_turns() {
    let list = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
    let all = in_turn(vec![list(&["a", "b", "c", "d"]), list(&["x", "a", "y"])]);
    assert_eq!(all, ["a", "x", "b", "c", "y"]);
    assert_eq!(in_turn(vec![]), [""; 0]);
}

/// The list takes what is a word, with a keyboard's apostrophe, once each.
#[test]
fn own_words_are_read_as_words() {
    let own = OwnWords::of([
        "  kyūbi  tofu ",
        "",
        "o\u{2019}neil",
        "tofu",
        &"x".repeat(101),
    ]);
    assert_eq!(own.lines(), "kyūbi\no'neil\ntofu");
    assert!(own.has("o'neil") && own.has("o\u{2019}neil") && !own.has("Tofu"));
    assert_eq!(with_small_start("Élan").as_deref(), Some("élan"));
    assert_eq!(with_small_start("élan"), None);
    let damaged: OwnWords =
        serde_json::from_value(json!(["ok", 1, null, "", ["no"]])).expect("read");
    assert_eq!(damaged.lines(), "ok");
    let damaged: OwnWords = serde_json::from_value(json!({ "ok": 1 })).expect("read");
    assert!(damaged.is_empty());
}
