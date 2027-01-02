// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The action-registry drift test
//! ([testing-and-automation.md, layer 4](../../../../docs/testing-and-automation.md#4-gpui-view-tests),
//! D25): every kyubi action GPUI's registry holds has documentation, builds
//! by name (without arguments, or from arguments its JSON Schema
//! describes, as `kyubi-ctl do` sends them), and is reachable from a
//! default binding of a keymap preset or from the palette.
//!
//! The registry holds the actions linked into this test binary: kyubi-ui's
//! own and its dependencies'. The feature-module crates (pins, polls,
//! reporting, spaces, threads) are not linked into kyubi-ui's tests, so
//! their actions are not checked here.

use std::collections::BTreeSet;

use gpui::TestAppContext;
use kyubi_settings::groups::KeymapPreset;

use super::preset_tests::workspace_with;

/// The namespaces of the actions GPUI, gpui-base and gpui-component
/// register, which are not kyubi's to document or bind. A namespace that
/// is in neither this list nor kyubi's own is checked, and fails until it
/// is named here or its actions meet the rules.
const FOREIGN: &[&str] = &[
    "zed",
    "input",
    "ui",
    "root",
    "dock",
    "number_input",
    "diff",
    "inspector",
    "grid_layout",
    "menu",
];

/// Actions that only kyubi-ui's own tests declare: `features::tests`'
/// module actions, the key matcher tests' own, and `view_tests`' stand-in
/// for the polls module's `polls::Create`.
const TEST_ONLY: &[&str] = &["kyubi_test::", "kyubi_probe::", "probe::", "polls::Create"];

/// The four relative resizes, `ctrl-w <`, `>`, `-` and `+`.
const RESIZES: &[&str] = &[
    "tab_group::Narrower",
    "tab_group::Wider",
    "tab_group::Shorter",
    "tab_group::Taller",
];

/// Kyubi's actions that are reached by neither a default binding nor the
/// palette, each with the reason (by design, or a TODO.md item) and the
/// actions the keyboard reaches the same effect through, which the test
/// checks are reached.
pub(super) const UNREACHED: &[(&str, &str, &[&str])] = &[
    // Absolute selects: what selecting an element through the
    // accessibility tree does (`a11y::select_handler`); the keyboard
    // reaches the same through the relative moves.
    (
        "timeline::SelectRow",
        "absolute select",
        &["timeline::SelectNextRow", "timeline::SelectPrevRow"],
    ),
    (
        "timeline::MarkMessage",
        "a click on the row's box, or with `ctrl` held",
        &["timeline::Mark"],
    ),
    (
        "timeline::MarkTo",
        "a click with `shift` held",
        &["timeline::Mark"],
    ),
    (
        "timeline::RowAlone",
        "what a button drawn on a message dispatches before its act",
        &["timeline::ClearMarks"],
    ),
    // A press on a link of the document, which hint mode presses too.
    ("media_viewer::OpenLink", "a link's press", &["hint::Start"]),
    (
        "navigator::Select",
        "absolute select",
        &["navigator::SelectNext", "navigator::SelectPrev"],
    ),
    (
        "navigator::ShowTab",
        "absolute select",
        &["navigator::NextTab", "navigator::PrevTab"],
    ),
    (
        "theme_editor::Select",
        "absolute select",
        &["theme_editor::SelectNext", "theme_editor::SelectPrev"],
    ),
    (
        "theme_editor::Slide",
        "what a press on a slider does; the keyboard moves the same slider",
        &["theme_editor::Adjust", "theme_editor::NextSlider"],
    ),
    (
        "share_ahead::Choose",
        "absolute select",
        &["share_ahead::NextChoice", "share_ahead::PrevChoice"],
    ),
    (
        "privacy::Select",
        "absolute select",
        &["privacy::SelectNext", "privacy::SelectPrev"],
    ),
    (
        "network_map::SelectNode",
        "absolute select of a graph node by click",
        &["network_map::StepTowards", "network_map::FindNode"],
    ),
    (
        "network_map::SetNumber",
        "what a press on a slider of the map's controls does; the keyboard \
         moves the same slider, and types the number",
        &["network_map::StepNumber", "network_map::EditNumber"],
    ),
    (
        "network_map::SelectNumber",
        "absolute select",
        &["network_map::NextNumber", "network_map::PrevNumber"],
    ),
    (
        "settings_editor::Select",
        "absolute select",
        &["settings_editor::SelectNext", "settings_editor::SelectPrev"],
    ),
    (
        "settings_editor::SelectSection",
        "absolute select",
        &[
            "settings_editor::NextSection",
            "settings_editor::PrevSection",
        ],
    ),
    (
        "settings_editor::ToggleArea",
        "a press on an area in the list of sections",
        &["settings_editor::FoldArea", "settings_editor::FoldAreas"],
    ),
    (
        "settings_editor::Set",
        "what a click on a checkbox or a listed value does; the keyboard edits \
         the selected setting",
        &["settings_editor::Edit", "settings_editor::Apply"],
    ),
    (
        "settings_editor::SetTarget",
        "absolute select",
        &["settings_editor::NextTarget", "settings_editor::PrevTarget"],
    ),
    (
        "button_form::Choose",
        "what a click on an offered value does; the keyboard goes through them",
        &["button_form::NextChoice", "button_form::PreviousChoice"],
    ),
    (
        "broadcast::Press",
        "what a click on a row does; the keyboard acts on the selected row",
        &["broadcast::Toggle", "broadcast::Fold", "broadcast::Unfold"],
    ),
    (
        "search::PickDepth",
        "what a click on an answer does; the keyboard goes to the next",
        &["search::NextDepth"],
    ),
    (
        "verification::Select",
        "absolute select",
        &["verification::SelectNext", "verification::SelectPrev"],
    ),
    (
        "account_manager::Select",
        "absolute select",
        &["account_manager::SelectNext", "account_manager::SelectPrev"],
    ),
    (
        "account_devices::Select",
        "absolute select",
        &["account_devices::SelectNext", "account_devices::SelectPrev"],
    ),
    (
        "account_connection::UseConnection",
        "a click on one of the form's connections",
        &["account_connection::NextConnection"],
    ),
    (
        "members::Select",
        "absolute select",
        &["members::SelectNext", "members::SelectPrev"],
    ),
    (
        "navigator::MarkEntry",
        "a click on the row's box, or with `ctrl` held",
        &["navigator::Mark"],
    ),
    (
        "navigator::MarkTo",
        "a click with `shift` held",
        &["navigator::Mark"],
    ),
    (
        "navigator::MarkTab",
        "a click on a space's tab with `ctrl` held",
        &["navigator::MarkSpace"],
    ),
    (
        "rooms::MarkRoom",
        "a click on the box of a room the question lists",
        &["rooms::Mark"],
    ),
    (
        "members::MarkMember",
        "a click on the row's box, or with `ctrl` held",
        &["members::Mark"],
    ),
    (
        "members::MarkTo",
        "a click with `shift` held",
        &["members::Mark"],
    ),
    (
        "members::Show",
        "absolute select",
        &["members::NextMembership", "members::PrevMembership"],
    ),
    (
        "moderate::SetLevel",
        "absolute select",
        &["moderate::NextRole", "moderate::PrevRole"],
    ),
    (
        "moderate::SetDelete",
        "absolute select",
        &["moderate::NextDelete", "moderate::PrevDelete"],
    ),
    (
        "manage::Select",
        "absolute select",
        &["manage::SelectNext", "manage::SelectPrev"],
    ),
    (
        "manage::Choose",
        "what a click on a value or a box does",
        &["manage::NextValue", "manage::PrevValue", "manage::Edit"],
    ),
    (
        "manage::ChooseVersion",
        "what a click on a version does",
        &["manage::NextVersion", "manage::PrevVersion"],
    ),
    (
        "manage::ChooseKind",
        "what a click on a kind does",
        &["manage::NextKind", "manage::PrevKind"],
    ),
    (
        "manage::OpenNamed",
        "what a click on a name does",
        &["person::Open", "manage::GoToEntry"],
    ),
    (
        "manage::ToggleCreator",
        "what a click on one person's box does",
        &["manage::ToggleCreators"],
    ),
    (
        "several::Select",
        "absolute select",
        &["several::SelectNext", "several::SelectPrev"],
    ),
    (
        "several::Choose",
        "what a click on a value does",
        &["several::NextValue", "several::PrevValue"],
    ),
    // The button on a room's chip, which hint mode presses too.
    (
        "several::TakeOut",
        "the button on a room of the page",
        &["hint::Start"],
    ),
    (
        "several::ShowSide",
        "a click on one of the two tabs",
        &["several::OtherSide"],
    ),
    (
        "several::Group",
        "a click on one of the two ways",
        &["several::GroupByRoom"],
    ),
    (
        "several::MarkChange",
        "what a click on a box does",
        &["several::Mark"],
    ),
    (
        "notifications::Select",
        "absolute select",
        &["notifications::SelectNext", "notifications::SelectPrev"],
    ),
    (
        "tasks::Select",
        "absolute select",
        &["tasks::SelectNext", "tasks::SelectPrev"],
    ),
    (
        "search::Select",
        "absolute select",
        &["search::SelectNext", "search::SelectPrev"],
    ),
    (
        "search::SetScope",
        "the buttons over the field, one for each scope",
        &["search::ToggleScope"],
    ),
    (
        "log::Select",
        "absolute select",
        &["log::SelectNext", "log::SelectPrev"],
    ),
    (
        "log::SelectTo",
        "a shift-click on a row",
        &["log::SelectRange", "log::SelectNext", "log::SelectPrev"],
    ),
    (
        "log::MarkRecord",
        "a click with `ctrl` held",
        &["log::Mark"],
    ),
    (
        "log::SelectField",
        "absolute select",
        &["log::NextField", "log::PrevField"],
    ),
    (
        "timeline::SelectPinned",
        "absolute select",
        &["timeline::NextPinned", "timeline::PrevPinned"],
    ),
    // The keyboard reaches these through the spaces and threads modules'
    // `SelectNext` and `SelectPrev`, which this binary does not link.
    (
        "space_browser::Select",
        "absolute select; the keyboard's are spaces::SelectNext and SelectPrev",
        &[],
    ),
    (
        "space_browser::SelectLeaveRoom",
        "absolute select; the keyboard's are spaces::SelectNext and SelectPrev \
         while the leave question waits",
        &[],
    ),
    (
        "thread::SelectRow",
        "absolute select; the keyboard's are threads::SelectNext and SelectPrev",
        &[],
    ),
    (
        "thread_list::Select",
        "absolute select; the keyboard's are threads::SelectNext and SelectPrev",
        &[],
    ),
    (
        "event::SelectRow",
        "absolute select",
        &["event::SelectNextRow", "event::SelectPrevRow"],
    ),
    (
        "tab_group::ActivatePanel",
        "absolute select",
        &["tab_group::NextTab", "tab_group::PrevTab"],
    ),
    (
        "panel::Drop",
        "letting go of a drag (D100, D102)",
        &[
            "tab_group::MovePanel",
            "tab_group::MoveGroup",
            "navigator::OpenRight",
        ],
    ),
    (
        "panel::Close",
        "closes the panel it names (D160): a middle click on a tab, a tab's X and its menu",
        &["tab_group::Close", "context_menu::Open"],
    ),
    (
        "tab_group::ResizeSplit",
        "a divider's accessibility Increment, Decrement and SetValue",
        RESIZES,
    ),
    (
        "create_join::ShowPage",
        "a click on one of the dialog's pages",
        &["create_join::NextPage", "create_join::PrevPage"],
    ),
    (
        "emoji_picker::ShowCategory",
        "a click on a category of the emoji picker",
        &["emoji_picker::NextCategory", "emoji_picker::PrevCategory"],
    ),
    (
        "invite_dialog::Take",
        "a click on a person the invite dialog suggests",
        &["invite_dialog::SelectNext", "invite_dialog::Send"],
    ),
    (
        "add_account::UseConnection",
        "a click on one of the form's connections",
        &["add_account::NextConnection"],
    ),
    (
        "account_manager::AddPassword",
        "takes its password as arguments, for the automation endpoint; the \
         account manager's form reaches the same login",
        &["account_manager::Add", "add_account::Submit"],
    ),
    (
        "account_manager::Recover",
        "TODO.md, Masked inputs: the account manager's masked field is not built",
        &[],
    ),
    (
        "link::OpenUri",
        "takes the matrix: URI as its argument, as the operating system's \
         hand-over will (TODO.md, Matrix links in the shell); a link in a \
         message reaches the same path",
        &["timeline::OpenLink"],
    ),
    (
        "app::Escape",
        "presses escape, for ctrl-c in the kyubi and the vim preset (D569); \
         escape is bound wherever it does something",
        &["palette::Close", "composer::Leave"],
    ),
    (
        "palette::FocusFilter",
        "goes back to the filter of a new tab, which the vim preset's \
         escape alone leaves (D567)",
        &["palette::SelectNext"],
    ),
    (
        "link::FromOutside",
        "takes the link as its argument, as another program gives it to \
         Kyubi (D711); the question it brings up has keys of its own",
        &["link_question::GoTo"],
    ),
    (
        "profile::Choose",
        "what the menu of the taskbar's icon asks for from outside (D1340); \
         it brings the window to the front, where a key already is",
        &["profile::OpenSwitcher"],
    ),
    (
        "workspace::ResizeDock",
        "TODO.md, The dock resize keys: space d <, >, - and + are unbound; \
         in a dock with no split on the axis, the relative resizes change \
         the dock's size (the core's `resize_toward`)",
        RESIZES,
    ),
];

/// Every keymap preset.
pub(super) const PRESETS: [KeymapPreset; 3] = [
    KeymapPreset::Kyubi,
    KeymapPreset::Standard,
    KeymapPreset::Vim,
];

fn is_test_only(name: &str) -> bool {
    TEST_ONLY
        .iter()
        .any(|t| name == *t || (t.ends_with("::") && name.starts_with(t)))
}

/// Whether the action `name` is one of kyubi's own.
pub(super) fn is_kyubis(name: &str) -> bool {
    let namespace = name.split("::").next().unwrap_or_default();
    !FOREIGN.contains(&namespace) && !is_test_only(name)
}

/// Every kyubi action is documented, builds by name and is reachable.
#[gpui::test]
fn every_kyubi_action_is_documented_buildable_and_reachable(cx: &mut TestAppContext) {
    let (_, cx) = workspace_with(cx, KeymapPreset::Vim);
    let bound: BTreeSet<&'static str> = PRESETS
        .into_iter()
        .flat_map(|preset| {
            crate::keymap::defaults(preset)
                .into_iter()
                .map(|d| d.action.name())
        })
        .collect();
    // Where the palette offers each is `palette_tests`' to check.
    let listed: BTreeSet<&'static str> = super::palette_tests::reached().collect();
    assert!(!listed.is_empty(), "the palette lists actions");

    let (checked, problems) = cx.update(|_, cx| {
        let docs = cx.action_documentation().clone();
        let names: Vec<&'static str> = cx.all_action_names().to_vec();
        let mut generator = schemars::generate::SchemaSettings::draft2020_12().into_generator();
        let mut checked = 0_usize;
        let mut problems = Vec::new();
        for name in names {
            if !is_kyubis(name) {
                continue;
            }
            checked += 1;
            if docs.get(name).is_none_or(|d| d.trim().is_empty()) {
                problems.push(format!("{name}: no documentation"));
            }
            let builds = cx.build_action(name, None).is_ok();
            let schema = cx
                .action_schema_by_name(name, &mut generator)
                .flatten()
                .is_some();
            if !builds && !schema {
                problems.push(format!(
                    "{name}: builds neither without arguments nor from a schema"
                ));
            }
            let excepted = UNREACHED.iter().any(|(n, _, _)| *n == name);
            if !excepted && !bound.contains(name) && !listed.contains(name) {
                problems.push(format!(
                    "{name}: reached by no default binding and not in the palette"
                ));
            }
        }
        (checked, problems)
    });
    assert!(checked > 0, "the registry holds kyubi's actions");
    assert_eq!(problems, Vec::<String>::new());
    // An exception names an action the registry still holds, and in each
    // preset the keyboard's way to the same effect is bound or, as the
    // `standard` preset leaves the bare keys out, in the palette.
    cx.update(|_, cx| {
        for (name, _, keyboard) in UNREACHED {
            assert!(cx.all_action_names().contains(name), "{name} is gone");
            for preset in PRESETS {
                // What `ctrl-c` stands for is asked only where it does (D569).
                if *name == "app::Escape" && preset == KeymapPreset::Standard {
                    continue;
                }
                let bound_here: BTreeSet<&'static str> = crate::keymap::defaults(preset)
                    .into_iter()
                    .map(|d| d.action.name())
                    .collect();
                for relative in *keyboard {
                    assert!(
                        bound_here.contains(relative) || listed.contains(relative),
                        "{name}: {relative} is reached in {preset:?}"
                    );
                }
            }
        }
    });
}
