// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The default keymap, in its three presets, each complete by itself
//! (D566): `kyubi`, the default (D101, its chords D119's;
//! [The kyubi preset](../../docs/ui-and-keyboard.md#the-kyubi-preset));
//! `standard`, the keys of an ordinary desktop application
//! ([The standard preset](../../docs/ui-and-keyboard.md#the-standard-preset),
//! D50, D568); and `vim`
//! ([Vim keys](../../docs/ui-and-keyboard.md#vim-keys), D560 to D567).
//! Bindings whose first keystroke is a bare printable key carry `!Input`.
//! They are bound after `gpui_component::init`, so they win over the
//! components' at equal depth.
//! The user's keymap file ([`user`]) is bound after them.
//!
//! One table holds every row, each marked with the presets that have it:
//! [`bind_preset`] binds the rows of a choice, and [`texts`] gives the same
//! rows as written here, for the startup check that finds a module binding
//! one of them again (`kyubi_feature_api::registry::Modules::check`). Which
//! rows a preset has is data, not a rule (`Rows`).
//!
//! Some keys differ by operating system, so the table is written for one:
//! `kyubi`'s panel modifier is `alt` on Windows and Linux and `ctrl-alt` on
//! macOS, where `alt` alone types characters (D119), and a shifted digit is
//! bound a second time as a US layout types it where GPUI reports it so
//! (`list_rows`). `secondary-` is left for `KeyBinding::load` to
//! resolve.

use std::rc::Rc;

use gpui::{Action, App, Global, KeyBinding, KeyBindingContextPredicate, OperatingSystem};
use kyubi_feature_api::keys::BindingError;
use kyubi_settings::groups::{Keymap, KeymapPreset};

use crate::accounts::{self, navigator};
use crate::actions::{self, RegionArg, Side, Towards, panel};
use crate::settings_editor;
use crate::workspace::account_settings_actions as account_settings;
use crate::workspace::dictionary_actions as dictionary;
use crate::workspace::event_panel_actions as event;
use crate::workspace::message_text_actions as message_text;
use crate::workspace::reactions_actions as reactions;
use crate::workspace::room_settings_actions as room_settings;
use crate::workspace::source_actions as source;
use crate::workspace::topic_actions as topic;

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

/// What a row of the table belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rows {
    /// Every preset.
    All,
    /// The `kyubi` and the `vim` preset: a bare printable key, or a sequence
    /// that starts with one other than `space`.
    Bare,
    /// The `kyubi` and the `vim` preset: D119's chords.
    Kyubi,
    /// The `kyubi` preset: a key that Vim gives another meaning, or that
    /// would keep one of Vim's waiting.
    Yields,
    /// The `standard` preset: chords and named keys, never a bare key or a
    /// sequence (D568).
    Standard,
    /// The `vim` preset: the `space` sequences, which `kyubi` has not since
    /// D119, the `ctrl-w` ones, where the others close the tab, the keys of
    /// the composer's modes, and what else is Vim's.
    Vim,
}

impl Rows {
    /// Whether `keys` has the row.
    fn has(self, keys: Keymap) -> bool {
        match self {
            Self::All => true,
            Self::Bare | Self::Kyubi => keys.preset != KeymapPreset::Standard,
            Self::Yields => keys.preset == KeymapPreset::Kyubi,
            Self::Standard => keys.preset == KeymapPreset::Standard,
            Self::Vim => keys.preset == KeymapPreset::Vim,
        }
    }
}

/// One row of the table.
struct Row {
    of: Rows,
    binding: DefaultBinding,
}

fn row(of: Rows, keystrokes: &'static str, action: impl Action, context: &'static str) -> Row {
    Row {
        of,
        binding: DefaultBinding {
            keystrokes,
            context,
            action: Box::new(action),
        },
    }
}

/// A row of every preset.
fn all(keystrokes: &'static str, action: impl Action, context: &'static str) -> Row {
    row(Rows::All, keystrokes, action, context)
}

/// A row of `kyubi` and of Vim's keys.
fn bare(keystrokes: &'static str, action: impl Action, context: &'static str) -> Row {
    row(Rows::Bare, keystrokes, action, context)
}

/// A row of `kyubi` that Vim's preset has too, D119's chords above all.
fn kyubi(keystrokes: &'static str, action: impl Action, context: &'static str) -> Row {
    row(Rows::Kyubi, keystrokes, action, context)
}

/// A row of the `kyubi` preset that gives way to Vim's keys.
fn yields(keystrokes: &'static str, action: impl Action, context: &'static str) -> Row {
    row(Rows::Yields, keystrokes, action, context)
}

/// A row of the `standard` preset.
fn standard(keystrokes: &'static str, action: impl Action, context: &'static str) -> Row {
    row(Rows::Standard, keystrokes, action, context)
}

/// A row of the `vim` preset.
fn vim(keystrokes: &'static str, action: impl Action, context: &'static str) -> Row {
    row(Rows::Vim, keystrokes, action, context)
}

/// The operating system kyubi was built for, as GPUI names it: what GPUI's
/// platform, its test platform too, reports at run time.
pub const fn host_os() -> OperatingSystem {
    if cfg!(target_os = "macos") {
        OperatingSystem::Mac
    } else if cfg!(target_os = "windows") {
        OperatingSystem::Windows
    } else {
        OperatingSystem::Linux
    }
}

/// The default bindings of `keys`, a preset and Vim's keys or none, on the
/// operating system kyubi was built for, in the order they are bound.
pub fn defaults(keys: impl Into<Keymap>) -> Vec<DefaultBinding> {
    defaults_for(keys, host_os())
}

/// The default bindings of `keys` on `os`, in the order they are bound.
pub fn defaults_for(keys: impl Into<Keymap>, os: OperatingSystem) -> Vec<DefaultBinding> {
    let keys = keys.into();
    rows(os)
        .into_iter()
        .filter(|r| r.of.has(keys))
        .map(|r| r.binding)
        .collect()
}

/// The default bindings of `keys` as (context, keystrokes), each as the
/// table writes it: the core's part of the startup duplicate check.
pub fn texts(keys: impl Into<Keymap>) -> Vec<(&'static str, &'static str)> {
    defaults(keys)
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

/// Binds the default keymap of `keys` for the operating system GPUI reports,
/// with `KeyBinding::load`, which resolves `secondary-` for it, and records
/// each row that did not load in [`DefaultFailures`].
pub fn bind_preset(cx: &mut App, keys: impl Into<Keymap>) {
    let keys = keys.into();
    cx.set_global(crate::features::InForce(keys));
    let mut bindings = Vec::new();
    let mut failures = Vec::new();
    for d in defaults_for(keys, cx.platform_info().os) {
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

/// Where a key acts on the selected message at once. `!Input` and the others
/// look at the whole context stack, so the keys are free again in the members
/// or the threads beside the messages, while a question waits for its answer and while
/// a dialog is open over them.
const ROW: &str = "Timeline && !Input && !MembersSidebar && !ThreadsSidebar && !confirming \
                   && !send_confirming && !link_asking && !dialog_open && !deleting \
                   && !paste_asking";

/// [`ROW`] in a thread panel.
const THREAD_ROW: &str = "ThreadPanel && !Input && !confirming && !send_confirming \
                          && !link_asking && !dialog_open && !deleting && !paste_asking";

/// The media viewer, but for the emoji picker's field in it, and while a link
/// of a file asks nothing.
const VIEWER: &str = "MediaViewer && !Input && !link_asking";

/// The same while it shows a text file, whose rows are bound after the others.
const VIEWED_TEXT: &str = "MediaViewer && text_file && !Input && !link_asking";

/// The same while it shows the drawing that a file is, whose text is a press
/// away (D1376).
const VIEWED_DRAWING: &str = "MediaViewer && drawn_file && !Input && !link_asking";

/// The same while it shows a video.
const VIEWED_VIDEO: &str = "MediaViewer && video && !Input && !link_asking";

/// The same in an event panel.
const EVENT_ROW: &str = "EventPanel && !Input && !link_asking";

/// The `ctrl-w` sequences for windows, in `context`, rows of `of`.
fn window_rows(context: &'static str) -> Vec<Row> {
    vec![
        vim("ctrl-w h", actions::FocusLeft, context),
        vim("ctrl-w j", actions::FocusDown, context),
        vim("ctrl-w k", actions::FocusUp, context),
        vim("ctrl-w l", actions::FocusRight, context),
        vim("ctrl-w left", actions::FocusLeft, context),
        vim("ctrl-w down", actions::FocusDown, context),
        vim("ctrl-w up", actions::FocusUp, context),
        vim("ctrl-w right", actions::FocusRight, context),
        vim("ctrl-w w", actions::FocusNext, context),
        vim("ctrl-w shift-w", actions::FocusPrev, context),
        vim("ctrl-w d", actions::ToggleDockFocus, context),
        vim("ctrl-w p", actions::FocusPreviousGroup, context),
        vim("ctrl-w v", actions::SplitRight, context),
        vim("ctrl-w s", actions::SplitDown, context),
        vim("ctrl-w shift-v", actions::SplitOutRight, context),
        vim("ctrl-w shift-s", actions::SplitOutDown, context),
        vim("ctrl-w m", actions::Merge, context),
        vim("ctrl-w x", actions::SwapNext, context),
        vim("ctrl-w shift-x", actions::FlipAxis, context),
        vim("ctrl-w r", actions::RotateForward, context),
        vim("ctrl-w shift-r", actions::RotateBack, context),
        vim("ctrl-w q", actions::Close, context),
        vim("ctrl-w c", actions::Close, context),
        vim("ctrl-w shift-q", actions::CloseGroup, context),
        vim("ctrl-w shift-o", actions::CloseOthers, context),
        vim("ctrl-w o", actions::ToggleZoom, context),
        vim("ctrl-w z", actions::ToggleZoom, context),
        vim("ctrl-w shift-c", actions::Collapse, context),
        vim("ctrl-w =", actions::Equalize, context),
        vim("ctrl-w <", actions::Narrower, context),
        vim("ctrl-w >", actions::Wider, context),
        vim("ctrl-w -", actions::Shorter, context),
        vim("ctrl-w +", actions::Taller, context),
        vim(
            "ctrl-w shift-h",
            actions::MovePanel {
                direction: Towards::Left,
            },
            context,
        ),
        vim(
            "ctrl-w shift-j",
            actions::MovePanel {
                direction: Towards::Down,
            },
            context,
        ),
        vim(
            "ctrl-w shift-k",
            actions::MovePanel {
                direction: Towards::Up,
            },
            context,
        ),
        vim(
            "ctrl-w shift-l",
            actions::MovePanel {
                direction: Towards::Right,
            },
            context,
        ),
    ]
}

/// A field that has not Vim's modes.
const OTHER_FIELD: &str = "Input && !(modal == vim)";

/// A composer with Vim's modes (`message_edit.rs`, `composer_context`), or a
/// message's text, open to be read with them.
const MODAL: &str = "((Composer || MessageText) && modal == vim) > Input";

/// A composer in Insert, where the field types.
const INSERT: &str = "(Composer && vim_mode == insert) > Input";

/// Normal, with no command begun.
const NORMAL: &str = "((Composer || MessageText) && vim_mode == normal) > Input";

/// Where keys are commands, or wait for a character's name.
const COMMANDS: &str = "((Composer || MessageText) && modal == vim && vim_mode != insert) > Input";

/// As [`COMMANDS`], in a composer: `enter` copies from a message's text.
const WRITING: &str = "(Composer && modal == vim && vim_mode != insert) > Input";

/// Vim's keys in text. First those of every field, and then those of a
/// composer's modes that the text field or the preset binds:
/// each goes to the modes in its stead. The keys nobody binds reach them
/// from the field's listener (`workspace/vim.rs`), so no row here starts
/// with one: a sequence would keep it waiting and then type it.
fn text_rows() -> Vec<Row> {
    use gpui_base::input;

    use crate::workspace::vim_actions::Press;
    let press = |keys: &str| Press {
        keys: keys.to_owned(),
    };
    let mut rows = vec![
        // In every other field one writes as in Insert (D567).
        vim("ctrl-w", input::DeleteToPreviousWordStart, OTHER_FIELD),
        vim("ctrl-u", input::DeleteToBeginningOfLine, OTHER_FIELD),
        vim("ctrl-c", actions::Escape, "Workspace > Input"),
        vim("ctrl-[", actions::Escape, "Workspace > Input"),
        // The last of an action's keys is the one that is shown.
        vim("ctrl-[", press("escape"), MODAL),
        vim("escape", press("escape"), MODAL),
        vim("ctrl-r", press("ctrl-r"), MODAL),
        vim("ctrl-w", input::DeleteToPreviousWordStart, INSERT),
        vim("ctrl-u", input::DeleteToBeginningOfLine, INSERT),
        // What the field takes back is a character at a time, or more, and
        // no command: these are the modes' own steps.
        vim("secondary-z", press("u"), NORMAL),
        vim("secondary-shift-z", press("ctrl-r"), NORMAL),
        vim("ctrl-o", actions::JumpBack, NORMAL),
        vim("ctrl-i", actions::JumpForward, NORMAL),
    ];
    rows.push(vim("enter", press("enter"), WRITING));
    for key in [
        "backspace",
        "delete",
        "left",
        "right",
        "up",
        "down",
        "home",
        "end",
        "tab",
        "shift-tab",
    ] {
        rows.push(vim(key, press(key), COMMANDS));
    }
    rows
}

/// Every row of every preset on `os`, in the order they are bound.
fn rows(os: OperatingSystem) -> Vec<Row> {
    use crate::workspace::create_join_actions as create_join;
    use crate::workspace::forward_actions as forward;
    use crate::workspace::identity_actions as identity;
    use crate::workspace::message_edit_actions as edits;
    use crate::workspace::message_ticks_actions as ticks;
    use crate::workspace::search_actions as search;
    use crate::workspace::unsent_actions as unsent;
    const WS: &str = "Workspace && !Input";
    const TG: &str = "TabGroup && !Input";
    const PAL: &str = "Palette > Input";
    const NEW_TAB: &str = "Palette && mode == new_tab && !Input";
    const SWITCH: &str = "ProfileSwitcher > Input";
    // Its warning that a deletion may lose keys, and all but that.
    const SWITCH_WARNS: &str = "ProfileSwitcher && warns > Input";
    const SWITCH_LISTS: &str = "ProfileSwitcher && !warns > Input";
    // A question of the profile switcher, which has no field.
    const SWITCH_ASKS: &str = "ProfileSwitcher && asking && !Input";
    const LINK_ASKS: &str = "LinkQuestion";
    const SWITCHER: &str = "Palette && mode == switcher > Input";
    const TICKS: &str = "Palette && ticks > Input";
    const TICKED: &str = "Palette && ticked > Input";
    const LAYOUTS: &str = "LayoutList > Input";
    const LAYOUT_ASKS: &str = "LayoutQuestion";
    const NAV: &str = "Navigator && !Input";
    const NAV_TICKED: &str = "Navigator && ticked && !Input";
    const NAV_FILTER: &str = "NavigatorFilter > Input";
    // Not while it asks before a room's own settings go.
    const SET: &str = "SettingsEditor && !Input && !resetting";
    const SET_ASKS: &str = "SettingsEditor && resetting && !Input";
    // Nor while the list of a setting's values is open over the rows.
    const SET_TEXT: &str = "SettingsEditor && text_open && !Input";
    const SET_ROWS: &str = "SettingsEditor && !Input && !choosing && !resetting";
    const SET_CHOICES: &str = "SettingsEditor && choosing && !Input";
    const SET_VALUE: &str = "SettingsValue > Input";
    const SET_FIND: &str = "SettingsFind > Input";
    const SET_SEARCH: &str = "SettingsSearch > Input";
    const TL: &str = "Timeline && !Input";
    // The messages of a room and of a thread, whose keys are the same
    // (D1436).
    const BOTH: &str = "(Timeline || ThreadPanel) && !Input";
    const COMPLETING: &str = "(Composer && completing) > Input";
    // Where `enter` starts a new line, the field's own binding does it
    // (D1193).
    const SENDS: &str = "(Composer && (completing || !enter_breaks)) > Input";
    // While the card of who reacted, or of the emoji, is open and no dialog
    // is.
    const REACTED: &str = "(Timeline || ThreadPanel || Navigator) && reactions_open && !Input";
    // While the card of the room's topic is open, and nothing completes what
    // is typed.
    const TOPIC: &str = "Timeline && topic_open && !Input";
    const TOPIC_WRITING: &str = "(Timeline && topic_open) > (Composer && !completing) > Input";
    const EVENT: &str = "EventPanel && !Input";
    // The panels that show messages, whose rich text acts in each (D136).
    const MESSAGES: &str = "(Timeline || ThreadPanel || EventPanel) && !Input";
    const CONFIRM: &str = "(Timeline || ThreadPanel) && confirming && !Input";
    const SEND_AS: &str = "Timeline && send_confirming && !long_asking && !Input";
    const SEND_AS_THREAD: &str = "ThreadPanel && send_confirming && !long_asking && !Input";
    // It is asked in the place of the send-as confirmation.
    const LONG: &str = "(Timeline || ThreadPanel) && long_asking && !Input";
    const PASTE: &str = "(Timeline || ThreadPanel) && paste_asking && !Input";
    const SOURCE: &str = "EventSource && !Input";
    // `alt` with a letter types a character on macOS.
    let bell = if matches!(os, OperatingSystem::Mac) {
        "ctrl-alt-i"
    } else {
        "alt-i"
    };
    let answered = if matches!(os, OperatingSystem::Mac) {
        "ctrl-alt-o"
    } else {
        "alt-o"
    };
    let mut rows = Vec::new();
    rows.extend([
        all("secondary-shift-p", actions::palette::Open, "Workspace"),
        all("f1", actions::palette::Open, "Workspace"),
        bare(":", actions::palette::Open, WS),
        all("secondary-k", actions::switcher::Open, "Workspace"),
        vim("space space", actions::switcher::Open, WS),
        all("ctrl-q", actions::Quit, "Workspace"),
        all(
            "secondary-shift-c",
            accounts::CopyPlain::default(),
            "Workspace",
        ),
        // `escape` is out of reach (D569). In a field the copy of what is
        // selected there comes first, but in Vim, where `y` copies.
        kyubi("ctrl-c", actions::Escape, "Workspace"),
        vim("ctrl-[", actions::Escape, "Workspace"),
        // The profile switcher, in text too, on the chord other apps with
        // several workspaces use for it (D134). The brackets some of them
        // step with need AltGr on many layouts.
        all(
            "secondary-shift-s",
            actions::profile::OpenSwitcher,
            "Workspace",
        ),
        // It may come up while somebody writes, whose keys it leaves alone.
        all(
            "secondary-shift-r",
            actions::link_question::GoTo,
            "Workspace",
        ),
        all(
            "secondary-shift-pagedown",
            actions::profile::Next,
            "Workspace",
        ),
        all(
            "secondary-shift-pageup",
            actions::profile::Previous,
            "Workspace",
        ),
        // The interface zoom (D170), in text too. `+` is a key of its own on
        // some layouts and the shifted `=` on others, so both are bound, as
        // browsers do; the last one bound is the one a tooltip shows.
        // Locking, and the passphrase that makes it possible (D636).
        all("secondary-shift-k", actions::Lock, "Workspace"),
        vim("space k l", actions::Lock, WS),
        vim("space k s", crate::at_rest::actions::Set, WS),
        vim("space k c", crate::at_rest::actions::Change, WS),
        vim("space k r", crate::at_rest::actions::UseKeyring, WS),
        all("secondary-=", actions::ZoomIn, "Workspace"),
        all("secondary-+", actions::ZoomIn, "Workspace"),
        all("secondary--", actions::ZoomOut, "Workspace"),
        all("secondary-0", actions::ResetZoom, "Workspace"),
        vim("space o r", actions::OpenNavigator, WS),
        vim("space o a", actions::OpenAccountManager, WS),
        vim("space o s", actions::OpenSettings, WS),
        vim("space o c", account_settings::OpenSettings::default(), WS),
        vim("space o l", actions::OpenLog, WS),
        vim(
            "space o shift-l",
            crate::workspace::log_actions::OpenReports,
            WS,
        ),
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
        vim("space d g", actions::ToggleLog, WS),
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
        // Without a name, each asks in the list of layouts (D480).
        vim("space w o", actions::OpenLayout::default(), WS),
        vim("space w s", actions::SaveLayout::default(), WS),
        vim("space w r", actions::ResetLayout, WS),
        vim("space w p", actions::profile::OpenSwitcher, WS),
        vim("space o u", actions::link_question::GoTo, WS),
        vim("space w ]", actions::profile::Next, WS),
        vim("space w [", actions::profile::Previous, WS),
    ]);
    // The `standard` preset's chords for the common `space` actions (D50).
    // They work in text too, so they reach the docks from the composer.
    // Saving a layout has no chord of its own here: `secondary-shift-s` is the
    // profile switcher's, and `secondary-s` saves from the list of layouts,
    // which `secondary-shift-o` opens (D480).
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
            actions::OpenLayout::default(),
            "Workspace",
        ),
        standard("secondary-,", actions::OpenSettings, "Workspace"),
        // As in a browser (D568), from a text field too.
        standard("secondary-w", actions::Close, "TabGroup && !Input"),
        standard("secondary-w", actions::Close, "TabGroup > Input"),
        standard("secondary-t", actions::NewTab, "Workspace"),
        standard("secondary-f", search::InRoom, "Workspace"),
        standard("secondary-f", search::InRoom, "Composer > Input"),
        standard("secondary-shift-f", search::InAccount, "Workspace"),
        standard("secondary-shift-f", search::InAccount, "Composer > Input"),
        standard(
            "secondary-n",
            crate::workspace::create_join::actions::OpenCreateJoin,
            "Workspace",
        ),
        // As chat apps have them; the page keys are the tabs' (D568).
        standard("alt-down", navigator::OpenNextRoom, "Workspace"),
        standard("alt-up", navigator::OpenPrevRoom, "Workspace"),
        standard("f6", actions::FocusNext, "Workspace"),
        standard("shift-f6", actions::FocusPrev, "Workspace"),
    ]);
    // In a composer's Normal mode too, where `ctrl-w` deletes no word.
    rows.extend(window_rows(TG));
    rows.extend(window_rows(NORMAL));
    rows.extend([
        all("secondary-shift-t", actions::ReopenClosed, "Workspace"),
        vim("ctrl-o", actions::JumpBack, WS),
        vim("ctrl-i", actions::JumpForward, WS),
        bare("shift-p", panel::KeepOpen::default(), TG),
        all("ctrl-tab", actions::NextTab, "TabGroup"),
        all("ctrl-shift-tab", actions::PrevTab, "TabGroup"),
        // As browsers and VS Code have them; on macOS `ctrl` with a page key
        // is `fn-ctrl` with an arrow, which tiles windows (D860).
        all("secondary-pagedown", actions::NextTab, "TabGroup"),
        all("secondary-pageup", actions::PrevTab, "TabGroup"),
        vim("space t l", actions::ListTabs, WS),
        vim("space t p", panel::TogglePin::default(), WS),
        bare("g t", actions::NextTab, TG),
        bare("g shift-t", actions::PrevTab, TG),
        all("up", actions::palette::SelectPrev, PAL),
        all("down", actions::palette::SelectNext, PAL),
        kyubi("ctrl-p", actions::palette::SelectPrev, PAL),
        kyubi("ctrl-n", actions::palette::SelectNext, PAL),
        all("enter", actions::palette::Confirm, PAL),
        all("escape", actions::palette::Close, PAL),
        // The list of a new tab, which `escape` leaves its filter for (D567).
        vim("j", actions::palette::SelectNext, NEW_TAB),
        vim("down", actions::palette::SelectNext, NEW_TAB),
        vim("k", actions::palette::SelectPrev, NEW_TAB),
        vim("up", actions::palette::SelectPrev, NEW_TAB),
        vim("enter", actions::palette::Confirm, NEW_TAB),
        vim("o", actions::palette::Confirm, NEW_TAB),
        vim("/", actions::palette::FocusFilter, NEW_TAB),
        vim("i", actions::palette::FocusFilter, NEW_TAB),
        vim("a", actions::palette::FocusFilter, NEW_TAB),
        all("ctrl-d", actions::profile::UnloadSelected, SWITCH),
        all("f2", actions::profile::RenameSelected, SWITCH),
        all("ctrl-shift-d", actions::profile::DeleteSelected, SWITCH),
        all("ctrl-enter", actions::profile::ConfirmKeyLoss, SWITCH_WARNS),
        all(
            "ctrl-enter",
            actions::profile::ConnectSelectedNow,
            SWITCH_LISTS,
        ),
        all("enter", actions::palette::Confirm, SWITCH_ASKS),
        all("escape", actions::palette::Close, SWITCH_ASKS),
        // The question about a link from outside (D711).
        all("tab", actions::link_question::Next, LINK_ASKS),
        all("down", actions::link_question::Next, LINK_ASKS),
        bare("j", actions::link_question::Next, LINK_ASKS),
        all("shift-tab", actions::link_question::Prev, LINK_ASKS),
        all("up", actions::link_question::Prev, LINK_ASKS),
        bare("k", actions::link_question::Prev, LINK_ASKS),
        all("enter", actions::link_question::Confirm, LINK_ASKS),
        all("escape", actions::link_question::Dismiss, LINK_ASKS),
        all("pagedown", actions::link_question::ScrollDown, LINK_ASKS),
        all("pageup", actions::link_question::ScrollUp, LINK_ASKS),
        all("secondary-s", actions::layouts::SaveNew, LAYOUTS),
        all(
            "secondary-enter",
            actions::layouts::SaveOverSelected,
            LAYOUTS,
        ),
        all("f2", actions::layouts::RenameSelected, LAYOUTS),
        all("ctrl-d", actions::layouts::DeleteSelected, LAYOUTS),
        all("secondary-r", actions::layouts::ToggleRooms, LAYOUTS),
        all("enter", actions::palette::Confirm, LAYOUT_ASKS),
        all("escape", actions::palette::Close, LAYOUT_ASKS),
        all("shift-enter", actions::switcher::OpenTab, SWITCHER),
        all("secondary-enter", actions::switcher::OpenRight, SWITCHER),
        all(
            "secondary-shift-enter",
            actions::switcher::OpenBelow,
            SWITCHER,
        ),
        // After the switcher's own `secondary-enter`, whose place it takes.
        all("tab", forward::Tick, TICKS),
        all("shift-tab", forward::TickBack, TICKS),
        all("alt-c", forward::Clear, TICKED),
        all("secondary-enter", forward::Send, TICKED),
    ]);
    // The navigator (ui-and-keyboard.md, Default keymap: Navigator), the
    // timeline and the composer.
    rows.extend([
        bare("j", navigator::SelectNext, NAV),
        all("down", navigator::SelectNext, NAV),
        bare("k", navigator::SelectPrev, NAV),
        all("up", navigator::SelectPrev, NAV),
        bare("a", navigator::NextAccount, NAV),
        bare("shift-a", navigator::PrevAccount, NAV),
        bare("]", navigator::NextTab, NAV),
        bare("[", navigator::PrevTab, NAV),
        // As the brackets step along the rails, shifted they move what is
        // shown there (D940, D941); a line moves with `alt` elsewhere.
        bare("}", navigator::MoveSpaceDown, NAV),
        bare("{", navigator::MoveSpaceUp, NAV),
        all("alt-down", navigator::MoveSpaceDown, NAV),
        all("alt-up", navigator::MoveSpaceUp, NAV),
        bare(">", navigator::MoveAccountRight, NAV),
        bare("<", navigator::MoveAccountLeft, NAV),
        all("enter", navigator::Open, NAV),
        all("shift-enter", navigator::OpenTab, NAV),
        bare("o", navigator::Open, NAV),
        bare("i", navigator::Write, NAV),
        bare("p", navigator::Preview, NAV),
        // A card of the selected thing, as the messages have them on `g`.
        bare("g m", navigator::ShowLatest, NAV),
        bare("l", navigator::Expand, NAV),
        all("right", navigator::Expand, NAV),
        bare("h", navigator::Collapse, NAV),
        all("left", navigator::Collapse, NAV),
        bare("z", navigator::ToggleFold, NAV),
        // Rooms are ticked as in every list (D1010).
        bare("x", navigator::Mark, NAV),
        yields("space", navigator::Mark, NAV),
        standard("secondary-shift-x", navigator::Mark, NAV),
        bare("shift-j", navigator::MarkNext, NAV),
        all("shift-down", navigator::MarkNext, NAV),
        bare("shift-k", navigator::MarkPrev, NAV),
        all("shift-up", navigator::MarkPrev, NAV),
        all("secondary-a", navigator::MarkAll, NAV),
        bare("u", navigator::ClearMarks, NAV),
        bare("shift-x", navigator::MarkSpace, NAV),
        vim("space n x", navigator::MarkSpaceRooms, NAV),
        vim("space n shift-x", navigator::MarkRoomsUnder, NAV),
        vim("space n o", navigator::OpenMarked, NAV),
        vim("space n e", navigator::ReadMarked, NAV),
        all("escape", navigator::ClearMarks, NAV_TICKED),
        bare("/", navigator::FocusFilter, NAV),
        all("down", navigator::SelectNext, NAV_FILTER),
        all("up", navigator::SelectPrev, NAV_FILTER),
        all("enter", navigator::Open, NAV_FILTER),
        all("escape", navigator::ClearFilter, NAV_FILTER),
        vim("space n r", navigator::RevealFocused, WS),
        vim("space n m", navigator::ShowDirect, WS),
        vim("space n s", navigator::NextSort, WS),
        vim("space n u", navigator::UseUsualOrder, WS),
        vim("space n v", navigator::ToggleRows, WS),
        vim("space n a", navigator::ToggleFollow, WS),
        vim("space n c", create_join::OpenCreateJoin, WS),
        vim("space n k", navigator::PinSpace::default(), WS),
        vim("space n shift-k", navigator::UnpinSpace::default(), WS),
        vim("space n b", navigator::ToggleAccountRail, WS),
        bare("m", navigator::OpenMessages::default(), NAV),
        bare("shift-m", navigator::OpenMessages { space: true }, NAV),
        bare("v", navigator::OpenRight, NAV),
        bare("s", navigator::OpenBelow, NAV),
        bare("i", accounts::FocusComposer, BOTH),
        bare("a", accounts::FocusComposer, BOTH),
        all("enter", accounts::composer::Send::default(), SENDS),
        all(
            "secondary-enter",
            accounts::composer::Send { secondary: true },
            "Composer > Input",
        ),
        bare("escape", accounts::composer::Leave, "Composer > Input"),
        // The composer as the last lines of the messages' document, and
        // `escape` as every dialog has it (D568).
        standard("escape", accounts::composer::Cancel, "Composer > Input"),
        standard("up", accounts::composer::Up, "Composer > Input"),
        standard(
            "secondary-v",
            accounts::composer::Paste,
            "Workspace && !Input",
        ),
        // A field pastes plain text already where it is no composer.
        all("secondary-shift-v", accounts::composer::PastePlain, "Input"),
        all("up", edits::EditLast, "(Composer && empty) > Input"),
        all("tab", accounts::composer::Complete, "Composer > Input"),
        all("secondary-e", accounts::composer::PickEmoji, "Composer"),
        all("secondary-l", accounts::composer::TogglePoll, "Composer"),
        // Spelling (D1386): the chord of VS Code's quick fixes, office
        // programs' f7, and in Vim's Normal mode Vim's own.
        all(
            "secondary-.",
            accounts::composer::SuggestSpelling,
            "Composer",
        ),
        all("f7", accounts::composer::NextMisspelling, "Composer"),
        all(
            "shift-f7",
            accounts::composer::PreviousMisspelling,
            "Composer",
        ),
        vim("z =", accounts::composer::SuggestSpelling, WRITING),
        vim("z g", accounts::composer::AddToDictionary, WRITING),
        vim("] s", accounts::composer::NextMisspelling, WRITING),
        vim("[ s", accounts::composer::PreviousMisspelling, WRITING),
        all(bell, accounts::composer::ToggleReplyBell, "Composer"),
        all(answered, accounts::composer::GoToReplied, "Composer"),
        // The composer's completion menu (D410).
        all("up", accounts::composer::PrevCompletion, COMPLETING),
        all("down", accounts::composer::NextCompletion, COMPLETING),
        kyubi("ctrl-p", accounts::composer::PrevCompletion, COMPLETING),
        kyubi("ctrl-n", accounts::composer::NextCompletion, COMPLETING),
        all("shift-tab", accounts::composer::PrevCompletion, COMPLETING),
        all("tab", accounts::composer::Accept::default(), COMPLETING),
        bare("@", accounts::MentionSender, ROW),
        bare("@", accounts::MentionSender, THREAD_ROW),
    ]);
    // Ticking messages, to act on several (ui-and-keyboard.md, Selecting
    // several; D1010, D1011).
    for row in [ROW, THREAD_ROW] {
        rows.extend([
            bare("x", ticks::Mark, row),
            yields("space", ticks::Mark, row),
            standard("secondary-shift-x", ticks::Mark, row),
            bare("shift-j", ticks::MarkNext, row),
            all("shift-down", ticks::MarkNext, row),
            bare("shift-k", ticks::MarkPrev, row),
            all("shift-up", ticks::MarkPrev, row),
            all("secondary-a", ticks::MarkAll, row),
        ]);
    }
    rows.push(all(
        "escape",
        ticks::ClearMarks,
        "(Timeline || ThreadPanel) && ticked && !Input",
    ));
    // Editing and deleting the selected message (ui-and-keyboard.md, Default
    // keymap: TimelineEvent; D250), and the question before a deletion,
    // which the panel's context names `deleting` while it waits.
    for row in [ROW, THREAD_ROW] {
        rows.extend([
            vim("d d", edits::DeleteMessage, row),
            bare("e", edits::EditMessage, row),
            bare("shift-d", edits::DeleteMessage, row),
            all("delete", edits::DeleteMessage, row),
            bare("g a", unsent::SendAgain, row),
            bare("g x", unsent::GiveUp, row),
            bare("g shift-v", identity::VerifyIdentity, row),
            bare("g y", identity::AcceptIdentity, row),
            bare("g shift-b", identity::BlockIdentity, row),
        ]);
    }
    for asking in [
        "Timeline && deleting && !Input",
        "ThreadPanel && deleting && !Input",
        "DeleteReason > Input",
    ] {
        rows.extend([
            all("enter", edits::Confirm, asking),
            all("escape", edits::Cancel, asking),
        ]);
    }
    // The navigator's dialog that creates or joins (D177), whose field
    // pushes `Input` inside `CreateJoinField`.
    rows.extend(
        ["NavigatorDialog && !Input", "CreateJoinField > Input"]
            .into_iter()
            .flat_map(|dialog| {
                [
                    all("tab", create_join::NextPage, dialog),
                    all("shift-tab", create_join::PrevPage, dialog),
                    all("secondary-e", create_join::ToggleEncryption, dialog),
                    all(
                        "secondary-shift-e",
                        create_join::ToggleStateEncryption,
                        dialog,
                    ),
                    all("enter", create_join::Submit, dialog),
                    all("escape", create_join::Cancel, dialog),
                ]
            }),
    );
    // The timeline's rows (ui-and-keyboard.md, Default keymap: Timeline and
    // TimelineEvent), and the confirmation before acting on a row decrypted
    // with another account's keys (D46), which the panel's context names
    // `confirming` while it waits.
    rows.extend([
        bare("j", accounts::SelectNextRow, TL),
        all("down", accounts::SelectNextRow, TL),
        bare("k", accounts::SelectPrevRow, TL),
        all("up", accounts::SelectPrevRow, TL),
        bare("g g", accounts::SelectOldestRow, BOTH),
        all("home", accounts::SelectOldestRow, BOTH),
        bare("shift-g", accounts::SelectNewestRow, BOTH),
        all("end", accounts::SelectNewestRow, BOTH),
        kyubi("ctrl-d", accounts::HalfPageDown, BOTH),
        kyubi("ctrl-u", accounts::HalfPageUp, BOTH),
        all("pagedown", accounts::PageDown, BOTH),
        all("pageup", accounts::PageUp, BOTH),
        // The event panel's moves, as the timeline's (D68, D25).
        bare("j", event::SelectNextRow, EVENT),
        all("down", event::SelectNextRow, EVENT),
        bare("k", event::SelectPrevRow, EVENT),
        all("up", event::SelectPrevRow, EVENT),
        bare("g g", event::SelectOldestRow, EVENT),
        all("home", event::SelectOldestRow, EVENT),
        bare("shift-g", event::SelectNewestRow, EVENT),
        all("end", event::SelectNewestRow, EVENT),
        kyubi("ctrl-d", event::HalfPageDown, EVENT),
        kyubi("ctrl-u", event::HalfPageUp, EVENT),
        all("pagedown", event::PageDown, EVENT),
        all("pageup", event::PageUp, EVENT),
        bare(">", accounts::Quote, BOTH),
        // As matui and concord have it.
        bare("r", accounts::PickReaction, ROW),
        bare("r", accounts::PickReaction, THREAD_ROW),
        vim("shift-r", accounts::Reply, BOTH),
        bare("g s", accounts::ViewSource, BOTH),
        bare("g shift-s", accounts::ViewRedactedSource, BOTH),
        bare("g c", accounts::CopySource, BOTH),
        // The selected row's notes in the status line (D138).
        bare("g n", accounts::ShowRowNotes, BOTH),
        // Who reacted to it, in a card that stays while the selection moves
        // (D267).
        bare("g +", accounts::ShowReactions, BOTH),
        // Its emoji in the same kind of card (D514).
        bare("g e", accounts::ShowEmoji, BOTH),
        // And what its links open (D713).
        bare("g k", accounts::ShowLinks, BOTH),
        // And who has read up to it, in the same card.
        bare("g v", accounts::ShowReaders, BOTH),
        all("escape", reactions::Close, REACTED),
        all("pagedown", reactions::ScrollDown, REACTED),
        all("pageup", reactions::ScrollUp, REACTED),
        // The topic's card (`topic.rs`), which leaves the keys with the
        // messages or the composer (D950).
        vim("space o d", topic::ShowTopic, TL),
        all("escape", topic::Close, TOPIC),
        all("pagedown", topic::ScrollDown, TOPIC),
        all("pageup", topic::ScrollUp, TOPIC),
        all("escape", topic::Close, TOPIC_WRITING),
        // The source panel's copy and its scrolling (`source.rs`); its
        // paging keys wait on Q272, as the timeline's do.
        bare("g c", accounts::CopySource, SOURCE),
        bare("r", source::ToggleRedacted, SOURCE),
        bare("t", source::ToggleRealText, SOURCE),
        bare("m", source::ToggleMyAccounts, SOURCE),
        bare("j", source::ScrollDown, SOURCE),
        all("down", source::ScrollDown, SOURCE),
        bare("k", source::ScrollUp, SOURCE),
        all("up", source::ScrollUp, SOURCE),
        bare("g g", source::ScrollToTop, SOURCE),
        all("home", source::ScrollToTop, SOURCE),
        bare("shift-g", source::ScrollToBottom, SOURCE),
        all("end", source::ScrollToBottom, SOURCE),
        bare("g r", accounts::SelectThreadRoot::default(), TL),
        bare("+", accounts::PickReaction, ROW),
        bare("+", accounts::PickReaction, THREAD_ROW),
        all("enter", accounts::pooled_row::Continue, CONFIRM),
        bare("o", accounts::pooled_row::OpenInDecrypter, CONFIRM),
        all("escape", accounts::pooled_row::Cancel, CONFIRM),
        all("enter", accounts::send_as::Confirm, SEND_AS),
        all("escape", accounts::send_as::Cancel, SEND_AS),
        all("enter", accounts::send_as::Confirm, SEND_AS_THREAD),
        all("escape", accounts::send_as::Cancel, SEND_AS_THREAD),
        all("enter", accounts::long_message::SendAsFile, LONG),
        all("alt-m", accounts::long_message::SendAsMessage, LONG),
        all("alt-r", accounts::long_message::ToggleRemember, LONG),
        all("escape", accounts::send_as::Cancel, LONG),
        all("enter", accounts::paste::Confirm, PASTE),
        all("escape", accounts::paste::Cancel, PASTE),
    ]);
    // Hint mode (ui-and-keyboard.md, Hint mode; D122): `secondary-j` in
    // every preset, from anywhere, text included, and from hint mode itself,
    // which it ends (D1143). Vim's keys have `f` and `shift-f`, not
    // inside hint mode's overlay, where `f` is a letter of the default
    // alphabet. Without them, `standard` and `kyubi` reach `hint::StartSplit` and the
    // link modes from the palette.
    {
        use crate::workspace::hint_actions as hint;
        const HINT: &str = "Workspace && !Input && !HintMode";
        rows.extend([
            all("secondary-j", hint::Start, "Workspace"),
            vim("f", hint::Start, HINT),
            vim("shift-f", hint::StartSplit, HINT),
            vim("space l t", hint::SetTarget, HINT),
            vim("space l f", hint::ToggleFilter, HINT),
        ]);
    }
    // Context menus (ui-and-keyboard.md, Context menus; D161): the keys
    // desktops give them, in every preset, and `.` where bare keys act on a
    // list's selection. Inside the menu its own keys go before the
    // workspace's.
    {
        use crate::workspace::context_menu_actions as menu;
        const MENU: &str = "ContextMenu";
        rows.extend([
            all("shift-f10", menu::Open::default(), WS),
            all("menu", menu::Open::default(), WS),
            bare(".", menu::Open::default(), ROW),
            bare(".", menu::Open::default(), THREAD_ROW),
            bare(".", menu::Open::default(), NAV),
            bare(".", menu::Open::default(), "Members && !Input"),
            all("down", menu::SelectNext, MENU),
            all("up", menu::SelectPrev, MENU),
            kyubi("ctrl-n", menu::SelectNext, MENU),
            kyubi("ctrl-p", menu::SelectPrev, MENU),
            bare("j", menu::SelectNext, MENU),
            bare("k", menu::SelectPrev, MENU),
            // Along the quick reactions of a message's menu (D515).
            all("left", menu::SelectLeft, MENU),
            all("right", menu::SelectRight, MENU),
            bare("h", menu::SelectLeft, MENU),
            bare("l", menu::SelectRight, MENU),
            all("enter", menu::Confirm, MENU),
            all("escape", menu::Close, MENU),
        ]);
    }
    rows.extend(media_rows(ROW, EVENT_ROW));
    // The selected message put into another room, for the user to send
    // (ui-and-keyboard.md, Forwarding a message; D252).
    for row in [ROW, THREAD_ROW, EVENT_ROW] {
        rows.push(bare("g f", forward::Forward, row));
    }
    // The selected message's spoilers, revealed or masked again
    // (ui-and-keyboard.md, Rich text). `standard` reaches it from the
    // palette (D50).
    rows.push(bare(
        "g h",
        crate::workspace::rich_text_actions::ToggleSpoilers::default(),
        MESSAGES,
    ));
    // The selected message's `details` blocks, opened or closed again
    // (ui-and-keyboard.md, Rich text, D139).
    rows.push(bare(
        "g d",
        crate::workspace::rich_text_actions::ToggleDetails::default(),
        MESSAGES,
    ));
    // The run of changes of the room the selected line is in, opened or
    // closed, as Vim's `za` does with a fold (ui-and-keyboard.md, Changes of
    // the room, D1030).
    rows.push(bare(
        "z a",
        crate::workspace::change_actions::ToggleFold::default(),
        TL,
    ));
    // The code of the selected message's drawings, or the drawings again
    // (ui-and-keyboard.md, Drawings, D932).
    rows.push(bare(
        "g z",
        crate::workspace::drawing_actions::ToggleDrawing::default(),
        MESSAGES,
    ));
    // The selected message's image, where its preview was held back or did
    // not load (ui-and-keyboard.md, Image previews, D190).
    rows.push(bare(
        "g i",
        crate::workspace::preview_actions::ShowImage::default(),
        BOTH,
    ));
    // The message the selected one answers, where it could not be loaded
    // (ui-and-keyboard.md, Replies, D691).
    rows.push(bare(
        "g l",
        crate::workspace::quote_actions::LoadReplied::default(),
        MESSAGES,
    ));
    // Play or pause the selected message's animated image
    // (ui-and-keyboard.md, Animated pictures, D750).
    rows.push(bare(
        "g shift-p",
        crate::workspace::motion_actions::PlayImage::default(),
        MESSAGES,
    ));
    // The key of the selected message, where it cannot be decrypted
    // (ui-and-keyboard.md, TimelineEvent, D773).
    rows.push(bare(
        "g shift-k",
        crate::workspace::key_lookup_actions::LookForKey::default(),
        MESSAGES,
    ));
    // The selected row's text, and `1` to `9` for the reactions it already
    // has (ui-and-keyboard.md, Default keymap: TimelineEvent).
    rows.push(bare("y", accounts::CopyText, BOTH));
    // The same text read-only, to select a part of it by key (D207); its
    // field pushes `Input` inside `MessageText`.
    rows.push(bare("shift-v", accounts::SelectText, BOTH));
    rows.push(vim("v", accounts::SelectText, BOTH));
    rows.extend([
        bare(
            "y",
            message_text::Copy,
            "(MessageText && !(modal == vim)) > Input",
        ),
        // Copies as in tmux; `standard` has no bare `y`.
        all("enter", message_text::Copy, "MessageText > Input"),
        all("escape", message_text::Close, "MessageText > Input"),
        // The user's own words; `enter` starts the next line there.
        all("secondary-enter", dictionary::Save, "Dictionary > Input"),
        all("escape", dictionary::Close, "Dictionary > Input"),
    ]);
    {
        // Below the keys of a row: of two bindings the later one wins.
        const ASKING: &str = "identity_blocking && !Input";
        rows.extend([
            all("enter", identity::ConfirmBlock, ASKING),
            bare("y", identity::ConfirmBlock, ASKING),
            all("escape", identity::CancelBlock, ASKING),
            bare("n", identity::CancelBlock, ASKING),
        ]);
    }
    for row in [ROW, THREAD_ROW] {
        rows.extend(
            DIGITS
                .into_iter()
                .zip(1..)
                .map(|(digit, nth)| bare(digit, accounts::ToggleNthReaction { nth }, row)),
        );
    }
    // The buttons that a bot put under it (D921), and their form's fields,
    // which push `Input` inside `ButtonForm`.
    {
        use crate::workspace::{button_form_actions as form, buttons_actions as buttons};
        const FORM: &str = "ButtonForm > Input";
        let nth = [
            "b 1", "b 2", "b 3", "b 4", "b 5", "b 6", "b 7", "b 8", "b 9",
        ];
        for row in [ROW, THREAD_ROW] {
            let press = |(keys, nth)| bare(keys, buttons::PressButton::nth(nth), row);
            rows.extend(nth.into_iter().zip(1..).map(press));
        }
        rows.extend([
            all("enter", form::Next, FORM),
            all("tab", form::Next, FORM),
            all("shift-tab", form::Previous, FORM),
            all("alt-down", form::NextChoice, FORM),
            all("alt-up", form::PreviousChoice, FORM),
            all("ctrl-enter", form::Send, FORM),
            all("escape", form::Cancel, FORM),
        ]);
    }
    // The selected row's permalink (ui-and-keyboard.md, Default keymap:
    // TimelineEvent). `standard` reaches it from the palette (D50).
    rows.push(bare(
        "shift-y",
        crate::workspace::link_actions::CopyPermalink,
        BOTH,
    ));
    // A link's question (privacy-and-security.md, Links and permalinks),
    // which the panel's context names `link_asking` while it waits.
    {
        use crate::workspace::link_actions as link;
        const LINK: &str = "(Timeline || ThreadPanel || EventPanel || MediaViewer || RoomInfo \
                            || Manage) && link_asking && !Input";
        const BROWSERS: &str = "(Timeline || ThreadPanel || EventPanel || MediaViewer || RoomInfo \
                                || Manage) && link_browsers && !Input";
        rows.extend([
            all("enter", link::Confirm, LINK),
            all("ctrl-c", link::Copy, LINK),
            bare("c", link::Copy, LINK),
            all("escape", link::Cancel, LINK),
        ]);
        // The panel at a link (D900), which has browsers to choose among.
        rows.extend(
            DIGITS
                .into_iter()
                .zip(1..)
                .map(|(digit, nth)| bare(digit, link::OpenWith { nth }, BROWSERS)),
        );
        rows.extend(
            ALT_DIGITS
                .into_iter()
                .zip(1..)
                .map(|(digit, nth)| standard(digit, link::OpenWith { nth }, BROWSERS)),
        );
        rows.extend([
            all("right", link::NextBrowser, BROWSERS),
            all("left", link::PrevBrowser, BROWSERS),
            all("tab", link::NextBrowser, BROWSERS),
            all("shift-tab", link::PrevBrowser, BROWSERS),
            bare("l", link::NextBrowser, BROWSERS),
            bare("h", link::PrevBrowser, BROWSERS),
            bare("a", link::ToggleRemember, BROWSERS),
            all("alt-a", link::ToggleRemember, BROWSERS),
            bare("w", link::NextScope, BROWSERS),
            all("alt-w", link::NextScope, BROWSERS),
            all(
                "backspace",
                link::ChooseAnother,
                "(Timeline || ThreadPanel || EventPanel || MediaViewer) \
                 && link_copied && !Input",
            ),
        ]);
    }
    // Reading a room before joining it (ui-and-keyboard.md, Reading a room
    // before joining; D730): from a link's question, a space's list, the
    // join dialog and an invitation, and in the preview itself. `enter`
    // alone never joins.
    {
        use crate::workspace::room_preview_actions as preview;
        const LINK: &str = "(Timeline || ThreadPanel || EventPanel) && link_asking && !Input";
        const PAGE: &str = "Invitation && !Input";
        const BROWSER: &str = "SpaceBrowser && !Input";
        const SHOWN: &str = "EventPanel && previewing && !Input";
        rows.extend([
            bare("p", preview::Open, LINK),
            bare("p", preview::Open, PAGE),
            vim("space i p", preview::Open, NAV),
            vim("space i p", preview::Open, PAGE),
            bare("shift-p", preview::Open, BROWSER),
            all("alt-p", preview::Open, "NavigatorDialog && !Input"),
            all("alt-p", preview::Open, "CreateJoinField > Input"),
            bare("a", preview::Join, SHOWN),
            all("secondary-enter", preview::Join, SHOWN),
            bare("r", preview::Reload, SHOWN),
            all("f5", preview::Reload, SHOWN),
            bare("b", preview::LoadOlder, SHOWN),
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
            bare("m", members::ToggleMembers, TL),
            bare("shift-m", members::FocusMembers, TL),
            bare("m", members::ToggleMembers, SIDEBAR),
            all("escape", members::LeaveSidebar, SIDEBAR),
            all("escape", members::LeaveSidebar, "ThreadsSidebar && !Input"),
            bare("j", members::SelectNext, MEMBERS),
            all("down", members::SelectNext, MEMBERS),
            bare("k", members::SelectPrev, MEMBERS),
            all("up", members::SelectPrev, MEMBERS),
            bare("r", members::Refresh, MEMBERS),
            bare("]", pins::NextPinned, TL),
            bare("[", pins::PrevPinned, TL),
            bare("g p", pins::GoToPinned, TL),
            bare("g u", accounts::GoToUnread, TL),
            bare("g b", accounts::ReturnToRow, BOTH),
            bare("g shift-u", accounts::MarkRead, TL),
            bare("g @", accounts::GoToNextMention, TL),
            bare("g o", accounts::GoToReplied::default(), MESSAGES),
            all("enter", report::Send, REPORT),
            all("escape", report::Cancel, REPORT),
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
            bare("]", members::NextMembership, MEMBERS),
            bare("[", members::PrevMembership, MEMBERS),
            bare("/", members::FocusFilter, MEMBERS),
            all("enter", members::OpenChat, OPEN),
            bare("o", members::OpenChat, OPEN),
            bare("l", members::OpenChat, OPEN),
            all("enter", members::StartDm, ASKING),
            all("escape", members::CancelStartDm, ASKING),
            all("escape", members::ClearFilter, FILTER),
            all("enter", members::LeaveFilter, FILTER),
        ]);
    }
    // The message search and the room info (ui-and-keyboard.md, Search and
    // Room info): the search field pushes `Input` inside `SearchField`.
    {
        use crate::workspace::room_info_actions as info;
        use crate::workspace::search_actions as search;
        const FOUND: &str = "MessageSearch && !Input";
        const FIELD: &str = "SearchField > Input";
        const ASKING: &str = "MessageSearch && depth_asking && !Input";
        const ASKING_FIELD: &str = "SearchField && depth_asking > Input";
        const INFO: &str = "RoomInfo && !Input";
        rows.extend([
            bare("/", search::InRoom, TL),
            vim("space o /", search::InAccount, WS),
            vim("space /", search::InAllAccounts, WS),
            vim("space o i", info::Open, WS),
            bare("j", search::SelectNext, FOUND),
            all("down", search::SelectNext, FOUND),
            bare("k", search::SelectPrev, FOUND),
            all("up", search::SelectPrev, FOUND),
            bare("g g", search::SelectFirst, FOUND),
            all("home", search::SelectFirst, FOUND),
            bare("shift-g", search::SelectLast, FOUND),
            all("end", search::SelectLast, FOUND),
            all("enter", search::Open::default(), FOUND),
            bare("o", search::Open::default(), FOUND),
            bare("l", search::Open::default(), FOUND),
            bare("/", search::FocusField, FOUND),
            bare("a", search::ToggleScope, FOUND),
            bare("shift-a", search::NextAccount, FOUND),
            all("alt-a", search::ToggleScope, FIELD),
            bare("b", search::LoadOlder, FOUND),
            all("alt-d", search::NextDepth, ASKING),
            all("alt-d", search::NextDepth, ASKING_FIELD),
            all("alt-enter", search::StartFetching, ASKING),
            all("alt-enter", search::StartFetching, ASKING_FIELD),
            all("enter", search::LeaveField, FIELD),
            all("down", search::LeaveField, FIELD),
            all("escape", search::ClearField, FIELD),
            bare("enter", info::GoTo, INFO),
            bare("y", info::CopyAddress, INFO),
            bare("shift-y", info::CopyId, INFO),
            bare("/", search::InRoom, INFO),
            bare("j", source::ScrollDown, INFO),
            all("down", source::ScrollDown, INFO),
            bare("k", source::ScrollUp, INFO),
            all("up", source::ScrollUp, INFO),
            bare("g g", source::ScrollToTop, INFO),
            all("home", source::ScrollToTop, INFO),
            bare("shift-g", source::ScrollToBottom, INFO),
            all("end", source::ScrollToBottom, INFO),
        ]);
    }
    // The person view (ui-and-keyboard.md, Person): `u` opens it from a
    // message, from a member and from the sender of an invitation.
    {
        use crate::workspace::person_actions as person;
        const FROM: &str = "(Timeline || Invitation || ThreadPanel && !send_confirming || EventPanel \
             || Members && !chat_asking) && !Input";
        const PERSON: &str = "Person && !Input && !chat_asking && !block_asking";
        const ASKING: &str = "Person && chat_asking && !Input";
        const BLOCKING: &str = "Person && block_asking && !Input";
        rows.extend([
            bare("u", person::Open::default(), FROM),
            bare("shift-u", person::OpenRight::default(), FROM),
            bare("y", person::CopyId, PERSON),
            bare("r", person::Refresh, PERSON),
            bare("v", person::ViewPicture, PERSON),
            bare("b", person::LoadBanner, PERSON),
            bare("m", person::Message, PERSON),
            bare("shift-v", person::Verify, PERSON),
            bare("d", person::CheckDevices, PERSON),
            bare("shift-d", person::ToggleDevices, PERSON),
            bare("shift-m", person::ToggleRooms, PERSON),
            bare("i", person::ToggleFields, PERSON),
            bare("shift-j", person::SelectNextRoom, PERSON),
            all("shift-down", person::SelectNextRoom, PERSON),
            bare("shift-k", person::SelectPreviousRoom, PERSON),
            all("shift-up", person::SelectPreviousRoom, PERSON),
            all("enter", person::OpenRoom::default(), PERSON),
            bare("a", person::NextAccount, PERSON),
            bare("j", source::ScrollDown, PERSON),
            all("down", source::ScrollDown, PERSON),
            bare("k", source::ScrollUp, PERSON),
            all("up", source::ScrollUp, PERSON),
            bare("g g", source::ScrollToTop, PERSON),
            all("home", source::ScrollToTop, PERSON),
            bare("shift-g", source::ScrollToBottom, PERSON),
            all("end", source::ScrollToBottom, PERSON),
            all("enter", person::StartChat, ASKING),
            all("escape", person::CancelChat, ASKING),
            bare("]", person::SelectNextDevice, PERSON),
            all("alt-shift-down", person::SelectNextDevice, PERSON),
            bare("[", person::SelectPreviousDevice, PERSON),
            all("alt-shift-up", person::SelectPreviousDevice, PERSON),
            bare("shift-b", person::BlockDevice::default(), PERSON),
            all("shift-delete", person::BlockDevice::default(), PERSON),
            bare("g shift-b", person::BlockPerson, PERSON),
            all("alt-shift-delete", person::BlockPerson, PERSON),
            all("enter", person::BlockHere, BLOCKING),
            bare("y", person::BlockHere, BLOCKING),
            all("alt-enter", person::BlockForAll, BLOCKING),
            bare("a", person::BlockForAll, BLOCKING),
            all("shift-enter", person::BlockForOthers, BLOCKING),
            bare("o", person::BlockForOthers, BLOCKING),
            all("escape", person::CancelBlock, BLOCKING),
            bare("n", person::CancelBlock, BLOCKING),
        ]);
    }
    // The log viewer (`workspace/log_view.rs`, D108): its query line
    // pushes `Input` inside `LogFilter`, and the session filter's field
    // inside `LogSessionFilter`. `f` and `shift-f` stay hint mode's. In
    // `standard`, the arrows, `home`, `end`, `enter` and `escape` are the
    // same, the filter and the copies have chords, and the palette and the
    // column headers reach the rest.
    {
        use crate::workspace::log_actions as log;
        const LOG: &str = "LogViewer && !Input";
        const FILTER: &str = "LogFilter > Input";
        const SESSION: &str = "LogSessionFilter > Input";
        rows.extend([
            bare("j", log::SelectNext, LOG),
            all("down", log::SelectNext, LOG),
            bare("k", log::SelectPrev, LOG),
            all("up", log::SelectPrev, LOG),
            bare("g g", log::SelectFirst, LOG),
            all("home", log::SelectFirst, LOG),
            bare("shift-g", log::ToggleFollow, LOG),
            all("end", log::ToggleFollow, LOG),
            bare("/", log::FocusFilter, LOG),
            standard("secondary-f", log::FocusFilter, LOG),
            all("escape", log::ClearFilter, LOG),
            all("escape", log::ClearFilter, FILTER),
            all("enter", log::LeaveFilter, FILTER),
            bare(
                "1",
                log::SetLevel {
                    level: log::LevelArg::Error,
                },
                LOG,
            ),
            bare(
                "2",
                log::SetLevel {
                    level: log::LevelArg::Warn,
                },
                LOG,
            ),
            bare(
                "3",
                log::SetLevel {
                    level: log::LevelArg::Info,
                },
                LOG,
            ),
            bare(
                "4",
                log::SetLevel {
                    level: log::LevelArg::Debug,
                },
                LOG,
            ),
            bare(
                "5",
                log::SetLevel {
                    level: log::LevelArg::Trace,
                },
                LOG,
            ),
            bare("a", log::FilterFocusedAccount, LOG),
            all("enter", log::ToggleDetail, LOG),
            bare("l", log::NextField, LOG),
            all("right", log::NextField, LOG),
            bare("h", log::PrevField, LOG),
            all("left", log::PrevField, LOG),
            bare("s", log::SortNextColumn, LOG),
            bare("shift-s", log::ReverseSort, LOG),
            bare("v", log::SelectRange, LOG),
            bare("x", log::Mark, LOG),
            bare("u", log::ClearMarks, LOG),
            all("secondary-a", log::SelectAll, LOG),
            bare("y", log::CopySelected, LOG),
            standard("secondary-c", log::CopySelected, LOG),
            bare("shift-y", log::CopySelectedRedacted, LOG),
            standard("secondary-shift-c", log::CopySelectedRedacted, LOG),
            bare("r", log::OpenReports, LOG),
            bare("shift-l", log::EditSessionFilter, LOG),
            bare("shift-x", log::ResetSessionFilter, LOG),
            all("enter", log::ApplySessionFilter::default(), SESSION),
            all("escape", log::CancelSessionFilter, SESSION),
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
        // What the panel asks, and the stages of a reset (`reset.rs`).
        // `ctrl-enter` answers the question that costs something, as it does
        // for an account's removal.
        const ASKS_RESET: &str = "Verification && asks_reset && !Input";
        const ASKS_KEY: &str = "Verification && asks_new_key && !Input";
        const RESET: &str = "Verification && reset && !Input";
        const APPROVAL: &str = "Verification && reset_approval && !Input";
        const STOPPED: &str = "Verification && reset_stopped && !Input";
        const PASSWORD: &str = "ResetPassword > Input";
        rows.extend([
            // The window that asks for the passphrase (D392).
            all(
                "enter",
                crate::unlock::actions::Submit,
                "UnlockPassphrase > Input",
            ),
            // A form with no field: enter presses its main button.
            all("enter", crate::unlock::actions::Submit, "Unlock && plain"),
            all("secondary-q", crate::unlock::actions::Quit, "Unlock"),
            all("escape", crate::unlock::actions::Back, "Unlock"),
            all("secondary-o", crate::unlock::actions::AddKeyFile, "Unlock"),
            all("alt-o", crate::unlock::actions::ForgetKeyFiles, "Unlock"),
            all(
                "secondary-shift-o",
                crate::unlock::actions::AddNewKeyFile,
                "Unlock",
            ),
            all(
                "alt-shift-o",
                crate::unlock::actions::ForgetNewKeyFiles,
                "Unlock",
            ),
            all("alt-l", crate::unlock::actions::StartOver, "Unlock"),
            all("pagedown", crate::unlock::actions::PageDown, "Unlock"),
            all("pageup", crate::unlock::actions::PageUp, "Unlock"),
            vim("space o v", verification::Open::default(), WS),
            bare("j", verification::SelectNext, VERIFY),
            all("down", verification::SelectNext, VERIFY),
            bare("k", verification::SelectPrev, VERIFY),
            all("up", verification::SelectPrev, VERIFY),
            bare("a", verification::Accept, VERIFY),
            bare("s", verification::StartSas, VERIFY),
            bare("shift-a", verification::AcceptSas, VERIFY),
            bare("y", verification::Confirm, VERIFY),
            bare("x", verification::Cancel, VERIFY),
            bare("v", verification::VerifyDevice, VERIFY),
            bare("m", verification::NoteIdentity, VERIFY),
            bare("shift-r", verification::SetUpRecovery, VERIFY),
            bare("e", verification::EnterRecoveryKey, VERIFY),
            bare("c", verification::CopyRecoveryKey, KEY_SHOWN),
            bare("d", verification::DismissRecoveryKey, KEY_SHOWN),
            all("enter", verification::SubmitRecoveryKey, ENTRY),
            all("escape", verification::CancelRecoveryKey, ENTRY),
            bare("shift-v", verification::RequestVerification, MEMBERS),
            bare("shift-n", verification::RenewRecoveryKey, VERIFY),
            bare("shift-i", verification::ResetIdentity, VERIFY),
            all("ctrl-enter", verification::ConfirmQuestion, ASKS_RESET),
            all("escape", verification::CancelQuestion, ASKS_RESET),
            all("enter", verification::ConfirmQuestion, ASKS_KEY),
            all("escape", verification::CancelQuestion, ASKS_KEY),
            all("enter", verification::SubmitResetPassword, PASSWORD),
            all("escape", verification::CancelReset, PASSWORD),
            all("escape", verification::CancelReset, RESET),
            all("enter", verification::ResetApproved, APPROVAL),
            bare("o", verification::OpenApproval, APPROVAL),
            bare("c", verification::CopyApproval, APPROVAL),
            all("enter", verification::RetryReset, STOPPED),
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
            vim("space i u", invite::Open, NAV),
            vim("space i shift-u", invite::OpenSpace, NAV),
            vim("space i r", invite::RetryWithHistory::default(), TL),
            vim("space i w", invite::SendWithoutHistory::default(), TL),
            all("enter", invite::Send, DIALOG),
            all("down", invite::SelectNext, DIALOG),
            all("up", invite::SelectPrev, DIALOG),
            all("ctrl-n", invite::SelectNext, DIALOG),
            all("ctrl-p", invite::SelectPrev, DIALOG),
            all("escape", invite::Cancel, DIALOG),
            all("tab", invite::NextField, DIALOG),
            all("shift-tab", invite::NextField, DIALOG),
        ]);
    }
    // Answering an invitation and leaving a room (ui-and-keyboard.md,
    // Invitations and leaving; D280), from the navigator's selected room,
    // from the room's timeline and from the page an invitation shows in its
    // place. `enter` alone never joins or leaves.
    {
        use crate::workspace::membership_actions as room;
        const PAGE: &str = "Invitation && !Input";
        use crate::workspace::room_commands_actions as rooms;
        use crate::workspace::tasks_actions as tasks;
        const ASKING: &str = "LeavingRoom && !Input";
        const ROOMS: &str = "RoomsQuestion && !Input";
        // The inbox's tab of invitations (D437).
        const INVITES: &str = "Invites && !Input";
        rows.extend([
            bare("a", room::AcceptInvitation, INVITES),
            all("secondary-enter", room::AcceptInvitation, INVITES),
            bare("d", room::DeclineInvitation, INVITES),
            all("secondary-backspace", room::DeclineInvitation, INVITES),
            bare("shift-d", room::DeclineWithReason, INVITES),
            all(
                "secondary-shift-backspace",
                room::DeclineWithReason,
                INVITES,
            ),
        ]);
        rows.extend([NAV, PAGE, INVITES].into_iter().flat_map(|at| {
            [
                vim("space i a", room::AcceptInvitation, at),
                vim("space i d", room::DeclineInvitation, at),
                vim("space i shift-d", room::DeclineWithReason, at),
                vim("space i c", room::WithdrawRequest, at),
            ]
        }));
        rows.extend([
            bare("a", room::AcceptInvitation, PAGE),
            all("secondary-enter", room::AcceptInvitation, PAGE),
            bare("d", room::DeclineInvitation, PAGE),
            all("secondary-backspace", room::DeclineInvitation, PAGE),
            bare("shift-d", room::DeclineWithReason, PAGE),
            all("secondary-shift-backspace", room::DeclineWithReason, PAGE),
            bare("j", source::ScrollDown, PAGE),
            all("down", source::ScrollDown, PAGE),
            bare("k", source::ScrollUp, PAGE),
            all("up", source::ScrollUp, PAGE),
            bare("g g", source::ScrollToTop, PAGE),
            all("home", source::ScrollToTop, PAGE),
            bare("shift-g", source::ScrollToBottom, PAGE),
            all("end", source::ScrollToBottom, PAGE),
            vim("space i l", room::Leave, NAV),
            vim("space i l", room::Leave, TL),
            vim("space i j", room::JoinAgain, TL),
            vim("space i j", room::JoinAgain, "Notifications && !Input"),
            vim("space i s", room::LeaveSpace, NAV),
            bare("y", room::leave_question::Confirm, ASKING),
            all("secondary-enter", room::leave_question::Confirm, ASKING),
            bare("n", room::leave_question::Cancel, ASKING),
            all("escape", room::leave_question::Cancel, ASKING),
            bare("y", rooms::Confirm, ROOMS),
            all("secondary-enter", rooms::Confirm, ROOMS),
            bare("n", rooms::Cancel, ROOMS),
            all("escape", rooms::Cancel, ROOMS),
            bare("j", rooms::SelectNext, ROOMS),
            all("down", rooms::SelectNext, ROOMS),
            bare("k", rooms::SelectPrev, ROOMS),
            all("up", rooms::SelectPrev, ROOMS),
            bare("x", rooms::Mark, ROOMS),
            yields("space", rooms::Mark, ROOMS),
            standard("secondary-shift-x", rooms::Mark, ROOMS),
            bare("p", tasks::TogglePause::default(), ROOMS),
            bare("b", tasks::ToBackground, ROOMS),
        ]);
    }
    // The field for a reason in the questions that have one (D463): the
    // keys start on the answers, so a letter typed as one is never text.
    {
        use crate::workspace::deleting_actions as deleting;
        use crate::workspace::membership_actions::leave_question;
        use crate::workspace::reason_actions as reason;
        use crate::workspace::room_commands_actions as rooms;
        const FIELD: &str = "ReasonField > Input";
        for asking in [
            "LeavingRoom && !Input",
            "RoomsQuestion && !Input",
            "DeletingMessages && !Input",
            "SpaceBrowser && leaving && !Input",
            "Timeline && deleting && !Input",
            "ThreadPanel && deleting && !Input",
        ] {
            rows.extend([
                bare("r", reason::Focus, asking),
                all("tab", reason::Focus, asking),
            ]);
        }
        rows.extend([
            all("enter", reason::Leave, FIELD),
            all("escape", reason::Leave, FIELD),
            all("tab", reason::Leave, FIELD),
            all("tab", reason::Leave, "DeleteReason > Input"),
            all(
                "secondary-enter",
                leave_question::Confirm,
                "LeavingRoom > ReasonField > Input",
            ),
            all(
                "secondary-enter",
                rooms::Confirm,
                "RoomsQuestion > ReasonField > Input",
            ),
            all(
                "secondary-enter",
                deleting::Confirm,
                "DeletingMessages > ReasonField > Input",
            ),
        ]);
    }
    // Acts on people (ui-and-keyboard.md, Removing, banning and roles;
    // D470, D473): from the members view and the member sidebar, and the
    // question they open. `enter` alone never acts.
    {
        use crate::workspace::acting_actions as moderate;
        use crate::workspace::members_actions as members;
        use crate::workspace::share_ahead_actions as ahead;
        use crate::workspace::tasks_actions as tasks;
        const MEMBERS: &str = "Members && !Input && !chat_asking";
        const TICKED: &str = "Members && ticked && !Input && !chat_asking";
        // Elsewhere among the members `u` and `shift-u` open a profile.
        const BANNED: &str = "Members && members_banned && !Input && !chat_asking";
        const ROLES: &str = "Acting && !ahead && !Input";
        const AHEAD: &str = "Acting && ahead && !Input";
        const ROOMS: &str = "Acting && ahead_rooms && !Input";
        const ASKING: &str = "Acting && !Input";
        const FIELD: &str = "ActingField > Input";
        rows.extend([
            bare("x", members::Mark, MEMBERS),
            yields("space", members::Mark, MEMBERS),
            standard("secondary-shift-x", members::Mark, MEMBERS),
            bare("shift-j", members::MarkNext, MEMBERS),
            all("shift-down", members::MarkNext, MEMBERS),
            bare("shift-k", members::MarkPrev, MEMBERS),
            all("shift-up", members::MarkPrev, MEMBERS),
            all("secondary-a", members::MarkAll, MEMBERS),
            bare("u", members::ClearMarks, TICKED),
            // Before the sidebar gives the keys back to the messages.
            all("escape", members::ClearMarks, TICKED),
            bare("a", members::LetIn, MEMBERS),
            bare("shift-x", members::Remove, MEMBERS),
            bare("shift-b", members::Ban, MEMBERS),
            bare("shift-u", members::Unban, BANNED),
            bare("shift-r", members::SetRole, MEMBERS),
            vim("space o m", members::OpenMembers, NAV),
            vim("space o shift-m", members::OpenRequests, NAV),
            vim("space o shift-m", members::OpenRequests, TL),
            vim("space o shift-m", members::OpenRequests, "Manage && !Input"),
            bare("y", moderate::Confirm, ASKING),
            all("secondary-enter", moderate::Confirm, ASKING),
            all("secondary-enter", moderate::Confirm, FIELD),
            bare("n", moderate::Cancel, ASKING),
            all("escape", moderate::Cancel, ASKING),
            bare("p", tasks::TogglePause::default(), ASKING),
            bare("b", tasks::ToBackground, ASKING),
            bare("r", moderate::FocusField, ASKING),
            all("tab", moderate::FocusField, ASKING),
            all("enter", moderate::LeaveField, FIELD),
            all("escape", moderate::LeaveField, FIELD),
            all("tab", moderate::LeaveField, FIELD),
            bare("l", moderate::NextRole, ROLES),
            all("right", moderate::NextRole, ROLES),
            bare("h", moderate::PrevRole, ROLES),
            all("left", moderate::PrevRole, ROLES),
            bare("w", moderate::WithoutHistory, ASKING),
            all("alt-w", moderate::WithoutHistory, ASKING),
            bare("s", moderate::ToggleSpaceRooms, ASKING),
            all("alt-s", moderate::ToggleSpaceRooms, ASKING),
            all("alt-s", moderate::ToggleSpaceRooms, FIELD),
            bare("d", moderate::NextDelete, ASKING),
            all("alt-d", moderate::NextDelete, ASKING),
            all("alt-d", moderate::NextDelete, FIELD),
            bare("shift-d", moderate::PrevDelete, ASKING),
            all("alt-shift-d", moderate::PrevDelete, ASKING),
            all("alt-shift-d", moderate::PrevDelete, FIELD),
        ]);
        // What goes with an invitation to a space (`share_ahead.rs`, D1104).
        rows.extend([
            bare("a", ahead::ToggleAll, AHEAD),
            all("alt-a", ahead::ToggleAll, AHEAD),
            bare("o", ahead::ShowRooms, AHEAD),
            all("alt-o", ahead::ShowRooms, AHEAD),
            bare("l", ahead::NextChoice, AHEAD),
            all("right", ahead::NextChoice, AHEAD),
            bare("h", ahead::PrevChoice, AHEAD),
            all("left", ahead::PrevChoice, AHEAD),
            bare("j", ahead::NextRoom, ROOMS),
            all("down", ahead::NextRoom, ROOMS),
            bare("k", ahead::PrevRoom, ROOMS),
            all("up", ahead::PrevRoom, ROOMS),
            bare("x", ahead::ToggleRoom::default(), ROOMS),
            all("alt-x", ahead::ToggleRoom::default(), ROOMS),
        ]);
    }
    // The question before several messages are deleted (D467). `enter` alone
    // never deletes.
    {
        use crate::workspace::deleting_actions as deleting;
        use crate::workspace::tasks_actions as tasks;
        const ASKING: &str = "DeletingMessages && !Input";
        rows.extend([
            bare("y", deleting::Confirm, ASKING),
            all("secondary-enter", deleting::Confirm, ASKING),
            bare("n", deleting::Cancel, ASKING),
            all("escape", deleting::Cancel, ASKING),
            bare("s", deleting::StopReading, ASKING),
            all("alt-s", deleting::StopReading, ASKING),
            bare("p", tasks::TogglePause::default(), ASKING),
            bare("b", tasks::ToBackground, ASKING),
        ]);
    }
    // Asking to join a room (`knocking.rs`, D740). `enter` alone never
    // sends.
    {
        use crate::workspace::knocking_actions::{self as room, question as knock};
        const ENDED: &str = "Invitation && request_ended";
        const ASKING: &str = "KnockQuestion && !Input";
        const FIELD: &str = "KnockReason > Input";
        rows.extend([
            bare("a", room::AskToJoin, ENDED),
            all("secondary-enter", room::AskToJoin, ENDED),
            bare("y", knock::Confirm, ASKING),
            all("secondary-enter", knock::Confirm, ASKING),
            all("secondary-enter", knock::Confirm, FIELD),
            bare("n", knock::Cancel, ASKING),
            all("escape", knock::Cancel, ASKING),
            bare("r", knock::FocusReason, ASKING),
            all("tab", knock::FocusReason, ASKING),
            all("enter", knock::LeaveReason, FIELD),
            all("escape", knock::LeaveReason, FIELD),
            all("tab", knock::LeaveReason, FIELD),
        ]);
    }
    // A room's older messages, for somebody in it (`share_history.rs`,
    // D1100 and D1101). `enter` alone never shares.
    {
        use crate::workspace::share_history_actions as share;
        const FROM: &str = "(Timeline || ThreadPanel || Members && !chat_asking \
             || Person && !chat_asking && !block_asking) && !Input";
        const ASKING: &str = "SharingHistory && !Input";
        rows.extend([
            vim("space i h", share::Open, FROM),
            vim("space i g", share::GetMessages::default(), TL),
            vim("space i n", share::NotNow::default(), TL),
            vim("space i k", share::ShareMissing, TL),
            vim("space i shift-k", share::KeepMissing, TL),
            bare("y", share::Confirm, ASKING),
            all("secondary-enter", share::Confirm, ASKING),
            bare("n", share::Cancel, ASKING),
            all("escape", share::Cancel, ASKING),
        ]);
    }
    // What a room or a space is set to (`manage.rs`, D471). In a field
    // `escape` goes back to the lines, and saving works from everywhere.
    {
        use crate::workspace::manage_actions as manage;
        use crate::workspace::moderation_history_actions as history;
        use crate::workspace::person_actions as person;
        use crate::workspace::tasks_actions as tasks;
        use crate::workspace::upgrade_actions as upgrade;
        const LINES: &str = "Manage && !Input && !manage_asking && !manage_saving \
                             && !link_asking && !manage_history";
        const HISTORY: &str = "Manage && manage_history && !link_asking";
        const OPEN: &str = "Manage && !manage_asking && !manage_saving && !manage_history";
        const ASKING: &str = "Manage && manage_asking && !Input";
        const SAVING: &str = "Manage && manage_saving && !Input";
        const UPGRADING: &str = "Manage && manage_upgrading && !Input";
        const TOPIC: &str = "ManageTopic > Input";
        const ADDRESS: &str = "ManageAddress > Input";
        const ENTRY: &str = "ManageEntry > Input";
        const NUMBER: &str = "ManageNumber > Input";
        const NAME: &str = "ManageField > Input";
        rows.extend([
            vim("space o e", manage::Open, WS),
            bare("j", manage::SelectNext, LINES),
            all("down", manage::SelectNext, LINES),
            bare("k", manage::SelectPrev, LINES),
            all("up", manage::SelectPrev, LINES),
            bare("]", manage::NextSection, LINES),
            bare("[", manage::PrevSection, LINES),
            all("pagedown", manage::NextSection, LINES),
            all("pageup", manage::PrevSection, LINES),
            bare("l", manage::NextValue, LINES),
            all("right", manage::NextValue, LINES),
            bare("h", manage::PrevValue, LINES),
            all("left", manage::PrevValue, LINES),
            all("enter", manage::Edit, LINES),
            bare("x", manage::TakeOff, LINES),
            bare("p", manage::SetPicture::default(), LINES),
            bare("u", manage::Revert, LINES),
            bare("shift-u", manage::Discard, LINES),
            bare("r", manage::Refresh, LINES),
            bare("s", manage::ResendState, LINES),
            bare("v", upgrade::Upgrade, LINES),
            bare("shift-h", history::ToggleHistory, LINES),
            all("alt-h", history::ToggleHistory, LINES),
            bare("shift-h", history::ToggleHistory, HISTORY),
            all("alt-h", history::ToggleHistory, HISTORY),
            all("escape", history::ToggleHistory, HISTORY),
            bare("j", manage::SelectNext, HISTORY),
            all("down", manage::SelectNext, HISTORY),
            bare("k", manage::SelectPrev, HISTORY),
            all("up", manage::SelectPrev, HISTORY),
            bare("l", history::NextKind, HISTORY),
            all("right", history::NextKind, HISTORY),
            bare("h", history::PrevKind, HISTORY),
            all("left", history::PrevKind, HISTORY),
            all("enter", history::GoToEntry::default(), HISTORY),
            bare("u", person::Open::default(), HISTORY),
            bare("b", history::LoadOlder, HISTORY),
            all("alt-b", history::LoadOlder, HISTORY),
            bare("r", manage::Refresh, HISTORY),
            bare("l", upgrade::NextVersion, UPGRADING),
            all("right", upgrade::NextVersion, UPGRADING),
            bare("h", upgrade::PrevVersion, UPGRADING),
            all("left", upgrade::PrevVersion, UPGRADING),
            bare("c", upgrade::ToggleCreators, UPGRADING),
            all("alt-c", upgrade::ToggleCreators, UPGRADING),
            bare("i", upgrade::ToggleInvite, UPGRADING),
            all("alt-i", upgrade::ToggleInvite, UPGRADING),
            bare("s", upgrade::ToggleSpaces, UPGRADING),
            all("alt-s", upgrade::ToggleSpaces, UPGRADING),
            all("secondary-s", manage::Save, OPEN),
            bare("y", manage::Confirm, ASKING),
            all("secondary-enter", manage::Confirm, ASKING),
            bare("n", manage::Cancel, ASKING),
            all("escape", manage::Cancel, ASKING),
            all("escape", manage::Cancel, SAVING),
            bare("p", tasks::TogglePause::default(), SAVING),
            all("enter", manage::LeaveField, NAME),
            all("enter", manage::AddAddress, ADDRESS),
            all("enter", manage::ShutOut, ENTRY),
            all("secondary-enter", manage::LetIn, ENTRY),
            all("enter", manage::SetNumber, NUMBER),
        ]);
        rows.extend([NAME, TOPIC, ADDRESS, ENTRY, NUMBER].map(|field| {
            // In a field `escape` goes back to the lines.
            all("escape", manage::LeaveField, field)
        }));
    }
    // The page that sets several rooms together (`several.rs`, D1020). The
    // keys of its list of changes hold only while it waits for an answer.
    {
        use crate::workspace::several_actions as several;
        use crate::workspace::tasks_actions as tasks;
        const PAGE: &str = "SeveralRooms && !several_asking && !several_making && !several_made";
        const LINES: &str =
            "SeveralRooms && !Input && !several_asking && !several_making && !several_made";
        const LISTS: &str = "SeveralRooms && !Input";
        const ASKING: &str = "SeveralRooms && several_asking";
        const MAKING: &str = "SeveralRooms && several_making";
        const MADE: &str = "SeveralRooms && several_made";
        const VALUE: &str = "SeveralValue > Input";
        rows.extend([
            bare("j", several::SelectNext, LISTS),
            all("down", several::SelectNext, LISTS),
            bare("k", several::SelectPrev, LISTS),
            all("up", several::SelectPrev, LISTS),
            bare("s", several::OtherSide, LISTS),
            all("alt-s", several::OtherSide, LISTS),
            bare("]", several::NextSection, LISTS),
            bare("[", several::PrevSection, LISTS),
            all("pagedown", several::NextSection, LISTS),
            all("pageup", several::PrevSection, LISTS),
            bare("l", several::NextValue, LINES),
            all("right", several::NextValue, LINES),
            bare("h", several::PrevValue, LINES),
            all("left", several::PrevValue, LINES),
            all("enter", several::Write, LINES),
            bare("o", several::ShowRooms, LINES),
            all("alt-enter", several::ShowRooms, LINES),
            bare("u", several::Undo, LINES),
            all("delete", several::Undo, LINES),
            bare("shift-u", several::Discard, LINES),
            all("shift-delete", several::Discard, LINES),
            all("secondary-s", several::Review, PAGE),
            all("enter", several::Apply, VALUE),
            all("escape", several::LeaveField, VALUE),
            bare("x", several::Mark, ASKING),
            yields("space", several::Mark, ASKING),
            standard("secondary-shift-x", several::Mark, ASKING),
            bare("b", several::GroupByRoom, ASKING),
            all("alt-b", several::GroupByRoom, ASKING),
            all("secondary-enter", several::Make, ASKING),
            all("escape", several::Back, ASKING),
            all("escape", several::Back, MAKING),
            bare("p", tasks::TogglePause::default(), MAKING),
            all("escape", several::Back, MADE),
        ]);
    }
    // The poll dialog (D1050): its fields push `Input` inside
    // `PollQuestion` and `PollAnswer`, beside which `empty` stands while an
    // answer holds nothing.
    {
        use crate::workspace::poll_dialog_actions as poll;
        const QUESTION: &str = "PollQuestion > Input";
        const ANSWER: &str = "PollAnswer > Input";
        const EMPTY: &str = "(PollAnswer && empty) > Input";
        rows.extend([
            all("alt-x", poll::RemoveAnswer::default(), ANSWER),
            all("backspace", poll::RemoveAnswer::default(), EMPTY),
            all("alt-up", poll::MoveAnswerUp, ANSWER),
            all("alt-down", poll::MoveAnswerDown, ANSWER),
            all("secondary-l", accounts::composer::TogglePoll, "PollDialog"),
        ]);
        rows.extend([QUESTION, ANSWER].into_iter().flat_map(|field| {
            [
                all("enter", poll::Next, field),
                all("down", poll::Next, field),
                all("up", poll::Previous, field),
                all("alt-m", poll::ToggleSeveral, field),
                all("alt--", poll::FewerSelections, field),
                all("alt-=", poll::MoreSelections, field),
                all("alt-d", poll::ToggleDisclosed, field),
                all("secondary-enter", poll::Send, field),
                all("escape", poll::Cancel, field),
                all("alt-shift-x", poll::Discard, field),
            ]
        }));
    }
    // The emoji picker, whose filter holds the keys (D411).
    {
        use crate::workspace::emoji_picker_actions as emoji;
        const EMOJI: &str = "EmojiPicker > Input";
        let more = emoji::Take {
            keep_open: true,
            ..emoji::Take::default()
        };
        rows.extend([
            all("left", emoji::SelectLeft, EMOJI),
            all("right", emoji::SelectRight, EMOJI),
            all("up", emoji::SelectUp, EMOJI),
            all("down", emoji::SelectDown, EMOJI),
            all("ctrl-pagedown", emoji::NextCategory, EMOJI),
            all("ctrl-pageup", emoji::PrevCategory, EMOJI),
            all("alt-t", emoji::NextTone, EMOJI),
            // The key that opened it turns it over (D512).
            all("secondary-e", emoji::ToggleStickers, EMOJI),
            all("enter", emoji::Take::default(), EMOJI),
            all("shift-enter", more, EMOJI),
            all("escape", emoji::Close, EMOJI),
        ]);
    }
    // Sending to several rooms (`broadcast::Open`, whose own key is the
    // module's): the picker's filter pushes `Input` inside
    // `BroadcastPicker`, and `empty` stands beside it while nothing is typed.
    // Plain `enter` sends nothing, so that no message goes to several rooms
    // by the key that sends it to one.
    {
        use crate::workspace::broadcast_actions as broadcast;
        use crate::workspace::broadcast_actions::Relation;
        const FILTER: &str = "BroadcastPicker > Input";
        const EMPTY: &str = "BroadcastPicker && empty > Input";
        const ASKED: &str = "BroadcastConfirm";
        let check = |relation| broadcast::CheckRelation { relation };
        rows.extend([
            all("down", broadcast::SelectNext, FILTER),
            all("up", broadcast::SelectPrev, FILTER),
            all("tab", broadcast::Toggle, FILTER),
            all("shift-tab", broadcast::ToggleBack, FILTER),
            all("left", broadcast::Fold, EMPTY),
            all("right", broadcast::Unfold, EMPTY),
            all("alt-g", check(Relation::Group), FILTER),
            all("alt-d", check(Relation::Shown), FILTER),
            all("alt-o", check(Relation::Open), FILTER),
            all("alt-a", broadcast::ToggleMatches, FILTER),
            all("alt-c", broadcast::Clear, FILTER),
            all("secondary-enter", broadcast::Send, FILTER),
            all("escape", broadcast::Cancel, FILTER),
            all("ctrl-enter", broadcast::Confirm, ASKED),
            all("escape", broadcast::Decline, ASKED),
            vim("space b s", broadcast::Stop, WS),
            vim("space b r", broadcast::RetryFailed, WS),
        ]);
    }
    // Attaching a file from the composer (ui-and-keyboard.md, Composer),
    // and the attachment review dialog, whose caption field pushes `Input`
    // inside `AttachmentCaption`, and each of whose buttons and boxes is an
    // `AttachmentControl`. In the caption `enter` sends, as it does in the
    // composer, and `shift-enter` is the field's own new line. `space`
    // has no row, since it leads the sequences of Vim's keys.
    {
        use crate::workspace::attachment_review_actions as review;
        const CAPTION: &str = "AttachmentCaption > Input";
        const CONTROL: &str = "AttachmentControl";
        rows.extend([
            all(
                "secondary-u",
                accounts::composer::Attach::default(),
                "Composer",
            ),
            standard("secondary-u", accounts::composer::Attach::default(), BOTH),
            all("enter", review::PressControl, CONTROL),
        ]);
        rows.extend([CAPTION, CONTROL].into_iter().flat_map(|at| {
            [
                all("ctrl-enter", review::Send, at),
                all("secondary-shift-enter", review::SendToRooms, at),
                all("escape", review::Cancel, at),
                all("alt-1", review::NameByType, at),
                all("alt-2", review::NameRandom, at),
                all("alt-3", review::NameHash, at),
                all("alt-4", review::NameOriginal, at),
                all("alt-n", review::NextName, at),
                all("alt-q", review::ToggleOriginalQuality, at),
                all("alt-c", review::ConfirmFindings, at),
                all("alt-m", review::MakeCopy, at),
                all("alt-i", review::ToggleReplyBell, at),
                all("alt-p", review::PlayPicture, at),
                all("tab", review::NextControl, at),
                all("shift-tab", review::PrevControl, at),
            ]
        }));
        // Last, so that the button's tooltip names it.
        rows.push(all("enter", review::Send, CAPTION));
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
        // The removal dialog's keys are no bare printable keys, so every
        // preset has them. `shift-d` and `shift-f` type a letter, so they
        // are not in `standard`, as `r` is not; it reaches
        // `account_manager::RemoveAccount` and `ForgetAccount` from the
        // palette (D50: what has no chord stays in the palette).
        const REMOVING: &str = "AccountManager && removing && !Input";
        use crate::workspace::account_removal_actions as removal;
        // The form for a new account: its fields push `Input` inside
        // `AddAccountField` and, the last one, `AddAccountPassword`.
        const ADDING: &str = "AccountManager && adding && !login_page && !Input";
        // The server's login page, whose one field is in `AddAccountAnswer`.
        const LOGIN_PAGE: &str = "AccountManager && login_page && !Input";
        const ADD_ANSWER: &str = "AddAccountAnswer > Input";
        const ADD_FIELD: &str = "AddAccountField > Input";
        const ADD_PASSWORD: &str = "AddAccountPassword > Input";
        use crate::workspace::add_account_actions as add;
        // Another connection's form, whose address pushes `Input` inside
        // `AccountConnectionField`.
        const CONNECTING: &str = "AccountManager && connecting && !Input";
        const CONNECT_FIELD: &str = "AccountConnectionField > Input";
        // The devices, whose keys come after the accounts' and so win.
        const DEVICES: &str = "AccountManager && devices && !Input";
        // The questions before a sign-out and a deactivation. The first has
        // no field before the homeserver asks for the password.
        const DECIDING: &str = "AccountManager && deciding && !Input";
        const WORD: &str = "AccountDeedWord > Input";
        const DEED_PASSWORD: &str = "AccountDeedPassword > Input";
        use crate::workspace::{
            account_actions as account, account_connection_actions as connection,
            account_deed_actions as deed, account_devices_actions as devices,
            vpn_exits_actions as exits,
        };
        // The lists of VPN exits, which lie over the rest of the panel.
        const EXITS: &str = "VpnExits";
        rows.extend(
            [ADDING, ADD_FIELD, ADD_PASSWORD, CONNECTING, CONNECT_FIELD]
                .into_iter()
                .flat_map(|at| {
                    [
                        all("alt-m", exits::PickMullvad, at),
                        all("alt-i", exits::PickIvpn, at),
                        all("alt-e", exits::PickOwn, at),
                        all("alt-v", exits::Open, at),
                    ]
                }),
        );
        rows.extend([
            bare("m", exits::FetchMullvad, EXITS),
            bare("shift-m", exits::ForgetMullvad, EXITS),
            bare("i", exits::FetchIvpn, EXITS),
            bare("shift-i", exits::ForgetIvpn, EXITS),
            bare("o", exits::LoadFile, EXITS),
            bare("shift-o", exits::ForgetOwn, EXITS),
            all("escape", exits::Close, EXITS),
        ]);
        rows.extend([ADD_FIELD, ADD_PASSWORD].into_iter().flat_map(|field| {
            [
                all("tab", add::NextField, field),
                all("shift-tab", add::PrevField, field),
                all("escape", add::Cancel, field),
            ]
        }));
        rows.extend(
            [ADDING, ADD_FIELD, ADD_PASSWORD]
                .into_iter()
                .flat_map(|at| {
                    [
                        all("alt-h", add::ToggleHomeserver, at),
                        all("alt-c", add::NextConnection, at),
                        all("alt-b", add::SubmitBrowser, at),
                        all("ctrl-enter", add::UseOAuth, at),
                    ]
                }),
        );
        rows.extend([LOGIN_PAGE, ADD_ANSWER].into_iter().flat_map(|at| {
            [
                all("enter", add::Answer, at),
                all("alt-o", add::OpenPage, at),
                all("alt-l", add::CopyPage, at),
                all("tab", add::NextField, at),
                all("shift-tab", add::PrevField, at),
                all("escape", add::Cancel, at),
            ]
        }));
        rows.extend([
            bare("j", manager::SelectNext, AM),
            all("down", manager::SelectNext, AM),
            bare("k", manager::SelectPrev, AM),
            all("up", manager::SelectPrev, AM),
            bare("a", add::Add, AM),
            all("enter", add::NextField, ADDING),
            all("escape", add::Cancel, ADDING),
            all("enter", add::NextField, ADD_FIELD),
            all("enter", add::Submit, ADD_PASSWORD),
            bare("r", manager::RenameDevice, AM),
            bare("shift-d", manager::RemoveAccount, AM),
            bare("m", actions::profile::MoveAccount::default(), AM),
            bare("shift-f", manager::ForgetAccount, AM),
            bare("c", account::Connection::default(), AM),
            bare("t", account::NewTorCircuit::default(), AM),
            bare("e", account::NewExit::default(), AM),
            bare("v", exits::Open, AM),
            bare("i", account::ToggleCircuitAddresses, AM),
            bare("p", account::Pause::default(), AM),
            bare("shift-p", account::Resume::default(), AM),
            bare("d", account::Devices::default(), AM),
            all("enter", removal::Confirm, REMOVING),
            all("ctrl-enter", removal::ConfirmKeyLoss, REMOVING),
            all("alt-r", removal::SetUpRecoveryFirst, REMOVING),
            all("escape", removal::Cancel, REMOVING),
            all("enter", rename::Continue, DIALOG),
            all("alt-enter", rename::ConfirmRemoval, DIALOG),
            all("escape", rename::Cancel, DIALOG),
            all("enter", rename::Submit, FIELD),
            all("alt-g", rename::Generate, FIELD),
            all("alt-r", rename::RemoveName, FIELD),
            all("ctrl-enter", rename::SendAnyway, FIELD),
            all("escape", rename::Cancel, FIELD),
        ]);
        rows.extend([CONNECTING, CONNECT_FIELD].into_iter().flat_map(|at| {
            [
                all("enter", connection::Submit, at),
                all("alt-c", connection::NextConnection, at),
                all("escape", connection::Cancel, at),
            ]
        }));
        rows.extend([
            bare("j", devices::SelectNext, DEVICES),
            all("down", devices::SelectNext, DEVICES),
            bare("k", devices::SelectPrev, DEVICES),
            all("up", devices::SelectPrev, DEVICES),
            bare("r", devices::Rename, DEVICES),
            bare("x", devices::SignOut, DEVICES),
            bare("shift-x", devices::SignOutOthers, DEVICES),
            bare("i", devices::ToggleAddresses, DEVICES),
            all("f5", devices::Refresh, DEVICES),
            all("alt-m", devices::ManageOnPage, DEVICES),
            all("alt-o", devices::OpenPage, DEVICES),
            all("alt-l", devices::CopyPage, DEVICES),
            all("escape", devices::Close, DEVICES),
            all("enter", deed::Confirm, DECIDING),
            all("enter", deed::Confirm, WORD),
            all("enter", deed::SendPassword, DEED_PASSWORD),
            all("alt-r", deed::ForgetHere, DECIDING),
        ]);
        rows.extend([DECIDING, WORD, DEED_PASSWORD].into_iter().flat_map(|at| {
            [
                all("alt-e", deed::ToggleErase, at),
                all("alt-o", deed::OpenPage, at),
                all("alt-l", deed::CopyPage, at),
                all("escape", deed::Cancel, at),
            ]
        }));
    }
    // The settings editor (ui-and-keyboard.md, Default keymap: SettingsEditor).
    rows.extend([
        all(
            "secondary-shift-,",
            room_settings::OpenSettings::default(),
            "Workspace",
        ),
        bare("shift-x", room_settings::ResetSettings::default(), SET_ROWS),
        all(
            "shift-delete",
            room_settings::ResetSettings::default(),
            SET_ROWS,
        ),
        all("enter", room_settings::ConfirmReset, SET_ASKS),
        bare("y", room_settings::ConfirmReset, SET_ASKS),
        all("escape", room_settings::CancelReset, SET_ASKS),
        bare("n", room_settings::CancelReset, SET_ASKS),
        bare("j", settings_editor::SelectNext, SET),
        all("down", settings_editor::SelectNext, SET),
        bare("k", settings_editor::SelectPrev, SET),
        all("up", settings_editor::SelectPrev, SET),
        bare("g g", settings_editor::SelectFirst, SET),
        all("home", settings_editor::SelectFirst, SET),
        bare("shift-g", settings_editor::SelectLast, SET),
        all("end", settings_editor::SelectLast, SET),
        bare("}", settings_editor::NextSection, SET_ROWS),
        all("pagedown", settings_editor::NextSection, SET_ROWS),
        bare("{", settings_editor::PrevSection, SET_ROWS),
        all("pageup", settings_editor::PrevSection, SET_ROWS),
        bare("z", settings_editor::FoldArea, SET_ROWS),
        bare("shift-z", settings_editor::FoldAreas, SET_ROWS),
        bare("]", settings_editor::NextTarget, SET_ROWS),
        all("right", settings_editor::NextTarget, SET_ROWS),
        bare("[", settings_editor::PrevTarget, SET_ROWS),
        all("left", settings_editor::PrevTarget, SET_ROWS),
        all("enter", settings_editor::Edit, SET_ROWS),
        bare("e", settings_editor::Edit, SET_ROWS),
        bare("x", settings_editor::Reset, SET_ROWS),
        all("delete", settings_editor::Reset, SET_ROWS),
        bare("shift-y", settings_editor::CopyLink, SET_ROWS),
        all("secondary-c", settings_editor::CopyLink, SET_ROWS),
        bare("/", settings_editor::FocusSearch, SET_ROWS),
        all("secondary-f", settings_editor::FocusSearch, SET_ROWS),
        all("escape", settings_editor::ClearSearch, SET_ROWS),
        bare("o", settings_editor::OpenFile, SET_ROWS),
        bare("shift-o", settings_editor::FinishText, SET_TEXT),
        bare("shift-d", settings_editor::DiscardText, SET_TEXT),
        all("enter", settings_editor::Apply, SET_CHOICES),
        all("escape", settings_editor::Cancel, SET_CHOICES),
        all("enter", settings_editor::Apply, SET_VALUE),
        all("escape", settings_editor::Cancel, SET_VALUE),
        all("down", settings_editor::SelectNext, SET_FIND),
        all("up", settings_editor::SelectPrev, SET_FIND),
        all("enter", settings_editor::Apply, SET_FIND),
        all("escape", settings_editor::Cancel, SET_FIND),
        all("enter", settings_editor::LeaveSearch, SET_SEARCH),
        all("down", settings_editor::LeaveSearch, SET_SEARCH),
        all("escape", settings_editor::ClearSearch, SET_SEARCH),
    ]);
    // The background tasks (D680).
    {
        use crate::workspace::tasks_actions as tasks;
        const IN: &str = "BackgroundTasks && !Input";
        rows.extend([
            vim("space o t", tasks::Open, WS),
            vim("space d t", tasks::Toggle, WS),
            bare("j", tasks::SelectNext, IN),
            all("down", tasks::SelectNext, IN),
            bare("k", tasks::SelectPrev, IN),
            all("up", tasks::SelectPrev, IN),
            bare("g g", tasks::SelectFirst, IN),
            all("home", tasks::SelectFirst, IN),
            bare("shift-g", tasks::SelectLast, IN),
            all("end", tasks::SelectLast, IN),
            bare("l", tasks::Unfold, IN),
            all("right", tasks::Unfold, IN),
            bare("h", tasks::Fold, IN),
            all("left", tasks::Fold, IN),
            all("enter", tasks::OpenSelected, IN),
            bare("p", tasks::TogglePause::default(), IN),
            bare("shift-p", tasks::TogglePauseAll, IN),
            bare("x", tasks::Cancel::default(), IN),
            bare("r", tasks::TryAgain::default(), IN),
            bare("d", tasks::Clear::default(), IN),
            all("delete", tasks::Clear::default(), IN),
            bare("shift-d", tasks::ClearFinished, IN),
        ]);
    }
    // The inbox (D430) and "do not disturb".
    {
        use crate::notify::actions as inbox;
        const IN: &str = "Notifications && !Input";
        const ASKING: &str = "MarkingAllRead && !Input";
        // Its tab of those who ask to join (D742).
        const REQUESTS: &str = "Requests && !Input";
        use crate::workspace::person_actions as person;
        rows.extend([
            vim("space o n", inbox::OpenInbox, WS),
            vim("space d n", inbox::ToggleInbox, WS),
            vim("space n n", inbox::OpenNextUnread, WS),
            vim("space n d", inbox::DoNotDisturb::default(), WS),
            // The user's own files that give something away (D581).
            vim(
                "space n f",
                crate::workspace::file_facts_actions::ShowExposed::default(),
                WS,
            ),
            // Their older photos (D584).
            vim(
                "space n p",
                crate::workspace::file_facts_actions::CheckOlderPhotos::default(),
                WS,
            ),
            vim(
                "space n shift-p",
                crate::workspace::file_facts_actions::StopCheckingPhotos::default(),
                WS,
            ),
            bare("j", inbox::SelectNext, IN),
            all("down", inbox::SelectNext, IN),
            bare("k", inbox::SelectPrev, IN),
            all("up", inbox::SelectPrev, IN),
            bare("g g", inbox::SelectFirst, IN),
            all("home", inbox::SelectFirst, IN),
            bare("shift-g", inbox::SelectLast, IN),
            all("end", inbox::SelectLast, IN),
            all("enter", inbox::OpenSelected, IN),
            bare("i", inbox::WriteSelected, IN),
            bare("p", inbox::PreviewSelected, IN),
            bare(
                "v",
                inbox::SplitSelected {
                    direction: inbox::SplitArg::Right,
                },
                IN,
            ),
            bare(
                "s",
                inbox::SplitSelected {
                    direction: inbox::SplitArg::Down,
                },
                IN,
            ),
            bare("shift-r", inbox::MarkRead::default(), IN),
            bare("m", inbox::MarkReadAlone::default(), IN),
            bare("w", inbox::OpenAs::default(), IN),
            bare("shift-a", inbox::MarkAllRead, IN),
            bare("]", inbox::NextTab, IN),
            bare("[", inbox::PrevTab, IN),
            bare("}", inbox::NextFilter, IN),
            bare("{", inbox::PrevFilter, IN),
            bare("r", inbox::ToggleRead, IN),
            bare("b", inbox::ToggleBans, IN),
            bare("e", inbox::ShowMore::default(), IN),
            bare("o", inbox::LookFurther::default(), IN),
            bare("shift-o", inbox::CheckRooms, IN),
            bare("a", inbox::LetIn, REQUESTS),
            all("secondary-enter", inbox::LetIn, REQUESTS),
            bare("d", inbox::TurnDown, REQUESTS),
            all("secondary-backspace", inbox::TurnDown, REQUESTS),
            bare("shift-b", inbox::BanAsker, REQUESTS),
            bare("u", person::Open::default(), REQUESTS),
            bare("shift-u", person::OpenRight::default(), REQUESTS),
            all("enter", inbox::ConfirmMarkAll, ASKING),
            all("escape", inbox::CancelMarkAll, ASKING),
        ]);
    }
    // The privacy dashboard (D590).
    {
        use crate::workspace::privacy_actions::{self as privacy, WayArg};
        const IN: &str = "PrivacyDashboard && !Input";
        let by = |way| privacy::Fix {
            finding: None,
            way: Some(way),
        };
        rows.extend([
            all("secondary-shift-y", privacy::OpenDashboard, "Workspace"),
            vim("space o y", privacy::OpenDashboard, WS),
            bare("j", privacy::SelectNext, IN),
            all("down", privacy::SelectNext, IN),
            bare("k", privacy::SelectPrev, IN),
            all("up", privacy::SelectPrev, IN),
            bare("g g", privacy::SelectFirst, IN),
            all("home", privacy::SelectFirst, IN),
            bare("shift-g", privacy::SelectLast, IN),
            all("end", privacy::SelectLast, IN),
            all("enter", privacy::Fix::default(), IN),
            bare("s", by(WayArg::Setting), IN),
            bare("r", by(WayArg::Rooms), IN),
            bare("x", privacy::Dismiss::default(), IN),
            all("delete", privacy::Dismiss::default(), IN),
            bare("c", privacy::Check::default(), IN),
            bare("shift-c", privacy::CheckAll, IN),
            bare("v", privacy::ToggleAddress::default(), IN),
            bare("shift-v", privacy::ToggleAddresses, IN),
            bare("h", privacy::MarkHomeNetwork::default(), IN),
            bare(
                "p",
                crate::workspace::file_facts_actions::CheckOlderPhotos::default(),
                IN,
            ),
            bare(
                "shift-p",
                crate::workspace::file_facts_actions::StopCheckingPhotos::default(),
                IN,
            ),
            bare("d", privacy::ToggleDismissed, IN),
            bare("]", privacy::NextFilter, IN),
            bare("[", privacy::PrevFilter, IN),
        ]);
    }
    // The theme editor (D889).
    {
        use crate::workspace::theme_editor_actions as theme;
        const IN: &str = "ThemeEditor && !Input";
        const ROWS: &str = "ThemeEditor && !Input && !choosing";
        const CHOICES: &str = "ThemeEditor && choosing && !Input";
        const POINTING: &str = "ThemeEditor && pointing && !Input";
        const TYPED: &str = "ThemeField > Input";
        const FIND: &str = "ThemeFind > Input";
        let by = |by| theme::Adjust { by };
        rows.extend([
            vim("space o shift-t", theme::Open, WS),
            bare("j", theme::SelectNext, IN),
            all("down", theme::SelectNext, IN),
            bare("k", theme::SelectPrev, IN),
            all("up", theme::SelectPrev, IN),
            bare("g g", theme::SelectFirst, IN),
            all("home", theme::SelectFirst, IN),
            bare("shift-g", theme::SelectLast, IN),
            all("end", theme::SelectLast, IN),
            bare("h", by(-1), ROWS),
            all("left", by(-1), ROWS),
            bare("l", by(1), ROWS),
            all("right", by(1), ROWS),
            bare("shift-h", by(-10), ROWS),
            all("shift-left", by(-10), ROWS),
            bare("shift-l", by(10), ROWS),
            all("shift-right", by(10), ROWS),
            bare("s", theme::NextSlider, ROWS),
            all("shift-down", theme::NextSlider, ROWS),
            bare("shift-s", theme::PrevSlider, ROWS),
            all("shift-up", theme::PrevSlider, ROWS),
            bare("]", theme::NextTab, ROWS),
            all("pagedown", theme::NextTab, ROWS),
            bare("[", theme::PrevTab, ROWS),
            all("pageup", theme::PrevTab, ROWS),
            all("enter", theme::Edit, ROWS),
            bare("e", theme::Edit, ROWS),
            bare("x", theme::Reset, ROWS),
            all("delete", theme::Reset, ROWS),
            bare("t", theme::ChooseTheme, ROWS),
            bare("f", theme::Fix, ROWS),
            bare("u", theme::UndoAll, ROWS),
            bare("p", theme::PointAt, ROWS),
            all("secondary-s", theme::Save, ROWS),
            all("escape", theme::Cancel, POINTING),
            all("enter", theme::Apply, CHOICES),
            all("escape", theme::Cancel, CHOICES),
            all("enter", theme::Apply, TYPED),
            all("escape", theme::Cancel, TYPED),
            all("down", theme::SelectNext, FIND),
            all("up", theme::SelectPrev, FIND),
            all("enter", theme::Apply, FIND),
            all("escape", theme::Cancel, FIND),
        ]);
    }
    // The 2D profile network map (D1070).
    {
        use crate::workspace::network_map_actions as network_map;
        const IN: &str = "NetworkMap && !numbers && !Input";
        const IN_PLAIN: &str = "NetworkMap && !choosing && !Input";
        const NODES: &str = "NetworkMap && !choosing && !numbers && !Input";
        const NUMBERS: &str = "NetworkMap && numbers && !Input";
        const TYPED: &str = "MapNumber > Input";
        const FIND: &str = "MapFind > Input";
        const CHOOSING: &str = "NetworkMap && choosing && !Input";
        rows.extend([
            all("secondary-shift-g", network_map::Open, "Workspace"),
            vim("space o g", network_map::Open, WS),
            vim("space g r", network_map::ShowRoom::default(), WS),
            vim("space g p", network_map::ShowPerson, WS),
            bare("/", network_map::FindNode, IN),
            all("secondary-f", network_map::FindNode, IN),
            all("down", network_map::FoundNext, FIND),
            all("up", network_map::FoundPrev, FIND),
            all("enter", network_map::TakeFound::default(), FIND),
            all("escape", network_map::LeaveFind, FIND),
            bare("n", network_map::StepNext, IN),
            bare("p", network_map::StepPrev, IN),
            all("pagedown", network_map::StepSpaceNext, IN),
            bare("]", network_map::StepSpaceNext, IN),
            all("pageup", network_map::StepSpacePrev, IN),
            bare("[", network_map::StepSpacePrev, IN),
            all("enter", network_map::OpenSelected, NODES),
            bare("f", network_map::TogglePin, IN_PLAIN),
            bare("h", network_map::ToggleHierarchy, IN_PLAIN),
            bare("u", network_map::ToggleHulls, IN_PLAIN),
            bare("m", network_map::NextSizeMode, IN_PLAIN),
            bare("b", network_map::ToggleCircles, IN_PLAIN),
            bare("y", network_map::ToggleTypeColours, IN_PLAIN),
            bare("a", network_map::TogglePictures, IN_PLAIN),
            bare("e", network_map::ToggleSpaceRooms, IN_PLAIN),
            bare("d", network_map::NextDirects, IN_PLAIN),
            bare("t", network_map::ToggleTalk, IN_PLAIN),
            bare("o", network_map::FilterNode::default(), IN_PLAIN),
            bare("x", network_map::HideNode::default(), NODES),
            bare("shift-x", network_map::ShowHidden, IN_PLAIN),
            bare("shift-o", network_map::ClearFilter, IN_PLAIN),
            bare("shift-m", network_map::SyncMembers, IN_PLAIN),
            bare("shift-f", network_map::FetchSelectedMembers, IN_PLAIN),
            bare("l", network_map::CycleLabels, IN_PLAIN),
            bare("s", network_map::ToggleSignals, IN_PLAIN),
            bare("shift-s", network_map::BurstSignals, IN_PLAIN),
            bare("=", network_map::ZoomIn, IN_PLAIN),
            bare("+", network_map::ZoomIn, IN_PLAIN),
            bare("-", network_map::ZoomOut, IN_PLAIN),
            bare("0", network_map::Fit, IN_PLAIN),
            all("home", network_map::Fit, IN_PLAIN),
            bare("r", network_map::Reseed, IN_PLAIN),
            bare("shift-r", network_map::ResetLayout, IN_PLAIN),
            bare(",", network_map::ToggleControls, IN_PLAIN),
            bare("i", network_map::ToggleInspector, IN_PLAIN),
            bare("?", network_map::ToggleLegend, IN_PLAIN),
            all("escape", network_map::ClearSelection, NODES),
            all("escape", network_map::CancelChooseAccount, CHOOSING),
            bare("c", network_map::NextNumber, IN_PLAIN),
            bare("shift-c", network_map::PrevNumber, IN_PLAIN),
            all("down", network_map::NextNumber, NUMBERS),
            bare("j", network_map::NextNumber, NUMBERS),
            all("up", network_map::PrevNumber, NUMBERS),
            bare("k", network_map::PrevNumber, NUMBERS),
            all("enter", network_map::EditNumber::default(), NUMBERS),
            bare("e", network_map::EditNumber::default(), NUMBERS),
            all("delete", network_map::ResetNumber, NUMBERS),
            bare("x", network_map::ResetNumber, NUMBERS),
            all("escape", network_map::LeaveNumbers, NUMBERS),
            all("enter", network_map::ApplyNumber, TYPED),
            all("escape", network_map::CancelNumber, TYPED),
        ]);
        for (key, by) in [
            ("left", -1),
            ("right", 1),
            ("shift-left", -5),
            ("shift-right", 5),
        ] {
            let step = network_map::StepNumber { number: None, by };
            rows.push(all(key, step, NUMBERS));
        }
        {
            use network_map::DirectionArg::{Down, Left, Right, Up};
            let ways = [
                ("shift-left", Left),
                ("shift-right", Right),
                ("shift-up", Up),
                ("shift-down", Down),
            ];
            for (key, direction) in ways {
                rows.push(all(key, network_map::Pan { direction }, IN));
            }
            let ways = [("left", Left), ("right", Right), ("up", Up), ("down", Down)];
            for (key, direction) in ways {
                rows.push(all(key, network_map::StepTowards { direction }, IN));
            }
            // Left and right have arrows alone: `h` and `l` are taken.
            for (key, direction) in [("j", Down), ("k", Up)] {
                rows.push(bare(key, network_map::StepTowards { direction }, IN));
            }
        }
        for (key, account) in DIGITS.into_iter().zip(1..) {
            rows.push(bare(key, network_map::OpenSelectedAs { account }, CHOOSING));
        }
    }
    // The reports of freezes and crashes (D1160).
    {
        use crate::workspace::freeze_report_actions as reports;
        const SHOWN: &str = "FreezeReports";
        rows.extend([
            all("down", reports::SelectNext, SHOWN),
            all("up", reports::SelectPrev, SHOWN),
            bare("j", reports::SelectNext, SHOWN),
            bare("k", reports::SelectPrev, SHOWN),
            all("pagedown", reports::PageDown, SHOWN),
            all("pageup", reports::PageUp, SHOWN),
            vim("ctrl-d", reports::PageDown, SHOWN),
            vim("ctrl-u", reports::PageUp, SHOWN),
            bare("y", reports::Copy, SHOWN),
            all("secondary-c", reports::Copy, SHOWN),
            bare("d", reports::Delete, SHOWN),
            all("delete", reports::Delete, SHOWN),
            all("enter", reports::Confirm, SHOWN),
            all("escape", reports::Close, SHOWN),
        ]);
    }
    // Timed mutes, and why something notified (D340, D342), with the
    // dialog of both.
    {
        use crate::workspace::quiet_actions as quiet;
        const DIALOG: &str = "QuietDialog";
        rows.extend([
            vim("space q m", quiet::Mute::default(), WS),
            vim("space q u", quiet::Unmute::default(), WS),
            vim("space q w", quiet::Why::default(), WS),
            vim("space q r", quiet::Why { room: true }, WS),
            vim("space q n", quiet::Levels::default(), WS),
            vim("space q e", quiet::SetRoomMentions::default(), WS),
            all("down", quiet::SelectNext, DIALOG),
            all("up", quiet::SelectPrev, DIALOG),
            all("tab", quiet::SelectNext, DIALOG),
            all("shift-tab", quiet::SelectPrev, DIALOG),
            kyubi("ctrl-n", quiet::SelectNext, DIALOG),
            kyubi("ctrl-p", quiet::SelectPrev, DIALOG),
            bare("j", quiet::SelectNext, DIALOG),
            bare("k", quiet::SelectPrev, DIALOG),
            all("enter", quiet::Confirm, DIALOG),
            all("escape", quiet::Close, DIALOG),
        ]);
    }
    rows.extend(jump_rows(os));
    rows.extend(message_rows(os));
    rows.extend(reading_rows(os));
    rows.extend(kyubi_rows(os));
    // The later binding wins: in Insert `ctrl-w` deletes a word, where the
    // `kyubi` preset has it close the tab.
    rows.extend(text_rows());
    // The space browser's bindings are the spaces module's
    // (`kyubi-feature-spaces`), loaded after these.
    // `1` to `9` browse the account at that place of the rail.
    rows.extend(
        DIGITS
            .into_iter()
            .zip(1..)
            .map(|(digit, place)| yields(digit, navigator::BrowseNthAccount { place }, NAV)),
    );
    // On a message the digits are counts with Vim's keys (D561).
    for row in &mut rows {
        if row.binding.action.name() == accounts::ToggleNthReaction::name_for_type() {
            row.of = Rows::Yields;
        }
    }
    rows
}

/// What the selected message holds, opened and saved (D300, D301), in the
/// panels that show messages, `timeline` and `event` being the contexts of two
/// of them; and the media viewer. `enter` replies in the `kyubi` preset's
/// timelines (D101), so it opens in the others.
fn media_rows(timeline: &'static str, event: &'static str) -> Vec<Row> {
    use crate::workspace::{
        file_facts_actions as facts, media_actions as media, media_viewer_actions as viewer,
    };
    let mut rows = vec![
        all("left", viewer::Previous, VIEWER),
        all("right", viewer::Next, VIEWER),
        // The `kyubi` preset reacts with these two, as in a timeline (D303).
        vim("h", viewer::Previous, VIEWER),
        vim("l", viewer::Next, VIEWER),
        all("up", viewer::ZoomIn, VIEWER),
        all("down", viewer::ZoomOut, VIEWER),
        bare("k", viewer::ZoomIn, VIEWER),
        bare("j", viewer::ZoomOut, VIEWER),
        bare("=", viewer::ZoomIn, VIEWER),
        bare("+", viewer::ZoomIn, VIEWER),
        bare("-", viewer::ZoomOut, VIEWER),
        all("home", viewer::Fit, VIEWER),
        all("end", viewer::ActualSize, VIEWER),
        bare("0", viewer::Fit, VIEWER),
        bare("1", viewer::ActualSize, VIEWER),
        standard("enter", viewer::ToggleSize, VIEWER),
        bare("z", viewer::ToggleSize, VIEWER),
        all("shift-left", viewer::PanLeft, VIEWER),
        all("shift-right", viewer::PanRight, VIEWER),
        all("shift-up", viewer::PanUp, VIEWER),
        all("shift-down", viewer::PanDown, VIEWER),
        bare("shift-h", viewer::PanLeft, VIEWER),
        bare("shift-l", viewer::PanRight, VIEWER),
        bare("shift-k", viewer::PanUp, VIEWER),
        bare("shift-j", viewer::PanDown, VIEWER),
        all("secondary-s", viewer::Save, VIEWER),
        bare("s", viewer::Save, VIEWER),
        all("secondary-i", viewer::ShowDetails, VIEWER),
        bare("m", viewer::ShowDetails, VIEWER),
        all("f5", viewer::Retry, VIEWER),
        bare("p", viewer::PlayPause, VIEWER),
        all("alt-p", viewer::PlayPause, VIEWER),
        bare("r", accounts::PickReaction, VIEWER),
        vim("shift-r", accounts::Reply, VIEWER),
        bare("q", viewer::Close, VIEWER),
        all("escape", viewer::Close, VIEWER),
        // A text file has no size, and is read down (D570).
        all("up", viewer::PanUp, VIEWED_TEXT),
        all("down", viewer::PanDown, VIEWED_TEXT),
        bare("k", viewer::PanUp, VIEWED_TEXT),
        bare("j", viewer::PanDown, VIEWED_TEXT),
        all("pageup", viewer::PageUp, VIEWED_TEXT),
        all("pagedown", viewer::PageDown, VIEWED_TEXT),
        kyubi("ctrl-u", viewer::HalfPageUp, VIEWED_TEXT),
        kyubi("ctrl-d", viewer::HalfPageDown, VIEWED_TEXT),
        all("home", viewer::Top, VIEWED_TEXT),
        all("end", viewer::Bottom, VIEWED_TEXT),
        bare("g g", viewer::Top, VIEWED_TEXT),
        bare("shift-g", viewer::Bottom, VIEWED_TEXT),
        bare("y", viewer::CopyText, VIEWED_TEXT),
        bare("m", viewer::ToggleSource, VIEWED_TEXT),
        standard("secondary-shift-c", viewer::CopyText, VIEWED_TEXT),
        // As VS Code has it.
        standard("secondary-shift-v", viewer::ToggleSource, VIEWED_TEXT),
        bare("m", viewer::ToggleSource, VIEWED_DRAWING),
        standard("secondary-shift-v", viewer::ToggleSource, VIEWED_DRAWING),
        // A video fills the window, and takes the keys that video players have
        // (D851). The files beside it are a `shift` away.
        // In the `vim` preset `space` leads, so there is the key mpv has too
        // (D854).
        yields("space", viewer::TogglePlay, VIEWED_VIDEO),
        standard("space", viewer::TogglePlay, VIEWED_VIDEO),
        bare("p", viewer::TogglePlay, VIEWED_VIDEO),
        standard("enter", viewer::TogglePlay, VIEWED_VIDEO),
        all("left", viewer::JumpBack, VIEWED_VIDEO),
        all("right", viewer::JumpForward, VIEWED_VIDEO),
        vim("h", viewer::JumpBack, VIEWED_VIDEO),
        vim("l", viewer::JumpForward, VIEWED_VIDEO),
        all("shift-left", viewer::Previous, VIEWED_VIDEO),
        all("shift-right", viewer::Next, VIEWED_VIDEO),
        bare("shift-h", viewer::Previous, VIEWED_VIDEO),
        bare("shift-l", viewer::Next, VIEWED_VIDEO),
        all("up", viewer::Louder, VIEWED_VIDEO),
        all("down", viewer::Quieter, VIEWED_VIDEO),
        bare("k", viewer::Louder, VIEWED_VIDEO),
        bare("j", viewer::Quieter, VIEWED_VIDEO),
        bare("m", viewer::ToggleMute, VIEWED_VIDEO),
        bare(",", viewer::PreviousPicture, VIEWED_VIDEO),
        bare(".", viewer::NextPicture, VIEWED_VIDEO),
        standard("alt-m", viewer::ToggleMute, VIEWED_VIDEO),
        standard("secondary-left", viewer::PreviousPicture, VIEWED_VIDEO),
        standard("secondary-right", viewer::NextPicture, VIEWED_VIDEO),
        all("home", viewer::JumpToTenth { tenth: 0 }, VIEWED_VIDEO),
        all("backspace", viewer::ReturnFromJump, VIEWED_VIDEO),
    ];
    rows.push(bare("0", viewer::JumpToTenth { tenth: 0 }, VIEWED_VIDEO));
    rows.extend(
        DIGITS
            .into_iter()
            .zip(1..)
            .map(|(digit, tenth)| bare(digit, viewer::JumpToTenth { tenth }, VIEWED_VIDEO)),
    );
    // What the file gives away (D580, D581).
    for context in [timeline, THREAD_ROW, event] {
        rows.push(bare("g m", facts::ShowDetails::default(), context));
        rows.push(bare("g shift-m", facts::HideWarning::default(), context));
        rows.push(bare("g w", facts::TellSender::default(), context));
    }
    let ask = crate::workspace::rich_text_actions::OpenLink {
        ask: true,
        ..Default::default()
    };
    for context in [timeline, THREAD_ROW, event] {
        rows.push(standard("enter", media::Open::default(), context));
        rows.push(bare("o", media::Open::default(), context));
        // Which browser: also where the settings name one (D900).
        rows.push(bare("shift-o", ask.clone(), context));
        rows.push(standard("shift-enter", ask.clone(), context));
        rows.push(all("secondary-s", media::Save::default(), context));
        rows.push(bare("s", media::Save::default(), context));
        rows.push(all(
            "shift-left",
            media::JumpInSound { seconds: -5 },
            context,
        ));
        rows.push(all(
            "shift-right",
            media::JumpInSound { seconds: 5 },
            context,
        ));
    }
    rows
}

/// Back and forward through what had the focus, by the keys browsers and
/// editors have for it on `os`, in every preset and in text too (D494):
/// `alt` with an arrow, and on macOS, where that moves by word in text,
/// `cmd` with a bracket. Outside text the arrows work there as well, for
/// the layouts that type a bracket with `alt`.
fn jump_rows(os: OperatingSystem) -> Vec<Row> {
    const WS: &str = "Workspace";
    // Over the input's own meaning of the chord, if it has one.
    const IN_TEXT: &str = "Workspace > Input";
    let mac = matches!(os, OperatingSystem::Mac);
    let arrows = if mac { "Workspace && !Input" } else { WS };
    let mut rows = vec![
        all("alt-left", actions::JumpBack, arrows),
        all("alt-right", actions::JumpForward, arrows),
    ];
    if mac {
        for context in [WS, IN_TEXT] {
            rows.push(all("cmd-[", actions::JumpBack, context));
            rows.push(all("cmd-]", actions::JumpForward, context));
        }
    }
    rows
}

/// The previous and next message by `ctrl` with an arrow, in every preset,
/// and from the composer to the newest (D860, D863). On macOS, where `ctrl`
/// with an arrow is Mission Control's, the panel modifier takes its place.
fn message_rows(os: OperatingSystem) -> Vec<Row> {
    // Not in the members or the threads beside the messages.
    const LISTED: &str = "Timeline && !Input && !MembersSidebar && !ThreadsSidebar";
    let (up, down) = if matches!(os, OperatingSystem::Mac) {
        ("ctrl-alt-up", "ctrl-alt-down")
    } else {
        ("ctrl-up", "ctrl-down")
    };
    vec![
        all(up, accounts::SelectPrevRow, LISTED),
        all(down, accounts::SelectNextRow, LISTED),
        all(up, event::SelectPrevRow, "EventPanel && !Input"),
        all(down, event::SelectNextRow, "EventPanel && !Input"),
        all(up, accounts::composer::LeaveUp, "ThreadPanel && !Input"),
        all(down, accounts::composer::LeaveDown, "ThreadPanel && !Input"),
        all(up, accounts::composer::LeaveUp, "Composer > Input"),
        all(down, accounts::composer::LeaveDown, "Composer > Input"),
    ]
}

/// Ways through a room's messages that work while one writes, in every
/// preset (D521): to the newest message and to the next mention, by the
/// panel modifier, which types nothing on `os` (D119).
fn reading_rows(os: OperatingSystem) -> Vec<Row> {
    let (newest, mention) = if matches!(os, OperatingSystem::Mac) {
        ("ctrl-alt-end", "ctrl-alt-a")
    } else {
        ("alt-end", "alt-a")
    };
    let mut rows = Vec::new();
    for context in ["Timeline && !Input", "Timeline > Composer > Input"] {
        rows.push(all(newest, accounts::SelectNewestRow, context));
        rows.push(all(mention, accounts::GoToNextMention, context));
    }
    for context in ["ThreadPanel && !Input", "ThreadPanel > Composer > Input"] {
        rows.push(all(newest, accounts::SelectNewestRow, context));
    }
    rows
}

/// The rows of the `kyubi` preset on `os` (D101, D119): bare keys
/// that act on the selected message, the panel modifier's chords for
/// panels and docks, and `secondary` chords that open things and act on
/// the app. Every chord holds in text too.
fn kyubi_rows(os: OperatingSystem) -> Vec<Row> {
    // It is `ctrl-w` but on macOS, which leads Vim's keys for windows.
    let close = if matches!(os, OperatingSystem::Mac) {
        kyubi
    } else {
        yields
    };
    let mut rows = vec![
        // In text too, over the input's own meaning of the chord, if it
        // has one: at the same depth the later binding wins.
        close("secondary-w", actions::Close, "TabGroup && !Input"),
        close("secondary-w", actions::Close, "TabGroup > Input"),
        // A new-tab panel (D104, D112), in text too, as `secondary-w` is.
        kyubi("secondary-t", actions::NewTab, "Workspace"),
        kyubi("enter", accounts::Reply, ROW),
        kyubi("enter", accounts::Reply, THREAD_ROW),
        // On the message of the image shown (D303).
        kyubi("enter", accounts::Reply, VIEWER),
    ];
    for row in [ROW, THREAD_ROW, VIEWER] {
        // The first of the user's quick reactions, as the setting's default
        // has them: like, heart, dislike (D515).
        rows.extend(
            (1..)
                .zip(["l", "h", "d"])
                .map(|(nth, keys)| yields(keys, accounts::QuickReact { nth }, row)),
        );
    }
    rows.extend(panel_rows(os));
    rows.extend(app_rows());
    rows.extend(list_rows(os));
    rows
}

/// The panel modifier's chords (D119): `alt` on Windows and Linux and
/// `ctrl-alt` on macOS, where `alt` alone types characters and `ctrl` alone
/// edits text. They act on panels and docks, from anywhere in the
/// workspace, text included.
///
/// `alt-shift` with an arrow selects by word in gpui-base's inputs on
/// Windows and Linux (and adds a cursor above or below on Linux), a binding
/// deeper than the workspace's, so the moves of a group are bound under
/// the input too, where the later binding wins at the same depth.
fn panel_rows(os: OperatingSystem) -> Vec<Row> {
    const WS: &str = "Workspace";
    const IN_TEXT: &str = "Workspace > Input";
    let p = PanelKeys::for_os(os);
    let mut rows = Vec::new();
    let towards = [Towards::Left, Towards::Down, Towards::Up, Towards::Right];
    rows.extend(
        p.focus
            .into_iter()
            .zip([
                Box::new(actions::FocusLeft) as Box<dyn Action>,
                Box::new(actions::FocusDown),
                Box::new(actions::FocusUp),
                Box::new(actions::FocusRight),
            ])
            .map(|(keys, action)| Row {
                of: Rows::Kyubi,
                binding: DefaultBinding {
                    keystrokes: keys,
                    context: WS,
                    action,
                },
            }),
    );
    for (keys, direction) in p.move_panel.into_iter().zip(towards) {
        rows.push(kyubi(keys, actions::MovePanel { direction }, WS));
    }
    for context in [WS, IN_TEXT] {
        for (keys, direction) in p.move_group.into_iter().zip(towards) {
            rows.push(kyubi(keys, actions::MoveGroup { direction }, context));
        }
    }
    rows.extend([
        kyubi(p.split_right, actions::SplitRight, WS),
        kyubi(p.split_down, actions::SplitDown, WS),
        kyubi(p.navigator, actions::ToggleDock { side: Side::Left }, WS),
        kyubi(p.right, actions::ToggleDock { side: Side::Right }, WS),
        kyubi(p.bottom, actions::ToggleDock { side: Side::Bottom }, WS),
        kyubi(
            p.members,
            crate::workspace::members_actions::ToggleMembers,
            WS,
        ),
        kyubi(p.tabs, actions::ListTabs, WS),
        kyubi(p.pin, panel::TogglePin::default(), WS),
    ]);
    rows
}

/// The panel modifier's chords on one operating system, as the table
/// writes them.
struct PanelKeys {
    /// Focus the group or dock to the left, below, above, to the right.
    focus: [&'static str; 4],
    /// Move the panel that way.
    move_panel: [&'static str; 4],
    /// Move the whole group that way.
    move_group: [&'static str; 4],
    split_right: &'static str,
    split_down: &'static str,
    /// Show or hide the navigator, the left dock.
    navigator: &'static str,
    right: &'static str,
    bottom: &'static str,
    /// Show or hide the focused timeline's member list.
    members: &'static str,
    /// List the tabs of the group.
    tabs: &'static str,
    /// Pin or unpin the tab.
    pin: &'static str,
}

/// Writes [`PanelKeys`] for one modifier, `alt-` or `ctrl-alt-`.
macro_rules! panel_keys {
    ($m:literal) => {
        PanelKeys {
            focus: [
                concat!($m, "h"),
                concat!($m, "j"),
                concat!($m, "k"),
                concat!($m, "l"),
            ],
            move_panel: [
                concat!($m, "shift-h"),
                concat!($m, "shift-j"),
                concat!($m, "shift-k"),
                concat!($m, "shift-l"),
            ],
            move_group: [
                concat!($m, "shift-left"),
                concat!($m, "shift-down"),
                concat!($m, "shift-up"),
                concat!($m, "shift-right"),
            ],
            split_right: concat!($m, "v"),
            split_down: concat!($m, "s"),
            navigator: concat!($m, "n"),
            right: concat!($m, "r"),
            bottom: concat!($m, "b"),
            members: concat!($m, "m"),
            tabs: concat!($m, "t"),
            pin: concat!($m, "p"),
        }
    };
}

impl PanelKeys {
    /// The panel modifier's chords on `os`: `ctrl-alt` on macOS, `alt`
    /// elsewhere.
    const fn for_os(os: OperatingSystem) -> Self {
        if matches!(os, OperatingSystem::Mac) {
            panel_keys!("ctrl-alt-")
        } else {
            panel_keys!("alt-")
        }
    }
}

/// The panel modifier as the table writes it on `os`, with its trailing
/// dash: `alt-`, or `ctrl-alt-` on macOS (D119). For tests and the docs'
/// examples that type a chord.
pub const fn panel_modifier(os: OperatingSystem) -> &'static str {
    if matches!(os, OperatingSystem::Mac) {
        "ctrl-alt-"
    } else {
        "alt-"
    }
}

/// D119's `secondary` chords that open things and act on the app, each in
/// text too. `secondary-p` opens the palette beside `secondary-shift-p` and
/// `f1`; inside the palette's input `ctrl-p` is still the previous entry,
/// that binding being deeper (D104). `secondary-f` searches the room in
/// focus and `secondary-shift-f` every room, as editors search a file and
/// all files (D361).
fn app_rows() -> Vec<Row> {
    const WS: &str = "Workspace";
    vec![
        kyubi("secondary-p", actions::palette::Open, WS),
        kyubi("secondary-f", crate::workspace::search_actions::InRoom, WS),
        // Over the input's own search, which a composer does not have.
        kyubi(
            "secondary-f",
            crate::workspace::search_actions::InRoom,
            "Composer > Input",
        ),
        kyubi(
            "secondary-shift-f",
            crate::workspace::search_actions::InAccount,
            WS,
        ),
        // Over the input's own replacing on macOS, which a composer does not
        // have either.
        kyubi(
            "secondary-shift-f",
            crate::workspace::search_actions::InAccount,
            "Composer > Input",
        ),
        kyubi(
            "alt-shift-f",
            crate::workspace::search_actions::InAllAccounts,
            WS,
        ),
        kyubi("secondary-,", actions::OpenSettings, WS),
        kyubi("secondary-shift-a", actions::OpenAccountManager, WS),
        kyubi("secondary-shift-m", crate::notify::actions::OpenInbox, WS),
        kyubi("secondary-shift-l", actions::OpenLog, WS),
        kyubi("secondary-shift-o", actions::OpenLayout::default(), WS),
        kyubi("secondary-shift-h", navigator::ShowOutside, WS),
        kyubi("secondary-shift-d", navigator::ShowDirect, WS),
        kyubi(
            "secondary-shift-b",
            crate::workspace::tasks_actions::Open,
            WS,
        ),
        kyubi(
            "secondary-n",
            crate::workspace::create_join::actions::OpenCreateJoin,
            WS,
        ),
    ]
}

/// Writes a modifier before each of nine keys, the digits unless others are
/// given.
macro_rules! nine {
    ($m:literal) => {
        nine!($m, "1" "2" "3" "4" "5" "6" "7" "8" "9")
    };
    ($m:literal, $($key:literal)+) => {
        [$(concat!($m, $key)),+]
    };
}

/// The chords of the navigator's lists, each holding in text too (D119,
/// D860): `ctrl` with `1` to `8` the first to eighth space of the strip and
/// with `9` the last, on every system; `alt-shift` with a digit the n-th
/// room of the space shown, or `ctrl-alt` on macOS; and with a page key the
/// space or room beside. `secondary-0` resets the interface zoom in every
/// preset (D170).
///
/// macOS keeps `cmd-shift` with `3` to `5` for screenshots, and tiles
/// windows by `fn-ctrl` with an arrow, which a laptop's `ctrl` with a page
/// key is, so `cmd-alt` takes the page keys there.
///
/// A chord with `shift` and a digit is bound as written and, on Linux,
/// again with the character a US layout types for the shifted digit. On
/// Windows GPUI maps a binding's key through the keyboard layout when it
/// loads it, so `alt-shift-1` matches whatever the layout's shifted `1`
/// is; on Linux it does not, and reports the shifted character in place of
/// `shift` and the digit, which the second form matches on a US layout
/// ([gpui.md, Shifted digits](../../docs/implementation/gpui.md#shifted-digits)).
/// Linux does not report `AltGr` as `alt`, so `alt-@` there takes no
/// character from the composer.
fn list_rows(os: OperatingSystem) -> Vec<Row> {
    const WS: &str = "Workspace";
    let [spaces @ .., last] = nine!("ctrl-");
    let mut rows: Vec<Row> = spaces
        .into_iter()
        .zip(1..)
        .map(|(keys, space)| kyubi(keys, navigator::ShowNthSpace { space }, WS))
        .collect();
    rows.push(kyubi(last, navigator::ShowLastSpace, WS));
    let rooms = match os {
        OperatingSystem::Mac => vec![nine!("ctrl-alt-")],
        OperatingSystem::Windows => vec![nine!("alt-shift-")],
        _ => vec![
            nine!("alt-shift-"),
            nine!("alt-", "!" "@" "#" "$" "%" "^" "&" "*" "("),
        ],
    };
    for keys in rooms {
        rows.extend(
            keys.into_iter()
                .zip(1..)
                .map(|(keys, room)| kyubi(keys, navigator::OpenNthRoom { room }, WS)),
        );
    }
    let [next_space, prev_space, next_room, prev_room] = if matches!(os, OperatingSystem::Mac) {
        [
            "cmd-alt-pagedown",
            "cmd-alt-pageup",
            "cmd-alt-shift-pagedown",
            "cmd-alt-shift-pageup",
        ]
    } else {
        [
            "alt-pagedown",
            "alt-pageup",
            "alt-shift-pagedown",
            "alt-shift-pageup",
        ]
    };
    rows.extend([
        kyubi(next_space, navigator::NextTab, WS),
        kyubi(prev_space, navigator::PrevTab, WS),
        kyubi(next_room, navigator::OpenNextRoom, WS),
        kyubi(prev_room, navigator::OpenPrevRoom, WS),
    ]);
    rows.extend(tab_rows(os));
    // The systems' own key for it.
    let full_screen = if matches!(os, OperatingSystem::Mac) {
        "ctrl-cmd-f"
    } else {
        "f11"
    };
    rows.push(all(full_screen, actions::ToggleFullScreen, WS));
    rows
}

/// The n-th tab of the group, in text too (D860): `alt` with a digit in
/// every preset, and on macOS, where `alt` types characters, `cmd`, as
/// browsers there have it. `standard` has browsers' `ctrl` with a digit on
/// the other systems too, where `9` is the last tab however many there are
/// (D568); in the others `ctrl` with a digit shows a space.
///
/// Bound after the rooms' chords: a layout that types its digits with
/// `shift` has one keystroke on Windows for the chord with `shift` and the
/// one without, and the later binding wins.
fn tab_rows(os: OperatingSystem) -> Vec<Row> {
    let chords = if matches!(os, OperatingSystem::Mac) {
        vec![(Rows::All, nine!("cmd-"))]
    } else {
        vec![(Rows::All, nine!("alt-")), (Rows::Standard, nine!("ctrl-"))]
    };
    let mut rows = Vec::new();
    for (of, keys) in chords {
        rows.extend(
            keys.into_iter()
                .zip(1..)
                .map(|(keys, tab)| row(of, keys, actions::ActivateTab { tab }, "Workspace")),
        );
    }
    rows.push(standard("secondary-9", actions::LastTab, "Workspace"));
    rows
}

/// The digit keys `1` to `9`, as the table writes them.
const DIGITS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];

pub(crate) mod live;

pub use live::{follow, resolved};
pub(crate) use live::{keep_libraries, preset};

/// `alt` with each digit: the browsers of the panel at a link in `standard`.
const ALT_DIGITS: [&str; 9] = nine!("alt-");

pub mod schema;
pub mod user;

#[cfg(test)]
mod tests;
