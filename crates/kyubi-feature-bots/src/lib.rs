// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `bots` feature module
//! ([features-and-mscs.md, Commands of bots](../../docs/features-and-mscs.md#commands-of-bots),
//! [D920](../../docs/architecture.md#decision-records)): the commands that
//! bots describe in a room
//! ([MSC4391](https://github.com/matrix-org/matrix-spec-proposals/pull/4391)),
//! and the buttons under their messages
//! ([Buttons of bots](../../docs/features-and-mscs.md#buttons-of-bots), D921,
//! [MSC4604](https://github.com/matrix-org/matrix-spec-proposals/pull/4604)).
//!
//! The module declares its flag and its gate, and draws the line that stands
//! for a command sent without a message. The commands are a part of the
//! composer's `/` menu, so `kyubi-ui` hosts them
//! (`workspace/bot_commands.rs`) where the module is offered;
//! `kyubi-matrix` asks for them and sends them (`account/bots.rs`); and which
//! command a name means and which parameter a word is for are the core's
//! (`kyubi_core::bot_command`). They are no commands of the module's own,
//! since they differ from room to room. The buttons are `kyubi-ui`'s
//! (`workspace/buttons.rs`) and `kyubi-matrix`'s (`account/buttons.rs`) in the
//! same way, and the rules are `kyubi_core::bot_button`'s.
//!
//! **Egress.** One request to the account's own homeserver asks for a room's
//! descriptions, when a command is typed there: egress inventory row 1 of
//! [privacy-and-security.md](../../docs/privacy-and-security.md#the-inventory).
//! A command goes to the room as a message does, a button's too. The module
//! reaches no third party.

#![forbid(unsafe_code)]

use gpui::{App, IntoElement as _, ParentElement as _, Window, div};
use kyubi_core::egress::Transport;
use kyubi_feature_api::events::{EventKind, EventRole, EventTypeSpec};
use kyubi_feature_api::gate::{
    DestinationClass, EgressNeed, Gate, Maturity, ServerRequirement, TransportNeeds,
};
use kyubi_feature_api::render::{RenderCx, Rendered, RendererKey, RendererRegistry};
use kyubi_feature_api::{
    FeatureModule, ItemName, ModuleId, ModuleInfo, feature_flag, register_module,
};
use kyubi_matrix::account::rows::TimelineRow;
use kyubi_settings::SettingGroup;

/// The module's ID: it names `features.bots`.
pub const ID: ModuleId = ModuleId::new("bots");

/// The module.
#[derive(Clone, Copy, Debug)]
pub struct Bots;

// `features.bots`: off by default, as both proposals are in review (Maturity
// `Experimental`, RG-10).
feature_flag! {
    pub static BOTS_FLAG: bots {
        title: "Commands and buttons of bots",
        description: "List the commands that a room's bots offer when you type a slash, complete what they take, and send them; show the buttons that bots put under their messages; and mark who is a bot (MSC4391 and MSC4604, proposals that may still change). When off, only Kyubi's own commands are listed and run, the homeserver is not asked for others, messages with buttons show their text alone, and nobody is marked.",
        default: false,
        merge: Replace,
        restricted: false,
        tags: [Experimental],
    }
}

static INFO: ModuleInfo = ModuleInfo {
    title: "Commands and buttons of bots",
    description: "Use the commands that the bots of a room offer, from the composer's slash menu, and the buttons under their messages, and see who is a bot.",
    mscs: &[4391, 4604],
    docs: "commands-of-bots",
};

/// The gate. Descriptions are room state and a command is an event, which
/// every server takes, so the module is client-only; no released version of
/// the specification has their types. No room predicate: whether the account
/// may write there is asked when it sends, as for a message.
static GATE: Gate = Gate {
    maturity: Maturity::Experimental,
    server: ServerRequirement::ClientOnly { stable_since: None },
    capability: None,
    transport: TransportNeeds::HttpOnly,
    egress: &[EgressNeed {
        destination: DestinationClass::Homeserver,
        transport: Transport::Tcp,
        switch: None,
    }],
    room: None,
};

/// The event that gives a bot a command where the bot asks for no message. The
/// name without the prefix is inferred from the other one, and only read.
static EVENT_TYPES: [EventTypeSpec; 1] = [EventTypeSpec {
    kind: EventKind::MessageLike,
    stable: "m.bot.command_invocation",
    unstable: &["org.matrix.msc4391.command_invocation"],
    role: EventRole::Item,
}];

/// What the row of a command without a message says. Neither its name nor its
/// values are shown: the bot asked for them to stay out of the conversation.
pub const HIDDEN_COMMAND: &str = "Sent a command to a bot, without a message";

/// Draws the row of a command without a message.
fn render(_cx: &RenderCx<'_>, _window: &mut Window, _app: &mut App) -> Rendered {
    Rendered::Element(div().child(HIDDEN_COMMAND).into_any_element())
}

/// The row's accessible label.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a renderer's label may be the generic one"
)]
fn label(_row: &TimelineRow, _json: Option<&str>) -> Option<String> {
    Some(HIDDEN_COMMAND.to_owned())
}

static SETTINGS: [&SettingGroup; 1] = [&BOTS_FLAG];

impl FeatureModule for Bots {
    fn id(&self) -> ModuleId {
        ID
    }

    fn info(&self) -> &ModuleInfo {
        &INFO
    }

    fn gate(&self) -> &Gate {
        &GATE
    }

    fn event_types(&self) -> &'static [EventTypeSpec] {
        &EVENT_TYPES
    }

    fn item_name(&self) -> Option<ItemName> {
        Some(ItemName {
            one: "a command to a bot",
            many: "Commands of bots",
        })
    }

    fn renderers(&self, reg: &mut RendererRegistry) {
        for name in EVENT_TYPES.iter().flat_map(EventTypeSpec::names) {
            reg.register_labelled(RendererKey::EventType(name), render, label);
        }
    }

    fn settings(&self) -> &'static [&'static SettingGroup] {
        &SETTINGS
    }
}

register_module!(Bots);
