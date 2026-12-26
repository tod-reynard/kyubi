// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `pins` feature module
//! ([features-and-mscs.md, Pinned events](../../docs/features-and-mscs.md#pinned-events)):
//! pinning and unpinning events, the `m.room.pinned_events` state event of
//! the Client-Server API, in the spec since v1.1.
//!
//! The module declares its gate, its flag, its actions and their default
//! bindings. Whether the user may pin in a room is its room predicate,
//! "may send `m.room.pinned_events` as state", which `kyubi-core` decides
//! from the room's power levels and creators (GT-6); `kyubi-ui` installs
//! the module's handlers on a timeline panel only where the core resolves
//! the module active for that room, so `pins::Pin` and `pins::Unpin` exist
//! only where the user may pin. Each handler hands its request to the host
//! (`kyubi_feature_api::host`), because the selected row is the panel's.
//!
//! The pinned-events list is not the module's action: it must open for
//! anyone who can read the room, also where the user may not pin. It is a
//! part of `kyubi-ui`'s timeline panel (`timeline::ShowPinned`), offered
//! where the module is active for the account as a whole, where no room
//! predicate is asked. Its data is the actor's
//! (`kyubi_matrix::account::pins`): a matrix-sdk-ui timeline with
//! `TimelineFocus::PinnedEvents`.
//!
//! **Egress.** Pinning sends a state event, and the list loads the pinned
//! events, through the account's client to its own homeserver alone. That
//! is egress inventory row 1 of
//! [privacy-and-security.md](../../docs/privacy-and-security.md#the-inventory);
//! the module reaches no third party and needs no row of its own (D16).

#![forbid(unsafe_code)]

use gpui::{Action, App, Window, actions};
use kyubi_core::egress::Transport;
use kyubi_feature_api::actions::{ActionCx, ActionRegistry, PaletteEntry};
use kyubi_feature_api::events::{EventKind, EventRole, EventTypeSpec};
use kyubi_feature_api::gate::{
    DestinationClass, EgressNeed, Gate, Maturity, RoomPredicate, ServerRequirement, SpecVersion,
    TransportNeeds,
};
use kyubi_feature_api::host::{self, HostRequest};
use kyubi_feature_api::keys::{KeyBindingSpec, KeyGroupSpec, Layer};
use kyubi_feature_api::{FeatureModule, ModuleId, ModuleInfo, feature_flag, register_module};
use kyubi_settings::SettingGroup;

/// The module's ID: it names `features.pins` and the `pins::` action
/// namespace.
pub const ID: ModuleId = ModuleId::new("pins");

/// The state event that holds a room's pinned events.
pub const PINNED_EVENTS: &str = "m.room.pinned_events";

/// The module.
#[derive(Clone, Copy, Debug)]
pub struct Pins;

// `features.pins`: on by default, as pinned events are in a released spec
// version (Maturity `Spec`, features-and-mscs.md, Flag tier).
feature_flag! {
    pub static PINS_FLAG: pins {
        title: "Pinned messages",
        description: "Pin and unpin messages where you may, and list a room's pinned messages. When off, nothing says which messages are pinned.",
        default: true,
        merge: Replace,
        restricted: false,
        tags: [],
    }
}

static INFO: ModuleInfo = ModuleInfo {
    title: "Pinned messages",
    description: "Pin a room's important messages, unpin them, and list the pinned messages.",
    mscs: &[],
    docs: "pinned-events",
};

/// The gate. `m.room.pinned_events` is a state event the server need not
/// know (spec v1.1, Client-Server API, `m.room.pinned_events`), so the
/// module is client-only: tier `Spec` where the server advertises v1.1 or
/// later, else `Unstable`, active either way. Its one identifier is the
/// stable one; there is no unstable name to send. The room predicate is
/// "may send the state event", the core's GT-6.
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
    room: Some(RoomPredicate::CanSendState(PINNED_EVENTS)),
};

/// The one state type the module reads and writes. It is never a timeline
/// item of the module's: the SDK shows its changes as a state row.
static EVENT_TYPES: [EventTypeSpec; 1] = [EventTypeSpec {
    kind: EventKind::State,
    stable: PINNED_EVENTS,
    unstable: &[],
    role: EventRole::Hidden,
}];

static SETTINGS: [&SettingGroup; 1] = [&PINS_FLAG];

actions!(
    pins,
    [
        /// Pin the selected message of the timeline.
        Pin,
        /// Unpin the selected entry of the list of pinned messages, or else the selected message of the timeline.
        Unpin,
    ]
);

/// Every action with its palette entry and the request it hands the host.
const ACTIONS: [(PaletteEntry, HostRequest); 2] = [
    (
        palette("Pin message", "Pin the selected message in this room"),
        HostRequest::PinSelected,
    ),
    (
        palette(
            "Unpin message",
            "Unpin the selected pinned message, or the selected message",
        ),
        HostRequest::UnpinSelected,
    ),
];

const fn palette(title: &'static str, description: &'static str) -> PaletteEntry {
    PaletteEntry {
        title,
        description,
        category: "Pinned messages",
        when: "Timeline",
    }
}

/// Registers action `A` with the palette entry and request at `index` of
/// [`ACTIONS`]. Its handler hands the request to the host; a refusal is
/// the host's to show in the status line, and with no host installed there
/// is nothing to do.
fn register<A: Action>(reg: &mut ActionRegistry, index: usize) {
    let Some((entry, request)) = ACTIONS.get(index).copied() else {
        return;
    };
    reg.register::<A>(
        entry,
        move |_: &A, cx: &ActionCx, window: &mut Window, app: &mut App| {
            let _carried = host::request(request, cx, window, app);
        },
    );
}

/// The default bindings (ui-and-keyboard.md, `TimelineEvent`): with Vim's
/// keys `space p p` pins and `space p u` unpins. Otherwise the message's
/// menu and the palette do (D119, D564). No bare letter: `p` and `shift-p` are
/// taken or planned in the timeline and the thread panel around it.
static BINDINGS: [KeyBindingSpec; 2] = [
    bind("space p p", "pins::Pin"),
    bind("space p u", "pins::Unpin"),
];

/// Their lead, for the which-key overlay.
static KEY_GROUPS: [KeyGroupSpec; 1] = [KeyGroupSpec {
    keystrokes: "space p",
    name: "Pins",
}];

const fn bind(keystrokes: &'static str, action: &'static str) -> KeyBindingSpec {
    KeyBindingSpec {
        layer: Layer::Vim,
        context: "Timeline && !Input",
        keystrokes,
        action,
        args: None,
    }
}

impl FeatureModule for Pins {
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

    fn actions(&self, reg: &mut ActionRegistry) {
        register::<Pin>(reg, 0);
        register::<Unpin>(reg, 1);
    }

    fn keybindings(&self) -> &'static [KeyBindingSpec] {
        &BINDINGS
    }

    fn key_groups(&self) -> &'static [KeyGroupSpec] {
        &KEY_GROUPS
    }

    fn settings(&self) -> &'static [&'static SettingGroup] {
        &SETTINGS
    }
}

register_module!(Pins);
