// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The default keymap, in its two presets (D28): the vim-like preset, from
//! the tables in [ui-and-keyboard.md](../../docs/ui-and-keyboard.md#default-keymap),
//! and the chord-only `standard` preset
//! ([The standard preset](../../docs/ui-and-keyboard.md#the-standard-preset),
//! D50). Bindings whose first keystroke is a bare printable key carry
//! `!Input`, and every `ctrl-w` sequence is bound `TabGroup && !Input`. They
//! are bound after `gpui_component::init`, so they win over the components'
//! at equal depth. The user keymap file and its loader come later.
//!
//! One table holds every row, each marked with the presets that have it:
//! [`bind_preset`] binds a preset's rows, and [`texts`] gives the same rows
//! as written here, for the startup check that finds a module binding one
//! of them again (`kyubi_feature_api::registry::Modules::check`). Which
//! rows a preset has is data, not a rule: the `standard` preset leaves out
//! every row whose first keystroke is a bare printable key or `space`, and
//! `ctrl-,`, and adds D50's chords (`secondary-,` in place of `ctrl-,`),
//! which a test checks against GPUI's parse.

use std::rc::Rc;

use gpui::{Action, App, Global, KeyBinding, KeyBindingContextPredicate};
use kyubi_feature_api::keys::BindingError;
use kyubi_settings::groups::KeymapPreset;

use crate::accounts::{self, navigator};
use crate::actions::{self, RegionArg, Side};
use crate::settings_editor;
use crate::workspace::event_panel_actions as event;
use crate::workspace::source_actions as source;

/// One binding of the default keymap, as the table writes it.
pub struct DefaultBinding {
    /// The keystrokes, such as `ctrl-w h`.
    pub keystrokes: &'static str,
    /// The key-context predicate.
    pub context: &'static str,
    /// The action, with its arguments.
    pub action: Box<dyn Action>,
}

impl std::fmt::Debug for DefaultBinding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DefaultBinding")
            .field("keystrokes", &self.keystrokes)
            .field("context", &self.context)
            .field("action", &self.action.name())
            .finish()
    }
}

/// The presets a row of the table belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Presets {
    /// Both presets.
    Both,
    /// The vim-like preset alone: a bare printable key or a `space`
    /// sequence.
    VimLike,
    /// The `standard` preset alone: D50's chords.
    Standard,
}

impl Presets {
    /// Whether `preset` has the row.
    fn has(self, preset: KeymapPreset) -> bool {
        matches!(
            (self, preset),
            (Self::Both, _)
                | (Self::VimLike, KeymapPreset::VimLike)
                | (Self::Standard, KeymapPreset::Standard)
        )
    }
}

/// One row of the table.
struct Row {
    presets: Presets,
    binding: DefaultBinding,
}

fn row(
    presets: Presets,
    keystrokes: &'static str,
    action: impl Action,
    context: &'static str,
) -> Row {
    Row {
        presets,
        binding: DefaultBinding {
            keystrokes,
            context,
            action: Box::new(action),
        },
    }
}

/// A row of both presets.
fn both(keystrokes: &'static str, action: impl Action, context: &'static str) -> Row {
    row(Presets::Both, keystrokes, action, context)
}

/// A row of the vim-like preset alone.
fn vim(keystrokes: &'static str, action: impl Action, context: &'static str) -> Row {
    row(Presets::VimLike, keystrokes, action, context)
}

/// A row of the `standard` preset alone.
fn standard(keystrokes: &'static str, action: impl Action, context: &'static str) -> Row {
    row(Presets::Standard, keystrokes, action, context)
}

/// The default bindings of `preset`, in the order they are bound.
pub fn defaults(preset: KeymapPreset) -> Vec<DefaultBinding> {
    rows()
        .into_iter()
        .filter(|r| r.presets.has(preset))
        .map(|r| r.binding)
        .collect()
}

/// The default bindings of `preset` as (context, keystrokes), each as the
/// table writes it: the core's part of the startup duplicate check.
pub fn texts(preset: KeymapPreset) -> Vec<(&'static str, &'static str)> {
    defaults(preset)
        .into_iter()
        .map(|d| (d.context, d.keystrokes))
        .collect()
}

/// The default bindings that did not load, by action name: none, unless
/// the table holds keystrokes or a predicate GPUI cannot parse, which a
/// test of each preset rules out. Such a row is left out of the keymap.
#[derive(Debug, Default)]
pub struct DefaultFailures(pub Vec<(&'static str, BindingError)>);

impl Global for DefaultFailures {}

/// Binds the vim-like preset, the default (D28).
pub fn bind_defaults(cx: &mut App) {
    bind_preset(cx, KeymapPreset::VimLike);
}

/// Binds `preset`'s default keymap, with `KeyBinding::load`, which resolves
/// `secondary-` for the operating system, and records each row that did
/// not load in [`DefaultFailures`].
pub fn bind_preset(cx: &mut App, preset: KeymapPreset) {
    let mut bindings = Vec::new();
    let mut failures = Vec::new();
    for d in defaults(preset) {
        let name = d.action.name();
        match load(d, cx) {
            Ok(binding) => bindings.push(binding),
            Err(e) => failures.push((name, e)),
        }
    }
    cx.bind_keys(bindings);
    cx.set_global(DefaultFailures(failures));
}

fn load(d: DefaultBinding, cx: &App) -> Result<KeyBinding, BindingError> {
    let context = KeyBindingContextPredicate::parse(d.context)
        .map_err(|e| BindingError::Context(e.into()))?;
    KeyBinding::load(
        d.keystrokes,
        d.action,
        Some(Rc::new(context)),
        false,
        None,
        cx,
    )
    .map_err(BindingError::Keystrokes)
}

/// Every row of both presets, in the order they are bound.
fn rows() -> Vec<Row> {
    const WS: &str = "Workspace && !Input";
    const TG: &str = "TabGroup && !Input";
    const PAL: &str = "Palette > Input";
    const NAV: &str = "Navigator && !Input";
    const NAV_FILTER: &str = "NavigatorFilter > Input";
    const SET: &str = "SettingsEditor && !Input";
    const SET_INPUT: &str = "SettingsEditor > Input";
    const TL: &str = "Timeline && !Input";
    const EVENT: &str = "EventPanel && !Input";
    const CONFIRM: &str = "Timeline && confirming && !Input";
    const SEND_AS: &str = "Timeline && send_confirming && !Input";
    const SEND_AS_THREAD: &str = "ThreadPanel && send_confirming && !Input";
    const SOURCE: &str = "EventSource && !Input";
    let mut rows = Vec::new();
    rows.extend([
        both("ctrl-shift-p", actions::palette::Open, "Workspace"),
        both("f1", actions::palette::Open, "Workspace"),
        vim(":", actions::palette::Open, WS),
        both("ctrl-q", actions::Quit, "Workspace"),
        vim("space o r", actions::OpenNavigator, WS),
        vim("space o a", actions::OpenAccountManager, WS),
        vim("space o s", actions::OpenSettings, WS),
        vim("space o l", actions::OpenLog, WS),
        vim("space o f", crate::features::actions::Open, WS),
        vim("space d h", actions::FocusDock { side: Side::Left }, WS),
        vim("space d l", actions::FocusDock { side: Side::Right }, WS),
        vim("space d j", actions::FocusDock { side: Side::Bottom }, WS),
        vim(
            "space d shift-h",
            actions::ToggleDock { side: Side::Left },
            WS,
        ),
        vim(
            "space d shift-l",
            actions::ToggleDock { side: Side::Right },
            WS,
        ),
        vim(
            "space d shift-j",
            actions::ToggleDock { side: Side::Bottom },
            WS,
        ),
        vim(
            "space d a h",
            actions::ToggleDockAutoHide { side: Side::Left },
            WS,
        ),
        vim(
            "space d a l",
            actions::ToggleDockAutoHide { side: Side::Right },
            WS,
        ),
        vim(
            "space d a j",
            actions::ToggleDockAutoHide { side: Side::Bottom },
            WS,
        ),
        // Nothing moves to the left dock, which is the navigator's (D94),
        // so `space m h` and `space m shift-h` are not bound.
        vim(
            "space m l",
            actions::MoveToRegion {
                region: RegionArg::Right,
            },
            WS,
        ),
        vim(
            "space m j",
            actions::MoveToRegion {
                region: RegionArg::Bottom,
            },
            WS,
        ),
        vim(
            "space m c",
            actions::MoveToRegion {
                region: RegionArg::Centre,
            },
            WS,
        ),
        vim(
            "space m shift-l",
            actions::MoveGroupToRegion {
                region: RegionArg::Right,
            },
            WS,
        ),
        vim(
            "space m shift-j",
            actions::MoveGroupToRegion {
                region: RegionArg::Bottom,
            },
            WS,
        ),
        vim(
            "space m shift-c",
            actions::MoveGroupToRegion {
                region: RegionArg::Centre,
            },
            WS,
        ),
        // Without a name, `OpenLayout` lists the layouts in the palette.
        // Saving a layout has no action yet (TODO.md, Workspace, "Named
        // layouts"), so `space w s` is not bound.
        vim("space w o", actions::OpenLayout { name: None }, WS),
        vim("space w r", actions::ResetLayout, WS),
    ]);
    // The `standard` preset's chords for the common `space` actions (D50).
    // They work in text too, so they reach the docks from the composer.
    // Its chord for saving a layout, `secondary-shift-s`, waits on that
    // action (TODO.md, Workspace, "Named layouts").
    rows.extend([
        standard(
            "secondary-shift-h",
            actions::FocusDock { side: Side::Left },
            "Workspace",
        ),
        standard(
            "secondary-shift-l",
            actions::FocusDock { side: Side::Right },
            "Workspace",
        ),
        standard(
            "secondary-shift-j",
            actions::FocusDock { side: Side::Bottom },
            "Workspace",
        ),
        standard("secondary-shift-e", actions::OpenNavigator, "Workspace"),
        standard(
            "secondary-shift-o",
            actions::OpenLayout { name: None },
            "Workspace",
        ),
        standard("secondary-,", actions::OpenSettings, "Workspace"),
    ]);
    rows.extend([
        both("ctrl-w h", actions::FocusLeft, TG),
        both("ctrl-w j", actions::FocusDown, TG),
        both("ctrl-w k", actions::FocusUp, TG),
        both("ctrl-w l", actions::FocusRight, TG),
        both("ctrl-w left", actions::FocusLeft, TG),
        both("ctrl-w down", actions::FocusDown, TG),
        both("ctrl-w up", actions::FocusUp, TG),
        both("ctrl-w right", actions::FocusRight, TG),
        both("ctrl-w w", actions::FocusNext, TG),
        both("ctrl-w shift-w", actions::FocusPrev, TG),
        both("ctrl-w d", actions::ToggleDockFocus, TG),
        both("ctrl-w p", actions::FocusPreviousGroup, TG),
        both("ctrl-w v", actions::SplitRight, TG),
        both("ctrl-w s", actions::SplitDown, TG),
        both("ctrl-w shift-v", actions::SplitOutRight, TG),
        both("ctrl-w shift-s", actions::SplitOutDown, TG),
        both("ctrl-w m", actions::Merge, TG),
        both("ctrl-w x", actions::SwapNext, TG),
        both("ctrl-w shift-x", actions::FlipAxis, TG),
        both("ctrl-w r", actions::RotateForward, TG),
        both("ctrl-w shift-r", actions::RotateBack, TG),
        both("ctrl-w q", actions::Close, TG),
        both("ctrl-w c", actions::Close, TG),
        both("ctrl-w shift-q", actions::CloseGroup, TG),
        both("ctrl-w shift-o", actions::CloseOthers, TG),
        both("ctrl-w o", actions::ToggleZoom, TG),
        both("ctrl-w z", actions::ToggleZoom, TG),
        both("ctrl-w shift-c", actions::Collapse, TG),
        both("ctrl-w =", actions::Equalize, TG),
        both("ctrl-w <", actions::Narrower, TG),
        both("ctrl-w >", actions::Wider, TG),
        both("ctrl-w -", actions::Shorter, TG),
        both("ctrl-w +", actions::Taller, TG),
        both("ctrl-tab", actions::NextTab, "TabGroup"),
        both("ctrl-shift-tab", actions::PrevTab, "TabGroup"),
        vim("g t", actions::NextTab, TG),
        vim("g shift-t", actions::PrevTab, TG),
        both("up", actions::palette::SelectPrev, PAL),
        both("down", actions::palette::SelectNext, PAL),
        both("ctrl-p", actions::palette::SelectPrev, PAL),
        both("ctrl-n", actions::palette::SelectNext, PAL),
        both("enter", actions::palette::Confirm, PAL),
        both("escape", actions::palette::Close, PAL),
    ]);
    // The navigator (ui-and-keyboard.md, Default keymap: Navigator), the
    // timeline and the composer.
    rows.extend([
        vim("j", navigator::SelectNext, NAV),
        both("down", navigator::SelectNext, NAV),
        vim("k", navigator::SelectPrev, NAV),
        both("up", navigator::SelectPrev, NAV),
        vim("a", navigator::NextAccount, NAV),
        vim("shift-a", navigator::PrevAccount, NAV),
        vim("]", navigator::NextTab, NAV),
        vim("[", navigator::PrevTab, NAV),
        both("enter", navigator::Open, NAV),
        vim("o", navigator::Open, NAV),
        vim("p", navigator::Preview, NAV),
        vim("l", navigator::Expand, NAV),
        both("right", navigator::Expand, NAV),
        vim("h", navigator::Collapse, NAV),
        both("left", navigator::Collapse, NAV),
        vim("z", navigator::ToggleFold, NAV),
        vim("/", navigator::FocusFilter, NAV),
        both("down", navigator::SelectNext, NAV_FILTER),
        both("up", navigator::SelectPrev, NAV_FILTER),
        both("enter", navigator::Open, NAV_FILTER),
        both("escape", navigator::ClearFilter, NAV_FILTER),
        vim("space n r", navigator::RevealFocused, WS),
        vim("v", navigator::OpenRight, NAV),
        vim("s", navigator::OpenBelow, NAV),
        vim("i", accounts::FocusComposer, TL),
        vim("a", accounts::FocusComposer, TL),
        both(
            "enter",
            accounts::composer::Send::default(),
            "Composer > Input",
        ),
        both(
            "secondary-enter",
            accounts::composer::Send { secondary: true },
            "Composer > Input",
        ),
        both("escape", accounts::composer::Leave, "Composer > Input"),
    ]);
    // The timeline's rows (ui-and-keyboard.md, Default keymap: Timeline and
    // TimelineEvent), and the confirmation before acting on a row decrypted
    // with another account's keys (D46), which the panel's context names
    // `confirming` while it waits.
    rows.extend([
        vim("j", accounts::SelectNextRow, TL),
        both("down", accounts::SelectNextRow, TL),
        vim("k", accounts::SelectPrevRow, TL),
        both("up", accounts::SelectPrevRow, TL),
        vim("g g", accounts::SelectOldestRow, TL),
        both("home", accounts::SelectOldestRow, TL),
        vim("shift-g", accounts::SelectNewestRow, TL),
        both("end", accounts::SelectNewestRow, TL),
        // The event panel's moves, as the timeline's (D68, D25).
        vim("j", event::SelectNextRow, EVENT),
        both("down", event::SelectNextRow, EVENT),
        vim("k", event::SelectPrevRow, EVENT),
        both("up", event::SelectPrevRow, EVENT),
        vim("g g", event::SelectOldestRow, EVENT),
        both("home", event::SelectOldestRow, EVENT),
        vim("shift-g", event::SelectNewestRow, EVENT),
        both("end", event::SelectNewestRow, EVENT),
        vim("r", accounts::Reply, TL),
        vim(">", accounts::Quote, TL),
        vim("g s", accounts::ViewSource, TL),
        vim("g c", accounts::CopySource, TL),
        // The source panel's copy and its scrolling (`source.rs`); its
        // paging keys wait on Q272, as the timeline's do.
        vim("g c", accounts::CopySource, SOURCE),
        vim("j", source::ScrollDown, SOURCE),
        both("down", source::ScrollDown, SOURCE),
        vim("k", source::ScrollUp, SOURCE),
        both("up", source::ScrollUp, SOURCE),
        vim("g g", source::ScrollToTop, SOURCE),
        both("home", source::ScrollToTop, SOURCE),
        vim("shift-g", source::ScrollToBottom, SOURCE),
        both("end", source::ScrollToBottom, SOURCE),
        vim("g r", accounts::SelectThreadRoot::default(), TL),
        vim(
            "+",
            accounts::React {
                key: "\u{1f44d}".to_owned(),
            },
            TL,
        ),
        both("enter", accounts::pooled_row::Continue, CONFIRM),
        vim("o", accounts::pooled_row::OpenInDecrypter, CONFIRM),
        both("escape", accounts::pooled_row::Cancel, CONFIRM),
        both("enter", accounts::send_as::Confirm, SEND_AS),
        both("escape", accounts::send_as::Cancel, SEND_AS),
        both("enter", accounts::send_as::Confirm, SEND_AS_THREAD),
        both("escape", accounts::send_as::Cancel, SEND_AS_THREAD),
    ]);
    // Hint mode (ui-and-keyboard.md, Hint mode). Not inside its own overlay,
    // where `f` is a letter of the default alphabet.
    {
        use crate::workspace::hint_actions as hint;
        const HINT: &str = "Workspace && !Input && !HintMode";
        rows.extend([
            vim("f", hint::Start, HINT),
            vim("shift-f", hint::StartSplit, HINT),
            vim("space l t", hint::SetTarget, HINT),
            vim("space l f", hint::ToggleFilter, HINT),
        ]);
    }
    // The first Matrix link of the selected message, opened in the app
    // (ui-and-keyboard.md, Mouse gestures and their keyboard equivalents).
    // Not while a pooled row's confirmation is open, where `o` opens the
    // row in the decrypting account.
    rows.push(vim(
        "o",
        crate::workspace::rich_text_actions::OpenLink::default(),
        "Timeline && !Input && !confirming",
    ));
    // The selected message's spoilers, revealed or masked again
    // (ui-and-keyboard.md, Rich text). `standard` reaches it from the
    // palette (D50).
    rows.push(vim(
        "g h",
        crate::workspace::rich_text_actions::ToggleSpoilers::default(),
        TL,
    ));
    // The selected row's permalink (ui-and-keyboard.md, Default keymap:
    // TimelineEvent). `standard` reaches it from the palette (D50).
    rows.push(vim(
        "shift-y",
        crate::workspace::link_actions::CopyPermalink,
        TL,
    ));
    // A link's question (privacy-and-security.md, Links and permalinks),
    // which the panel's context names `link_asking` while it waits.
    {
        use crate::workspace::link_actions as link;
        const LINK: &str = "Timeline && link_asking && !Input";
        rows.extend([
            both("enter", link::Confirm, LINK),
            both("ctrl-c", link::Copy, LINK),
            vim("c", link::Copy, LINK),
            both("escape", link::Cancel, LINK),
        ]);
    }
    // The pinned-events list of a timeline panel, offered where the pins
    // module is active for the account, and the report dialog, whose field
    // pushes `Input` inside `ReportDialog` (features-and-mscs.md, Pinned
    // events and Reporting).
    {
        use crate::workspace::members_actions as members;
        use crate::workspace::pins_actions as pins;
        use crate::workspace::report_dialog_actions as report;
        const REPORT: &str = "ReportDialog > Input";
        const SIDEBAR: &str = "MembersSidebar && !Input && !chat_asking";
        const MEMBERS: &str = "Members && !Input";

        rows.extend([
            vim("space o p", pins::ShowPinned, TL),
            vim("space o m", members::OpenMembers, TL),
            vim("m", members::ToggleMembers, TL),
            vim("shift-m", members::FocusMembers, TL),
            vim("m", members::ToggleMembers, SIDEBAR),
            both("escape", members::LeaveSidebar, SIDEBAR),
            vim("j", members::SelectNext, MEMBERS),
            both("down", members::SelectNext, MEMBERS),
            vim("k", members::SelectPrev, MEMBERS),
            both("up", members::SelectPrev, MEMBERS),
            vim("r", members::Refresh, MEMBERS),
            vim("]", pins::NextPinned, TL),
            vim("[", pins::PrevPinned, TL),
            vim("g p", pins::GoToPinned, TL),
            both("enter", report::Send, REPORT),
            both("escape", report::Cancel, REPORT),
        ]);
    }
    // The members view's memberships, filter field and direct rooms
    // (ui-and-keyboard.md, Views): the field pushes `Input` inside
    // `MembersFilter`, and the question before a new direct chat names the
    // panel's context `chat_asking` while it waits. In `standard`, `enter`
    // opens the direct room or answers the question, `escape` drops it, and
    // the field's keys are the same; the palette reaches the rest.
    {
        use crate::workspace::members_actions as members;
        const MEMBERS: &str = "Members && !Input";
        const OPEN: &str = "Members && !Input && !chat_asking";
        const ASKING: &str = "Members && chat_asking && !Input";
        const FILTER: &str = "MembersFilter > Input";
        rows.extend([
            vim("]", members::NextMembership, MEMBERS),
            vim("[", members::PrevMembership, MEMBERS),
            vim("/", members::FocusFilter, MEMBERS),
            both("enter", members::OpenChat, OPEN),
            vim("o", members::OpenChat, OPEN),
            vim("l", members::OpenChat, OPEN),
            both("enter", members::StartDm, ASKING),
            both("escape", members::CancelStartDm, ASKING),
            both("escape", members::ClearFilter, FILTER),
            both("enter", members::LeaveFilter, FILTER),
        ]);
    }
    // The verification panel (`workspace/verification.rs`), its recovery
    // key while it is shown (`key_shown`), and the recovery-key field, which
    // pushes `Input` inside `RecoveryEntry`. In `standard`, the arrows select
    // and the field's `enter` and `escape` are the same; the palette reaches
    // the rest, which have no chord yet.
    {
        use crate::workspace::verification_actions as verification;
        const VERIFY: &str = "Verification && !Input";
        const KEY_SHOWN: &str = "Verification && key_shown && !Input";
        const ENTRY: &str = "RecoveryEntry > Input";
        const MEMBERS: &str = "Members && !Input";
        rows.extend([
            vim("space o v", verification::Open::default(), WS),
            vim("j", verification::SelectNext, VERIFY),
            both("down", verification::SelectNext, VERIFY),
            vim("k", verification::SelectPrev, VERIFY),
            both("up", verification::SelectPrev, VERIFY),
            vim("a", verification::Accept, VERIFY),
            vim("s", verification::StartSas, VERIFY),
            vim("shift-a", verification::AcceptSas, VERIFY),
            vim("y", verification::Confirm, VERIFY),
            vim("x", verification::Cancel, VERIFY),
            vim("v", verification::VerifyDevice, VERIFY),
            vim("shift-r", verification::SetUpRecovery, VERIFY),
            vim("e", verification::EnterRecoveryKey, VERIFY),
            vim("c", verification::CopyRecoveryKey, KEY_SHOWN),
            vim("d", verification::DismissRecoveryKey, KEY_SHOWN),
            both("enter", verification::SubmitRecoveryKey, ENTRY),
            both("escape", verification::CancelRecoveryKey, ENTRY),
            vim("shift-v", verification::RequestVerification, MEMBERS),
        ]);
    }
    // Inviting to a timeline's room, and the choices for a failed invite
    // (accounts-and-crypto.md, When the history share fails): the dialog's
    // field pushes `Input` inside `InviteDialog`. In `standard` the field's
    // keys are the same and the palette reaches the rest.
    {
        use crate::workspace::invite_actions as invite;
        const DIALOG: &str = "InviteDialog > Input";
        rows.extend([
            vim("space i u", invite::Open, TL),
            vim("space i r", invite::RetryWithHistory::default(), TL),
            vim("space i w", invite::SendWithoutHistory::default(), TL),
            both("enter", invite::Send, DIALOG),
            both("escape", invite::Cancel, DIALOG),
        ]);
    }
    // The poll dialog (`polls::Create` from the palette): its two fields
    // push `Input` inside `PollQuestion` and `PollAnswer`.
    {
        use crate::workspace::poll_dialog_actions as poll;
        const QUESTION: &str = "PollQuestion > Input";
        const ANSWER: &str = "PollAnswer > Input";
        rows.extend([
            both("enter", poll::Next, QUESTION),
            both("enter", poll::AddAnswer, ANSWER),
        ]);
        rows.extend([QUESTION, ANSWER].into_iter().flat_map(|field| {
            [
                both("ctrl-enter", poll::Send, field),
                both("escape", poll::Cancel, field),
                both("alt-x", poll::RemoveAnswer, field),
                both("alt-d", poll::ToggleDisclosed, field),
                both("alt-up", poll::MoreSelections, field),
                both("alt-down", poll::FewerSelections, field),
            ]
        }));
    }
    // Attaching a file from the composer (ui-and-keyboard.md, Composer),
    // and the attachment review dialog, whose caption field pushes `Input`
    // inside `AttachmentCaption`.
    {
        use crate::workspace::attachment_review_actions as review;
        const CAPTION: &str = "AttachmentCaption > Input";
        rows.extend([
            both(
                "secondary-u",
                accounts::composer::Attach::default(),
                "Composer",
            ),
            both("ctrl-enter", review::Send, CAPTION),
            both("escape", review::Cancel, CAPTION),
            both("alt-n", review::ToggleKeepName, CAPTION),
            both("alt-q", review::ToggleOriginalQuality, CAPTION),
            both("alt-c", review::ConfirmFindings, CAPTION),
        ]);
    }
    // The account manager: its list, and its device-rename dialog, whose
    // warning keeps the keys on the panel (`renaming`) and whose name field
    // pushes `Input` inside `DeviceRenameName`.
    {
        use crate::workspace::account_manager_actions as manager;
        use crate::workspace::device_rename_actions as rename;
        const AM: &str = "AccountManager && !Input";
        const DIALOG: &str = "AccountManager && renaming && !Input";
        const FIELD: &str = "DeviceRenameName > Input";
        // The removal dialog's keys are no bare printable keys, so both
        // presets have them. `shift-d` and `shift-f` type a letter, so they
        // are the vim-like preset's alone, as `r` is; `standard` reaches
        // `account_manager::RemoveAccount` and `ForgetAccount` from the
        // palette (D50: what has no chord stays in the palette).
        const REMOVING: &str = "AccountManager && removing && !Input";
        use crate::workspace::account_removal_actions as removal;
        // The form for a new account: its fields push `Input` inside
        // `AddAccountField` and, the last one, `AddAccountPassword`.
        const ADDING: &str = "AccountManager && adding && !Input";
        const ADD_FIELD: &str = "AddAccountField > Input";
        const ADD_PASSWORD: &str = "AddAccountPassword > Input";
        use crate::workspace::add_account_actions as add;
        rows.extend([ADD_FIELD, ADD_PASSWORD].into_iter().flat_map(|field| {
            [
                both("tab", add::NextField, field),
                both("shift-tab", add::PrevField, field),
                both("alt-h", add::ToggleHomeserver, field),
                both("escape", add::Cancel, field),
            ]
        }));
        rows.extend([
            vim("j", manager::SelectNext, AM),
            both("down", manager::SelectNext, AM),
            vim("k", manager::SelectPrev, AM),
            both("up", manager::SelectPrev, AM),
            vim("a", add::Add, AM),
            both("enter", add::NextField, ADDING),
            both("escape", add::Cancel, ADDING),
            both("enter", add::NextField, ADD_FIELD),
            both("enter", add::Submit, ADD_PASSWORD),
            vim("r", manager::RenameDevice, AM),
            vim("shift-d", manager::RemoveAccount, AM),
            vim("shift-f", manager::ForgetAccount, AM),
            both("enter", removal::Confirm, REMOVING),
            both("ctrl-enter", removal::ConfirmKeyLoss, REMOVING),
            both("alt-r", removal::SetUpRecoveryFirst, REMOVING),
            both("alt-k", removal::KeepSettings, REMOVING),
            both("escape", removal::Cancel, REMOVING),
            both("enter", rename::Continue, DIALOG),
            both("escape", rename::Cancel, DIALOG),
            both("enter", rename::Submit, FIELD),
            both("alt-g", rename::Generate, FIELD),
            both("ctrl-enter", rename::SendAnyway, FIELD),
            both("escape", rename::Cancel, FIELD),
        ]);
    }
    // The settings editor (ui-and-keyboard.md, Default keymap: SettingsEditor).
    // The `standard` preset opens settings with `secondary-,` instead.
    rows.extend([
        vim("ctrl-,", actions::OpenSettings, "Workspace"),
        vim("j", settings_editor::SelectNext, SET),
        both("down", settings_editor::SelectNext, SET),
        vim("k", settings_editor::SelectPrev, SET),
        both("up", settings_editor::SelectPrev, SET),
        vim("]", settings_editor::NextTarget, SET),
        vim("[", settings_editor::PrevTarget, SET),
        both("enter", settings_editor::Edit, SET),
        vim("e", settings_editor::Edit, SET),
        vim("x", settings_editor::Reset, SET),
        both("enter", settings_editor::Apply, SET_INPUT),
        both("escape", settings_editor::Cancel, SET_INPUT),
    ]);
    // The latest desktop notification's room (D62), as activating it does.
    rows.extend([
        vim("space o n", crate::notify::actions::Open::default(), WS),
        vim(
            "space n d",
            crate::notify::actions::DoNotDisturb::default(),
            WS,
        ),
    ]);
    // The space browser's bindings are the spaces module's
    // (`kyubi-feature-spaces`), loaded after these.
    // `1` to `9` browse that account of the rail.
    rows.extend(
        DIGITS
            .into_iter()
            .zip(1..)
            .map(|(digit, account)| vim(digit, navigator::BrowseAccount { account }, NAV)),
    );
    rows
}

/// The digit keys `1` to `9`, as the table writes them.
const DIGITS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];

#[cfg(test)]
mod tests;
