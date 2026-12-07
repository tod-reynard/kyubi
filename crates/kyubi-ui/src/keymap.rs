// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The default keymap, the vim-like preset (D28), from the tables in
//! [ui-and-keyboard.md](../../docs/ui-and-keyboard.md#default-keymap).
//! Bindings whose first keystroke is a bare printable key carry `!Input`,
//! and every `ctrl-w` sequence is bound `TabGroup && !Input`. They are bound
//! after `gpui_component::init`, so they win over the components' at equal
//! depth. The user keymap file and its loader come later.

use gpui::{App, KeyBinding};

use crate::accounts::{self, navigator};
use crate::actions::{self, RegionArg, Side};
use crate::settings_editor;

/// Binds kyubi's default keymap.
pub fn bind_defaults(cx: &mut App) {
    const WS: Option<&str> = Some("Workspace && !Input");
    const TG: Option<&str> = Some("TabGroup && !Input");
    const PAL: Option<&str> = Some("Palette > Input");
    const NAV: Option<&str> = Some("Navigator && !Input");
    const SET: Option<&str> = Some("SettingsEditor && !Input");
    const SET_INPUT: Option<&str> = Some("SettingsEditor > Input");
    const TL: Option<&str> = Some("Timeline && !Input");
    const CONFIRM: Option<&str> = Some("Timeline && confirming && !Input");
    const SEND_AS: Option<&str> = Some("Timeline && send_confirming && !Input");
    const SEND_AS_THREAD: Option<&str> = Some("ThreadPanel && send_confirming && !Input");
    cx.bind_keys([
        KeyBinding::new("ctrl-shift-p", actions::palette::Open, Some("Workspace")),
        KeyBinding::new("f1", actions::palette::Open, Some("Workspace")),
        KeyBinding::new(":", actions::palette::Open, WS),
        KeyBinding::new("ctrl-q", actions::Quit, Some("Workspace")),
        KeyBinding::new("space o r", actions::OpenNavigator, WS),
        KeyBinding::new("space o a", actions::OpenAccountManager, WS),
        KeyBinding::new("space o s", actions::OpenSettings, WS),
        KeyBinding::new("space o l", actions::OpenLog, WS),
        KeyBinding::new("space d h", actions::FocusDock { side: Side::Left }, WS),
        KeyBinding::new("space d l", actions::FocusDock { side: Side::Right }, WS),
        KeyBinding::new("space d j", actions::FocusDock { side: Side::Bottom }, WS),
        KeyBinding::new(
            "space d shift-h",
            actions::ToggleDock { side: Side::Left },
            WS,
        ),
        KeyBinding::new(
            "space d shift-l",
            actions::ToggleDock { side: Side::Right },
            WS,
        ),
        KeyBinding::new(
            "space d shift-j",
            actions::ToggleDock { side: Side::Bottom },
            WS,
        ),
        KeyBinding::new(
            "space d a h",
            actions::ToggleDockAutoHide { side: Side::Left },
            WS,
        ),
        KeyBinding::new(
            "space d a l",
            actions::ToggleDockAutoHide { side: Side::Right },
            WS,
        ),
        KeyBinding::new(
            "space d a j",
            actions::ToggleDockAutoHide { side: Side::Bottom },
            WS,
        ),
        KeyBinding::new(
            "space m h",
            actions::MoveToRegion {
                region: RegionArg::Left,
            },
            WS,
        ),
        KeyBinding::new(
            "space m l",
            actions::MoveToRegion {
                region: RegionArg::Right,
            },
            WS,
        ),
        KeyBinding::new(
            "space m j",
            actions::MoveToRegion {
                region: RegionArg::Bottom,
            },
            WS,
        ),
        KeyBinding::new(
            "space m c",
            actions::MoveToRegion {
                region: RegionArg::Centre,
            },
            WS,
        ),
        KeyBinding::new(
            "space m shift-h",
            actions::MoveGroupToRegion {
                region: RegionArg::Left,
            },
            WS,
        ),
        KeyBinding::new(
            "space m shift-l",
            actions::MoveGroupToRegion {
                region: RegionArg::Right,
            },
            WS,
        ),
        KeyBinding::new(
            "space m shift-j",
            actions::MoveGroupToRegion {
                region: RegionArg::Bottom,
            },
            WS,
        ),
        KeyBinding::new(
            "space m shift-c",
            actions::MoveGroupToRegion {
                region: RegionArg::Centre,
            },
            WS,
        ),
        KeyBinding::new("ctrl-w h", actions::FocusLeft, TG),
        KeyBinding::new("ctrl-w j", actions::FocusDown, TG),
        KeyBinding::new("ctrl-w k", actions::FocusUp, TG),
        KeyBinding::new("ctrl-w l", actions::FocusRight, TG),
        KeyBinding::new("ctrl-w left", actions::FocusLeft, TG),
        KeyBinding::new("ctrl-w down", actions::FocusDown, TG),
        KeyBinding::new("ctrl-w up", actions::FocusUp, TG),
        KeyBinding::new("ctrl-w right", actions::FocusRight, TG),
        KeyBinding::new("ctrl-w w", actions::FocusNext, TG),
        KeyBinding::new("ctrl-w shift-w", actions::FocusPrev, TG),
        KeyBinding::new("ctrl-w d", actions::ToggleDockFocus, TG),
        KeyBinding::new("ctrl-w p", actions::FocusPreviousGroup, TG),
        KeyBinding::new("ctrl-w v", actions::SplitRight, TG),
        KeyBinding::new("ctrl-w s", actions::SplitDown, TG),
        KeyBinding::new("ctrl-w shift-v", actions::SplitOutRight, TG),
        KeyBinding::new("ctrl-w shift-s", actions::SplitOutDown, TG),
        KeyBinding::new("ctrl-w m", actions::Merge, TG),
        KeyBinding::new("ctrl-w x", actions::SwapNext, TG),
        KeyBinding::new("ctrl-w shift-x", actions::FlipAxis, TG),
        KeyBinding::new("ctrl-w r", actions::RotateForward, TG),
        KeyBinding::new("ctrl-w shift-r", actions::RotateBack, TG),
        KeyBinding::new("ctrl-w q", actions::Close, TG),
        KeyBinding::new("ctrl-w c", actions::Close, TG),
        KeyBinding::new("ctrl-w shift-q", actions::CloseGroup, TG),
        KeyBinding::new("ctrl-w shift-o", actions::CloseOthers, TG),
        KeyBinding::new("ctrl-w o", actions::ToggleZoom, TG),
        KeyBinding::new("ctrl-w z", actions::ToggleZoom, TG),
        KeyBinding::new("ctrl-w shift-c", actions::Collapse, TG),
        KeyBinding::new("ctrl-w =", actions::Equalize, TG),
        KeyBinding::new("ctrl-w <", actions::Narrower, TG),
        KeyBinding::new("ctrl-w >", actions::Wider, TG),
        KeyBinding::new("ctrl-w -", actions::Shorter, TG),
        KeyBinding::new("ctrl-w +", actions::Taller, TG),
        KeyBinding::new("ctrl-tab", actions::NextTab, Some("TabGroup")),
        KeyBinding::new("ctrl-shift-tab", actions::PrevTab, Some("TabGroup")),
        KeyBinding::new("g t", actions::NextTab, TG),
        KeyBinding::new("g shift-t", actions::PrevTab, TG),
        KeyBinding::new("up", actions::palette::SelectPrev, PAL),
        KeyBinding::new("down", actions::palette::SelectNext, PAL),
        KeyBinding::new("ctrl-p", actions::palette::SelectPrev, PAL),
        KeyBinding::new("ctrl-n", actions::palette::SelectNext, PAL),
        KeyBinding::new("enter", actions::palette::Confirm, PAL),
        KeyBinding::new("escape", actions::palette::Close, PAL),
    ]);
    // The navigator (ui-and-keyboard.md, Default keymap: Navigator), the
    // timeline and the composer, in a second batch so neither array grows
    // past clippy's large-stack limit.
    cx.bind_keys([
        KeyBinding::new("j", navigator::SelectNext, NAV),
        KeyBinding::new("down", navigator::SelectNext, NAV),
        KeyBinding::new("k", navigator::SelectPrev, NAV),
        KeyBinding::new("up", navigator::SelectPrev, NAV),
        KeyBinding::new("a", navigator::NextAccount, NAV),
        KeyBinding::new("shift-a", navigator::PrevAccount, NAV),
        KeyBinding::new("]", navigator::NextTab, NAV),
        KeyBinding::new("[", navigator::PrevTab, NAV),
        KeyBinding::new("enter", navigator::Open, NAV),
        KeyBinding::new("o", navigator::Open, NAV),
        KeyBinding::new("l", navigator::Open, NAV),
        KeyBinding::new("v", navigator::OpenRight, NAV),
        KeyBinding::new("s", navigator::OpenBelow, NAV),
        KeyBinding::new("i", accounts::FocusComposer, Some("Timeline && !Input")),
        KeyBinding::new("a", accounts::FocusComposer, Some("Timeline && !Input")),
        KeyBinding::new("enter", accounts::composer::Send, Some("Composer > Input")),
        KeyBinding::new(
            "escape",
            accounts::composer::Leave,
            Some("Composer > Input"),
        ),
    ]);
    // The timeline's rows (ui-and-keyboard.md, Default keymap: Timeline and
    // TimelineEvent), and the confirmation before acting on a row decrypted
    // with another account's keys (D46), which the panel's context names
    // `confirming` while it waits.
    cx.bind_keys([
        KeyBinding::new("j", accounts::SelectNextRow, TL),
        KeyBinding::new("down", accounts::SelectNextRow, TL),
        KeyBinding::new("k", accounts::SelectPrevRow, TL),
        KeyBinding::new("up", accounts::SelectPrevRow, TL),
        KeyBinding::new("g g", accounts::SelectOldestRow, TL),
        KeyBinding::new("home", accounts::SelectOldestRow, TL),
        KeyBinding::new("shift-g", accounts::SelectNewestRow, TL),
        KeyBinding::new("end", accounts::SelectNewestRow, TL),
        KeyBinding::new("r", accounts::Reply, TL),
        KeyBinding::new(">", accounts::Quote, TL),
        KeyBinding::new("g s", accounts::ViewSource, TL),
        KeyBinding::new("g c", accounts::CopySource, TL),
        KeyBinding::new("g r", accounts::SelectThreadRoot::default(), TL),
        KeyBinding::new(
            "+",
            accounts::React {
                key: "\u{1f44d}".to_owned(),
            },
            TL,
        ),
        KeyBinding::new("enter", accounts::pooled_row::Continue, CONFIRM),
        KeyBinding::new("o", accounts::pooled_row::OpenInDecrypter, CONFIRM),
        KeyBinding::new("escape", accounts::pooled_row::Cancel, CONFIRM),
        KeyBinding::new("enter", accounts::send_as::Confirm, SEND_AS),
        KeyBinding::new("escape", accounts::send_as::Cancel, SEND_AS),
        KeyBinding::new("enter", accounts::send_as::Confirm, SEND_AS_THREAD),
        KeyBinding::new("escape", accounts::send_as::Cancel, SEND_AS_THREAD),
    ]);
    // Hint mode (ui-and-keyboard.md, Hint mode). Not inside its own overlay,
    // where `f` is a letter of the default alphabet.
    {
        use crate::workspace::hint_actions as hint;
        const HINT: Option<&str> = Some("Workspace && !Input && !HintMode");
        cx.bind_keys([
            KeyBinding::new("f", hint::Start, HINT),
            KeyBinding::new("shift-f", hint::StartSplit, HINT),
            KeyBinding::new("space l t", hint::SetTarget, HINT),
            KeyBinding::new("space l f", hint::ToggleFilter, HINT),
        ]);
    }
    // The first Matrix link of the selected message, opened in the app
    // (ui-and-keyboard.md, Mouse gestures and their keyboard equivalents).
    // Not while a pooled row's confirmation is open, where `o` opens the
    // row in the decrypting account.
    cx.bind_keys([KeyBinding::new(
        "o",
        crate::workspace::rich_text_actions::OpenLink::default(),
        Some("Timeline && !Input && !confirming"),
    )]);
    // The pinned-events list of a timeline panel, offered where the pins
    // module is active for the account, and the report dialog, whose field
    // pushes `Input` inside `ReportDialog` (features-and-mscs.md, Pinned
    // events and Reporting).
    {
        use crate::workspace::members_actions as members;
        use crate::workspace::pins_actions as pins;
        use crate::workspace::report_dialog_actions as report;
        const REPORT: Option<&str> = Some("ReportDialog > Input");
        const MEMBERS: Option<&str> = Some("Members && !Input");

        cx.bind_keys([
            KeyBinding::new("space o p", pins::ShowPinned, TL),
            KeyBinding::new("space o m", members::OpenMembers, TL),
            KeyBinding::new("j", members::SelectNext, MEMBERS),
            KeyBinding::new("down", members::SelectNext, MEMBERS),
            KeyBinding::new("k", members::SelectPrev, MEMBERS),
            KeyBinding::new("up", members::SelectPrev, MEMBERS),
            KeyBinding::new("r", members::Refresh, MEMBERS),
            KeyBinding::new("]", pins::NextPinned, TL),
            KeyBinding::new("[", pins::PrevPinned, TL),
            KeyBinding::new("g p", pins::GoToPinned, TL),
            KeyBinding::new("enter", report::Send, REPORT),
            KeyBinding::new("escape", report::Cancel, REPORT),
        ]);
    }
    // The poll dialog (`polls::Create` from the palette): its two fields
    // push `Input` inside `PollQuestion` and `PollAnswer`.
    {
        use crate::workspace::poll_dialog_actions as poll;
        const QUESTION: Option<&str> = Some("PollQuestion > Input");
        const ANSWER: Option<&str> = Some("PollAnswer > Input");
        cx.bind_keys([
            KeyBinding::new("enter", poll::Next, QUESTION),
            KeyBinding::new("enter", poll::AddAnswer, ANSWER),
        ]);
        cx.bind_keys([QUESTION, ANSWER].into_iter().flat_map(|field| {
            [
                KeyBinding::new("ctrl-enter", poll::Send, field),
                KeyBinding::new("escape", poll::Cancel, field),
                KeyBinding::new("alt-x", poll::RemoveAnswer, field),
                KeyBinding::new("alt-d", poll::ToggleDisclosed, field),
                KeyBinding::new("alt-up", poll::MoreSelections, field),
                KeyBinding::new("alt-down", poll::FewerSelections, field),
            ]
        }));
    }
    // The account manager: its list, and its device-rename dialog, whose
    // warning keeps the keys on the panel (`renaming`) and whose name field
    // pushes `Input` inside `DeviceRenameName`.
    {
        use crate::workspace::account_manager_actions as manager;
        use crate::workspace::device_rename_actions as rename;
        const AM: Option<&str> = Some("AccountManager && !Input");
        const DIALOG: Option<&str> = Some("AccountManager && renaming && !Input");
        const FIELD: Option<&str> = Some("DeviceRenameName > Input");
        cx.bind_keys([
            KeyBinding::new("j", manager::SelectNext, AM),
            KeyBinding::new("down", manager::SelectNext, AM),
            KeyBinding::new("k", manager::SelectPrev, AM),
            KeyBinding::new("up", manager::SelectPrev, AM),
            KeyBinding::new("r", manager::RenameDevice, AM),
            KeyBinding::new("enter", rename::Continue, DIALOG),
            KeyBinding::new("escape", rename::Cancel, DIALOG),
            KeyBinding::new("enter", rename::Submit, FIELD),
            KeyBinding::new("alt-g", rename::Generate, FIELD),
            KeyBinding::new("ctrl-enter", rename::SendAnyway, FIELD),
            KeyBinding::new("escape", rename::Cancel, FIELD),
        ]);
    }
    // The settings editor (ui-and-keyboard.md, Default keymap: SettingsEditor).
    cx.bind_keys([
        KeyBinding::new("ctrl-,", actions::OpenSettings, Some("Workspace")),
        KeyBinding::new("j", settings_editor::SelectNext, SET),
        KeyBinding::new("down", settings_editor::SelectNext, SET),
        KeyBinding::new("k", settings_editor::SelectPrev, SET),
        KeyBinding::new("up", settings_editor::SelectPrev, SET),
        KeyBinding::new("]", settings_editor::NextTarget, SET),
        KeyBinding::new("[", settings_editor::PrevTarget, SET),
        KeyBinding::new("enter", settings_editor::Edit, SET),
        KeyBinding::new("e", settings_editor::Edit, SET),
        KeyBinding::new("x", settings_editor::Reset, SET),
        KeyBinding::new("enter", settings_editor::Apply, SET_INPUT),
        KeyBinding::new("escape", settings_editor::Cancel, SET_INPUT),
    ]);
    // The latest desktop notification's room (D62), as activating it does.
    cx.bind_keys([
        KeyBinding::new("space o n", crate::notify::actions::Open::default(), WS),
        KeyBinding::new(
            "space n d",
            crate::notify::actions::DoNotDisturb::default(),
            WS,
        ),
    ]);
    // The space browser's bindings are the spaces module's
    // (`kyubi-feature-spaces`), loaded after these.
    // `1` to `9` browse that account of the rail.
    cx.bind_keys((1..=9).map(|n| {
        KeyBinding::new(
            DIGITS.get(n - 1).copied().unwrap_or("9"),
            navigator::BrowseAccount { account: n },
            NAV,
        )
    }));
}

/// The digit keys `1` to `9`, as `KeyBinding::new` takes them.
const DIGITS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];
