// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the user's keymap file (D531): what is wrong with an entry and
//! where it is said, what is bound on each system, and what a read of a
//! changed, broken or missing file leaves bound.
//!
//! The property tests ask GPUI's own matcher about the operating system in
//! `when` (component 120, KW-1 to KW-5;
//! [verification.md, Property tests in the shell](../../../../../docs/verification.md#property-tests-in-the-shell)):
//! the condition as it was written, on key contexts that all carry
//! `os=<the system>`, must hold at the depth at which what is left of it
//! holds on the contexts alone.

use std::path::{Path, PathBuf};

use gpui::{App, KeyBindingContextPredicate as Predicate, KeyContext, Keystroke, TestAppContext};
use kyubi_core::keys::System;
use kyubi_settings::groups::KeymapPreset;
use kyubi_settings::keymap::{KeymapFile, KeymapRead, new_file, read};
use kyubi_settings::read::Severity;
use kyubi_settings::schema::FileFormat;
use proptest::prelude::*;

use super::{Checked, Place, UserKeymap, check, install, reload};

const ALL: [System; 3] = [System::Linux, System::MacOs, System::Windows];

fn file(text: &str) -> KeymapFile {
    let (read, diagnostics) = read(text, FileFormat::Toml);
    KeymapFile {
        path: None,
        text: text.to_owned(),
        read,
        diagnostics,
    }
}

/// The problems of a TOML file, as `line severity code: message`.
fn problems(text: &str) -> Vec<String> {
    let said = |checked: &Checked| -> Vec<String> {
        let said = checked.diagnostics.iter().map(|d| {
            let severity = match d.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
                Severity::Info => "info",
            };
            format!("{} {severity} {}: {}", d.start.line, d.code, d.message)
        });
        said.collect()
    };
    let [linux, macos, windows] = ALL.map(|os| said(&check(&file(text), os)));
    assert_eq!(linux, macos, "a file is judged alike on every system");
    assert_eq!(linux, windows, "a file is judged alike on every system");
    linux
}

/// What an entry of `members` is told, without the line.
fn entry(members: &str) -> Vec<String> {
    problems(&format!("[[bindings]]\n{members}\n"))
        .into_iter()
        .map(|p| p.split_once(' ').expect("a line number").1.to_owned())
        .collect()
}

/// How many entries are bound on each system.
fn bound(text: &str) -> [usize; 3] {
    ALL.map(|os| check(&file(text), os).entries.len())
}

#[test]
fn a_right_entry_is_told_nothing() {
    let text = r#"
[[bindings]]
keys = "secondary-j"
action = "timeline::SelectNextRow"
when = "Timeline"

[[bindings]]
keys = ["f4", "ctrl-alt-n"]
action = "workspace::ToggleDock"
args = { side = "left" }
when = "Workspace && os=macos"

[[bindings]]
keys = "l"
action = false
when = "Timeline"

[[bindings]]
keys = "g g"
action = "timeline::SelectOldestRow"
context = "Timeline && !Input && os != macos"
"#;
    assert_eq!(problems(text), Vec::<String>::new());
    assert_eq!(bound(text), [3, 3, 3]);
}

/// One mistake for each error, and what is said of it. None of these
/// entries is bound on any system.
#[test]
fn a_wrong_entry_says_what_is_wrong_and_is_not_bound() {
    let cases = [
        (
            "keys = \"f4\"\naction = \"timeline::SlectNextRow\"",
            "error unknown-action: there is no action `timeline::SlectNextRow`",
        ),
        (
            "keys = \"f4\"\naction = \"timeline::selectnextrow\"",
            "error unknown-action: there is no action `timeline::selectnextrow`; did you mean `timeline::SelectNextRow`?",
        ),
        (
            "keys = \"f4\"\naction = \"zed::NoAction\"",
            "error unknown-action: there is no action `zed::NoAction`",
        ),
        (
            "keys = \"f4\"\naction = \"timeline::SelectNextRow\"\nargs = { by = 2 }",
            "error bad-arguments: `timeline::SelectNextRow` takes no arguments",
        ),
        (
            "keys = \"f4\"\naction = \"workspace::ToggleDock\"\nargs = { side = \"left\", sid = 1 }",
            "error bad-arguments: `workspace::ToggleDock` has no argument `sid`",
        ),
        (
            "keys = \"ctrl-shft-f4\"\naction = \"timeline::SelectNextRow\"",
            "error bad-keys: `ctrl-shft-f4` is not a key",
        ),
        (
            "keys = \"ctrl-\"\naction = \"timeline::SelectNextRow\"",
            "error bad-keys: `ctrl-` is not a key",
        ),
        (
            "keys = \"f4\"\naction = \"timeline::SelectNextRow\"\nwhen = \"Timeline &&\"",
            "error bad-condition: the condition does not parse",
        ),
        (
            "keys = \"f4\"\naction = \"timeline::SelectNextRow\"\nwhen = \"\"",
            "error bad-condition: the condition does not parse",
        ),
        (
            "keys = \"f4\"\naction = \"timeline::SelectNextRow\"\nwhen = \"Timeline && os=macosx\"",
            "error bad-condition: there is no system `macosx`: os is linux, macos or windows",
        ),
        (
            "keys = \"f4\"\naction = \"timeline::SelectNextRow\"\nwhen = \"Timeline && os\"",
            "error bad-condition: `os` needs a system: os=linux, os=macos or os=windows",
        ),
        (
            "keys = \"f4\"\naction = \"timeline::SelectNextRow\"\nwhen = \"Timeline>Input\"",
            "error bad-condition: `Timeline>Input` needs spaces around its `>`",
        ),
        (
            "keys = \"f4\"\naction = \"timeline::SelectNextRow\"\nwhen = \"os=macos > Input\"",
            "error bad-condition: `os` may not decide a side of `>` alone; write it beside the whole condition",
        ),
        (
            "keys = \"f4\"\naction = \"timeline::SelectNextRow\"\nwhen = \"Timeline\"\ncontext = \"Input\"",
            "error duplicate: `context` is another name for `when`; give one of them",
        ),
        (
            "keys = \"f4\"",
            "error missing-key: the entry has no `action`",
        ),
        (
            "action = \"timeline::SelectNextRow\"",
            "error missing-key: the entry has no `keys`",
        ),
        (
            "keys = []\naction = \"timeline::SelectNextRow\"",
            "error type: `keys` names no key",
        ),
        (
            "keys = \"f4\"\naction = true",
            "error type: `action` is an action's name, or `false` to take the keys away",
        ),
        (
            "keys = \"f4\"\naction = false\nargs = {}",
            "error unknown-key: `args` are an action's, and `action = false` is none",
        ),
        (
            "keys = \"f4\"\naction = \"timeline::SelectNextRow\"\nwhere = \"Timeline\"",
            "error unknown-key: `where` means nothing in an entry; it has `keys`, `action`, `args` and `when`",
        ),
    ];
    for (members, said) in cases {
        assert_eq!(entry(members), [said], "{members}");
        let text = format!("[[bindings]]\n{members}\n");
        assert_eq!(bound(&text), [0; 3], "{members}");
    }
}

/// Arguments that do not fit are an error with serde's words, which are not
/// pinned here.
#[test]
fn arguments_that_do_not_fit_are_an_error() {
    for members in [
        "keys = \"f4\"\naction = \"workspace::ToggleDock\"",
        "keys = \"f4\"\naction = \"workspace::ToggleDock\"\nargs = { side = \"middle\" }",
        "keys = \"f4\"\naction = \"workspace::ToggleDock\"\nargs = 3",
    ] {
        let said = entry(members);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said.iter()
                .all(|s| s.starts_with("error bad-arguments: the arguments of")),
            "{said:?}"
        );
    }
}

/// A condition so long or so deep that reading it would end the process is
/// an error.
#[test]
fn a_condition_has_a_longest_length() {
    let deep = "(".repeat(100_000);
    let said = entry(&format!(
        "keys = \"f4\"\naction = \"timeline::SelectNextRow\"\nwhen = \"{deep}\""
    ));
    assert_eq!(
        said,
        ["error bad-condition: a condition has at most 1000 characters"]
    );
    // As deep as the length allows, on a test thread's small stack.
    let nested = format!("{}a{}", "!(".repeat(330), ")".repeat(330));
    let said = entry(&format!(
        "keys = \"f4\"\naction = \"timeline::SelectNextRow\"\nwhen = \"{nested}\""
    ));
    assert_eq!(said, Vec::<String>::new());
}

/// What is only worth a warning is said, and the entry is bound.
#[test]
fn a_warning_leaves_the_entry_bound() {
    let typing = "warning takes-typing: `x` would act while you type; add `!Input` to `when`";
    let cases: [(&str, Vec<&str>); 9] = [
        (
            "keys = \"x\"\naction = \"timeline::SelectNextRow\"",
            vec![typing],
        ),
        (
            "keys = \"x\"\naction = \"timeline::SelectNextRow\"\nwhen = \"Timeline\"",
            vec![typing],
        ),
        (
            "keys = \"x\"\naction = \"timeline::SelectNextRow\"\nwhen = \"Timeline && !Input\"",
            vec![],
        ),
        (
            "keys = \"ctrl-x\"\naction = \"timeline::SelectNextRow\"\nwhen = \"Timeline\"",
            vec![],
        ),
        ("keys = \"x\"\naction = false\nwhen = \"Timeline\"", vec![]),
        (
            "keys = \"alt-f4\"\naction = \"timeline::SelectNextRow\"",
            vec!["warning reserved-keys: Linux and Windows may take `alt-f4` before Kyubi sees it"],
        ),
        (
            "keys = \"alt-f4\"\naction = \"timeline::SelectNextRow\"\nwhen = \"os=macos\"",
            vec![],
        ),
        (
            "keys = \"secondary-q\"\naction = \"timeline::SelectNextRow\"\nwhen = \"os=linux\"",
            vec![],
        ),
        (
            "keys = \"pgdn\"\naction = \"timeline::SelectNextRow\"",
            vec!["warning unknown-key-name: no key is called `pgdn`"],
        ),
    ];
    for (members, said) in cases {
        assert_eq!(entry(members), said, "{members}");
        let text = format!("[[bindings]]\n{members}\n");
        assert_ne!(bound(&text), [0; 3], "{members}");
    }
}

/// The system decides whether an entry is bound, and the rest of its
/// condition where it holds.
#[test]
fn the_system_decides_whether_an_entry_is_bound() {
    let entry = |when: &str| {
        format!(
            "[[bindings]]\nkeys = \"f4\"\naction = \"timeline::SelectNextRow\"\nwhen = \"{when}\"\n"
        )
    };
    for (when, on) in [
        ("os=linux", [1, 0, 0]),
        ("os==macos", [0, 1, 0]),
        ("os = windows", [0, 0, 1]),
        ("os != macos", [1, 0, 1]),
        ("!(os=macos)", [1, 0, 1]),
        ("Timeline && (os=linux || os=windows)", [1, 0, 1]),
        ("os=linux && os=macos", [0, 0, 0]),
        ("Timeline || os=macos", [1, 1, 1]),
        ("(Timeline && os=macos) > Input", [0, 1, 0]),
    ] {
        assert_eq!(bound(&entry(when)), on, "{when}");
    }
}

/// The files kyubi makes have nothing wrong, and neither do they with their
/// example taken out of the comment, in each format.
#[test]
fn a_new_file_and_its_example_are_right() {
    for format in [FileFormat::Toml, FileFormat::Yaml, FileFormat::Jsonc] {
        let text = new_file(format);
        let judged = |text: String| {
            let (read, diagnostics) = read(&text, format);
            let file = KeymapFile {
                path: None,
                text,
                read,
                diagnostics,
            };
            let checked = check(&file, System::Linux);
            assert!(
                checked.diagnostics.is_empty(),
                "{format:?}: {:?}",
                checked.diagnostics
            );
            checked.entries.len()
        };
        assert_eq!(judged(text.clone()), 0, "{format:?}");
        let example: Vec<String> = text
            .lines()
            .scan(false, |inside, line| {
                let bare = line
                    .trim_start()
                    .trim_start_matches("//")
                    .trim_start_matches('#');
                *inside |= bare.contains("bindings:")
                    || bare.contains("[[bindings]]")
                    || bare.contains("\"keys\"");
                Some(if *inside && line.trim_start().starts_with(['#', '/']) {
                    bare.strip_prefix(' ').unwrap_or(bare).to_owned()
                } else {
                    line.to_owned()
                })
            })
            .collect();
        assert_eq!(judged(example.join("\n")), 1, "{format:?}: {example:#?}");
    }
}

fn directory(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kyubi-keymap-{test}-{}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("the old directory goes");
    }
    std::fs::create_dir_all(&dir).expect("the directory is made");
    dir
}

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).expect("the file is written");
}

/// The action of `keys` with the focus in a timeline's list, by name.
fn action_of(keys: &str, cx: &App) -> Option<&'static str> {
    let contexts: Vec<KeyContext> = ["Workspace", "TabGroup", "Panel Timeline"]
        .iter()
        .map(|c| KeyContext::parse(c).expect("a context"))
        .collect();
    let input: Vec<Keystroke> = keys
        .split(' ')
        .map(|k| Keystroke::parse_with_os(k, crate::keymap::host_os()).expect("a key"))
        .collect();
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    let (bindings, _) = keymap.bindings_for_input(&input, &contexts);
    bindings.first().map(|b| b.action().name())
}

fn count(cx: &App) -> usize {
    cx.key_bindings().borrow().bindings().len()
}

/// A read binds the file's entries over the built-in ones, and a read of the
/// changed file starts again from the built-in ones: nothing is left of the
/// entries before, and the component library's own bindings survive (Q60).
#[gpui::test]
fn a_read_starts_from_the_built_in_bindings(cx: &mut TestAppContext) {
    let dir = directory("reads");
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::keymap::bind_preset(cx, KeymapPreset::Kyubi);
        let before = count(cx);
        install(Some(dir.clone()), cx);
        assert_eq!(count(cx), before, "no file adds nothing");
        assert_eq!(action_of("j", cx), Some("timeline::SelectNextRow"));

        write(
            &dir,
            "keymap.toml",
            "[[bindings]]\nkeys = [\"j\", \"f4\"]\naction = \"timeline::SelectPrevRow\"\nwhen = \"Timeline && !Input\"\n\
             [[bindings]]\nkeys = \"k\"\naction = false\nwhen = \"Timeline\"\n",
        );
        reload(cx);
        assert_eq!(count(cx), before + 3);
        assert_eq!(action_of("j", cx), Some("timeline::SelectPrevRow"));
        assert_eq!(action_of("f4", cx), Some("timeline::SelectPrevRow"));
        assert_eq!(action_of("k", cx), None, "`false` takes the key away");

        // An entry with a mistake is left out, and the others hold.
        write(
            &dir,
            "keymap.toml",
            "[[bindings]]\nkeys = \"f4\"\naction = \"timeline::SelectNextRow\"\n\
             [[bindings]]\nkeys = \"ctrl-j\"\naction = \"no::Such\"\n",
        );
        reload(cx);
        assert_eq!(count(cx), before + 1);
        assert_eq!(action_of("j", cx), Some("timeline::SelectNextRow"));
        assert_eq!(
            cx.global::<UserKeymap>().problems().as_deref(),
            Some("Your keyboard shortcuts file has a problem. Line 6: there is no action `no::Such`")
        );

        // Half a file changes no key.
        write(&dir, "keymap.toml", "[[bindings]]\nkeys = \"f4");
        reload(cx);
        assert_eq!(count(cx), before + 1);
        assert_eq!(action_of("f4", cx), Some("timeline::SelectNextRow"));
        assert!(cx.global::<UserKeymap>().problems().is_some());

        // Neither of two files is used.
        write(&dir, "keymap.yaml", "bindings: []\n");
        reload(cx);
        assert_eq!(count(cx), before);
        assert!(cx.global::<UserKeymap>().problems().is_some());

        std::fs::remove_file(dir.join("keymap.toml")).expect("the file goes");
        std::fs::remove_file(dir.join("keymap.yaml")).expect("the file goes");
        reload(cx);
        assert_eq!(count(cx), before);
        assert_eq!(cx.global::<UserKeymap>().problems(), None);
    });
    std::fs::remove_dir_all(&dir).expect("the directory goes");
}

/// The names a random condition is made of.
const NAMES: [&str; 4] = ["a", "b", "mode=x", "mode!=x"];
const SYSTEM_TERMS: [&str; 6] = [
    "os=linux",
    "os=macos",
    "os = windows",
    "os!=linux",
    "os != macos",
    "os==windows",
];

/// A condition as text. Each `>`, `&&` and `||` stands in brackets, so that
/// the tree is the one drawn.
fn condition() -> impl Strategy<Value = String> {
    let leaf = prop_oneof![
        3 => proptest::sample::select(&NAMES[..]).prop_map(str::to_owned),
        2 => proptest::sample::select(&SYSTEM_TERMS[..]).prop_map(str::to_owned),
    ];
    leaf.prop_recursive(4, 24, 2, |inner| {
        prop_oneof![
            inner.clone().prop_map(|c| format!("!({c})")),
            (inner.clone(), inner.clone()).prop_map(|(l, r)| format!("({l}) && ({r})")),
            (inner.clone(), inner.clone()).prop_map(|(l, r)| format!("({l}) || ({r})")),
            (inner.clone(), inner).prop_map(|(l, r)| format!("({l}) > ({r})")),
        ]
    })
}

/// The key contexts from the window's to the focus.
fn stack() -> impl Strategy<Value = Vec<String>> {
    let context = (any::<bool>(), any::<bool>(), 0..3_u8).prop_map(|(a, b, mode)| {
        let mut words = vec!["c"];
        words.extend(a.then_some("a"));
        words.extend(b.then_some("b"));
        words.extend(match mode {
            0 => None,
            1 => Some("mode=x"),
            _ => Some("mode=y"),
        });
        words.join(" ")
    });
    proptest::collection::vec(context, 1..5)
}

fn contexts(stack: &[String], and: &str) -> Vec<KeyContext> {
    stack
        .iter()
        .map(|c| KeyContext::parse(&format!("{c} {and}")).expect("a context"))
        .collect()
}

/// The condition for GPUI's parser, which knows `==` alone: a second way to
/// write what `double_equals` does.
fn doubled(when: &str) -> String {
    when.replace("!=", "\u{1}")
        .replace("==", "=")
        .replace('=', "==")
        .replace('\u{1}', "!=")
}

fn name(os: System) -> &'static str {
    match os {
        System::Linux => "linux",
        System::MacOs => "macos",
        System::Windows => "windows",
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// KW-1 to KW-3: what is left of a condition holds where GPUI finds the
    /// condition to hold when every context names the system, and at the same
    /// depth, which decides between two bindings. Where nothing is left the
    /// entry holds at the deepest place; where it is not bound, it held
    /// nowhere.
    #[test]
    fn what_is_left_holds_where_gpui_finds_the_condition_to(when in condition(), stack in stack()) {
        let written = Predicate::parse(&doubled(&when)).expect("a condition");
        let mut refused = 0;
        for os in ALL {
            let with_system = contexts(&stack, &format!("os={}", name(os)));
            let depth = written.depth_of(&with_system);
            match Place::of(Some(&when), os) {
                Ok(Some(Place(Some(left)))) => {
                    prop_assert!(!left.to_string().contains("os "), "{left}");
                    prop_assert_eq!(left.depth_of(&contexts(&stack, "")), depth, "{} on {}", when, name(os));
                }
                Ok(Some(Place(None))) => prop_assert_eq!(depth, Some(stack.len()), "{}", when),
                Ok(None) => prop_assert_eq!(depth, None, "{}", when),
                Err(said) => {
                    prop_assert!(said.contains("side of `>`"), "{said}");
                    prop_assert!(when.contains('>') && when.contains("os"), "{when}");
                    refused += 1;
                }
            }
        }
        // KW-4: refused on every system or on none.
        prop_assert!(refused == 0 || refused == 3, "{when}");
    }

    /// KW-5, on text of the signs alone: every lone `=` is doubled, and
    /// nothing else changes.
    #[test]
    fn a_lone_equals_sign_is_doubled(text in "[a=! ]{0,12}") {
        let chars: Vec<char> = text.chars().collect();
        let got: String = kyubi_core::keys::double_equals(&chars).into_iter().collect();
        let mut want = String::new();
        for (at, c) in chars.iter().enumerate() {
            want.push(*c);
            let before = at.checked_sub(1).and_then(|b| chars.get(b));
            let after = chars.get(at + 1);
            if *c == '=' && !matches!(before, Some('=' | '!')) && after != Some(&'=') {
                want.push('=');
            }
        }
        prop_assert_eq!(got, want);
    }
}

/// The reader gives no entry for a file it could not read.
#[test]
fn half_a_file_is_unread() {
    assert_eq!(file("[[bindings]]\nkeys = \"f4").read, KeymapRead::Unread);
    assert_eq!(file("").read, KeymapRead::Entries(Vec::new()));
}

/// Another preset leaves the file's entries bound, last and once, even while
/// the file cannot be read (D565).
#[gpui::test]
fn the_entries_stay_through_a_change_of_the_preset(cx: &mut TestAppContext) {
    use crate::keymap::live::{self, tests::choose};
    let (settings, dir) = live::tests::store("keymap-user-live");
    cx.update(|cx| {
        let kyubi = KeymapPreset::Kyubi;
        crate::init(cx, crate::notify::Delivery::Withheld, kyubi.into());
        let modules = crate::features::linked(true, kyubi).expect("no module clashes");
        crate::features::install(modules, cx);
        cx.set_global(crate::settings::SettingsGlobal(settings));
        crate::keymap::follow(cx);
        write(
            &dir,
            "keymap.toml",
            "[[bindings]]\nkeys = \"ctrl-t\"\naction = \"timeline::SelectPrevRow\"\n",
        );
        install(Some(dir.clone()), cx);
        write(&dir, "keymap.toml", "[[bindings]]\nkeys = \"ctrl");
    });
    let mut counts = Vec::new();
    for preset in ["standard", "vim", "standard"] {
        cx.update(|cx| choose(preset, cx));
        cx.run_until_parked();
        counts.push(cx.update(|cx| {
            assert_eq!(action_of("ctrl-t", cx), Some("timeline::SelectPrevRow"));
            count(cx)
        }));
    }
    assert_eq!(counts[0], counts[2], "bound once");
    std::fs::remove_dir_all(&dir).expect("the directory goes");
}
