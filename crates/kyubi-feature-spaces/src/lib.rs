// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `spaces` feature module
//! ([features-and-mscs.md, Spaces](../../docs/features-and-mscs.md#spaces)):
//! spaces (MSC1772, `m.space.child` and `m.space.parent`) and the space
//! hierarchy (MSC2946, `GET /v1/rooms/{roomId}/hierarchy`), both in spec
//! v1.2.
//!
//! The module declares its gate, its flag and its event types as data. Its
//! view, the space browser, is hosted in `kyubi-ui`, because it needs
//! `kyubi-ui`'s list components and the workspace's panels; `kyubi-ui`
//! offers it only where `kyubi-core` resolves this module active for the
//! panel's account. The browser's paging and joins run in the account actor
//! (`kyubi_matrix::account::spaces`), which already owns the account's
//! `SpaceService` for the navigator's space tabs (D38); a hierarchy is paged
//! only under the core's `HierarchyPermit` for the browser's own account
//! (`kyubi_core::space`, SH-1 to SH-4).
//!
//! **Egress.** Every request goes to the account's own homeserver through
//! the account's client: `/hierarchy`, also for a space on another server,
//! which the homeserver fetches over federation, and joins over the `via`
//! servers of `m.space.child`, which the homeserver contacts. Those are
//! egress inventory rows 1 and 29 of
//! [privacy-and-security.md](../../docs/privacy-and-security.md#the-inventory);
//! the module reaches no third party, so it needs no row of its own and no
//! third-party egress review (D16).

#![forbid(unsafe_code)]

use kyubi_core::egress::Transport;
use kyubi_feature_api::events::{EventKind, EventRole, EventTypeSpec};
use kyubi_feature_api::gate::{
    DestinationClass, EgressNeed, Gate, Maturity, ServerRequirement, SpecVersion, TransportNeeds,
};
use kyubi_feature_api::{FeatureModule, ModuleId, ModuleInfo, feature_flag, register_module};
use kyubi_settings::SettingGroup;

/// The module's ID: it names `features.spaces` and the `spaces::` action
/// namespace.
pub const ID: ModuleId = ModuleId::new("spaces");

/// The module.
#[derive(Clone, Copy, Debug)]
pub struct Spaces;

// `features.spaces`: on by default, as spaces are in a released spec
// version (Maturity `Spec`, features-and-mscs.md, Flag tier).
feature_flag! {
    pub static SPACES_FLAG: spaces {
        title: "Spaces",
        description: "Browse a space's rooms and join them (MSC1772, MSC2946).",
        default: true,
        merge: Replace,
        restricted: false,
        tags: [],
    }
}

static INFO: ModuleInfo = ModuleInfo {
    title: "Spaces",
    description: "Browse a space's rooms and subspaces, page its hierarchy and join its rooms.",
    mscs: &[1772, 2946],
    docs: "spaces",
};

/// The gate. MSC1772's state events need nothing of the server, but the
/// browser needs `/hierarchy`, which is in spec v1.2 and has no flag of its
/// own (spec v1.2, Client-Server API, "Spaces"). The module only makes
/// HTTP requests, and only through the account's client to its homeserver,
/// which reaches other homeservers itself. No room predicate: a browser's
/// context is an account and a space, and a space the account has not
/// joined has no room facts.
static GATE: Gate = Gate {
    maturity: Maturity::Spec,
    server: ServerRequirement::Tiered {
        spec: Some(SpecVersion::new(1, 2)),
        stable_flag: None,
        unstable_flag: None,
    },
    capability: None,
    transport: TransportNeeds::HttpOnly,
    egress: &[
        EgressNeed {
            destination: DestinationClass::Homeserver,
            transport: Transport::Tcp,
            switch: None,
        },
        EgressNeed {
            destination: DestinationClass::OtherHomeserver,
            transport: Transport::Tcp,
            switch: None,
        },
    ],
    room: None,
};

/// The state events the module reads: a space's children and a room's
/// parents. Neither is ever a timeline item: the SDK keeps state events as
/// state rows, and the module renders none.
static EVENT_TYPES: [EventTypeSpec; 2] = [
    EventTypeSpec {
        kind: EventKind::State,
        stable: "m.space.child",
        unstable: &[],
        role: EventRole::Hidden,
    },
    EventTypeSpec {
        kind: EventKind::State,
        stable: "m.space.parent",
        unstable: &[],
        role: EventRole::Hidden,
    },
];

static SETTINGS: [&SettingGroup; 1] = [&SPACES_FLAG];

impl FeatureModule for Spaces {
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

    fn settings(&self) -> &'static [&'static SettingGroup] {
        &SETTINGS
    }
}

register_module!(Spaces);
