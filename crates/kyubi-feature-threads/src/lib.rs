// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `threads` feature module
//! ([features-and-mscs.md, Threads](../../docs/features-and-mscs.md#threads)):
//! threads (MSC3440), threaded read receipts (MSC3771) and thread
//! notifications (MSC3773), all in spec v1.4, and thread subscriptions
//! (MSC4306) with their simplified sliding-sync extension (MSC4308), in
//! review and used only where the server advertises `org.matrix.msc4306`
//! (D49).
//!
//! The module declares its gate, its flag, its settings, its actions and
//! their default bindings. Its views, the thread panel and the thread list,
//! are hosted in `kyubi-ui`, because they are a timeline plus a composer
//! and a list; each action's handler, installed only where `kyubi-core`
//! resolves the module active for the panel's context, hands its request
//! to the host (`kyubi_feature_api::host`). The SDK glue, thread timelines,
//! the thread list, subscriptions, receipts and the per-thread unread
//! counts, runs in the account actor (`kyubi_matrix::account::threads`).
//! Every badge, list filter, notification and subscription-toggle decision
//! is `kyubi_core::thread_rules`' (TH-1 to TH-12), which `kyubi-ui` asks.
//!
//! The account's client is built with threading support when
//! `features.threads` is on when the account starts, with subscriptions
//! when `threads.subscriptions` is on too; a change takes effect at the
//! account's next start (`kyubi_matrix::account::Threading`). The module's
//! account hook carries the module's account-level resolution to the actor,
//! which then hides thread replies in the room timelines it opens.
//!
//! **Egress.** Every request goes through the account's client to its own
//! homeserver: the thread list (`/v1/rooms/{roomId}/threads`), thread
//! timelines (`/relations` and `/context`), receipts, and the MSC4306 and
//! MSC4308 subscription endpoints. That is egress inventory row 1 of
//! [privacy-and-security.md](../../docs/privacy-and-security.md#the-inventory);
//! the module reaches no third party and no other homeserver of its own,
//! so it needs no inventory row and no third-party egress review (D16).

#![forbid(unsafe_code)]

use gpui::{Action, App, Window, actions};
use kyubi_core::egress::Transport;
use kyubi_core::gate::Resolution;
use kyubi_feature_api::actions::{ActionCx, ActionRegistry, PaletteEntry};
use kyubi_feature_api::gate::{
    DestinationClass, EgressNeed, Gate, Maturity, ServerRequirement, SpecVersion, TransportNeeds,
};
use kyubi_feature_api::hooks::AccountHooks;
use kyubi_feature_api::host::{self, HostRequest};
use kyubi_feature_api::keys::{KeyBindingSpec, Layer};
use kyubi_feature_api::{FeatureModule, ModuleId, ModuleInfo, feature_flag, register_module};
use kyubi_matrix::account::actor::{AccountHandle, Command};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::threads::ThreadCommand;
use kyubi_settings::{Setting, SettingGroup};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The module's ID: it names `features.threads`, the `threads.` settings
/// and the `threads::` action namespace.
pub const ID: ModuleId = ModuleId::new("threads");

/// The module.
#[derive(Clone, Copy, Debug)]
pub struct Threads;

// `features.threads`: on by default, as threads are in spec v1.4 (Maturity
// `Spec`, features-and-mscs.md, Flag tier; configuration.md registers it
// as room scope, `replace`).
feature_flag! {
    pub static THREADS_FLAG: threads {
        title: "Threads",
        description: "Read and reply in threads, with threaded read receipts, per-thread unread counts and thread subscriptions (MSC3440, MSC3771, MSC3773, MSC4306, MSC4308). When off, replies in a thread stand among the room's other messages, and nothing opens, lists or follows a thread. Unread counts and read receipts follow when the account next starts.",
        default: true,
        merge: Replace,
        restricted: false,
        tags: [],
        max_scope: Account,
    }
}

/// Where a thread opens (`threads.open_in`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum OpenIn {
    /// Beside the room's messages, in the split that is there or in a new one.
    /// The room's next thread takes its place.
    #[default]
    Split,
    /// In a tab next to the room's own.
    Tab,
}

/// Which thread replies may notify (`threads.notify`), as the core's
/// `ThreadNotify` reads it (TH-8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Notify {
    /// Replies in threads you are subscribed to, and mentions.
    #[default]
    Subscribed,
    /// Replies in every thread.
    All,
    /// Mentions alone.
    Mentions,
}

impl Notify {
    /// The core's form of the setting.
    pub fn to_core(self) -> kyubi_core::thread_rules::ThreadNotify {
        match self {
            Self::Subscribed => kyubi_core::thread_rules::ThreadNotify::Subscribed,
            Self::All => kyubi_core::thread_rules::ThreadNotify::All,
            Self::Mentions => kyubi_core::thread_rules::ThreadNotify::Mentions,
        }
    }
}

/// # Threads
/// How threads open, whether thread subscriptions are used, and which
/// thread replies notify.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "threads", order = 2100, feature = "threads")]
pub struct ThreadSettings {
    /// # Where threads open
    /// Where a thread opens: `split` beside its room, in the split that is
    /// there or in a new one if there is none, where the next thread takes its
    /// place, or `tab` in a tab next to the room's.
    #[setting(max_scope = "profile", keywords = ["thread", "panel", "split", "tab"])]
    pub open_in: OpenIn,
    /// # Reuse the thread tab
    /// With threads in tabs: whether a room's next thread takes the tab of
    /// the last one, or gets a tab of its own.
    #[setting(max_scope = "profile", keywords = ["thread", "tab", "replace"])]
    pub tab_replaces: bool,
    /// # Use thread subscriptions
    /// Use thread subscriptions (MSC4306) where your homeserver offers
    /// them. Read when an account starts, so a change applies at its next
    /// start.
    #[setting(max_scope = "account", keywords = ["thread", "subscribe", "follow"])]
    pub subscriptions: bool,
    /// # Thread notifications
    /// Which thread replies may notify: `subscribed` (threads you are
    /// subscribed to, and mentions), `all`, or `mentions`.
    #[setting(keywords = ["thread", "notification", "mention"])]
    pub notify: Notify,
}

impl Default for ThreadSettings {
    /// Subscriptions are on by default where the server offers them (D49).
    fn default() -> Self {
        Self {
            open_in: OpenIn::Split,
            tab_replaces: true,
            subscriptions: true,
            notify: Notify::Subscribed,
        }
    }
}

static INFO: ModuleInfo = ModuleInfo {
    title: "Threads",
    description: "Threads beside their timeline, a thread list per room, threaded read receipts, per-thread unread counts and thread subscriptions.",
    mscs: &[3440, 3771, 3773, 4306, 4308],
    docs: "threads",
};

/// The gate. Threads, threaded receipts and thread notifications are in
/// spec v1.4; a server may serve the stable threads API earlier under
/// `org.matrix.msc3440.stable` (roadmap row 3440). Thread subscriptions are
/// not part of the gate: where the server does not advertise
/// `org.matrix.msc4306` the module stays active and hides subscription UI
/// (TH-11), which the SDK's own check decides. HTTP requests only, through
/// the account's client to its own homeserver.
static GATE: Gate = Gate {
    maturity: Maturity::Spec,
    server: ServerRequirement::Tiered {
        spec: Some(SpecVersion::new(1, 4)),
        stable_flag: Some("org.matrix.msc3440.stable"),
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

static SETTINGS: [&SettingGroup; 2] = [&THREADS_FLAG, <ThreadSettings as Setting>::GROUP];

actions!(
    threads,
    [
        /// Open the thread of the selected message, or start one on it, in the timeline's thread place; in the thread list, open the selected thread.
        Open,
        /// Focus the thread panel's composer.
        ReplyInThread,
        /// Close the thread panel and focus its timeline.
        Close,
        /// Subscribe to the thread, or unsubscribe from it (MSC4306, where the homeserver offers it).
        ToggleSubscription,
        /// Go to the next thread with something unread.
        NextUnread,
        /// Go to the previous thread with something unread.
        PrevUnread,
        /// Open the room's thread list in a panel of its own.
        OpenList,
        /// Select the thread's root.
        SelectRoot,
        /// Focus the room's timeline, opening it if it is closed.
        FocusParent,
        /// Mark the thread, or the thread list's selected one, read (a threaded read receipt, MSC3771).
        MarkRead,
        /// Show every thread, or only yours: subscribed, taken part in or mentioned in.
        ToggleFilter,
        /// Load more threads.
        LoadMore,
        /// Select the next thread or reply.
        SelectNext,
        /// Select the previous thread or reply.
        SelectPrev,
        /// Show or hide the room's threads at the side of the focused timeline, in the member list's place.
        ToggleList,
        /// Put the keys in the threads at the timeline's side, showing them if they are hidden.
        FocusList,
        /// Open the selected thread where the setting does not say: in a tab for a split, or in a split for a tab.
        OpenOther,
    ]
);

/// Every action with its palette entry and the request it hands the host.
const ACTIONS: [(PaletteEntry, HostRequest); 17] = [
    (
        palette(
            "Open thread",
            "Open the selected message's thread, or start one",
        ),
        HostRequest::OpenThread,
    ),
    (
        palette("Reply in thread", "Focus the thread's composer"),
        HostRequest::ReplyInThread,
    ),
    (
        palette(
            "Close thread",
            "Close the thread panel and focus its timeline",
        ),
        HostRequest::CloseThread,
    ),
    (
        palette(
            "Toggle thread subscription",
            "Subscribe to this thread, or unsubscribe",
        ),
        HostRequest::ToggleThreadSubscription,
    ),
    (
        palette(
            "Next unread thread",
            "Go to the next thread with something unread",
        ),
        HostRequest::NextUnreadThread,
    ),
    (
        palette(
            "Previous unread thread",
            "Go to the previous thread with something unread",
        ),
        HostRequest::PrevUnreadThread,
    ),
    (
        palette(
            "Open thread list in a panel",
            "List this room's threads in a panel of their own",
        ),
        HostRequest::OpenThreadList,
    ),
    (
        palette(
            "Select thread root",
            "Select the message that started the thread",
        ),
        HostRequest::SelectThreadRoot,
    ),
    (
        palette("Focus room timeline", "Focus this thread's room timeline"),
        HostRequest::FocusParentTimeline,
    ),
    (
        palette("Mark thread read", "Send a read receipt for this thread"),
        HostRequest::MarkThreadRead,
    ),
    (
        palette("Toggle thread filter", "Show every thread, or only yours"),
        HostRequest::ToggleThreadFilter,
    ),
    (
        palette("Load more threads", "Load the next page of threads"),
        HostRequest::LoadMoreThreads,
    ),
    (
        palette(
            "Select next thread or reply",
            "Select the next thread or reply",
        ),
        HostRequest::SelectNextThread,
    ),
    (
        palette(
            "Select previous thread or reply",
            "Select the previous thread or reply",
        ),
        HostRequest::SelectPrevThread,
    ),
    (
        palette(
            "Show or hide the room's threads",
            "List this room's threads at the timeline's side, in the member list's place",
        ),
        HostRequest::ToggleThreadSidebar,
    ),
    (
        palette(
            "Go to the room's threads",
            "Focus the threads at the timeline's side, showing them if they are hidden",
        ),
        HostRequest::FocusThreadSidebar,
    ),
    (
        PaletteEntry {
            title: "Open thread the other way",
            description: "Open the selected thread in a tab where threads open in a split, or in a split where they open in a tab",
            category: "Threads",
            when: "ThreadsSidebar",
        },
        HostRequest::OpenThreadElsewhere,
    ),
];

const fn palette(title: &'static str, description: &'static str) -> PaletteEntry {
    PaletteEntry {
        title,
        description,
        category: "Threads",
        when: "Timeline || ThreadPanel || ThreadList",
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

const TIMELINE: &str = "Timeline && !Input";
const PANEL: &str = "ThreadPanel && !Input";
const LIST: &str = "ThreadList && !Input";
/// The thread list at a timeline's side, which stands in the timeline's
/// own context as well.
const SIDEBAR: &str = "ThreadsSidebar && !Input";

/// The default bindings (ui-and-keyboard.md, `TimelineEvent` and
/// `ThreadPanel`). `t` opens a thread from the timeline's selected event;
/// `shift-p` in a thread panel is the core's `panel::KeepOpen`, not the
/// module's.
static BINDINGS: [KeyBindingSpec; 30] = [
    bare(TIMELINE, "t", "threads::Open"),
    // A list of its own has no key but this: `shift-t` shows the one beside
    // the timeline (D564).
    KeyBindingSpec {
        layer: Layer::Vim,
        ..bind(TIMELINE, "space o h", "threads::OpenList")
    },
    bare(TIMELINE, "shift-t", "threads::FocusList"),
    bare(PANEL, "g r", "threads::SelectRoot"),
    bare(PANEL, "g p", "threads::FocusParent"),
    bare(PANEL, "q", "threads::Close"),
    bare(PANEL, "shift-s", "threads::ToggleSubscription"),
    bare(PANEL, "r", "threads::ReplyInThread"),
    bare(PANEL, "shift-r", "threads::MarkRead"),
    bare(PANEL, "n", "threads::NextUnread"),
    bare(PANEL, "shift-n", "threads::PrevUnread"),
    bare(PANEL, "j", "threads::SelectNext"),
    bare(PANEL, "k", "threads::SelectPrev"),
    bind(PANEL, "down", "threads::SelectNext"),
    bind(PANEL, "up", "threads::SelectPrev"),
    bare(PANEL, "shift-t", "threads::FocusList"),
    bare(LIST, "o", "threads::Open"),
    bind(LIST, "enter", "threads::Open"),
    bare(LIST, "shift-s", "threads::ToggleSubscription"),
    bare(LIST, "f", "threads::ToggleFilter"),
    bare(LIST, "m", "threads::LoadMore"),
    bare(LIST, "n", "threads::NextUnread"),
    bare(LIST, "shift-n", "threads::PrevUnread"),
    bare(LIST, "j", "threads::SelectNext"),
    bare(LIST, "k", "threads::SelectPrev"),
    bind(LIST, "down", "threads::SelectNext"),
    bind(LIST, "up", "threads::SelectPrev"),
    bare(LIST, "shift-r", "threads::MarkRead"),
    bare(SIDEBAR, "shift-t", "threads::ToggleList"),
    bind(SIDEBAR, "shift-enter", "threads::OpenOther"),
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

/// The module's account hook: it carries the module's account-level
/// resolution to the actor, which hides thread replies in the room
/// timelines it opens while the module is active for the account, and each
/// room resolution, which the actor's notification task asks the core with
/// (NT-13), until the gate drops it.
struct Hooks;

impl AccountHooks for Hooks {
    fn on_gate_changed(
        &self,
        acct: &dyn AccountHandle,
        room: Option<RoomKey>,
        now: Resolution,
        _cx: &mut App,
    ) {
        let command = match room {
            None => ThreadCommand::HideThreaded { hide: now.active },
            Some(room) => ThreadCommand::RoomActive {
                room,
                active: Some(now.active),
            },
        };
        let _sent = acct.command(Command::Threads(command));
    }

    fn on_room_dropped(&self, acct: &dyn AccountHandle, room: RoomKey, _cx: &mut App) {
        let _sent = acct.command(Command::Threads(ThreadCommand::RoomActive {
            room,
            active: None,
        }));
    }
}

static HOOKS: Hooks = Hooks;

impl FeatureModule for Threads {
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
        register::<Open>(reg, 0);
        register::<ReplyInThread>(reg, 1);
        register::<Close>(reg, 2);
        register::<ToggleSubscription>(reg, 3);
        register::<NextUnread>(reg, 4);
        register::<PrevUnread>(reg, 5);
        register::<OpenList>(reg, 6);
        register::<SelectRoot>(reg, 7);
        register::<FocusParent>(reg, 8);
        register::<MarkRead>(reg, 9);
        register::<ToggleFilter>(reg, 10);
        register::<LoadMore>(reg, 11);
        register::<SelectNext>(reg, 12);
        register::<SelectPrev>(reg, 13);
        register::<ToggleList>(reg, 14);
        register::<FocusList>(reg, 15);
        register::<OpenOther>(reg, 16);
    }

    fn keybindings(&self) -> &'static [KeyBindingSpec] {
        &BINDINGS
    }

    fn settings(&self) -> &'static [&'static SettingGroup] {
        &SETTINGS
    }

    fn start_settings(&self) -> &'static [&'static str] {
        // `kyubi_matrix::account::Threading` is read from both when the
        // account's client is built.
        &["features.threads", "threads.subscriptions"]
    }

    fn account_hooks(&self) -> Option<&dyn AccountHooks> {
        Some(&HOOKS)
    }
}

register_module!(Threads);
