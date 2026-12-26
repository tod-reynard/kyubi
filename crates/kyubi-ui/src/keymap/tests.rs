// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the default keymap's two presets, without Vim's keys and with
//! them: every row loads, binding a
//! preset adds exactly its rows, the `standard` preset has no bare-key or
//! `space` binding and has D50's chords, `kyubi` has D119's on each
//! operating system and no chord that takes a character through `AltGr`,
//! a chord bound in the whole workspace holds in the composer, and each
//! preset's rows are free of duplicates in the startup check.

use std::collections::{BTreeMap, BTreeSet};

use gpui::{Action as _, App, OperatingSystem, TestAppContext};
use kyubi_feature_api::FeatureModule;
use kyubi_feature_api::registry::Modules;
use kyubi_settings::groups::{Keymap, KeymapPreset, ModalScope};

use super::{
    DefaultBinding, DefaultFailures, bind_preset, defaults, defaults_for, panel_modifier, texts,
};
use crate::accounts;

const PRESETS: [Keymap; 4] = [
    Keymap::plain(KeymapPreset::Kyubi),
    Keymap::vim(KeymapPreset::Kyubi),
    Keymap::plain(KeymapPreset::Standard),
    Keymap::vim(KeymapPreset::Standard),
];

/// `standard`, without Vim's keys and with them.
const STANDARD: [Keymap; 2] = [
    Keymap::plain(KeymapPreset::Standard),
    Keymap::vim(KeymapPreset::Standard),
];

/// Every row of each preset loads, and binding a preset adds exactly its
/// rows to the keymap: nothing is bound beside the table.
#[gpui::test]
fn every_row_of_each_preset_loads(cx: &mut TestAppContext) {
    cx.update(|cx| {
        for preset in PRESETS {
            cx.clear_key_bindings();
            bind_preset(cx, preset);
            let failures: Vec<String> = cx
                .global::<DefaultFailures>()
                .0
                .iter()
                .map(|(name, e)| format!("{name}: {e}"))
                .collect();
            assert_eq!(failures, Vec::<String>::new(), "{preset:?}");
            assert_eq!(
                cx.key_bindings().borrow().bindings().len(),
                defaults(preset).len(),
                "{preset:?}"
            );
        }
    });
}

/// No binding of the `standard` preset starts with a bare printable key
/// or `space`, as GPUI parses it: a key that types a character, with no
/// `ctrl`, `alt`, `cmd` or `fn` (shift types one too). `space` alone plays and
/// pauses a video, where nothing is typed (D854).
#[gpui::test]
fn the_standard_preset_has_no_bare_key_or_space_binding(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.clear_key_bindings();
        bind_preset(cx, KeymapPreset::Standard);
        let keymap = cx.key_bindings();
        let keymap = keymap.borrow();
        let bare: Vec<String> = keymap
            .bindings()
            .filter_map(|binding| {
                let first = binding.keystrokes().first()?.inner();
                let m = &first.modifiers;
                let chord = m.control || m.alt || m.platform || m.function;
                let types = first.key == "space" || first.key.chars().count() == 1;
                let plays = binding.keystrokes().len() == 1
                    && binding.action().name() == "media_viewer::TogglePlay";
                (!chord && types && !plays).then(|| first.key.clone())
            })
            .collect();
        assert_eq!(bare, Vec::<String>::new());
    });
}

/// The `standard` preset has D50's chords, with their actions, and `kyubi`
/// has not all of them, with Vim's keys or without.
#[test]
fn the_standard_preset_has_the_chords_of_d50() {
    let chords = [
        ("secondary-shift-h", "workspace::FocusDock"),
        ("secondary-shift-l", "workspace::FocusDock"),
        ("secondary-shift-j", "workspace::FocusDock"),
        ("secondary-shift-e", "workspace::OpenNavigator"),
        ("secondary-shift-o", "workspace::OpenLayout"),
        ("secondary-,", "workspace::OpenSettings"),
    ];
    let rows = |keys: Keymap| -> Vec<(&'static str, &'static str)> {
        defaults(keys)
            .iter()
            .filter(|d| d.context == "Workspace")
            .map(|d| (d.keystrokes, d.action.name()))
            .collect()
    };
    for chord in chords {
        for keys in PRESETS {
            let standard = keys.preset == KeymapPreset::Standard;
            // Both open the settings and the layouts with these.
            let shared = matches!(chord.0, "secondary-," | "secondary-shift-o");
            assert_eq!(
                rows(keys).contains(&chord),
                standard || shared,
                "{keys:?}: {chord:?}"
            );
        }
    }
}

/// The operating systems a table is written for.
const SYSTEMS: [OperatingSystem; 3] = [
    OperatingSystem::Mac,
    OperatingSystem::Windows,
    OperatingSystem::Linux,
];

/// The `kyubi` preset has D119's chords on each operating system, with
/// their actions: the panel modifier's for panels and docks, `alt` on
/// Windows and Linux and `ctrl-alt` on macOS, and `secondary`'s that open
/// things, each bound in the whole workspace so that it holds in text.
/// Closing a panel is bound in text too, under the input as well as beside
/// it. No binding starts with `space`, the leader D119 ends, nor with
/// `ctrl-w`, which would make that chord wait for a second key, and the
/// chords D119 replaced are gone.
#[test]
fn the_kyubi_preset_has_the_chords_of_d119() {
    for os in SYSTEMS {
        let rows = defaults_for(KeymapPreset::Kyubi, os);
        let p = panel_modifier(os);
        let has = |keys: &str, context: &str, action: &str| {
            rows.iter()
                .any(|d| d.keystrokes == keys && d.context == context && d.action.name() == action)
        };
        let panel = [
            ("h", "tab_group::FocusLeft"),
            ("j", "tab_group::FocusDown"),
            ("k", "tab_group::FocusUp"),
            ("l", "tab_group::FocusRight"),
            ("shift-h", "tab_group::MovePanel"),
            ("shift-l", "tab_group::MovePanel"),
            ("shift-left", "tab_group::MoveGroup"),
            ("shift-down", "tab_group::MoveGroup"),
            ("v", "tab_group::SplitRight"),
            ("s", "tab_group::SplitDown"),
            ("n", "workspace::ToggleDock"),
            ("r", "workspace::ToggleDock"),
            ("b", "workspace::ToggleDock"),
            ("m", "timeline::ToggleMembers"),
        ];
        for (key, action) in panel {
            let keys = format!("{p}{key}");
            assert!(has(&keys, "Workspace", action), "{os:?}: {keys}: {action}");
        }
        for key in ["shift-left", "shift-right", "shift-up", "shift-down"] {
            let keys = format!("{p}{key}");
            let moves = "tab_group::MoveGroup";
            assert!(has(&keys, "Workspace > Input", moves), "{os:?}: {keys}");
        }
        for (keys, action) in [
            ("secondary-f", "search::InRoom"),
            ("secondary-shift-f", "search::InAccount"),
            ("alt-shift-f", "search::InAllAccounts"),
            ("secondary-k", "switcher::Open"),
            ("secondary-p", "palette::Open"),
            ("secondary-shift-p", "palette::Open"),
            ("f1", "palette::Open"),
            ("secondary-,", "workspace::OpenSettings"),
            ("secondary-shift-a", "workspace::OpenAccountManager"),
            ("secondary-shift-m", "notifications::OpenInbox"),
            ("secondary-shift-l", "workspace::OpenLog"),
            ("secondary-shift-b", "tasks::Open"),
            ("secondary-shift-y", "privacy::OpenDashboard"),
            ("secondary-shift-o", "workspace::OpenLayout"),
            ("secondary-shift-h", "navigator::ShowOutside"),
            ("secondary-shift-d", "navigator::ShowDirect"),
            ("secondary-n", "navigator::OpenCreateJoin"),
            ("secondary-t", "workspace::NewTab"),
            ("secondary-shift-t", "workspace::ReopenClosed"),
        ] {
            assert!(has(keys, "Workspace", action), "{os:?}: {keys}: {action}");
        }
        for (keys, action) in [
            ("ctrl-tab", "tab_group::NextTab"),
            ("ctrl-shift-tab", "tab_group::PrevTab"),
            ("secondary-pagedown", "tab_group::NextTab"),
            ("secondary-pageup", "tab_group::PrevTab"),
            ("secondary-w", "tab_group::Close"),
        ] {
            assert!(
                rows.iter()
                    .any(|d| d.keystrokes == keys && d.action.name() == action),
                "{os:?}: {keys}"
            );
        }
        for (keys, action) in [
            ("alt-left", "workspace::JumpBack"),
            ("alt-right", "workspace::JumpForward"),
            ("shift-p", "panel::KeepOpen"),
            ("shift-enter", "navigator::OpenTab"),
            ("enter", "timeline::Reply"),
            ("r", "timeline::PickReaction"),
            ("y", "timeline::CopyText"),
        ] {
            assert!(
                rows.iter()
                    .any(|d| d.keystrokes == keys && d.action.name() == action),
                "{os:?}: {keys}"
            );
        }
        let led: Vec<&str> = rows
            .iter()
            .map(|d| d.keystrokes)
            // `space` alone plays a video, and leads nowhere (D854).
            .filter(|k| k.starts_with("ctrl-w") || k.starts_with("space "))
            .collect();
        assert_eq!(led, Vec::<&str>::new(), "{os:?}");
        let gone = [
            "f4",
            "ctrl-b",
            "ctrl-h",
            "ctrl-j",
            "ctrl-k",
            "ctrl-l",
            "ctrl-shift-l",
            "secondary-\\",
            "secondary-|",
        ];
        let replaced: Vec<&str> = rows
            .iter()
            .map(|d| d.keystrokes)
            .filter(|k| gone.contains(k))
            .collect();
        assert_eq!(replaced, Vec::<&str>::new(), "{os:?}");
        // The whole group moves with the arrows, the panel with the letters.
        let by_letter = rows.iter().any(|d| {
            d.action.name() == "tab_group::MoveGroup"
                && !["left", "down", "up", "right"]
                    .iter()
                    .any(|arrow| d.keystrokes.ends_with(arrow))
        });
        assert!(!by_letter, "{os:?}");
        let close: Vec<&str> = rows
            .iter()
            .filter(|d| d.keystrokes == "secondary-w")
            .map(|d| d.context)
            .collect();
        assert!(close.iter().any(|c| c.contains("> Input")), "{close:?}");
    }
}

/// Vim's keys bring the `space` and the `ctrl-w` sequences to either preset
/// (D560), which `kyubi` has not without them (D119), nor `standard` those
/// of `space`. With `composer_only` neither preset gets one.
#[test]
fn vims_keys_bring_the_sequences() {
    let led = |keys: Keymap, by: &str| {
        defaults(keys)
            .iter()
            .filter(|d| d.keystrokes.starts_with(by))
            .count()
    };
    for preset in [KeymapPreset::Kyubi, KeymapPreset::Standard] {
        let plain = Keymap::plain(preset);
        let vim = Keymap::vim(preset);
        let modes = Keymap {
            modal_scope: ModalScope::ComposerOnly,
            ..vim
        };
        assert!(led(vim, "space ") > 30, "{preset:?}");
        assert!(led(vim, "ctrl-w ") > 30, "{preset:?}");
        for by in ["space ", "ctrl-w "] {
            assert_eq!(led(modes, by), led(plain, by), "{preset:?}: {by}");
        }
        assert_eq!(led(plain, "space "), 0, "{preset:?}");
    }
    assert_eq!(led(Keymap::plain(KeymapPreset::Kyubi), "ctrl-w "), 0);
}

/// With Vim's keys everywhere, none of them waits for another binding: no
/// binding that can hold where it does is a longer sequence that starts
/// with it. A row that would is left out ([`super::Rows::Yields`]).
#[test]
fn no_key_waits_for_a_longer_one() {
    // The first term of a predicate, which names the place: two rows of
    // different places never meet in one stack at the same depth.
    let place = |context: &str| {
        context
            .split(|c: char| !c.is_alphanumeric())
            .find(|word| !word.is_empty())
            .map(str::to_owned)
    };
    for keys in PRESETS {
        for os in SYSTEMS {
            let rows = defaults_for(keys, os);
            let mut held = Vec::new();
            for short in &rows {
                let sequence = format!("{} ", short.keystrokes);
                for long in &rows {
                    let everywhere = place(long.context).as_deref() == Some("Workspace")
                        || place(short.context).as_deref() == Some("Workspace");
                    let meet = everywhere || place(long.context) == place(short.context);
                    // One in text and one outside it never meet.
                    let text = |d: &DefaultBinding| d.context.contains("> Input");
                    let bare = |d: &DefaultBinding| d.context.contains("!Input");
                    // Nor do two modes of a composer.
                    let mode = |d: &DefaultBinding| {
                        let (_, after) = d.context.split_once("vim_mode == ")?;
                        after
                            .split(|c: char| !c.is_alphanumeric())
                            .next()
                            .map(str::to_owned)
                    };
                    let modes = mode(short).zip(mode(long)).is_some_and(|(a, b)| a != b);
                    let apart = modes || text(short) && bare(long) || text(long) && bare(short);
                    if long.keystrokes.starts_with(&sequence) && meet && !apart {
                        held.push(format!(
                            "{} ({}) by {} ({})",
                            short.keystrokes, short.context, long.keystrokes, long.context
                        ));
                    }
                }
            }
            assert_eq!(held, Vec::<String>::new(), "{keys:?}, {os:?}");
        }
    }
}

/// With Vim's keys, the keys of the `kyubi` preset that would send something
/// or keep one waiting are gone: the reactions of `l`, `h`, `d` and the
/// digits, which are counts, and `secondary-w` where it is `ctrl-w`; `r`
/// still picks a reaction, and `shift-r` replies (D561). With
/// `composer_only` the preset keeps them.
#[test]
fn vims_keys_come_before_the_presets() {
    let vim = Keymap::vim(KeymapPreset::Kyubi);
    let modes = Keymap {
        modal_scope: ModalScope::ComposerOnly,
        ..vim
    };
    for os in SYSTEMS {
        let of = |keys: Keymap, name: &str| -> Vec<&'static str> {
            defaults_for(keys, os)
                .iter()
                .filter(|d| d.action.name() == name)
                .map(|d| d.keystrokes)
                .collect()
        };
        for name in ["timeline::QuickReact", "timeline::ToggleNthReaction"] {
            assert_eq!(of(vim, name), Vec::<&str>::new(), "{os:?}: {name}");
            assert!(!of(modes, name).is_empty(), "{os:?}: {name}");
        }
        let closes = of(vim, "tab_group::Close").contains(&"secondary-w");
        assert_eq!(closes, os == OperatingSystem::Mac, "{os:?}");
        assert!(of(modes, "tab_group::Close").contains(&"secondary-w"));
        assert!(of(vim, "timeline::PickReaction").contains(&"r"));
        assert!(of(vim, "timeline::Reply").contains(&"shift-r"));
        assert!(of(vim, "timeline::Reply").contains(&"enter"));
        assert!(of(vim, "timeline::DeleteMessage").contains(&"d d"));
        assert!(!of(modes, "timeline::Reply").contains(&"shift-r"));
    }
}

/// The chords of each list (D119, D860) on each operating system, each with
/// its argument and bound in the whole workspace, so in text too. In the
/// `kyubi` preset: tabs by `alt` with a digit, on macOS by `cmd`; spaces by
/// `ctrl`, `9` the last, on every system; rooms by `alt-shift`, on Linux
/// also as a US layout types it, and on macOS by `ctrl-alt`; and the space
/// or room beside by a page key. The `standard` preset has the tabs too,
/// and keeps `secondary` and a digit for the groups.
#[test]
fn the_digit_and_page_chords_are_those_of_d119_and_d860() {
    use crate::accounts::navigator;
    use crate::actions;
    let typed = ["!", "@", "#", "$", "%", "^", "&", "*", "("];
    for os in SYSTEMS {
        let bound = |preset: Keymap, keys: &str, action: &dyn gpui::Action| {
            defaults_for(preset, os).iter().any(|d| {
                d.keystrokes == keys && d.context == "Workspace" && d.action.partial_eq(action)
            })
        };
        let mac = os == OperatingSystem::Mac;
        let kyubi = |keys: &str, action: &dyn gpui::Action| {
            assert!(
                bound(KeymapPreset::Kyubi.into(), keys, action),
                "{os:?}: {keys}"
            );
            for preset in STANDARD {
                assert!(!bound(preset, keys, action), "{os:?} {preset:?}: {keys}");
            }
        };
        let (tabs, rooms) = if mac {
            ("cmd-", "ctrl-alt-")
        } else {
            ("alt-", "alt-shift-")
        };
        for (n, typed) in (1..=9).zip(typed) {
            if n == 9 {
                kyubi("ctrl-9", &navigator::ShowLastSpace);
            } else {
                kyubi(&format!("ctrl-{n}"), &navigator::ShowNthSpace { space: n });
            }
            let room = navigator::OpenNthRoom { room: n };
            kyubi(&format!("{rooms}{n}"), &room);
            assert_eq!(
                bound(KeymapPreset::Kyubi.into(), &format!("alt-{typed}"), &room),
                os == OperatingSystem::Linux,
                "{os:?}: alt-{typed}"
            );
            let tab = actions::ActivateTab { tab: n };
            assert!(bound(
                KeymapPreset::Kyubi.into(),
                &format!("{tabs}{n}"),
                &tab
            ));
            let standard = format!("{}{n}", panel_modifier(os));
            assert!(
                bound(KeymapPreset::Standard.into(), &standard, &tab),
                "{os:?}"
            );
            let group = actions::FocusGroup { group: n };
            let groups = format!("secondary-{n}");
            assert!(
                !bound(KeymapPreset::Kyubi.into(), &groups, &group),
                "{os:?}"
            );
            for preset in STANDARD {
                assert!(bound(preset, &groups, &group), "{os:?} {preset:?}");
            }
        }
        let page = if mac { "cmd-alt-" } else { "alt-" };
        kyubi(&format!("{page}pagedown"), &navigator::NextTab);
        kyubi(&format!("{page}pageup"), &navigator::PrevTab);
        kyubi(&format!("{page}shift-pagedown"), &navigator::OpenNextRoom);
        kyubi(&format!("{page}shift-pageup"), &navigator::OpenPrevRoom);
    }
    for preset in PRESETS {
        let palette = defaults(preset)
            .iter()
            .any(|d| d.keystrokes == "secondary-p" && d.action.name() == "palette::Open");
        assert_eq!(palette, preset.preset == KeymapPreset::Kyubi, "{preset:?}");
    }
}

/// The interface zoom's keys (D170) are the same in every preset and on
/// every system, bound in the whole workspace, and no preset gives any of
/// them to another action, in any context.
#[test]
fn every_preset_has_the_zoom_keys_and_nothing_else_takes_them() {
    for os in SYSTEMS {
        for preset in PRESETS {
            for (keys, action) in [
                ("secondary-=", "app::ZoomIn"),
                ("secondary-+", "app::ZoomIn"),
                ("secondary--", "app::ZoomOut"),
                ("secondary-0", "app::ResetZoom"),
            ] {
                let bound: Vec<(&str, &str)> = defaults_for(preset, os)
                    .iter()
                    .filter(|d| d.keystrokes == keys)
                    .map(|d| (d.action.name(), d.context))
                    .collect();
                assert_eq!(bound, [(action, "Workspace")], "{os:?} {preset:?}: {keys}");
            }
        }
    }
}

/// Every preset has the keys of browsers for back and forward, in text too:
/// `alt` with an arrow, or on macOS `cmd` with a bracket, since the arrows
/// move by word in its text fields (D494).
#[test]
fn every_preset_goes_back_and_forward() {
    for preset in PRESETS {
        for os in SYSTEMS {
            let rows = defaults_for(preset, os);
            let mac = matches!(os, OperatingSystem::Mac);
            let keys = if mac {
                ["cmd-[", "cmd-]"]
            } else {
                ["alt-left", "alt-right"]
            };
            for (keys, action) in keys.into_iter().zip(["JumpBack", "JumpForward"]) {
                let action = format!("workspace::{action}");
                let bound = rows.iter().any(|d| {
                    d.keystrokes == keys && d.context == "Workspace" && d.action.name() == action
                });
                assert!(bound, "{preset:?}, {os:?}: {keys}");
            }
            let word = rows.iter().find(|d| d.keystrokes == "alt-left");
            let word = word.expect("a binding outside text");
            assert_eq!(word.context.contains("!Input"), mac, "{os:?}");
        }
    }
}

/// Punctuation that common layouts type only through `AltGr`: German,
/// French, Polish, Nordic and others put these on `AltGr` (D119).
const ALTGR: [&str; 7] = ["\\", "|", "[", "]", "{", "}", "@"];

/// On Windows and Linux, where `AltGr` is `ctrl-alt` (Windows) or a level
/// of its own (Linux), no chord of the `kyubi` preset holds `ctrl` with
/// `alt`, which would take a character such as `@`, `{` or `ł` from the
/// composer on many layouts, and none holds punctuation that such layouts
/// reach only through `AltGr`, as GPUI parses each keystroke of each
/// binding. A bare key is no chord: the navigator's `]` and `[` stay.
/// The one exception is Linux's `alt-@`, the US layout's `alt-shift-2` as
/// GPUI reports it there; Linux does not report `AltGr` as `alt`, so it
/// takes no character.
#[test]
fn no_kyubi_chord_needs_altgr_or_takes_its_characters() {
    for os in [OperatingSystem::Windows, OperatingSystem::Linux] {
        let mut found = Vec::new();
        for d in defaults_for(KeymapPreset::Kyubi, os) {
            let excepted = os == OperatingSystem::Linux && d.keystrokes == "alt-@";
            for keys in d.keystrokes.split_whitespace() {
                let k = gpui::Keystroke::parse_with_os(keys, os).expect("a keystroke");
                let m = &k.modifiers;
                let chord = m.control || m.alt || m.platform || m.function;
                if m.control && m.alt {
                    found.push(format!("{os:?}: {} (ctrl-alt)", d.keystrokes));
                }
                if chord && ALTGR.contains(&k.key.as_str()) && !excepted {
                    found.push(format!("{os:?}: {} (AltGr)", d.keystrokes));
                }
            }
        }
        assert_eq!(found, Vec::<String>::new());
    }
}

/// Every chord of the `kyubi` preset that is bound in the whole workspace
/// runs its action from the composer too, with gpui-base's and
/// gpui-component's bindings in place as the app binds them, on the
/// operating system the test runs on: no input binding of the same chord
/// shadows it.
#[gpui::test]
fn every_workspace_chord_of_the_kyubi_preset_holds_in_the_composer(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.clear_key_bindings();
        gpui_component::init(cx);
        bind_preset(cx, KeymapPreset::Kyubi);
        let composer = ["Workspace", "TabGroup", "Timeline", "Composer", "Input"];
        let mut lost = Vec::new();
        for d in defaults_for(KeymapPreset::Kyubi, cx.platform_info().os) {
            if d.context != "Workspace" || d.keystrokes.contains(' ') {
                continue;
            }
            if !runs(cx, &composer, d.keystrokes, d.action.as_ref()) {
                let won = winner(cx, &composer, d.keystrokes).map(|a| a.name());
                lost.push(format!("{}: {won:?}", d.keystrokes));
            }
        }
        assert_eq!(lost, Vec::<String>::new());
    });
}

/// The action of the binding GPUI picks for `keys`, `secondary-` as the
/// platform reads it, in the key-context stack `stack`, by its precedence.
fn winner(cx: &App, stack: &[&str], keys: &str) -> Option<Box<dyn gpui::Action>> {
    let stack: Vec<_> = stack
        .iter()
        .map(|c| gpui::KeyContext::parse(c).expect("a context"))
        .collect();
    let keystroke =
        gpui::Keystroke::parse_with_os(keys, cx.platform_info().os).expect("a keystroke");
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    let (bindings, _) = keymap.bindings_for_input(&[keystroke], &stack);
    bindings.first().map(|b| b.action().boxed_clone())
}

/// Whether a row bound under `context` holds in `stack`.
fn holds(context: &str, stack: &[&str]) -> bool {
    let stack: Vec<_> = stack
        .iter()
        .map(|c| gpui::KeyContext::parse(c).expect("a context"))
        .collect();
    gpui::KeyBindingContextPredicate::parse(context)
        .expect("a predicate")
        .eval(&stack)
}

/// Whether `keys` in `stack` runs `action`.
fn runs(cx: &App, stack: &[&str], keys: &str, action: &dyn gpui::Action) -> bool {
    winner(cx, stack, keys).is_some_and(|a| a.partial_eq(action))
}

/// In the `kyubi` preset `secondary-p` opens the palette, also in text,
/// and inside the palette's input `ctrl-p` is still the previous entry: the
/// deeper binding wins.
#[gpui::test]
fn ctrl_p_in_the_palettes_input_is_the_previous_entry(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.clear_key_bindings();
        bind_preset(cx, KeymapPreset::Kyubi);
        for stack in [
            &["Workspace"][..],
            &["Workspace", "TabGroup", "Timeline"],
            &["Workspace", "TabGroup", "Timeline", "Composer", "Input"],
        ] {
            let open = crate::actions::palette::Open;
            assert!(runs(cx, stack, "secondary-p", &open), "{stack:?}");
        }
        let previous = crate::actions::palette::SelectPrev;
        let stack = ["Workspace", "Palette", "Input"];
        assert!(runs(cx, &stack, "ctrl-p", &previous));
    });
}

/// GPUI's test platform reads a binding's `shift` and digit as written,
/// which is how Windows' layout mapping makes them match, while Linux
/// reports the shifted character in their place: the `kyubi` preset matches
/// both for a room of the navigator, in text too, and the typed form only
/// there. On macOS that chord has no `shift` (D119, D860).
#[gpui::test]
fn a_shifted_digit_chord_matches_as_written_and_as_typed(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.clear_key_bindings();
        bind_preset(cx, KeymapPreset::Kyubi);
        let room = accounts::navigator::OpenNthRoom { room: 1 };
        let os = cx.platform_info().os;
        let written = if os == OperatingSystem::Mac {
            "ctrl-alt-1"
        } else {
            "alt-shift-1"
        };
        for stack in [
            &["Workspace"][..],
            &["Workspace", "TabGroup", "Timeline", "Composer", "Input"],
        ] {
            assert!(runs(cx, stack, written, &room), "{stack:?}");
            let typed = runs(cx, stack, "alt-!", &room);
            assert_eq!(typed, os == OperatingSystem::Linux, "{stack:?}");
        }
    });
}

/// In every preset, `ctrl` with an arrow, or the panel modifier on macOS,
/// whose Mission Control has `ctrl-up`, moves among the messages of each
/// kind of panel that lists them, from its composer too, and the tab chords
/// hold in both, with the components' own bindings in place (D860).
#[gpui::test]
fn every_preset_moves_among_messages_and_tabs_by_chord(cx: &mut TestAppContext) {
    use crate::accounts::composer;
    use crate::workspace::event_panel_actions as event;
    let timeline = ["Workspace", "TabGroup", "Timeline"];
    let thread = ["Workspace", "TabGroup", "ThreadPanel"];
    let panel = ["Workspace", "TabGroup", "EventPanel"];
    let members = ["Workspace", "TabGroup", "Timeline", "MembersSidebar"];
    let mut writing = Vec::new();
    for at in ["Timeline", "ThreadPanel"] {
        for composer in ["Composer", "Composer empty", "Composer completing"] {
            writing.push(["Workspace", "TabGroup", at, composer, "Input"]);
        }
    }
    for preset in PRESETS {
        cx.update(|cx| {
            cx.clear_key_bindings();
            gpui_component::init(cx);
            bind_preset(cx, preset);
            let mac = cx.platform_info().os == OperatingSystem::Mac;
            let arrow = if mac { "ctrl-alt-" } else { "ctrl-" };
            let (up, down) = (format!("{arrow}up"), format!("{arrow}down"));
            assert!(runs(cx, &timeline, &up, &accounts::SelectPrevRow));
            assert!(runs(cx, &timeline, &down, &accounts::SelectNextRow));
            assert!(runs(cx, &panel, &up, &event::SelectPrevRow));
            assert!(runs(cx, &panel, &down, &event::SelectNextRow));
            assert!(runs(cx, &thread, &up, &composer::LeaveUp));
            assert!(runs(cx, &thread, &down, &composer::LeaveDown));
            assert!(winner(cx, &members, &up).is_none(), "{preset:?}");
            for stack in &writing {
                assert!(runs(cx, stack, &up, &composer::LeaveUp), "{stack:?}");
                assert!(runs(cx, stack, &down, &composer::LeaveDown), "{stack:?}");
                let (next, prev) = (crate::actions::NextTab, crate::actions::PrevTab);
                assert!(runs(cx, stack, "secondary-pagedown", &next), "{stack:?}");
                assert!(runs(cx, stack, "secondary-pageup", &prev), "{stack:?}");
            }
        });
    }
}

/// The keys that act on the selected message at once are bound in the
/// timeline, and not where text is typed, in the member list beside it, nor
/// while a question or a dialog waits.
#[test]
fn the_message_keys_rest_while_something_waits() {
    let rows: Vec<_> = defaults(KeymapPreset::Kyubi)
        .into_iter()
        .filter(|d| {
            let name = d.action.name();
            name == accounts::QuickReact::name_for_type()
                || name == accounts::ToggleNthReaction::name_for_type()
                || name == accounts::PickReaction::name_for_type()
                || (name == accounts::Reply::name_for_type() && d.keystrokes == "enter")
        })
        .collect();
    // The media viewer has some of them for the message it shows (D303).
    let (viewer, rows): (Vec<_>, Vec<_>) = rows
        .into_iter()
        .partition(|d| d.context.starts_with("MediaViewer"));
    assert_eq!(viewer.len(), 3 + 1 + 1);
    // A thread's messages have all but the answer: what is written there
    // answers the thread (D614).
    let (thread, rows): (Vec<_>, Vec<_>) = rows
        .into_iter()
        .partition(|d| d.context.starts_with("ThreadPanel"));
    assert_eq!(thread.len(), 3 + 9 + 1);
    assert_eq!(rows.len(), 3 + 9 + 2 + 1);
    for row in viewer {
        let picking = ["Workspace", "MediaViewer", "EmojiPicker", "Input"];
        assert!(holds(row.context, &["Workspace", "MediaViewer"]));
        assert!(!holds(row.context, &picking), "{}", row.keystrokes);
    }
    for row in thread {
        assert!(holds(row.context, &["Workspace", "ThreadPanel"]));
        for panel in [
            &["Workspace", "ThreadPanel", "Composer", "Input"][..],
            &["Workspace", "ThreadPanel send_confirming"],
            &["Workspace", "ThreadPanel link_asking"],
            &["Workspace", "Timeline"],
        ] {
            assert!(!holds(row.context, panel), "{}: {panel:?}", row.keystrokes);
        }
    }
    for row in rows {
        assert!(
            holds(row.context, &["Workspace", "Timeline"]),
            "{}",
            row.keystrokes
        );
        for panel in [
            &["Workspace", "Timeline", "Composer", "Input"][..],
            &["Workspace", "Timeline", "MembersSidebar"],
            &["Workspace", "Timeline confirming"],
            &["Workspace", "Timeline send_confirming"],
            &["Workspace", "Timeline link_asking"],
            &["Workspace", "Timeline dialog_open"],
            &["Workspace", "ThreadPanel"],
        ] {
            assert!(!holds(row.context, panel), "{}: {panel:?}", row.keystrokes);
        }
    }
}

/// Each preset's rows, with the composer's own slash commands, pass the
/// startup duplicate check alone as a debug build, which refuses on any
/// duplicate (RG-6): the core's own registrations never clash with one
/// another.
#[test]
fn each_presets_defaults_pass_the_startup_check() {
    for preset in PRESETS {
        let core = crate::features::core_defaults(preset);
        assert_eq!(core.bindings, texts(preset));
        let none: [&'static dyn FeatureModule; 0] = [];
        if let Err(refused) = Modules::freeze(none).check(&core, true) {
            panic!("{preset:?}: {refused}");
        }
    }
}

/// No keys mean two things on a message of a room, where most of the bare
/// keys are: the startup check compares contexts as they are written, and
/// two that are written differently can both hold there.
#[gpui::test]
fn no_keys_mean_two_things_on_a_message(cx: &mut TestAppContext) {
    let stack = ["Workspace", "TabGroup", "Timeline"];
    let contexts = stack.map(|c| gpui::KeyContext::parse(c).expect("a context"));
    for preset in PRESETS {
        cx.update(|cx| {
            let os = cx.platform_info().os;
            let mut found: BTreeMap<(&str, usize), BTreeSet<&str>> = BTreeMap::new();
            for d in defaults_for(preset, os) {
                let holds = gpui::KeyBindingContextPredicate::parse(d.context)
                    .expect("a predicate")
                    .depth_of(&contexts);
                if let Some(depth) = holds {
                    let actions = found.entry((d.keystrokes, depth)).or_default();
                    actions.insert(d.action.name());
                }
            }
            found.retain(|_, actions| actions.len() > 1);
            assert_eq!(found, BTreeMap::new(), "{preset:?}");
        });
    }
}

/// `secondary-t` opens a new-tab panel in the `kyubi` preset alone (D104,
/// D112), in text too, as `secondary-w` closes a panel there; the other
/// presets reach `workspace::NewTab` through the palette and the split
/// keys.
#[test]
fn secondary_t_opens_a_new_tab_in_the_kyubi_preset() {
    for preset in PRESETS {
        let contexts: Vec<&str> = defaults(preset)
            .iter()
            .filter(|d| d.keystrokes == "secondary-t")
            .inspect(|d| assert_eq!(d.action.name(), "workspace::NewTab", "{preset:?}"))
            .map(|d| d.context)
            .collect();
        let expected: &[&str] = if preset.preset == KeymapPreset::Kyubi {
            &["Workspace"]
        } else {
            &[]
        };
        assert_eq!(contexts, expected, "{preset:?}");
    }
}

/// `secondary-j` starts hint mode in every preset, in text too, with
/// gpui-base's and gpui-component's bindings in place, and in hint mode's
/// own overlay, where it starts again; the bare `f` and `shift-f` are the
/// Vim keys' alone (D122).
#[gpui::test]
fn secondary_j_starts_hint_mode_in_every_preset(cx: &mut TestAppContext) {
    use crate::workspace::hint_actions as hint;
    for preset in PRESETS {
        cx.update(|cx| {
            cx.clear_key_bindings();
            gpui_component::init(cx);
            bind_preset(cx, preset);
            for stack in [
                &["Workspace", "TabGroup", "Timeline", "Composer", "Input"][..],
                &["Workspace", "TabGroup", "Navigator"][..],
                &["Workspace", "HintMode"][..],
            ] {
                assert!(
                    runs(cx, stack, "secondary-j", &hint::Start),
                    "{preset:?}: {stack:?}"
                );
            }
        });
        let bare: Vec<(&str, &str)> = defaults(preset)
            .iter()
            .filter(|d| d.keystrokes == "f" || d.keystrokes == "shift-f")
            .filter(|d| d.action.name().starts_with("hint::"))
            .map(|d| (d.keystrokes, d.action.name()))
            .collect();
        let expected: &[(&str, &str)] = if preset.vim_everywhere() {
            &[("f", "hint::Start"), ("shift-f", "hint::StartSplit")]
        } else {
            &[]
        };
        assert_eq!(bare, expected, "{preset:?}");
    }
}

/// At one place in a panel a key does one thing: no two rows of a preset
/// that name different actions meet on the same keys at the same depth.
/// There the later row wins and the earlier one is dead without a word
/// (B386: `u` in the members no longer opened a profile).
#[test]
fn no_key_means_two_things_in_one_panel() {
    let panels = [
        "Timeline",
        "ThreadPanel",
        "EventPanel",
        "Navigation Navigator",
        "Navigation ThreadList",
        "Navigation MessageSearch",
        "Navigation RoomInfo",
        "Navigation Members",
        "Navigation Members members_marked",
        "Navigation Members members_banned",
        "Navigation Members members_marked members_banned",
        "Navigation Members chat_asking",
        "Navigation Person",
        "Navigation Person chat_asking",
        "Navigation Person block_asking",
        "Manage",
        "Acting",
    ];
    // While somebody is marked, `u` takes the marks off, and where who is
    // banned is listed, `shift-u` lifts a ban: the narrower row is meant.
    let meant = [
        ("members_marked", "u", "members::ClearMarks"),
        ("members_banned", "shift-u", "members::Unban"),
    ];
    let mut twice = Vec::new();
    for preset in PRESETS {
        for panel in panels {
            let around = ["Workspace", "TabGroup"];
            let inside = ["Workspace", "TabGroup", panel];
            let mut keys = Vec::<(&str, &str)>::new();
            for row in defaults(preset) {
                if !holds(row.context, &inside) || holds(row.context, &around) {
                    continue;
                }
                let name = row.action.name();
                let earlier = keys.iter().rfind(|(keys, _)| *keys == row.keystrokes);
                if let Some((_, first)) = earlier
                    && *first != name
                    && !meant.iter().any(|(state, keys, action)| {
                        panel.contains(state) && *keys == row.keystrokes && *action == name
                    })
                {
                    twice.push(format!(
                        "{preset:?} {panel}: {} is {first} and {name}",
                        row.keystrokes
                    ));
                }
                keys.push((row.keystrokes, name));
            }
        }
    }
    assert!(twice.is_empty(), "{}", twice.join("\n"));
}

/// `u` and `shift-u` open a member's profile, except while somebody is
/// marked and where the banned are listed (B386).
#[gpui::test]
fn the_profile_keys_work_among_the_members(cx: &mut TestAppContext) {
    use crate::workspace::members_actions as members;
    use crate::workspace::person_actions as person;
    cx.update(|cx| {
        cx.clear_key_bindings();
        bind_preset(cx, KeymapPreset::Kyubi);
        let plain = ["Workspace", "TabGroup", "Navigation Members"];
        assert!(runs(cx, &plain, "u", &person::Open::default()));
        assert!(runs(cx, &plain, "shift-u", &person::OpenRight::default()));
        let marked = [
            "Workspace",
            "TabGroup",
            "Navigation Members members_marked MembersSidebar",
        ];
        assert!(runs(cx, &marked, "u", &members::ClearMarks));
        assert!(runs(cx, &marked, "shift-u", &person::OpenRight::default()));
        let banned = ["Workspace", "TabGroup", "Navigation Members members_banned"];
        assert!(runs(cx, &banned, "u", &person::Open::default()));
        assert!(runs(cx, &banned, "shift-u", &members::Unban));
    });
}
