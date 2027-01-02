// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The form the settings editor reads each registered setting's values in.

use kyubi_settings::Registry;
use kyubi_settings::shape::Shape;
use serde_json::json;

fn shape(key: &str) -> Shape {
    let registry = Registry::collect().expect("registry");
    Shape::of(registry.get(key).expect("registered"))
}

#[test]
fn a_setting_has_the_form_of_its_type() {
    assert_eq!(
        shape("messages.timeline.show_membership_events"),
        Shape::Toggle
    );
    assert_eq!(
        shape("writing.images.jpeg_quality"),
        Shape::Number {
            min: Some(1),
            max: Some(100),
            auto: false,
        }
    );
    assert_eq!(
        shape("appearance.window.cards_opacity"),
        Shape::Number {
            min: Some(0),
            max: Some(100),
            auto: true,
        }
    );
    assert_eq!(shape("advanced.logs.filter"), Shape::Text);
    assert_eq!(shape("accounts.names.tag"), Shape::Text);
    assert_eq!(shape("writing.spelling.languages"), Shape::Words);
    let Shape::Table(looks) = shape("messages.timeline.event_visibility") else {
        panic!("a table");
    };
    let labels: Vec<_> = looks.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["Shown", "Collapsed", "Hidden"]);
    let Shape::Set(days) = shape("notifications.quiet.days") else {
        panic!("a set");
    };
    let labels: Vec<_> = days.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels.len(), 7);
    assert_eq!(labels[..2], ["Monday", "Tuesday"]);
}

#[test]
fn a_choice_lists_every_value_with_what_it_does() {
    let Shape::Choice(choices) = shape("writing.composer.send_key") else {
        panic!("a choice");
    };
    let found: Vec<_> = choices
        .iter()
        .map(|c| (c.value.as_str(), c.label.as_str(), c.description.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (
                "enter",
                "Enter",
                "Enter sends, and so does Ctrl+Enter, or Cmd+Enter on macOS."
            ),
            (
                "ctrl-enter",
                "Ctrl enter",
                "Ctrl+Enter sends, or Cmd+Enter on macOS. Enter starts a new line."
            ),
        ]
    );
}

/// A table is typed as `name = value`, and what a field shows of one reads
/// back as it was. One that cannot be shown so is shown as JSON.
#[test]
fn a_table_reads_back() {
    let table = shape("messages.timeline.event_visibility");
    let value = serde_json::json!({"com.example.a": "hidden", "m.room.topic": "shown"});
    let text = table.edit_text(&value);
    assert_eq!(text, "com.example.a = hidden, m.room.topic = shown");
    let read = |text: &str| serde_json::from_str::<serde_json::Value>(&table.typed(text));
    assert_eq!(read(&text).ok(), Some(value));
    assert_eq!(read(" ").ok(), Some(serde_json::json!({})));
    assert_eq!(read("a=b,").ok(), Some(serde_json::json!({"a": "b"})));
    for odd in ["a, b", "a = b", "{a", ""] {
        let value = serde_json::json!({odd: "shown"});
        assert_eq!(read(&table.edit_text(&value)).ok(), Some(value), "{odd}");
    }
    // Not a table: it stays as typed, and the setting refuses it.
    assert_eq!(table.typed("m.room.topic"), "m.room.topic");
    assert_eq!(table.typed("= shown"), "= shown");
}

/// Sets of names stand by name, after the default, which is no set like the
/// others. Choices with an order of their own, such as levels, keep it.
#[test]
fn named_sets_are_listed_by_name() {
    for key in ["appearance.icons.emoji", "controls.keyboard.preset"] {
        let Shape::Choice(choices) = shape(key) else {
            panic!("{key}: a choice");
        };
        let labels: Vec<_> = choices.iter().map(|c| c.label.to_lowercase()).collect();
        let (default, named) = labels.split_first().expect("a choice");
        assert!(["system", "kyubi"].contains(&default.as_str()), "{key}");
        assert!(named.is_sorted(), "{key}: {named:?}");
    }
}

/// Every setting's default can be shown in its widget and read back.
#[test]
fn every_default_reads_back_through_its_form() {
    let registry = Registry::collect().expect("registry");
    for meta in registry.settings() {
        let shape = Shape::of(meta);
        let value = (meta.default_value)().expect("a default");
        if let Shape::Choice(choices) = &shape {
            assert!(
                choices
                    .iter()
                    .any(|c| Some(c.value.as_str()) == value.as_str()),
                "{}: the default is a choice",
                meta.key
            );
        }
        let text = shape.typed(&shape.edit_text(&value));
        assert_eq!(meta.value_from_text(&text), Ok(value), "{}", meta.key);
    }
}

#[test]
fn a_list_is_typed_as_words() {
    let words = Shape::Words;
    assert_eq!(words.edit_text(&json!(["en-GB", "de"])), "en-GB, de");
    assert_eq!(words.typed(" en-GB,de , "), r#"["en-GB","de"]"#);
    assert_eq!(words.typed(""), "[]");
    // A word that commas cannot part is shown as JSON, which is read as it
    // stands.
    let odd = json!(["a,b"]);
    assert_eq!(words.typed(&words.edit_text(&odd)), odd.to_string());
}
