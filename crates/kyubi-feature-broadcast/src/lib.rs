// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `broadcast` feature module
//! ([features-and-mscs.md, Sending to several rooms](../../docs/features-and-mscs.md#sending-to-several-rooms),
//! [D132](../../docs/architecture.md#decision-records)): one message sent to
//! several rooms, chosen in a picker or by the panels that are open.
//!
//! The module declares the command `/broadcast`, the action
//! `broadcast::Open` with its key, and its flag. The picker, the
//! confirmation and the run stand over the window and reach several
//! accounts, so `kyubi-ui` hosts them (`workspace/broadcast.rs`), with the
//! other `broadcast::` actions. How `/broadcast`'s flags are read is the
//! core's (`kyubi_core::command`, D460), as is every rule of
//! which rooms receive and when the user is asked.
//!
//! **Egress.** Each message goes through its account's client to its own
//! homeserver, as one from that room's composer does: egress inventory row
//! 1 of [privacy-and-security.md](../../docs/privacy-and-security.md#the-inventory).
//! The module reaches no third party. Nothing on the wire marks a message
//! as one of several (D23).

#![forbid(unsafe_code)]

use gpui::{Action, App, Window};
use kyubi_core::broadcast::Relations;
use kyubi_core::command::Follows;
use kyubi_core::egress::Transport;
use kyubi_feature_api::actions::{ActionCx, ActionRegistry, PaletteEntry};
use kyubi_feature_api::command_line::Parsed;
use kyubi_feature_api::composer::{ArgError, CommandSpec, FlagSpec, FlagTakes, SlashCommand};
use kyubi_feature_api::gate::{
    DestinationClass, EgressNeed, Gate, Maturity, ServerRequirement, SpecVersion, TransportNeeds,
};
use kyubi_feature_api::host::{self, Broadcast as Request};
use kyubi_feature_api::keys::{KeyBindingSpec, Layer};
use kyubi_feature_api::{FeatureModule, ModuleId, ModuleInfo, feature_flag, register_module};
use kyubi_settings::SettingGroup;
use schemars::JsonSchema;
use serde::Deserialize;

/// The module's ID: it names `features.broadcast` and the `broadcast::`
/// action namespace.
pub const ID: ModuleId = ModuleId::new("broadcast");

/// The module.
#[derive(Clone, Copy, Debug)]
pub struct Broadcast;

// `features.broadcast`: whether a broadcast can be begun in a room. It does
// not keep the room from being chosen in another room's picker.
feature_flag! {
    pub static BROADCAST_FLAG: broadcast {
        title: "Sending to several rooms",
        description: "Send one message to several rooms at once, with /broadcast. When off for a room, nothing there starts such a message; the room can still be chosen from another, and one already on its way goes on.",
        default: true,
        merge: Replace,
        restricted: false,
        tags: [],
    }
}

static INFO: ModuleInfo = ModuleInfo {
    title: "Sending to several rooms",
    description: "Send one message to several rooms at once, chosen from a list or from what is open.",
    mscs: &[],
    docs: "sending-to-several-rooms",
};

/// The gate. A broadcast sends `m.room.message` as the composer does, which
/// every server takes, so the module is client-only and its type stable
/// since spec v1.1. Which rooms the account may send in is asked of each
/// room when the picker opens, not of the room the user writes in.
static GATE: Gate = Gate {
    maturity: Maturity::Spec,
    server: ServerRequirement::ClientOnly {
        stable_since: Some(SpecVersion::new(1, 1)),
    },
    capability: None,
    transport: TransportNeeds::HttpOnly,
    egress: &[EgressNeed {
        destination: DestinationClass::Homeserver,
        transport: Transport::Tcp,
        switch: None,
    }],
    room: None,
};

static SETTINGS: [&SettingGroup; 1] = [&BROADCAST_FLAG];

/// Send one message to several rooms: choose them in a list, or name the
/// panels that are open. Without a text it is the composer's draft. A
/// broadcast through more than one account asks first, unless
/// `broadcast.confirm_accounts` allows it.
#[derive(Clone, PartialEq, Eq, Default, Deserialize, JsonSchema, Action)]
#[expect(
    clippy::unsafe_derive_deserialize,
    reason = "the unsafe is in the impls gpui's Action derive generates; the arguments are plain values"
)]
#[action(namespace = broadcast)]
pub struct Open {
    /// The message; the composer's draft when absent.
    #[serde(default)]
    pub text: Option<String>,
    /// Send to the rooms and threads open in the composer's tab group,
    /// without the list.
    #[serde(default)]
    pub group: bool,
    /// Send to the room or thread each tab group shows, without the list.
    #[serde(default)]
    pub shown: bool,
    /// Send to every room and thread open in the window, without the list.
    #[serde(default)]
    pub open: bool,
}

impl std::fmt::Debug for Open {
    /// Prints no text: the message is the user's.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Open")
            .field("text", &self.text.is_some())
            .field("group", &self.group)
            .field("shown", &self.shown)
            .field("open", &self.open)
            .finish()
    }
}

impl Open {
    /// What the action asks of the view host.
    pub fn request(&self) -> Request {
        let to = Relations {
            group: self.group,
            shown: self.shown,
            open: self.open,
        };
        Request {
            text: self.text.clone(),
            to: (to.group || to.shown || to.open).then_some(to),
        }
    }
}

/// Why `/broadcast` with nothing to send is refused.
const NO_TEXT: ArgError = ArgError("write the message after it, as in /broadcast Hello");
const GROUP: &str = "group";
const SHOWN: &str = "shown";
const OPEN: &str = "open";

/// `/broadcast [--group] [--shown] [--open] <message>`: the flags as the
/// core's command language reads them, and the message, line breaks
/// included. No flag opens the list.
///
/// # Errors
///
/// No message.
fn parse(given: &Parsed) -> Result<Box<dyn Action>, ArgError> {
    if given.rest.text.trim().is_empty() {
        return Err(NO_TEXT);
    }
    Ok(Box::new(Open {
        text: Some(given.rest.text.clone()),
        group: given.has(GROUP),
        shown: given.has(SHOWN),
        open: given.has(OPEN),
    }))
}

/// The module's composer command. The draft stays until the message goes
/// out, so that closing the picker loses nothing.
static COMMANDS: [SlashCommand; 1] = [SlashCommand {
    spec: CommandSpec {
        name: "broadcast",
        summary: "Send one message to several rooms",
        flags: &[
            FlagSpec {
                long: GROUP,
                short: Some('g'),
                takes: FlagTakes::Nothing,
                help: "To the rooms open in this tab group, without the list",
            },
            FlagSpec {
                long: SHOWN,
                short: Some('s'),
                takes: FlagTakes::Nothing,
                help: "To the rooms on screen, without the list",
            },
            FlagSpec {
                long: OPEN,
                short: Some('o'),
                takes: FlagTakes::Nothing,
                help: "To every room open in the window, without the list",
            },
        ],
        follows: Follows::Message { needed: true },
        rest: "<message>",
        ..CommandSpec::PLAIN
    },
    keeps_draft: true,
    parse,
}];

/// The default binding, in every preset: beside `enter`, which sends to the
/// one room.
static BINDINGS: [KeyBindingSpec; 1] = [KeyBindingSpec {
    layer: Layer::Every,
    context: "Composer",
    keystrokes: "secondary-shift-enter",
    action: "broadcast::Open",
    args: None,
}];

/// The handler of [`Open`]. The host says in the status line why it did not
/// begin.
fn open(action: &Open, cx: &ActionCx, window: &mut Window, app: &mut App) {
    let _begun = host::broadcast(action.request(), cx, window, app);
}

impl FeatureModule for Broadcast {
    fn id(&self) -> ModuleId {
        ID
    }

    fn info(&self) -> &ModuleInfo {
        &INFO
    }

    fn gate(&self) -> &Gate {
        &GATE
    }

    fn actions(&self, reg: &mut ActionRegistry) {
        reg.register::<Open>(
            PaletteEntry {
                title: "Send to several rooms…",
                description: "Send the message you are writing to several rooms at once",
                category: "Composer",
                when: "Timeline || ThreadPanel",
            },
            open,
        );
    }

    fn keybindings(&self) -> &'static [KeyBindingSpec] {
        &BINDINGS
    }

    fn composer_commands(&self) -> &'static [SlashCommand] {
        &COMMANDS
    }

    fn settings(&self) -> &'static [&'static SettingGroup] {
        &SETTINGS
    }
}

register_module!(Broadcast);
