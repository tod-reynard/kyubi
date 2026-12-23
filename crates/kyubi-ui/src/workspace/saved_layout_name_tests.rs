// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::saved_layouts` (component 116 of
//! verification.md, SV-1 to SV-6; D77), kept in the shell that calls it
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by the saved layouts' implementer, by neither Verus role, from
//! D480 and the prose of SV-1 to SV-6, without reading the specification
//! functions. It asks through the shell's own `typed`, `folded` and
//! `reserved`, so what the core cannot see is checked too: that two names
//! are one in every case of their letters, and that no name that comes with
//! kyubi is left out. Names worked out by hand come first, then random runs
//! of saves, renames and deletions against a model that keeps plain text.
//! Tested here, verified in `kyubi-core`.

use kyubi_core::saved_layouts::{
    LAYOUT_NAME_MAX, LAYOUTS_MAX, NameFault, Named, RenameStep, SaveStep, layout_named,
    rename_step, save_step,
};
use proptest::prelude::*;

use super::layouts::Preset;
use super::saved_layouts::{PREVIOUS, folded, reserved, tidy, typed};

fn folds(names: &[&str]) -> Vec<Vec<u32>> {
    names.iter().map(|name| folded(name)).collect()
}

/// What saving under `name` does, in words.
fn save(name: &str, saved: &[&str], replace: bool) -> String {
    let step = save_step(
        &typed(name),
        &folded(name),
        &folds(saved),
        &reserved(),
        replace,
    );
    match step {
        SaveStep::Refused(why) => fault(why).to_owned(),
        SaveStep::Full => "full".to_owned(),
        SaveStep::Add => "add".to_owned(),
        SaveStep::Ask(at) => format!("ask {at}"),
        SaveStep::Replace(at) => format!("replace {at}"),
    }
}

fn rename(at: usize, name: &str, saved: &[&str]) -> String {
    match rename_step(at, &typed(name), &folded(name), &folds(saved), &reserved()) {
        RenameStep::Gone => "gone".to_owned(),
        RenameStep::Refused(why) => fault(why).to_owned(),
        RenameStep::Taken(at) => format!("taken {at}"),
        RenameStep::Rename => "rename".to_owned(),
    }
}

fn open(name: &str, saved: &[&str]) -> String {
    match layout_named(&folded(name), &folds(saved), &reserved()) {
        Named::Reserved(at) => format!("reserved {at}"),
        Named::Saved(at) => format!("saved {at}"),
        Named::Nothing => "nothing".to_owned(),
    }
}

const fn fault(why: NameFault) -> &'static str {
    match why {
        NameFault::Empty => "empty",
        NameFault::TooLong => "too long",
        NameFault::Spaces => "spaces",
        NameFault::Reserved => "reserved",
    }
}

/// D480's rules for a name, by hand: 1 to 40 characters, counted as
/// characters and not as bytes or as what they fold to; single spaces, none
/// at the ends; and the order of the refusals.
#[test]
fn what_a_name_may_be() {
    let forty = "x".repeat(40);
    let sharp = "ß".repeat(40);
    let fox = "🦊".repeat(40);
    for name in ["a", "night shift", "a b c", "夜", &forty, &sharp, &fox] {
        assert_eq!(save(name, &[], false), "add", "{name:?}");
        assert_eq!(rename(0, name, &["old"]), "rename", "{name:?}");
    }
    let long = "x".repeat(41);
    let spaced = format!(" {forty}");
    let table = [
        ("", "empty"),
        (long.as_str(), "too long"),
        (&spaced, "too long"),
        (" ", "spaces"),
        (" a", "spaces"),
        ("a ", "spaces"),
        ("a  b", "spaces"),
        (" classic", "spaces"),
        ("two  chats", "spaces"),
        ("classic", "reserved"),
        ("CLASSIC", "reserved"),
        ("Two Chats", "reserved"),
        ("Previous", "reserved"),
    ];
    for (name, why) in table {
        assert_eq!(save(name, &[], false), why, "{name:?}");
        assert_eq!(save(name, &["a"], true), why, "{name:?}");
        assert_eq!(rename(0, name, &["old"]), why, "{name:?}");
        assert_eq!(rename(1, name, &["old"]), "gone", "{name:?}");
    }
    assert_eq!(LAYOUT_NAME_MAX, 40);
}

/// Two names that differ in the case of their letters alone are one name,
/// with a final sigma, a sharp s and its capital too; marks and other
/// letters keep names apart.
#[test]
fn case_alone_keeps_no_names_apart() {
    for (a, b) in [
        ("Work", "wORK"),
        ("ΟΔΟΣ", "οδος"),
        ("STRASSE", "straße"),
        ("STRAẞE", "straße"),
        ("ÉTÉ", "été"),
    ] {
        for (saved, asked) in [(a, b), (b, a)] {
            let all = ["other", saved];
            assert_eq!(save(asked, &all, false), "ask 1", "{asked} {saved}");
            assert_eq!(save(asked, &all, true), "replace 1", "{asked} {saved}");
            assert_eq!(rename(0, asked, &all), "taken 1", "{asked} {saved}");
            assert_eq!(rename(1, asked, &all), "rename", "its own name");
            assert_eq!(open(asked, &all), "saved 1", "{asked} {saved}");
        }
    }
    for (a, b) in [("ete", "été"), ("work", "work 2"), ("ab", "a b")] {
        assert_eq!(save(a, &[b], true), "add", "{a} {b}");
        assert_eq!(open(a, &[b]), "nothing", "{a} {b}");
    }
}

/// Every character folds as its upper and its lower case do.
#[test]
fn every_character_folds_as_its_cases_do() {
    for c in '\0'..=char::MAX {
        let fold = folded(&c.to_string());
        let upper: String = c.to_uppercase().collect();
        let lower: String = c.to_lowercase().collect();
        assert_eq!(folded(&upper), fold, "U+{:04X}", u32::from(c));
        assert_eq!(folded(&lower), fold, "U+{:04X}", u32::from(c));
    }
}

/// Each layout that comes with kyubi, and the previous one, has its name for
/// itself; each is allowed as a name in its own right, so that the table of
/// refusals above says why.
#[test]
fn what_comes_with_kyubi_is_reserved() {
    let mut own: Vec<&str> = Preset::ALL.into_iter().map(Preset::name).collect();
    own.push(PREVIOUS);
    assert_eq!(own, ["classic", "two chats", "previous"]);
    assert_eq!(reserved().len(), own.len());
    for (at, name) in own.into_iter().enumerate() {
        assert_eq!(tidy(name), name);
        // Even a file that was tampered with cannot take the name.
        for saved in [&[][..], &[name]] {
            assert_eq!(open(name, saved), format!("reserved {at}"));
            assert_eq!(save(name, saved, true), "reserved");
        }
    }
}

/// A full profile takes no new layout, while one of its own can still be
/// replaced or renamed; a full list says so last.
#[test]
fn a_hundred_layouts_are_enough() {
    let names: Vec<String> = (0..101).map(|n| format!("layout {n}")).collect();
    let all: Vec<&str> = names.iter().map(String::as_str).collect();
    assert_eq!(LAYOUTS_MAX, 100);
    assert_eq!(save("new", &all[..99], false), "add");
    for full in [&all[..100], &all[..]] {
        assert_eq!(save("new", full, false), "full");
        assert_eq!(save("new", full, true), "full");
        assert_eq!(save("", full, false), "empty");
        assert_eq!(save("classic", full, false), "reserved");
        assert_eq!(save("Layout 7", full, false), "ask 7");
        assert_eq!(save("Layout 7", full, true), "replace 7");
        assert_eq!(rename(7, "new", full), "rename");
        assert_eq!(rename(full.len(), "new", full), "gone");
    }
}

/// A damaged list: equal names mean the first, an empty one is meant by
/// nothing.
#[test]
fn a_damaged_list_answers_too() {
    assert_eq!(open("a", &["", "a", "A"]), "saved 1");
    assert_eq!(open("", &["", "a"]), "nothing");
    assert_eq!(save("a", &["", "a", "A"], true), "replace 1");
    assert_eq!(rename(1, "a", &["", "a", "A"]), "taken 2");
}

/// One thing asked of the kept layouts.
#[derive(Debug, Clone)]
enum Ask {
    Save(String, bool),
    Rename(usize, String),
    Delete(usize),
}

/// Few letters, so that names meet: some whose folds are longer than they
/// are, spaces of two kinds, and now and then a name that is reserved or
/// near the limit.
fn name() -> impl Strategy<Value = String> {
    prop_oneof![
        8 => "[aAbßẞSsσςΣ \u{a0}]{0,4}",
        1 => Just("Classic".to_owned()),
        1 => Just("previouS".to_owned()),
        1 => "[aß]{39,42}",
    ]
}

fn ask() -> impl Strategy<Value = Ask> {
    prop_oneof![
        4 => (name(), any::<bool>()).prop_map(|(name, replace)| Ask::Save(name, replace)),
        2 => (0..8_usize, name()).prop_map(|(at, name)| Ask::Rename(at, name)),
        1 => (0..8_usize).prop_map(Ask::Delete),
    ]
}

/// The name as people compare it, by the standard library's whole-text
/// mappings and not by `folded`.
fn heard(name: &str) -> String {
    name.to_lowercase().to_uppercase()
}

/// Why D480 refuses a name, by the words between its spaces.
fn wrong(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return Some("empty");
    }
    if name.chars().count() > 40 {
        return Some("too long");
    }
    if name.split(' ').any(str::is_empty) {
        return Some("spaces");
    }
    let own = ["classic", "two chats", "previous"];
    own.iter()
        .any(|own| heard(own) == heard(name))
        .then_some("reserved")
}

proptest! {
    /// What the core answers through a run of saves, renames and deletions
    /// is what D480 says of the names as text, and the names stay as it
    /// has them: allowed, and no two the same.
    #[test]
    fn the_names_stay_as_designed(asks in prop::collection::vec(ask(), 1..40)) {
        let mut kept: Vec<String> = Vec::new();
        for ask in asks {
            let all: Vec<&str> = kept.iter().map(String::as_str).collect();
            let has = |name: &str, but: Option<usize>| {
                let mut at = kept.iter().enumerate();
                at.find(|(at, k)| Some(*at) != but && heard(k) == heard(name)).map(|(at, _)| at)
            };
            match ask {
                Ask::Save(name, replace) => {
                    let want = match (wrong(&name), has(&name, None)) {
                        (Some(why), _) => why.to_owned(),
                        (None, None) => "add".to_owned(),
                        (None, Some(at)) if replace => format!("replace {at}"),
                        (None, Some(at)) => format!("ask {at}"),
                    };
                    prop_assert_eq!(save(&name, &all, replace), want.clone());
                    if want == "add" {
                        kept.push(name);
                    } else if let (true, Some(at)) = (want.starts_with("replace"), has(&name, None)) {
                        kept[at] = name;
                    }
                }
                Ask::Rename(at, name) => {
                    let want = match (wrong(&name), has(&name, Some(at))) {
                        _ if at >= kept.len() => "gone".to_owned(),
                        (Some(why), _) => why.to_owned(),
                        (None, Some(other)) => format!("taken {other}"),
                        (None, None) => "rename".to_owned(),
                    };
                    prop_assert_eq!(rename(at, &name, &all), want.clone());
                    if want == "rename" {
                        kept[at] = name;
                    }
                }
                Ask::Delete(at) => {
                    if at < kept.len() {
                        kept.remove(at);
                    }
                }
            }
            let all: Vec<&str> = kept.iter().map(String::as_str).collect();
            for (at, name) in all.iter().enumerate() {
                prop_assert_eq!(wrong(name), None);
                prop_assert_eq!(open(&heard(name), &all), format!("saved {at}"));
            }
        }
    }

    /// No list and no text makes the core panic, and what is tidied never
    /// has the fault the user cannot see.
    #[test]
    fn anything_is_answered(text in any::<String>(), saved in prop::collection::vec(any::<String>(), 0..4)) {
        let all: Vec<&str> = saved.iter().map(String::as_str).collect();
        let _answers = (save(&text, &all, true), rename(1, &text, &all), open(&text, &all));
        prop_assert_ne!(save(&tidy(&text), &all, false), "spaces");
    }
}
