// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `reporting` feature module
//! ([features-and-mscs.md, Reporting](../../docs/features-and-mscs.md#reporting)):
//! reporting a room (MSC4151, spec v1.13), a user (MSC4260, v1.14) or an
//! event (`POST /rooms/{roomId}/report/{eventId}`, in every spec version;
//! MSC4277 aligned the three in v1.18) to the account's own homeserver.
//!
//! The module declares its gate, its flag, its actions and their default
//! bindings. Each action's handler, installed only where `kyubi-core`
//! resolves the module active for the panel's context, hands its request
//! to the host (`kyubi_feature_api::host`), which opens the report dialog
//! in the panel: the reason is typed there, and nothing is sent until the
//! user sends it. The request runs in the account actor
//! (`kyubi_matrix::account::reporting`), through the panel's account (D11).
//! All three act in a timeline panel; `reporting::ReportRoom` acts in the
//! navigator too, on its selected room through the browsed account
//! (2026-12-06).
//!
//! **Which endpoint.** One gate serves the three kinds. Event reports are
//! in spec v1.1, so the module is `Tiered` on v1.1, which every server
//! kyubi can sync with advertises. Room and user reports have a stable
//! path from v1.13 and v1.14 and an unstable path before, and neither MSC
//! names an `unstable_features` flag ("Unstable prefix" in both), so no
//! gate can tell whether a server serves the unstable one. ruma picks the
//! path from the server's advertised versions, as features-and-mscs.md's
//! *Server tier* allows for a module that only calls ruma endpoints: the
//! stable path from v1.13 or v1.14, else the unstable path the MSC names.
//! A server that has neither answers `M_UNRECOGNIZED`; the user sees that
//! it does not take that kind of report, and the actor reads the server
//! facts again. MSC4277 removed the `score` field, which ruma no longer
//! sends, and changed nothing else a client sends.
//!
//! **Egress.** A report goes to the account's own homeserver alone,
//! through the account's client, never to the reported user's or room's
//! server. It carries the reason the user typed, which is content leaving
//! the machine: privacy-and-security.md's egress inventory says so in the
//! homeserver row, and the reason is never logged (D16).

#![forbid(unsafe_code)]

use gpui::{Action, App, Window, actions};
use kyubi_core::egress::Transport;
use kyubi_feature_api::actions::{ActionCx, ActionRegistry, PaletteEntry};
use kyubi_feature_api::gate::{
    DestinationClass, EgressNeed, Gate, Maturity, ServerRequirement, SpecVersion, TransportNeeds,
};
use kyubi_feature_api::host::{self, HostRequest};
use kyubi_feature_api::keys::{KeyBindingSpec, KeyGroupSpec, Layer};
use kyubi_feature_api::{FeatureModule, ModuleId, ModuleInfo, feature_flag, register_module};
use kyubi_settings::SettingGroup;

/// The module's ID: it names `features.reporting` and the `reporting::`
/// action namespace.
pub const ID: ModuleId = ModuleId::new("reporting");

/// The module.
#[derive(Clone, Copy, Debug)]
pub struct Reporting;

// `features.reporting`: on by default, as reporting is in released spec
// versions and is basic safety (Maturity `Spec`, features-and-mscs.md,
// Flag tier).
feature_flag! {
    pub static REPORTING_FLAG: reporting {
        title: "Reporting",
        description: "Report rooms, users and messages to your homeserver's administrators (MSC4151, MSC4260, MSC4277). When off, nothing offers to report.",
        default: true,
        merge: Replace,
        restricted: false,
        tags: [],
        max_scope: Account,
    }
}

static INFO: ModuleInfo = ModuleInfo {
    title: "Reporting",
    description: "Report a room, a user or a message to your homeserver's administrators, with a reason.",
    mscs: &[4151, 4260, 4277],
    docs: "reporting",
};

/// The gate: event reports are in spec v1.1, and the room and user kinds
/// fall back to their unflagged unstable paths (above). No room predicate:
/// anyone who can see a room may report it, and the server decides.
static GATE: Gate = Gate {
    maturity: Maturity::Spec,
    server: ServerRequirement::Tiered {
        spec: Some(SpecVersion::new(1, 1)),
        stable_flag: None,
        unstable_flag: None,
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

static SETTINGS: [&SettingGroup; 1] = [&REPORTING_FLAG];

actions!(
    reporting,
    [
        /// Report this room to your homeserver's administrators, with a reason.
        ReportRoom,
        /// Report the selected message to your homeserver's administrators, with a reason.
        ReportEvent,
        /// Report the selected message's sender to your homeserver's administrators, with a reason.
        ReportUser,
    ]
);

/// Every action with its palette entry and the request it hands the host.
const ACTIONS: [(PaletteEntry, HostRequest); 3] = [
    (
        palette(
            "Report room",
            "Report this room, or the navigator's selected room, to your homeserver",
            "Timeline || Navigator",
        ),
        HostRequest::ReportRoom,
    ),
    (
        palette(
            "Report message",
            "Report the selected message to your homeserver",
            "Timeline",
        ),
        HostRequest::ReportSelectedEvent,
    ),
    (
        palette(
            "Report user",
            "Report the selected message's sender, the members view's selected member or the person shown, to your homeserver",
            "Timeline || Members || Person",
        ),
        HostRequest::ReportSelectedSender,
    ),
];

const fn palette(
    title: &'static str,
    description: &'static str,
    when: &'static str,
) -> PaletteEntry {
    PaletteEntry {
        title,
        description,
        category: "Reporting",
        when,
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

/// The default bindings (ui-and-keyboard.md, `TimelineEvent`, `Navigator`,
/// `Members` and `Person`), with Vim's keys alone, for the menus and the
/// palette report too (D564): `space r` then `r` (room), `e` (event) or `u` (user) in
/// a timeline, `space r r` for the selected room in the navigator, and
/// `space r u` for the selected member in a members view and for the person
/// a person view shows.
static BINDINGS: [KeyBindingSpec; 6] = [
    bind("Timeline && !Input", "space r r", "reporting::ReportRoom"),
    bind("Timeline && !Input", "space r e", "reporting::ReportEvent"),
    bind("Timeline && !Input", "space r u", "reporting::ReportUser"),
    bind("Navigator && !Input", "space r r", "reporting::ReportRoom"),
    bind("Members && !Input", "space r u", "reporting::ReportUser"),
    bind(
        "Person && !Input && !chat_asking",
        "space r u",
        "reporting::ReportUser",
    ),
];

/// Their lead, for the which-key overlay.
static KEY_GROUPS: [KeyGroupSpec; 1] = [KeyGroupSpec {
    keystrokes: "space r",
    name: "Report",
}];

const fn bind(
    context: &'static str,
    keystrokes: &'static str,
    action: &'static str,
) -> KeyBindingSpec {
    KeyBindingSpec {
        layer: Layer::Vim,
        context,
        keystrokes,
        action,
        args: None,
    }
}

impl FeatureModule for Reporting {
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
        register::<ReportRoom>(reg, 0);
        register::<ReportEvent>(reg, 1);
        register::<ReportUser>(reg, 2);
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

register_module!(Reporting);
