// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `spaces` feature module
//! ([features-and-mscs.md, Spaces](../../docs/features-and-mscs.md#spaces)):
//! spaces (MSC1772, `m.space.child` and `m.space.parent`) and the space
//! hierarchy (MSC2946, `GET /v1/rooms/{roomId}/hierarchy`), both in spec
//! v1.2.
//!
//! The module declares its gate, its event types, its actions and
//! their default bindings. Its view, the space browser, is hosted in
//! `kyubi-ui`, because it needs `kyubi-ui`'s list components and the
//! workspace's panels; each action's handler, installed only where
//! `kyubi-core` resolves this module active for the panel's account, hands
//! its request to the host (`kyubi_feature_api::host`), which carries it
//! out for the panel the handler ran on, with that panel's account and
//! selection (D11). The browser's paging and joins run in the account actor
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

use gpui::{Action, App, Window, actions};
use kyubi_core::egress::Transport;
use kyubi_feature_api::actions::{ActionCx, ActionRegistry, PaletteEntry};
use kyubi_feature_api::events::{EventKind, EventRole, EventTypeSpec};
use kyubi_feature_api::gate::{
    DestinationClass, EgressNeed, Gate, Maturity, ServerRequirement, SpecVersion, TransportNeeds,
};
use kyubi_feature_api::host::{self, HostRequest};
use kyubi_feature_api::keys::{KeyBindingSpec, Layer};
use kyubi_feature_api::{FeatureModule, ModuleId, ModuleInfo, register_module};

/// The module's ID: it names the `spaces::` action namespace. There is no
/// `features.spaces`: the navigator, the settings of a space and a room's
/// home space rest on spaces, so Kyubi is not whole without them and nothing
/// turns them off (D650).
pub const ID: ModuleId = ModuleId::new("spaces");

/// The module.
#[derive(Clone, Copy, Debug)]
pub struct Spaces;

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

actions!(
    spaces,
    [
        /// Open the space browser for the navigator's space tab, through the browsed account, or for the subspace selected in a space browser.
        OpenBrowser,
        /// Select the next child of the space; reaching the last loads the next page.
        SelectNext,
        /// Select the previous child of the space.
        SelectPrev,
        /// Open the selected child through the panel's account: a joined room's timeline, or a subspace's own browser. An unjoined room asks to join it first.
        Open,
        /// Load the next page of the space's hierarchy through the panel's account.
        LoadMore,
        /// Join the selected room through the panel's account, after showing which account will join.
        Join,
        /// Go on with the join the browser asked about.
        ConfirmJoin,
        /// Do not join.
        CancelJoin,
        /// Browse the space as the next account of the rail: the panel then pages through that account alone.
        NextAccount,
        /// Browse the space as the previous account of the rail.
        PrevAccount,
        /// Show a summary of the selected room or subspace, through the panel's account.
        Preview,
        /// Close the summary.
        ClosePreview,
        /// Ask to leave this space through the panel's account, choosing which of its rooms to leave with it.
        Leave,
        /// Leave the selected room with the space, or no longer.
        ToggleLeaveRoom,
        /// Leave the space and the chosen rooms.
        ConfirmLeave,
        /// Do not leave.
        CancelLeave,
        /// Add one of your rooms to this space, through an account of yours that may change its rooms: pick the account, then the room.
        AddChild,
        /// Remove the selected room from this space, through an account of yours that may change its rooms.
        RemoveChild,
        /// Offer the next account of yours that may change this space's rooms.
        NextEditor,
        /// Go on with the change: choose the room to add, or remove the selected room.
        ConfirmEdit,
        /// Do not change the space's rooms.
        CancelEdit,
        /// Show the selected subspace's rooms in place, under it, through the panel's account.
        Expand,
        /// Stop showing the selected subspace's rooms in place, or, on a room shown in place, its parent's.
        Collapse,
        /// Also make the space the home space of the room to add, or not.
        ToggleHomeSpace,
    ]
);

/// Where an action is meant for, as its palette entry says: the space
/// browser, and the navigator too for the action that opens one.
/// `kyubi-ui` installs the handlers on a navigator only where this
/// predicate matches its key context.
const IN_BROWSER: &str = "SpaceBrowser";
const IN_NAVIGATOR: &str = "Navigator || SpaceBrowser";
/// The browser while it asks about a join, shows a summary, asks which
/// rooms to leave, or asks about a change of the space: what answers it is
/// offered then alone.
const WHILE_JOINING: &str = "SpaceBrowser && confirming";
const WHILE_PREVIEWING: &str = "SpaceBrowser && previewing";
const WHILE_LEAVING: &str = "SpaceBrowser && leaving";
const WHILE_EDITING: &str = "SpaceBrowser && editing";
const WHILE_CHOOSING_HOME: &str = "SpaceBrowser && home";

/// Every action with its palette entry and the request it hands the host.
const ACTIONS: [(PaletteEntry, HostRequest); 24] = [
    (
        palette(
            "Open space browser",
            "Browse the rooms of the navigator's space tab, or of the selected subspace",
            IN_NAVIGATOR,
        ),
        HostRequest::OpenSpaceBrowser,
    ),
    (
        palette(
            "Select next room",
            "Select the next room of the space",
            IN_BROWSER,
        ),
        HostRequest::SelectNextSpaceChild,
    ),
    (
        palette(
            "Select previous room",
            "Select the previous room of the space",
            IN_BROWSER,
        ),
        HostRequest::SelectPrevSpaceChild,
    ),
    (
        palette(
            "Open selected room",
            "Open the selected room or subspace, or ask to join it",
            IN_BROWSER,
        ),
        HostRequest::OpenSpaceChild,
    ),
    (
        palette(
            "Load more rooms",
            "Load the next page of the space's rooms",
            IN_BROWSER,
        ),
        HostRequest::LoadMoreSpaceChildren,
    ),
    (
        palette(
            "Join room",
            "Join the selected room through this panel's account",
            IN_BROWSER,
        ),
        HostRequest::JoinSpaceChild,
    ),
    (
        palette(
            "Confirm join",
            "Join the room the browser asked about",
            WHILE_JOINING,
        ),
        HostRequest::ConfirmJoinSpaceChild,
    ),
    (
        palette("Cancel join", "Do not join the room", WHILE_JOINING),
        HostRequest::CancelJoinSpaceChild,
    ),
    (
        palette(
            "Browse as next account",
            "Browse this space through the next account of the rail",
            IN_BROWSER,
        ),
        HostRequest::BrowseSpaceAsNext,
    ),
    (
        palette(
            "Browse as previous account",
            "Browse this space through the previous account of the rail",
            IN_BROWSER,
        ),
        HostRequest::BrowseSpaceAsPrev,
    ),
    (
        palette(
            "Preview room",
            "Show a summary of the selected room or subspace",
            IN_BROWSER,
        ),
        HostRequest::PreviewSpaceChild,
    ),
    (
        palette(
            "Close preview",
            "Close the room's summary",
            WHILE_PREVIEWING,
        ),
        HostRequest::CloseSpacePreview,
    ),
    (
        palette(
            "Leave space",
            "Leave this space through this panel's account, and choose which of its rooms to leave with it",
            IN_BROWSER,
        ),
        HostRequest::LeaveSpace,
    ),
    (
        palette(
            "Toggle room to leave",
            "Leave the selected room with the space, or keep it",
            WHILE_LEAVING,
        ),
        HostRequest::ToggleLeaveRoom,
    ),
    (
        palette(
            "Confirm leave",
            "Leave the space and the chosen rooms",
            WHILE_LEAVING,
        ),
        HostRequest::ConfirmLeaveSpace,
    ),
    (
        palette("Cancel leave", "Do not leave the space", WHILE_LEAVING),
        HostRequest::CancelLeaveSpace,
    ),
    (
        palette(
            "Add room to space",
            "Add one of your rooms to this space, through an account that may change its rooms",
            IN_BROWSER,
        ),
        HostRequest::AddSpaceChild,
    ),
    (
        palette(
            "Remove room from space",
            "Remove the selected room from this space, through an account that may change its rooms",
            IN_BROWSER,
        ),
        HostRequest::RemoveSpaceChild,
    ),
    (
        palette(
            "Next editing account",
            "Offer the next account that may change this space's rooms",
            WHILE_EDITING,
        ),
        HostRequest::NextSpaceEditor,
    ),
    (
        palette(
            "Confirm space change",
            "Choose the room to add, add it, or remove the selected room",
            WHILE_EDITING,
        ),
        HostRequest::ConfirmSpaceEdit,
    ),
    (
        palette(
            "Cancel space change",
            "Do not change the space's rooms",
            WHILE_EDITING,
        ),
        HostRequest::CancelSpaceEdit,
    ),
    (
        palette(
            "Expand subspace",
            "Show the selected subspace's rooms in place, through the panel's account",
            IN_BROWSER,
        ),
        HostRequest::ExpandSpaceChild,
    ),
    (
        palette(
            "Collapse subspace",
            "Stop showing the selected subspace's rooms in place, or its parent's",
            IN_BROWSER,
        ),
        HostRequest::CollapseSpaceChild,
    ),
    (
        palette(
            "Toggle home space",
            "Also make this space the home space of the room you add, or not",
            WHILE_CHOOSING_HOME,
        ),
        HostRequest::ToggleHomeSpace,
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
        category: "Spaces",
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

const WORKSPACE: &str = "Workspace && !Input";
const OPENS: &str = "(Navigator || SpaceBrowser) && !Input";
const BROWSER: &str = "SpaceBrowser && !Input";
const CONFIRMING: &str = "SpaceBrowser && confirming && !Input";
const PREVIEWING: &str = "SpaceBrowser && previewing && !Input";
const LEAVING: &str = "SpaceBrowser && leaving && !Input";
const EDITING: &str = "SpaceBrowser && editing && !Input";
const CHOOSING_HOME: &str = "SpaceBrowser && home && !Input";

/// The default bindings (ui-and-keyboard.md, `SpaceBrowser`). They load
/// after the core's, so in a browser, whose panel is also `Navigation`,
/// its `enter`, `o`, `l`, `j` and `k` win over the navigator's; and the
/// join question's `y` and `enter`, listed after `Open`'s, win while it
/// waits, as do the leave question's. While the leave question waits,
/// `j` and `k` move through the rooms it lists. The keys that open a
/// browser act only on a navigator or a browser, where the handler is:
/// `b` there, a chord in the `standard` preset, which has no bare letters
/// of the core's, and `space o b` with Vim's keys, bound for the whole
/// workspace (D564).
static BINDINGS: [KeyBindingSpec; 38] = [
    KeyBindingSpec {
        layer: Layer::Kyubi,
        ..bind(OPENS, "b", "spaces::OpenBrowser")
    },
    standard("Workspace", "secondary-shift-b", "spaces::OpenBrowser"),
    KeyBindingSpec {
        layer: Layer::Vim,
        ..bind(WORKSPACE, "space o b", "spaces::OpenBrowser")
    },
    bare(BROWSER, "j", "spaces::SelectNext"),
    bind(BROWSER, "down", "spaces::SelectNext"),
    bare(BROWSER, "k", "spaces::SelectPrev"),
    bind(BROWSER, "up", "spaces::SelectPrev"),
    bind(BROWSER, "enter", "spaces::Open"),
    bare(BROWSER, "o", "spaces::Open"),
    bare(BROWSER, "l", "spaces::Open"),
    bare(BROWSER, "m", "spaces::LoadMore"),
    bind(BROWSER, "shift-enter", "spaces::Join"),
    bare(BROWSER, "a", "spaces::NextAccount"),
    bare(BROWSER, "shift-a", "spaces::PrevAccount"),
    bare(BROWSER, "p", "spaces::Preview"),
    bare(BROWSER, "shift-l", "spaces::Leave"),
    bare(CONFIRMING, "y", "spaces::ConfirmJoin"),
    bind(CONFIRMING, "enter", "spaces::ConfirmJoin"),
    bare(CONFIRMING, "n", "spaces::CancelJoin"),
    bind(CONFIRMING, "escape", "spaces::CancelJoin"),
    bind(PREVIEWING, "escape", "spaces::ClosePreview"),
    bare(LEAVING, "x", "spaces::ToggleLeaveRoom"),
    standard(LEAVING, "space", "spaces::ToggleLeaveRoom"),
    bare(LEAVING, "y", "spaces::ConfirmLeave"),
    bind(LEAVING, "enter", "spaces::ConfirmLeave"),
    bare(LEAVING, "n", "spaces::CancelLeave"),
    bind(LEAVING, "escape", "spaces::CancelLeave"),
    bare(BROWSER, "c", "spaces::AddChild"),
    bare(BROWSER, "shift-d", "spaces::RemoveChild"),
    bind(EDITING, "tab", "spaces::NextEditor"),
    bare(EDITING, "y", "spaces::ConfirmEdit"),
    bind(EDITING, "enter", "spaces::ConfirmEdit"),
    bare(EDITING, "n", "spaces::CancelEdit"),
    bind(EDITING, "escape", "spaces::CancelEdit"),
    bind(BROWSER, "right", "spaces::Expand"),
    bind(BROWSER, "left", "spaces::Collapse"),
    bare(CHOOSING_HOME, "x", "spaces::ToggleHomeSpace"),
    standard(CHOOSING_HOME, "space", "spaces::ToggleHomeSpace"),
];

const fn bind(
    context: &'static str,
    keystrokes: &'static str,
    action: &'static str,
) -> KeyBindingSpec {
    KeyBindingSpec {
        layer: Layer::Every,
        context,
        keystrokes,
        action,
        args: None,
    }
}

/// As [`bind`], for a key that types a character, which `standard` leaves to
/// writing.
const fn bare(
    context: &'static str,
    keystrokes: &'static str,
    action: &'static str,
) -> KeyBindingSpec {
    KeyBindingSpec {
        layer: Layer::Bare,
        ..bind(context, keystrokes, action)
    }
}

/// As [`bind`], for a key of the `standard` preset alone.
const fn standard(
    context: &'static str,
    keystrokes: &'static str,
    action: &'static str,
) -> KeyBindingSpec {
    KeyBindingSpec {
        layer: Layer::Standard,
        ..bind(context, keystrokes, action)
    }
}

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

    fn actions(&self, reg: &mut ActionRegistry) {
        register::<OpenBrowser>(reg, 0);
        register::<SelectNext>(reg, 1);
        register::<SelectPrev>(reg, 2);
        register::<Open>(reg, 3);
        register::<LoadMore>(reg, 4);
        register::<Join>(reg, 5);
        register::<ConfirmJoin>(reg, 6);
        register::<CancelJoin>(reg, 7);
        register::<NextAccount>(reg, 8);
        register::<PrevAccount>(reg, 9);
        register::<Preview>(reg, 10);
        register::<ClosePreview>(reg, 11);
        register::<Leave>(reg, 12);
        register::<ToggleLeaveRoom>(reg, 13);
        register::<ConfirmLeave>(reg, 14);
        register::<CancelLeave>(reg, 15);
        register::<AddChild>(reg, 16);
        register::<RemoveChild>(reg, 17);
        register::<NextEditor>(reg, 18);
        register::<ConfirmEdit>(reg, 19);
        register::<CancelEdit>(reg, 20);
        register::<Expand>(reg, 21);
        register::<Collapse>(reg, 22);
        register::<ToggleHomeSpace>(reg, 23);
    }

    fn keybindings(&self) -> &'static [KeyBindingSpec] {
        &BINDINGS
    }
}

register_module!(Spaces);
