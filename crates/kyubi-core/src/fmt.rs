// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! `Debug` and `Display` for the core's types, outside `verus!` (D30).
//!
//! Impls only: each writes fields or names variants and decides nothing.
//! Most types hold interned keys and counters. The identifier types of
//! `ids`, `redact::Found`, `redact::KnownServers`, `network::UrlParts` and
//! `egress::LinkFacts` hold text that may name a user, room or server, or
//! that comes from a message, so their impls print a length or a count,
//! never the text.
use crate::layout::{
    AcctRef, Axis, ClosedPanel, ContextKey, Dest, Direction, Drawn, EditError, Layout, Link,
    NodeId, NodeView, OpenedAs, PanelAccounts, PanelFacts, PanelId, PanelRole, Plan, Region, Side,
    Visibility,
};
use core::fmt;

impl fmt::Debug for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NodeId")
            .field("index", &self.index())
            .field("generation", &self.generation())
            .finish()
    }
}

impl fmt::Debug for PanelId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("PanelId").field(&self.raw()).finish()
    }
}

impl fmt::Debug for ContextKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("ContextKey").field(&self.raw()).finish()
    }
}

impl fmt::Debug for AcctRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("AcctRef").field(&self.raw()).finish()
    }
}

// Profiles in the layout (LT-44 to LT-46): interned values, which name
// nothing.
impl fmt::Debug for crate::layout::ProfileRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("ProfileRef").field(&self.raw()).finish()
    }
}

impl fmt::Debug for crate::layout::AccountHome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountHome")
            .field("account", &self.account)
            .field("profile", &self.profile)
            .finish()
    }
}

impl fmt::Debug for crate::layout::ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OtherProfile => f.write_str("OtherProfile"),
            Self::Edit(e) => f.debug_tuple("Edit").field(e).finish(),
        }
    }
}

// A background open's refusal (LT-47): a name, which holds nothing.
impl fmt::Debug for crate::layout::BackgroundError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::OtherProfile => "OtherProfile",
            Self::StartPanel => "StartPanel",
            Self::NoPlace => "NoPlace",
            Self::Exhausted => "Exhausted",
        })
    }
}

// The plan of a background open is a specification's value: no code holds
// one.
impl fmt::Debug for crate::layout::BackgroundPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BackgroundPlan").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::layout::Dropped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Dropped")
            .field("panels", &self.panels)
            .field("other_profile", &self.other_profile)
            .finish()
    }
}

impl fmt::Debug for Axis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Horizontal => "Horizontal",
            Self::Vertical => "Vertical",
        })
    }
}

impl fmt::Display for Axis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
        })
    }
}

impl fmt::Debug for Region {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Centre => "Centre",
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Bottom => "Bottom",
        })
    }
}

impl fmt::Display for Region {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Centre => "centre",
            Self::Left => "left dock",
            Self::Right => "right dock",
            Self::Bottom => "bottom dock",
        })
    }
}

impl fmt::Debug for Visibility {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Shown => "Shown",
            Self::Hidden => "Hidden",
            Self::AutoHide => "AutoHide",
        })
    }
}

impl fmt::Display for Visibility {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Shown => "shown",
            Self::Hidden => "hidden",
            Self::AutoHide => "auto-hide",
        })
    }
}

impl fmt::Debug for PanelRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Start => "Start",
            Self::Navigation => "Navigation",
            Self::Timeline => "Timeline",
            Self::Other => "Other",
        })
    }
}

impl fmt::Debug for PanelAccounts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAccount => f.write_str("NoAccount"),
            Self::One(acct) => f.debug_tuple("One").field(acct).finish(),
            Self::All => f.write_str("All"),
        }
    }
}

impl fmt::Debug for OpenedAs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Preview => "Preview",
            Self::Thread => "Thread",
        })
    }
}

impl fmt::Debug for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Before => "Before",
            Self::After => "After",
        })
    }
}

impl fmt::Debug for Direction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Up => "Up",
            Self::Down => "Down",
        })
    }
}

impl fmt::Display for Direction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Up => "up",
            Self::Down => "down",
        })
    }
}

impl fmt::Debug for Dest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Into(group, index) => f.debug_tuple("Into").field(group).field(index).finish(),
            Self::Beside(group, direction) => f
                .debug_tuple("Beside")
                .field(group)
                .field(direction)
                .finish(),
            Self::Region(region) => f.debug_tuple("Region").field(region).finish(),
        }
    }
}

impl fmt::Debug for Plan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Noop => f.write_str("Noop"),
            Self::Into(group, index) => f.debug_tuple("Into").field(group).field(index).finish(),
            Self::Reorder(index) => f.debug_tuple("Reorder").field(index).finish(),
            Self::Beside(group, axis, side) => f
                .debug_tuple("Beside")
                .field(group)
                .field(axis)
                .field(side)
                .finish(),
            Self::NewDock(region) => f.debug_tuple("NewDock").field(region).finish(),
        }
    }
}

impl fmt::Debug for crate::layout::DropZone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Centre => f.write_str("Centre"),
            Self::Edge(direction) => f.debug_tuple("Edge").field(direction).finish(),
        }
    }
}

impl fmt::Debug for crate::layout::Dragged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Panel(panel) => f.debug_tuple("Panel").field(panel).finish(),
            Self::Context(context) => f.debug_tuple("Context").field(context).finish(),
            Self::Group(group) => f.debug_tuple("Group").field(group).finish(),
        }
    }
}

impl fmt::Debug for crate::layout::DropAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Body(group, zone) => f.debug_tuple("Body").field(group).field(zone).finish(),
            Self::Tab(group, index) => f.debug_tuple("Tab").field(group).field(index).finish(),
        }
    }
}

impl fmt::Debug for crate::layout::DropPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused => f.write_str("Refused"),
            Self::Nothing => f.write_str("Nothing"),
            Self::Keep(panel) => f.debug_tuple("Keep").field(panel).finish(),
            Self::Move(panel, dest) => f.debug_tuple("Move").field(panel).field(dest).finish(),
            Self::MoveGroup(group, dest) => {
                f.debug_tuple("MoveGroup").field(group).field(dest).finish()
            }
            Self::JoinGroup(group, into, index) => f
                .debug_tuple("JoinGroup")
                .field(group)
                .field(into)
                .field(index)
                .finish(),
            Self::Insert(group, index) => {
                f.debug_tuple("Insert").field(group).field(index).finish()
            }
            Self::Split(group, axis, side) => f
                .debug_tuple("Split")
                .field(group)
                .field(axis)
                .field(side)
                .finish(),
        }
    }
}

impl fmt::Debug for Drawn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Hidden => "Hidden",
            Self::Strip => "Strip",
            Self::Full => "Full",
        })
    }
}

impl fmt::Debug for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Target { from, to } => f
                .debug_struct("Target")
                .field("from", from)
                .field("to", to)
                .finish(),
            Self::Filter { from, to } => f
                .debug_struct("Filter")
                .field("from", from)
                .field("to", to)
                .finish(),
        }
    }
}

impl fmt::Debug for PanelFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PanelFacts")
            .field("context", &self.context)
            .field("role", &self.role)
            .field("accounts", &self.accounts)
            .field("per_room", &self.per_room)
            .finish()
    }
}

impl fmt::Debug for ClosedPanel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClosedPanel")
            .field("facts", &self.facts)
            .field("group", &self.group)
            .field("index", &self.index)
            .finish()
    }
}

impl fmt::Debug for NodeView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Split {
                axis,
                children,
                weights,
            } => f
                .debug_struct("Split")
                .field("axis", axis)
                .field("children", children)
                .field("weights", weights)
                .finish(),
            Self::TabGroup {
                panels,
                active,
                collapsed,
            } => f
                .debug_struct("TabGroup")
                .field("panels", panels)
                .field("active", active)
                .field("collapsed", collapsed)
                .finish(),
        }
    }
}

impl fmt::Debug for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Stale => "Stale",
            Self::NotTabGroup => "NotTabGroup",
            Self::NotSplit => "NotSplit",
            Self::StartPanel => "StartPanel",
            Self::LastPanel => "LastPanel",
            Self::TooSmall => "TooSmall",
            Self::DepthLimit => "DepthLimit",
            Self::Alone => "Alone",
            Self::NoSplit => "NoSplit",
            Self::LastExpanded => "LastExpanded",
            Self::EmptyDock => "EmptyDock",
            Self::NoDock => "NoDock",
            Self::NotNavigation => "NotNavigation",
            Self::SelfTarget => "SelfTarget",
            Self::Cycle => "Cycle",
            Self::Incompatible => "Incompatible",
            Self::NothingClosed => "NothingClosed",
            Self::NothingToUndo => "NothingToUndo",
            Self::Exhausted => "Exhausted",
            Self::Full => "Full",
            Self::OutOfRange => "OutOfRange",
            Self::OtherRegion => "OtherRegion",
            Self::NotInPlace => "NotInPlace",
        })
    }
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Stale => "that panel or group is gone",
            Self::NotTabGroup => "that is not a group of tabs",
            Self::NotSplit => "that is not a split",
            Self::StartPanel => "the start screen cannot be moved or copied",
            Self::LastPanel => "only the start screen is open",
            Self::TooSmall => "the group is too small to split",
            Self::DepthLimit => "too many splits lie inside each other here",
            Self::Alone => "there is no other panel or group",
            Self::NoSplit => "the group is not in a split",
            Self::LastExpanded => "the last open group cannot be collapsed",
            Self::EmptyDock => "the dock is empty",
            Self::NoDock => "there is no dock here",
            Self::NotNavigation => "only the navigator and a timeline can do this",
            Self::SelfTarget => "the panel is in that group itself",
            Self::Cycle => "the panels would filter each other in a circle",
            Self::Incompatible => "the two do not go together",
            Self::NothingClosed => "no panel has been closed",
            Self::NothingToUndo => "there is nothing to undo",
            Self::Exhausted => "no more panels can be opened before a restart",
            Self::Full => "the layout holds no more panels",
            Self::OutOfRange => "there is no tab at that place",
            Self::OtherRegion => "the two groups are in different parts of the window",
            Self::NotInPlace => "nothing opens in place of the navigator or a timeline",
        })
    }
}

impl fmt::Debug for Layout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Layout")
            .field("focus", &self.focus())
            .field("zoomed", &self.zoomed())
            .field("panels", &self.panels())
            .field("links", &self.links())
            .finish_non_exhaustive()
    }
}

/// Writes a variant's name, for the plain enums of `appearance` and `dirs`.
macro_rules! debug_variants {
    ($ty:ty { $($variant:ident),+ $(,)? }) => {
        impl fmt::Debug for $ty {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(match self {
                    $(<$ty>::$variant => stringify!($variant),)+
                })
            }
        }
    };
}

debug_variants!(crate::appearance::AppearanceMode {
    System,
    Light,
    Dark
});
debug_variants!(crate::appearance::OsAppearance { Light, Dark });
debug_variants!(crate::appearance::ThemeMode { Light, Dark });
debug_variants!(crate::appearance::ContrastSetting {
    System,
    Normal,
    High
});
debug_variants!(crate::appearance::OsContrast {
    High,
    Normal,
    Unknown
});
debug_variants!(crate::appearance::LastInput { Key, Pointer });
debug_variants!(crate::appearance::RowMark {
    None,
    Wedge,
    Outline
});
debug_variants!(crate::appearance::ZoomStep { In, Out, Reset });

// Where a zoom is saved (ZW-1 to ZW-6): a percentage.
impl fmt::Debug for crate::appearance::ZoomWrite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::InProfile(zoom) => f.debug_tuple("InProfile").field(zoom).finish(),
            Self::InApplication(zoom) => f.debug_tuple("InApplication").field(zoom).finish(),
            Self::TakeAway => f.write_str("TakeAway"),
        }
    }
}

debug_variants!(crate::dirs::BuildKind {
    Development,
    Release
});
debug_variants!(crate::dirs::RootSource {
    PlatformDefaults,
    Flag,
    Environment
});
debug_variants!(crate::dirs::GateRefusal {
    ReleaseBuild,
    NoFlag,
    NoOverride,
    NoHarness,
    EmptyAllowlist,
    ForeignAccount,
});

impl fmt::Debug for crate::dirs::RootChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RootChoice")
            .field("source", &self.source)
            .field("portable_indicator", &self.portable_indicator)
            .finish()
    }
}

impl fmt::Debug for crate::dirs::AutomationPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AutomationPermit")
    }
}

debug_variants!(crate::dirs::Reveal {
    SnapshotText,
    LogField,
    Pixels,
    OsTree,
    StatusText,
});

impl fmt::Debug for crate::dirs::RevealPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RevealPermit")
    }
}

// What a `do` answers (AG-9 to AG-12): a kind, a flag and an answer, which
// hold no text.
debug_variants!(crate::action_answer::TextKind {
    Said,
    Refused,
    Failed
});

impl fmt::Debug for crate::action_answer::StatusMark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StatusMark")
            .field("kind", &self.kind)
            .field("earlier", &self.earlier)
            .finish()
    }
}

debug_variants!(crate::action_answer::DoAnswer {
    Dispatched,
    Refused,
    Failed
});

// The idle settle rule (IS-1 to IS-6): times, a counter and two revisions.
impl fmt::Debug for crate::settle::Observation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Observation")
            .field("at_ms", &self.at_ms)
            .field("busy", &self.busy)
            .field("revision", &self.revision)
            .field("data_revision", &self.data_revision)
            .finish()
    }
}

impl fmt::Debug for crate::settle::Settle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Settle").finish_non_exhaustive()
    }
}

debug_variants!(crate::storage::AceKind { Allow, Deny, Other });
debug_variants!(crate::storage::Trustee {
    CurrentUser,
    System,
    Administrators,
    Other
});
debug_variants!(crate::storage::KeyStorage {
    Keyring,
    Passphrase
});
debug_variants!(crate::storage::SecretStore {
    FixtureFile,
    OsKeyring,
    Passphrase
});
debug_variants!(crate::storage::PassphraseStart {
    AskExisting,
    AskNew,
    Refuse
});
debug_variants!(crate::storage::PassphraseRefusal { TooShort, NotAlike });
debug_variants!(crate::storage::StateKeyAction {
    UseExisting,
    CreateFresh,
    SetAsideRegistry,
    Refuse
});
debug_variants!(crate::storage::SessionPlace {
    Keyring,
    SealedFile
});

impl fmt::Debug for crate::storage::Ace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ace")
            .field("kind", &self.kind)
            .field("trustee", &self.trustee)
            .finish()
    }
}

impl fmt::Debug for crate::storage::SecretStoreChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretStoreChoice")
            .field("store", &self.store)
            .field("keyring_unavailable", &self.keyring_unavailable)
            .finish()
    }
}

// Account removal (ST-13 to ST-17). A ticket prints its account as the
// `acct-id`'s number, which names nothing on the wire.
debug_variants!(crate::storage::RemovalKind {
    Remove,
    ForgetLocally,
});
debug_variants!(crate::storage::RemovalStep {
    SignOut,
    ClosePanels,
    StopActor,
    DeleteSecrets,
    DeleteData,
    DeleteCache,
    DeleteSettings,
    DeleteEntry,
});
debug_variants!(crate::storage::RemovalRefusal {
    Busy,
    KeyLossUnconfirmed,
});

impl fmt::Debug for crate::storage::RemovalFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemovalFacts")
            .field("kind", &self.kind)
            .field("last_device", &self.last_device)
            .field("only_here", &self.only_here)
            .field("recovery_set_up", &self.recovery_set_up)
            .field("key_loss_confirmed", &self.key_loss_confirmed)
            .field("keep_settings", &self.keep_settings)
            .finish()
    }
}

impl fmt::Debug for crate::storage::RemovalTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemovalTicket")
            .field("acct", &self.acct())
            .field("step", &self.step())
            .finish()
    }
}

impl fmt::Debug for crate::storage::RemovalNext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Do(ticket) => f.debug_tuple("Do").field(ticket).finish(),
            Self::Finished => f.write_str("Finished"),
            Self::Failed(step) => f.debug_tuple("Failed").field(step).finish(),
            Self::NotRunning => f.write_str("NotRunning"),
        }
    }
}

impl fmt::Debug for crate::storage::Removals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Removals")
            .field("running", &self.running())
            .finish()
    }
}

impl fmt::Debug for crate::storage::ModeRefusals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModeRefusals")
            .field("group", &self.group)
            .field("world", &self.world)
            .finish()
    }
}

// Folders, moves of the keys and the old key file (ST-23 to ST-30): variants
// and flags, which name no folder and hold no key.
debug_variants!(crate::storage::OthersMay {
    Nothing,
    Read,
    Write
});
debug_variants!(crate::storage::FolderOwner {
    CurrentUser,
    System,
    Other
});
debug_variants!(crate::storage::FolderRefusal {
    AnotherOwner,
    OthersWrite
});
debug_variants!(crate::storage::KeyMove {
    ToPassphrase,
    ToKeyring
});
debug_variants!(crate::storage::Held {
    Absent,
    Same,
    Different
});
debug_variants!(crate::storage::KeyMoveRefusal {
    AlreadyThere,
    NoKeyring,
    AnothersKeys,
    FixtureStore
});
debug_variants!(crate::storage::OldFileStep {
    Nothing,
    PutBack,
    Delete
});

impl fmt::Debug for crate::storage::FolderAce {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FolderAce")
            .field("ace", &self.ace)
            .field("passes_on", &self.passes_on)
            .field("lets_write", &self.lets_write)
            .finish()
    }
}

impl fmt::Debug for crate::storage::FolderStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open => f.write_str("Open"),
            Self::Mend => f.write_str("Mend"),
            Self::OpenExposed => f.write_str("OpenExposed"),
            Self::OpenUnprotected => f.write_str("OpenUnprotected"),
            Self::Refuse(why) => f.debug_tuple("Refuse").field(why).finish(),
        }
    }
}

// The lock (LK-1 to LK-6): settings, causes and times.
debug_variants!(crate::lock::LockAnswer {
    Lock,
    NoPassphrase,
    Stay
});

impl fmt::Debug for crate::lock::LockSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LockSettings")
            .field("idle_minutes", &self.idle_minutes)
            .field("on_screen_lock", &self.on_screen_lock)
            .field("on_sleep", &self.on_sleep)
            .finish()
    }
}

impl fmt::Debug for crate::lock::LockCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asked => f.write_str("Asked"),
            Self::Idle { for_ms } => f.debug_struct("Idle").field("for_ms", for_ms).finish(),
            Self::ScreenLocked => f.write_str("ScreenLocked"),
            Self::Sleeping => f.write_str("Sleeping"),
        }
    }
}

// Log files (LE-1 to LE-10): kinds, lengths and numbers of frames, never what
// a frame holds. A reader and a ticket keep their fields to themselves.
debug_variants!(crate::log_file::LogEnd {
    Closed,
    NotClosed,
    CutShort
});
debug_variants!(crate::log_file::FrameRefusal {
    AfterTheLast,
    Kind,
    Number,
    Length
});
debug_variants!(crate::log_file::LogFileStep {
    Write,
    Begin,
    Hold,
    Close,
    Nothing
});
debug_variants!(crate::log_file::LogFileKind {
    Plain,
    Known,
    Unknown
});

impl fmt::Debug for crate::log_file::FrameHead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FrameHead")
            .field("kind", &self.kind)
            .field("len", &self.len)
            .field("seq", &self.seq)
            .finish()
    }
}

impl fmt::Debug for crate::log_file::LogReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LogReader").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::log_file::FrameTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FrameTicket")
            .field("bytes", &self.bytes())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::log_file::FrameStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Take(ticket) => f.debug_tuple("Take").field(ticket).finish(),
            Self::End(end) => f.debug_tuple("End").field(end).finish(),
            Self::Refuse(why) => f.debug_tuple("Refuse").field(why).finish(),
        }
    }
}

debug_variants!(crate::logs::FilterSource {
    Flag,
    Environment,
    Setting
});

// A step's index is a place in a list, not an identifier.
impl fmt::Debug for crate::navigator::Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Next => f.write_str("Next"),
            Self::Prev => f.write_str("Prev"),
            Self::First => f.write_str("First"),
            Self::Last => f.write_str("Last"),
            Self::To(index) => f.debug_tuple("To").field(index).finish(),
        }
    }
}

// A member's name is a user's text: its length is printed, never the name.
impl fmt::Debug for crate::members::MemberSeen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemberSeen")
            .field("creator", &self.creator)
            .field("power", &self.power)
            .field("name_len", &self.name.len())
            .finish()
    }
}

// Module-side aggregation (CE-1 to CE-13). Rooms, users, event types and
// reaction keys are the shell's interned keys, and who edited or reacted
// is still not written: the facts the rules read are printed, and counts.
// An event's ID names an event, so its length is printed, never its bytes.
impl fmt::Debug for crate::custom_event::Stamp<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stamp")
            .field("pending", &self.pending)
            .field("ts", &self.ts)
            .field("id_len", &self.id.len())
            .finish()
    }
}

impl fmt::Debug for crate::custom_event::Parent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Parent")
            .field("state", &self.state)
            .field("replaces", &self.replaces)
            .field("annotates", &self.annotates)
            .field("encrypted", &self.encrypted)
            .field("redacted", &self.redacted)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::custom_event::EditSeen<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EditSeen")
            .field("stamp", &self.stamp)
            .field("state", &self.state)
            .field("new_content", &self.new_content)
            .field("encrypted", &self.encrypted)
            .field("redacted", &self.redacted)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::custom_event::ReactionSeen<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReactionSeen")
            .field("stamp", &self.stamp)
            .field("redacted", &self.redacted)
            .field("ignored", &self.ignored)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::custom_event::ReactionGroup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReactionGroup")
            .field("senders", &self.senders.len())
            .field("mine", &self.mine.is_some())
            .finish_non_exhaustive()
    }
}

// The keymap's conflict findings (KT-12 to KT-18): layers, kinds and places
// in the keymap, and the shell's numbers for actions.
debug_variants!(crate::keys::Layer {
    Components,
    Defaults,
    Module,
    User,
});
debug_variants!(crate::keys::Owner { Shipped, User });
debug_variants!(crate::keys::System {
    Windows,
    MacOs,
    Linux,
});

// A key binding's condition (KW-1 to KW-6): the systems it names, and the
// places of its other leaves, whose text the shell keeps.
impl fmt::Debug for crate::keys::When {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Os { system, is } => f
                .debug_struct("Os")
                .field("system", system)
                .field("is", is)
                .finish(),
            Self::Atom(at) => f.debug_tuple("Atom").field(at).finish(),
            Self::Not(inner) => f.debug_tuple("Not").field(inner).finish(),
            Self::And(left, right) => f.debug_tuple("And").field(left).field(right).finish(),
            Self::Or(left, right) => f.debug_tuple("Or").field(left).field(right).finish(),
            Self::Under(parent, child) => {
                f.debug_tuple("Under").field(parent).field(child).finish()
            }
        }
    }
}

impl fmt::Debug for crate::keys::Settled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Always => f.write_str("Always"),
            Self::Never => f.write_str("Never"),
            Self::When(when) => f.debug_tuple("When").field(when).finish(),
            Self::BesideArrow => f.write_str("BesideArrow"),
        }
    }
}

// A chord of a keymap (KT-20 to KT-22): modifiers and a key's name, which
// are the keymap's own and name nothing of an account.
impl fmt::Debug for crate::keys::ChordKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Space => f.write_str("Space"),
            Self::Tab => f.write_str("Tab"),
            Self::Escape => f.write_str("Escape"),
            Self::Delete => f.write_str("Delete"),
            Self::Up => f.write_str("Up"),
            Self::Down => f.write_str("Down"),
            Self::F(number) => f.debug_tuple("F").field(number).finish(),
            Self::Char(key) => f.debug_tuple("Char").field(key).finish(),
            Self::Other => f.write_str("Other"),
        }
    }
}

impl fmt::Debug for crate::keys::Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Chord")
            .field("control", &self.control)
            .field("alt", &self.alt)
            .field("shift", &self.shift)
            .field("platform", &self.platform)
            .field("function", &self.function)
            .field("key", &self.key)
            .finish()
    }
}

// Key badges (KB-1 to KB-9): modifiers and digits, which are the keyboard's
// own and name nothing of an account.
impl fmt::Debug for crate::keys::HeldModifiers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeldModifiers")
            .field("control", &self.control)
            .field("alt", &self.alt)
            .field("shift", &self.shift)
            .field("platform", &self.platform)
            .field("function", &self.function)
            .finish()
    }
}

impl fmt::Debug for crate::keys::KeyBadge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyBadge")
            .field("binding", &self.binding)
            .field("bright", &self.bright)
            .field("digit", &self.digit)
            .finish()
    }
}
debug_variants!(crate::keys::BadgeState {
    Idle,
    Waiting,
    Shown,
    Spent,
});

impl fmt::Debug for crate::keys::BadgeEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Modifiers(held) => f.debug_tuple("Modifiers").field(held).finish(),
            Self::KeyPressed => f.write_str("KeyPressed"),
            Self::MousePressed => f.write_str("MousePressed"),
            Self::DelayOver => f.write_str("DelayOver"),
            Self::WindowInactive => f.write_str("WindowInactive"),
        }
    }
}

impl fmt::Debug for crate::keys::BadgeStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BadgeStep")
            .field("state", &self.state)
            .field("start_delay", &self.start_delay)
            .finish()
    }
}
debug_variants!(crate::keys::Severity {
    Info,
    Warning,
    Error,
});
debug_variants!(crate::keys::FindingKind {
    Clash,
    Override,
    Ambiguous,
    PrintableInText,
    SequenceInText,
    UnknownAction,
    Deprecated,
    Reserved,
    Unhandled,
});

impl fmt::Debug for crate::keys::BindingSeen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BindingSeen")
            .field("layer", &self.layer)
            .field("action", &self.action)
            .field("disables", &self.disables)
            .finish()
    }
}

impl fmt::Debug for crate::keys::Match {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Match")
            .field("binding", &self.binding)
            .field("depth", &self.depth)
            .field("handled", &self.handled)
            .finish()
    }
}

impl fmt::Debug for crate::keys::Probe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Probe")
            .field("in_text", &self.in_text)
            .field("printable_first", &self.printable_first)
            .field("strokes", &self.strokes)
            .field("matched", &self.matched)
            .field("pending", &self.pending)
            .field("longer", &self.longer)
            .field("complete", &self.complete)
            .field("extending", &self.extending)
            .finish()
    }
}

impl fmt::Debug for crate::keys::Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Finding")
            .field("kind", &self.kind)
            .field("owner", &self.owner)
            .field("probe", &self.probe)
            .field("binding", &self.binding)
            .field("other", &self.other)
            .finish()
    }
}

impl fmt::Debug for crate::keys::Site {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Site").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::keys::EntryLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Action(a) => f.debug_tuple("Action").field(a).finish(),
            Self::Group(g) => f.debug_tuple("Group").field(g).finish(),
            Self::Unnamed => f.write_str("Unnamed"),
        }
    }
}

impl fmt::Debug for crate::keys::WhichKeyEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WhichKeyEntry")
            .field("next", &self.next)
            .field("label", &self.label)
            .field("bindings", &self.bindings)
            .finish()
    }
}

impl fmt::Debug for crate::layout::OpenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Target => f.write_str("Target"),
            Self::Preview => f.write_str("Preview"),
            Self::Beside(axis, side) => f.debug_tuple("Beside").field(axis).field(side).finish(),
            Self::Thread => f.write_str("Thread"),
        }
    }
}

impl fmt::Debug for crate::layout::SidePlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Beside => "Beside",
            Self::OwnGroup => "OwnGroup",
        })
    }
}

impl fmt::Debug for crate::layout::Settled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Left => "Left",
            Self::Held => "Held",
            Self::Closed => "Closed",
        })
    }
}

impl fmt::Debug for crate::layout::OpenTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Group(group) => f.debug_tuple("Group").field(group).finish(),
            Self::RightOf(group) => f.debug_tuple("RightOf").field(group).finish(),
        }
    }
}

impl fmt::Debug for crate::layout::OpenPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Focus(panel) => f.debug_tuple("Focus").field(panel).finish(),
            Self::Reveal(panel) => f.debug_tuple("Reveal").field(panel).finish(),
            Self::Replace(panel) => f.debug_tuple("Replace").field(panel).finish(),
            Self::Tab(group) => f.debug_tuple("Tab").field(group).finish(),
            Self::TabAt(group, index) => f.debug_tuple("TabAt").field(group).field(index).finish(),
            Self::Beside(group, axis, side) => f
                .debug_tuple("Beside")
                .field(group)
                .field(axis)
                .field(side)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::layout::FilterPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unsupported => "Unsupported",
            Self::ByAccount => "ByAccount",
            Self::Supported => "Supported",
        })
    }
}

impl fmt::Debug for crate::layout::DockExtent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DockExtent")
            .field("size", &self.size)
            .field("overlay", &self.overlay)
            .finish()
    }
}

impl fmt::Debug for crate::layout::DockExtents {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DockExtents")
            .field("left", &self.left)
            .field("right", &self.right)
            .field("bottom", &self.bottom)
            .finish()
    }
}

impl fmt::Debug for crate::layout::DockPress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Refuse => "Refuse",
            Self::Hide => "Hide",
            Self::Leave => "Leave",
            Self::Show => "Show",
            Self::Focus => "Focus",
        })
    }
}

impl fmt::Debug for crate::layout::Area {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Area")
            .field("x0", &self.x0)
            .field("y0", &self.y0)
            .field("x1", &self.x1)
            .field("y1", &self.y1)
            .finish()
    }
}

impl fmt::Debug for crate::layout::GroupRect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GroupRect")
            .field("group", &self.group)
            .field("rect", &self.rect)
            .finish()
    }
}

impl fmt::Debug for crate::layout::LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::BadIndex => "BadIndex",
            Self::NotWellFormed => "NotWellFormed",
            Self::Exhausted => "Exhausted",
        })
    }
}

impl fmt::Debug for crate::layout::PanelRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PanelRef")
            .field("region", &self.region)
            .field("index", &self.index)
            .finish()
    }
}

impl fmt::Debug for crate::layout::NodeRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NodeRef")
            .field("region", &self.region)
            .field("index", &self.index)
            .finish()
    }
}

impl fmt::Debug for crate::layout::NodeDesc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Split {
                parent,
                depth,
                axis,
                children,
                weights,
            } => f
                .debug_struct("Split")
                .field("parent", parent)
                .field("depth", depth)
                .field("axis", axis)
                .field("children", children)
                .field("weights", weights)
                .finish(),
            Self::Tabs {
                parent,
                depth,
                panels,
                active,
                collapsed,
            } => f
                .debug_struct("Tabs")
                .field("parent", parent)
                .field("depth", depth)
                .field("panels", panels)
                .field("active", active)
                .field("collapsed", collapsed)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::layout::PanelDesc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PanelDesc")
            .field("facts", &self.facts)
            .field("group", &self.group)
            .field("thread_of", &self.thread_of)
            .field("preview_of", &self.preview_of)
            .finish()
    }
}

impl fmt::Debug for crate::layout::RegionDesc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegionDesc")
            .field("nodes", &self.nodes)
            .field("root", &self.root)
            .field("panels", &self.panels)
            .field("size", &self.size)
            .field("visibility", &self.visibility)
            .finish()
    }
}

impl fmt::Debug for crate::layout::LinkDesc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Target { from, to } => f
                .debug_struct("Target")
                .field("from", from)
                .field("to", to)
                .finish(),
            Self::Filter { from, to } => f
                .debug_struct("Filter")
                .field("from", from)
                .field("to", to)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::layout::LayoutDesc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LayoutDesc")
            .field("centre", &self.centre)
            .field("left", &self.left)
            .field("right", &self.right)
            .field("bottom", &self.bottom)
            .field("links", &self.links)
            .field("focus", &self.focus)
            .field("mru", &self.mru)
            .finish()
    }
}

impl fmt::Debug for crate::layout::SessionCase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::AsWritten => "AsWritten",
            Self::Merged => "Merged",
            Self::Plain => "Plain",
            Self::Fallback => "Fallback",
            Self::Start => "Start",
        })
    }
}

impl fmt::Debug for crate::layout::SessionReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionReport")
            .field("case", &self.case)
            .field("rejected", &self.rejected)
            .field("dropped_links", &self.dropped_links)
            .field("dropped_history", &self.dropped_history)
            .field("focus_dropped", &self.focus_dropped)
            .field("cleared_marks", &self.cleared_marks)
            .field("dropped", &self.dropped)
            .finish()
    }
}

debug_variants!(crate::egress::NetworkPolicy {
    Tor,
    TorExternal,
    Proxy,
    Direct
});
debug_variants!(crate::egress::OsFetch {
    Browser,
    Revocation
});

impl fmt::Debug for crate::egress::Destination {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Homeserver => f.write_str("Homeserver"),
            Self::OtherHomeserver => f.write_str("OtherHomeserver"),
            Self::ThirdParty => f.write_str("ThirdParty"),
            Self::OperatingSystem(fetch) => f.debug_tuple("OperatingSystem").field(fetch).finish(),
        }
    }
}
debug_variants!(crate::egress::Transport { Tcp, Udp });
debug_variants!(crate::egress::Stage {
    Onboarding,
    Account
});
debug_variants!(crate::egress::Slot {
    Account,
    Throwaway,
    PerDestination
});

impl fmt::Debug for crate::egress::Route {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Direct => f.write_str("Direct"),
            Self::UserProxy => f.write_str("UserProxy"),
            Self::Tor(slot) => f.debug_tuple("Tor").field(slot).finish(),
        }
    }
}

debug_variants!(crate::egress::AddressFamily { Ipv4, Any });

impl fmt::Debug for crate::egress::EgressSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EgressSettings")
            .field("third_party_on", &self.third_party_on)
            .field("require_tor", &self.require_tor)
            .field("ipv4_only", &self.ipv4_only)
            .finish()
    }
}

impl fmt::Debug for crate::egress::Denial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Denial")
            .field("tor_udp", &self.tor_udp)
            .field("third_party_off", &self.third_party_off)
            .field("no_user_action", &self.no_user_action)
            .field("proxy_udp", &self.proxy_udp)
            .field("require_tor", &self.require_tor)
            .field("tor_operating_system", &self.tor_operating_system)
            .field("proxy_revocation", &self.proxy_revocation)
            .field("ipv4_only_revocation", &self.ipv4_only_revocation)
            .field("direct_udp", &self.direct_udp)
            .field("onboarding_destination", &self.onboarding_destination)
            .field("onboarding_udp", &self.onboarding_udp)
            .finish()
    }
}

impl fmt::Debug for crate::egress::PermitFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PermitFacts")
            .field("policy", &self.policy)
            .field("dest", &self.dest)
            .field("transport", &self.transport)
            .field("stage", &self.stage)
            .field("route", &self.route)
            .field("bypasses_proxy", &self.bypasses_proxy)
            .field("family", &self.family)
            .finish()
    }
}

impl fmt::Debug for crate::egress::EgressPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("EgressPermit").field(&self.facts()).finish()
    }
}

// A link's scheme comes from a message, so it is not written: `LinkFacts`
// prints the scheme's length and its two flags, and its model nothing (D30).
impl fmt::Debug for crate::egress::LinkFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinkFacts")
            .field("scheme_len", &self.scheme.len())
            .field("matrix", &self.matrix)
            .field("unc_path", &self.unc_path)
            .finish()
    }
}

impl fmt::Debug for crate::egress::LinkModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinkModel").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::egress::LinkAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OpenInApp => f.write_str("OpenInApp"),
            Self::Confirm { bypasses_proxy } => f
                .debug_struct("Confirm")
                .field("bypasses_proxy", bypasses_proxy)
                .finish(),
            Self::CopyOnly => f.write_str("CopyOnly"),
            Self::Refuse => f.write_str("Refuse"),
        }
    }
}

// What a Matrix link opens (LA-8 to LA-12): interned rooms and flags.
impl fmt::Debug for crate::egress::LinkShows {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Person => "Person",
            Self::Room => "Room",
        })
    }
}

impl fmt::Debug for crate::egress::HeldRoom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeldRoom")
            .field("room", &self.room)
            .field("joined", &self.joined)
            .finish()
    }
}

impl fmt::Debug for crate::egress::LinkOpens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Room { room, event } => f
                .debug_struct("Room")
                .field("room", room)
                .field("event", event)
                .finish(),
            Self::AskJoin => f.write_str("AskJoin"),
            Self::AskChat => f.write_str("AskChat"),
            Self::Join => f.write_str("Join"),
            Self::Chat => f.write_str("Chat"),
        }
    }
}

impl fmt::Debug for crate::egress::PanelPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Known {
                policy,
                require_tor,
            } => f
                .debug_struct("Known")
                .field("policy", policy)
                .field("require_tor", require_tor)
                .finish(),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

// A slot's host is a destination a user's request named, so only its
// length is written (D30).
impl fmt::Debug for crate::egress::HeldSlot<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeldSlot")
            .field("id", &self.id)
            .field("acct", &self.acct)
            .field("host_len", &self.host.len())
            .finish()
    }
}

impl fmt::Debug for crate::egress::SlotChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotIsolated => f.write_str("NotIsolated"),
            Self::NoHost => f.write_str("NoHost"),
            Self::Reuse(id) => f.debug_tuple("Reuse").field(id).finish(),
            Self::Open => f.write_str("Open"),
        }
    }
}

// The scheme and the transport are text a server sent, so only their
// lengths are written (D30).
impl fmt::Debug for crate::egress::IceUri<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IceUri")
            .field("scheme_len", &self.scheme.len())
            .field("transport_len", &self.transport.map(<[u8]>::len))
            .finish()
    }
}

debug_variants!(crate::egress::MediaKind { Media, Avatar });
debug_variants!(crate::egress::LinkLookUp {
    Never,
    Unencrypted,
    Always
});

impl fmt::Debug for crate::egress::MediaItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MediaItem")
            .field("autoload", &self.autoload)
            .field("previews", &self.previews)
            .field("invite_avatars", &self.invite_avatars)
            .field("join_rule", &self.join_rule)
            .field("membership", &self.membership)
            .field("kind", &self.kind)
            .field("own_server", &self.own_server)
            .field("other_servers", &self.other_servers)
            .field("clicked", &self.clicked)
            .finish()
    }
}

// An image's preview (PI-1 to PI-10): kinds and declared sizes, which name
// nothing.
debug_variants!(crate::egress::PreviewFile {
    ServerThumbnail,
    SenderThumbnail,
    Image,
    Drawing
});
debug_variants!(crate::egress::PreviewOver {
    NeedsClick,
    TooLarge
});

impl fmt::Debug for crate::egress::SenderThumbnail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Absent => f.write_str("Absent"),
            Self::Plain => f.write_str("Plain"),
            Self::Encrypted { size } => f.debug_struct("Encrypted").field("size", size).finish(),
        }
    }
}

impl fmt::Debug for crate::egress::PreviewImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreviewImage")
            .field("pending", &self.pending)
            .field("encrypted", &self.encrypted)
            .field("drawing", &self.drawing)
            .field("thumbnail", &self.thumbnail)
            .field("size", &self.size)
            .field("clicked", &self.clicked)
            .finish()
    }
}

impl fmt::Debug for crate::egress::PreviewFetch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fetch(file) => f.debug_tuple("Fetch").field(file).finish(),
            Self::Stored => f.write_str("Stored"),
            Self::NeedsClick => f.write_str("NeedsClick"),
            Self::TooLarge => f.write_str("TooLarge"),
        }
    }
}

// What opening a message does and the viewer's zoom (RF-7 to RF-11): a kind
// and a scale, which name nothing.
debug_variants!(crate::received::MessageFile {
    None,
    Image,
    Text,
    Video,
    Sound,
    Other
});
debug_variants!(crate::playing::claim::PlayClaim {
    Nothing,
    Video,
    Sound
});
debug_variants!(crate::received::Opens {
    Viewer,
    Play,
    Save,
    Link,
    Nothing
});

impl fmt::Debug for crate::received::ViewZoom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fit => f.write_str("Fit"),
            Self::Scale(scale) => f.debug_tuple("Scale").field(scale).finish(),
        }
    }
}

// An image opened in the viewer (RF-1 to RF-5): a size, which names nothing.
debug_variants!(crate::received::WholeFetch {
    Stored,
    Fetch,
    TooLarge
});

impl fmt::Debug for crate::received::ReceivedImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReceivedImage")
            .field("pending", &self.pending)
            .field("size", &self.size)
            .finish()
    }
}

// A URL's scheme and host are a homeserver's or a proxy's, so neither is
// written: these two impls name the type and nothing else (D30).
impl fmt::Debug for crate::network::UrlParts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UrlParts").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::network::UrlModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UrlModel").finish_non_exhaustive()
    }
}

debug_variants!(crate::network::Environment {
    Plain,
    Tails,
    Whonix
});
impl fmt::Debug for crate::network::EnvFindings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnvFindings")
            .field("whonix_workstation_file", &self.whonix_workstation_file)
            .field("whonix_marker_file", &self.whonix_marker_file)
            .field("tails_version_file", &self.tails_version_file)
            .field("tor_socks_vars", &self.tor_socks_vars)
            .finish()
    }
}

impl fmt::Debug for crate::network::PolicySet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PolicySet")
            .field("tor", &self.tor)
            .field("tor_external", &self.tor_external)
            .field("proxy", &self.proxy)
            .field("direct", &self.direct)
            .finish()
    }
}

impl fmt::Debug for crate::network::PolicyRefusals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PolicyRefusals")
            .field("homeserver_scheme", &self.homeserver_scheme)
            .field("not_on_harness", &self.not_on_harness)
            .field("onion_needs_tor", &self.onion_needs_tor)
            .field("proxy_missing", &self.proxy_missing)
            .field("proxy_scheme", &self.proxy_scheme)
            .field("require_tor", &self.require_tor)
            .field("tor_over_tor", &self.tor_over_tor)
            .field("proxy_port", &self.proxy_port)
            .field("onion_trailing_dot", &self.onion_trailing_dot)
            .finish()
    }
}

impl fmt::Debug for crate::network::PolicyAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PolicyAnswer")
            .field("homeserver_accepted", &self.homeserver_accepted)
            .field("allowed", &self.allowed)
            .field("may_start", &self.may_start)
            .field("preselection", &self.preselection)
            .field("refusals", &self.refusals)
            .finish()
    }
}

// The Tor helper's supervisor: times, exit codes, a loopback port and
// counters, none of them an identifier.
debug_variants!(crate::network::Phase {
    Starting,
    Listening,
    Ready,
    GaveUp
});

impl fmt::Debug for crate::network::ExitRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExitRecord")
            .field("at_secs", &self.at_secs)
            .field("code", &self.code)
            .field("first_ready_secs", &self.first_ready_secs)
            .finish()
    }
}

impl fmt::Debug for crate::network::HelperEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exited { code, at_secs } => f
                .debug_struct("Exited")
                .field("code", code)
                .field("at_secs", at_secs)
                .finish(),
            Self::SpawnFailed { at_secs } => f
                .debug_struct("SpawnFailed")
                .field("at_secs", at_secs)
                .finish(),
            Self::Listening { port } => f.debug_struct("Listening").field("port", port).finish(),
            Self::Bootstrap { ready, at_secs } => f
                .debug_struct("Bootstrap")
                .field("ready", ready)
                .field("at_secs", at_secs)
                .finish(),
            Self::UserRestart => f.write_str("UserRestart"),
        }
    }
}

impl fmt::Debug for crate::network::Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CloseGates => f.write_str("CloseGates"),
            Self::Spawn {
                after_secs,
                port_hint,
            } => f
                .debug_struct("Spawn")
                .field("after_secs", after_secs)
                .field("port_hint", port_hint)
                .finish(),
            Self::Resend => f.write_str("Resend"),
            Self::RebuildClients => f.write_str("RebuildClients"),
            Self::OpenGates => f.write_str("OpenGates"),
            Self::GiveUp { maybe_outdated } => f
                .debug_struct("GiveUp")
                .field("maybe_outdated", maybe_outdated)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::network::SupervisorState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SupervisorState")
            .field("phase", &self.phase())
            .field("kept_exits", &self.kept_exits())
            .field("restarts", &self.restarts())
            .field("port", &self.port())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::network::GateOpening {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GateOpening").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::network::SupervisorModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SupervisorModel").finish_non_exhaustive()
    }
}

// The identifier types of `ids` and the redactor's `Found` and `KnownServers`
// hold Matrix identifiers and server names. Their `Debug` writes a length or
// a count, never the text.
debug_variants!(crate::ids::IdError {
    Sigil,
    TooLong,
    Empty,
    Nul,
    NoServerName,
    ServerName,
    MediaId,
});

impl fmt::Display for crate::ids::IdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Sigil => "the text does not start as this kind of identifier does",
            Self::TooLong => "the identifier is longer than 255 bytes",
            Self::Empty => "nothing follows the sigil",
            Self::Nul => "the identifier holds a NUL",
            Self::NoServerName => "the identifier has no server name",
            Self::ServerName => "the server name is not valid",
            Self::MediaId => "the media ID is empty or has a byte it may not have",
        })
    }
}

/// Writes an identifier's type and its length in bytes, never its text.
macro_rules! debug_length {
    ($ty:ty, $name:literal) => {
        impl fmt::Debug for $ty {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct($name)
                    .field("len", &self.as_str().len())
                    .finish_non_exhaustive()
            }
        }
    };
}

debug_length!(crate::ids::ServerName, "ServerName");
debug_length!(crate::ids::UserId, "UserId");
debug_length!(crate::ids::RoomAlias, "RoomAlias");
debug_length!(crate::ids::RoomId, "RoomId");
debug_length!(crate::ids::EventId, "EventId");
debug_length!(crate::ids::MxcUri, "MxcUri");

// Hint mode. A target's identifier is the shell's own number and a label is
// letters of the hint alphabet, so neither names anything of an account.
debug_variants!(crate::keys::HintError { Alphabet });

impl fmt::Debug for crate::keys::HintTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HintTarget")
            .field("id", &self.id)
            .field("left", &self.left)
            .field("top", &self.top)
            .field("bottom", &self.bottom)
            .finish()
    }
}

impl fmt::Debug for crate::keys::HintLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HintLabel")
            .field("target", &self.target)
            .field("source", &self.source)
            .field("label", &self.label)
            .finish()
    }
}

impl fmt::Debug for crate::keys::HintKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Letter(letter) => f.debug_tuple("Letter").field(letter).finish(),
            Self::Backspace => f.write_str("Backspace"),
            Self::Escape => f.write_str("Escape"),
        }
    }
}

impl fmt::Debug for crate::keys::HintState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Narrowed { typed, remaining } => f
                .debug_struct("Narrowed")
                .field("typed", typed)
                .field("remaining", remaining)
                .finish(),
            Self::Completed { target } => {
                f.debug_struct("Completed").field("target", target).finish()
            }
            Self::Cancelled => f.write_str("Cancelled"),
        }
    }
}

// The schedules of `timing`. A seed is random bits and names nothing, but a
// log has no use for it, so `Draw` writes its account alone.
impl fmt::Debug for crate::timing::Draw {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Draw")
            .field("account", &self.account)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::timing::Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Step")
            .field("account", &self.account)
            .field("wait", &self.wait)
            .finish()
    }
}

impl fmt::Debug for crate::timing::GapBounds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GapBounds")
            .field("min", &self.min)
            .field("max", &self.max)
            .finish()
    }
}

impl fmt::Debug for crate::timing::Turn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Turn")
            .field("account", &self.account)
            .field("at", &self.at)
            .finish()
    }
}

impl fmt::Debug for crate::timing::TurnQueue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TurnQueue").finish_non_exhaustive()
    }
}

// A Matrix link names a user, a room or an event. Its `Debug` writes what
// kind of thing it names and lengths, never an identifier or a server name.
debug_variants!(crate::ids::UriKind {
    User,
    RoomAlias,
    RoomId
});
debug_variants!(crate::ids::UriAction { Join, Chat });
debug_variants!(crate::ids::UriError {
    Scheme,
    Path,
    Identifier,
    Via
});

impl fmt::Display for crate::ids::UriError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Scheme => "the text does not start as a Matrix link does",
            Self::Path => "the link does not name a user, a room or an event in a room",
            Self::Identifier => "an identifier in the link is not valid",
            Self::Via => "a routing server in the link is not a server name",
        })
    }
}

impl fmt::Debug for crate::ids::MatrixUri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MatrixUri")
            .field("kind", &self.kind())
            .field("id_len", &self.id().len())
            .field("event_len", &self.event().map(<[u8]>::len))
            .field("action", &self.action())
            .field("via", &self.via().len())
            .finish()
    }
}

impl fmt::Debug for crate::ids::UriModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UriModel").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::ids::QueryModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QueryModel").finish_non_exhaustive()
    }
}

debug_variants!(crate::redact::Kind {
    User,
    Room,
    Alias,
    Event,
    Mxc,
    Secret,
    Server,
});

impl fmt::Display for crate::redact::Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::User => "user",
            Self::Room => "room",
            Self::Alias => "alias",
            Self::Event => "event",
            Self::Mxc => "mxc",
            Self::Secret => "secret",
            Self::Server => "server",
        })
    }
}

impl fmt::Debug for crate::redact::SpanModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // A span of the specification: its offsets are ghost integers.
        f.debug_struct("SpanModel")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

debug_variants!(crate::redact::TagError { Length, Byte });

impl fmt::Display for crate::redact::TagError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Length => "a tag is 4 to 16 bytes long",
            Self::Byte => "a tag holds only the bytes 0-9 and a-f",
        })
    }
}

impl fmt::Debug for crate::redact::Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // A tag is a keyed hash in `0-9 a-f`, not an identifier.
        f.debug_tuple("Tag")
            .field(&core::str::from_utf8(self.as_bytes()).unwrap_or_default())
            .finish()
    }
}

impl fmt::Debug for crate::redact::KnownServers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KnownServers")
            .field("names", &self.count())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::redact::Found {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Found")
            .field("spans", &self.span_count())
            .finish_non_exhaustive()
    }
}

// The settings resolver. A setting value, a profile name and a room ID may
// hold text the user wrote or that names a room, so `Value`, `Layer`,
// `ProfileDecl` and the space-graph types print a shape, a length or a count
// and never the text (D30).
debug_variants!(crate::settings::Scope {
    Default,
    Application,
    Profile,
    Account,
    Space,
    Room,
    Session,
    Policy,
});
debug_variants!(crate::settings::MergeKind {
    Replace,
    DeepMerge,
    Union,
    TightenOnly
});
debug_variants!(crate::settings::Source {
    BuiltIn,
    File,
    Sync,
    CommandLine,
    Session,
    MachinePolicy,
    Derived,
});
debug_variants!(crate::settings::JoinRule {
    Public,
    Invite,
    Knock,
    Restricted,
    KnockRestricted,
    Other,
});
debug_variants!(crate::settings::Membership {
    Join,
    Invite,
    Other
});
debug_variants!(crate::settings::Ignored {
    MaxScope,
    BlockContent,
    OnHomeserver,
    SessionFlag,
    Restricted,
    NonEmptyScope,
});
debug_variants!(crate::settings::StartKind { Room, Space });
debug_variants!(crate::settings::Hop {
    Own,
    Pin,
    Canonical
});
debug_variants!(crate::settings::StepKind {
    Meet,
    Set,
    Deep,
    Union
});
debug_variants!(crate::settings::Trust { Trusted, Untrusted });
debug_variants!(crate::settings::StackError {
    DuplicateLayer,
    RepeatedKey,
    PolicyBlock,
    ChainMismatch,
    PinMismatch,
    StrayDepth,
    StrayPolicy,
});
debug_variants!(crate::settings::EditError { NoSuchLayer });
debug_variants!(crate::settings::ProfileCut {
    DefaultExtends,
    Repeated,
    Missing,
    TooLong,
});
debug_variants!(crate::settings::ProfilePick {
    CommandLine,
    Saved,
    DefaultSetting,
    BuiltIn,
});
debug_variants!(crate::settings::SyncMode {
    Never,
    OptIn,
    Default
});
debug_variants!(crate::settings::MediaPreviews { Off, Private, On });

/// The text of a setting is what a homeserver sent, so its length alone is
/// printed.
impl fmt::Debug for crate::settings::RawSetting<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unset => f.write_str("Unset"),
            Self::Text(text) => f.debug_tuple("Text").field(&text.len()).finish(),
            Self::NotText => f.write_str("NotText"),
            Self::Unread => f.write_str("Unread"),
        }
    }
}
debug_variants!(crate::settings::InviteAvatars { Off, On });
debug_variants!(crate::settings::Autoload { Never, Joined, All });

impl fmt::Display for crate::settings::StackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::DuplicateLayer => "two layers share scope, chain position, condition and source",
            Self::RepeatedKey => "a layer defines a key twice",
            Self::PolicyBlock => "a policy layer holds a condition block",
            Self::ChainMismatch => "a space or room layer does not belong to the space chain",
            Self::PinMismatch => "the space chain names a pin the layers do not hold",
            Self::StrayDepth => "a layer has a depth its scope does not use",
            Self::StrayPolicy => "a policy layer comes from a source that is no policy",
        })
    }
}

impl fmt::Display for crate::settings::EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoSuchLayer => "the stack holds no layer with that key",
        })
    }
}

impl fmt::Debug for crate::settings::Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The shape and never the content: a value may hold text the user
        // wrote.
        match self {
            Self::Bool(_) => f.write_str("Bool"),
            Self::Int(_) => f.write_str("Int"),
            Self::Enum(_) => f.write_str("Enum"),
            Self::Str(text) => f.debug_struct("Str").field("len", &text.len()).finish(),
            Self::List(items) => f.debug_struct("List").field("len", &items.len()).finish(),
            Self::Map(entries) => f.debug_struct("Map").field("len", &entries.len()).finish(),
        }
    }
}

impl fmt::Debug for crate::settings::SafeOrder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(safe) => f.debug_tuple("Bool").field(safe).finish(),
            Self::Enum => f.write_str("Enum"),
            Self::Lower => f.write_str("Lower"),
            Self::Higher => f.write_str("Higher"),
            Self::Subset => f.write_str("Subset"),
            Self::Superset => f.write_str("Superset"),
        }
    }
}

impl fmt::Debug for crate::settings::CondSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CondSet")
            .field("dm", &self.dm)
            .field("encrypted", &self.encrypted)
            .field("favourite", &self.favourite)
            .field("invite", &self.invite)
            .field("low_priority", &self.low_priority)
            .field("linux", &self.linux)
            .field("macos", &self.macos)
            .field("windows", &self.windows)
            .field("public", &self.public)
            .field("thread", &self.thread)
            .finish()
    }
}

impl fmt::Debug for crate::settings::Facts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Facts")
            .field("direct", &self.direct)
            .field("encrypted", &self.encrypted)
            .field("join_rule", &self.join_rule)
            .field("membership", &self.membership)
            .field("low_priority", &self.low_priority)
            .field("favourite", &self.favourite)
            .field("thread", &self.thread)
            .field("os", &self.os)
            .finish()
    }
}

impl fmt::Debug for crate::settings::LayerKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LayerKey")
            .field("scope", &self.scope)
            .field("depth", &self.depth)
            .field("condition", &self.condition)
            .field("source", &self.source)
            .finish()
    }
}

impl fmt::Debug for crate::settings::ScopeSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScopeSet")
            .field("default", &self.default)
            .field("application", &self.application)
            .field("profile", &self.profile)
            .field("account", &self.account)
            .field("space", &self.space)
            .field("room", &self.room)
            .field("session", &self.session)
            .field("policy", &self.policy)
            .finish()
    }
}

impl fmt::Debug for crate::settings::SettingMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SettingMeta")
            .field("max_scope", &self.max_scope)
            .field("merge", &self.merge)
            .field("order", &self.order)
            .field("session", &self.session)
            .field("restricted", &self.restricted)
            .field("on_homeserver", &self.on_homeserver)
            .field("nonempty_scopes", &self.nonempty_scopes)
            .field("default", &self.default)
            .finish()
    }
}

impl fmt::Debug for crate::settings::Permit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Any => f.write_str("Any"),
            Self::EmptyOnly => f.write_str("EmptyOnly"),
            Self::Never(reason) => f.debug_tuple("Never").field(reason).finish(),
        }
    }
}

impl fmt::Debug for crate::settings::Layer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The table and the pin are room IDs, and the entries hold the
        // values of the user: only whether and how many.
        f.debug_struct("Layer")
            .field("key", &self.key)
            .field("table", &self.table.is_some())
            .field("settings_parent", &self.settings_parent.is_some())
            .field("entries", &self.entries.len())
            .finish()
    }
}

impl fmt::Debug for crate::settings::ParentEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParentEvent")
            .field("canonical", &self.canonical)
            .field("sender_level", &self.sender_level)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::settings::RoomFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomFacts")
            .field("joined_space", &self.joined_space)
            .field("children", &self.children.len())
            .field("child_level", &self.child_level)
            .field("parents", &self.parents.len())
            .field("settings_parent", &self.settings_parent.is_some())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::settings::SpaceGraph {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpaceGraph")
            .field("rooms", &self.rooms.len())
            .finish()
    }
}

impl fmt::Debug for crate::settings::SpaceChain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpaceChain")
            .field("hops", &self.len())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::settings::Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Winner { tightened } => f
                .debug_struct("Winner")
                .field("tightened", tightened)
                .finish(),
            Self::Met { tightened, clamped } => f
                .debug_struct("Met")
                .field("tightened", tightened)
                .field("clamped", clamped)
                .finish(),
            Self::Merged => f.write_str("Merged"),
            Self::Overridden => f.write_str("Overridden"),
            Self::Ignored(reason) => f.debug_tuple("Ignored").field(reason).finish(),
            Self::Inactive => f.write_str("Inactive"),
        }
    }
}

impl fmt::Debug for crate::settings::LayerReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LayerReport")
            .field("key", &self.key)
            .field("trust", &self.trust)
            .field("role", &self.role)
            .finish()
    }
}

impl fmt::Debug for crate::settings::LayerStack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LayerStack")
            .field("layers", &self.len())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::settings::Resolved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Resolved")
            .field("value", &self.value)
            .field("locked", &self.locked)
            .finish()
    }
}

impl fmt::Debug for crate::settings::Inspection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Inspection")
            .field("value", &self.value)
            .field("locked", &self.locked)
            .field("layers", &self.layers)
            .finish()
    }
}

impl fmt::Debug for crate::settings::EditOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Set(value) => f.debug_tuple("Set").field(value).finish(),
            Self::Remove => f.write_str("Remove"),
        }
    }
}

impl fmt::Debug for crate::settings::ProfileDecl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // A profile name is text the user chose.
        f.debug_struct("ProfileDecl")
            .field("name_len", &self.name.len())
            .field("extends", &self.extends.is_some())
            .finish()
    }
}

impl fmt::Debug for crate::settings::SyncMerge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncMerge")
            .field("take_remote", &self.take_remote)
            .field("conflict", &self.conflict)
            .finish()
    }
}

/// Names a type of the specification and writes none of its ghost fields.
macro_rules! debug_model {
    ($($ty:ty => $name:literal),+ $(,)?) => {
        $(
            impl fmt::Debug for $ty {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.debug_struct($name).finish_non_exhaustive()
                }
            }
        )+
    };
}

debug_model!(
    crate::settings::ValueModel => "ValueModel",
    crate::settings::MetaModel => "MetaModel",
    crate::settings::LayerModel => "LayerModel",
    crate::settings::ParentModel => "ParentModel",
    crate::settings::RoomModel => "RoomModel",
    crate::settings::HopModel => "HopModel",
    crate::settings::ChainModel => "ChainModel",
    crate::settings::Placed => "Placed",
    crate::settings::Step => "Step",
    crate::settings::VState => "VState",
    crate::settings::ResolvedModel => "ResolvedModel",
    crate::settings::Trace => "Trace",
    crate::settings::EditModel => "EditModel",
    crate::settings::ProfileModel => "ProfileModel",
);

// A redirect hop's answer is flags, and a capture read a value of one
// setting: neither holds a URL, a host or any other identifier.
impl fmt::Debug for crate::egress::HopRefusals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HopRefusals")
            .field("unsplit", &self.unsplit)
            .field("downgrade", &self.downgrade)
            .field("off_onion", &self.off_onion)
            .field("onion_trailing_dot", &self.onion_trailing_dot)
            .field("other_host", &self.other_host)
            .field("too_many", &self.too_many)
            .finish()
    }
}

impl fmt::Debug for crate::egress::HopAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HopAnswer")
            .field("follow", &self.follow)
            .field("refusals", &self.refusals)
            .finish()
    }
}

impl fmt::Debug for crate::capture::CaptureRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(exclude) => f.debug_tuple("Value").field(exclude).finish(),
            Self::Failed => f.write_str("Failed"),
            Self::Absent { default } => f.debug_struct("Absent").field("default", default).finish(),
        }
    }
}

impl fmt::Debug for crate::capture::CaptureCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Excluded => f.write_str("Excluded"),
            Self::Shown => f.write_str("Shown"),
            Self::Unsupported => f.write_str("Unsupported"),
            Self::Failed { hide } => f.debug_struct("Failed").field("hide", hide).finish(),
        }
    }
}

impl fmt::Debug for crate::capture::WindowNotice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::StaysHidden => "StaysHidden",
            Self::FirstHidden => "FirstHidden",
            Self::HideFailed => "HideFailed",
            Self::ShowFailed => "ShowFailed",
        })
    }
}

impl fmt::Debug for crate::capture::CaptureNotices {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CaptureNotices")
            .field("read_failed", &self.read_failed)
            .field("window", &self.window)
            .field("first_hidden_shown", &self.first_hidden_shown)
            .finish()
    }
}

// A lease's admission is two flags, and says nothing of whose lease it is.
impl fmt::Debug for crate::network::LeaseAdmission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LeaseAdmission")
            .field("send_now", &self.send_now)
            .field("schedule_open", &self.schedule_open)
            .finish()
    }
}

// The key pool. An account is named by its `acct-id`, which may be written.
// A room ID, a session ID and a profile name may not: a room's permit and a
// list of members print none of them, and a key and a row print lengths.
impl fmt::Debug for crate::key_pool::AcctId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AcctId({:032x})", self.raw())
    }
}

impl fmt::Debug for crate::key_pool::PoolMember {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // A profile name is text the user chose.
        f.debug_struct("PoolMember")
            .field("acct", &self.acct)
            .field("profile_len", &self.profile.len())
            .field("order", &self.order)
            .field("signed_in", &self.signed_in)
            .field("unlocked", &self.unlocked)
            .finish()
    }
}

impl fmt::Debug for crate::key_pool::FactsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ListedTwice(acct) => f.debug_tuple("ListedTwice").field(acct).finish(),
        }
    }
}

impl fmt::Display for crate::key_pool::FactsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ListedTwice(_) => "the list of accounts names an account twice",
        })
    }
}

impl fmt::Debug for crate::key_pool::PoolFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PoolFacts")
            .field("requester", &self.requester())
            .field("members", &self.member_count())
            .field("enabled", &self.enabled())
            .finish()
    }
}

impl fmt::Debug for crate::key_pool::ProfileFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProfileFacts")
            .field("members", &self.member_count())
            .field("enabled", &self.enabled())
            .finish()
    }
}

impl fmt::Debug for crate::key_pool::KeyPoolPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyPoolPermit")
            .field("requester", &self.requester())
            .field("decrypter", &self.decrypter())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::key_pool::OwnReadPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OwnReadPermit")
            .field("requester", &self.requester())
            .finish_non_exhaustive()
    }
}

debug_variants!(crate::key_pool::ReceiveFrom {
    CrossSigned,
    CrossSignedOrLegacy,
    AnyDevice,
});
debug_variants!(crate::key_pool::Reported {
    Verified,
    UnverifiedIdentity,
    UnsignedDevice,
    NoDeviceInfo,
    VerificationViolation,
    MismatchedSender,
});
debug_variants!(crate::key_pool::RowAction {
    Reply,
    Quote,
    React,
    Forward,
    ReadReceipt,
    Pin,
    Unpin,
    Report,
    Delete,
});
debug_variants!(crate::key_pool::Provenance { Own, Pooled });
debug_variants!(crate::key_pool::BackupDownload {
    Once,
    OnceAndPerMessage,
});
debug_variants!(crate::key_pool::FetchCause {
    OwnRow,
    ByHand,
    PooledAttempt
});
debug_variants!(crate::key_pool::UtdReason {
    MissingSession,
    UnknownIndex,
    SenderNotTrusted,
    Other,
});

debug_variants!(crate::key_pool::FetchOutcome {
    KeyReturned,
    NotInBackup,
    NoBackup,
    Failed,
});

impl fmt::Debug for crate::key_pool::KeptAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::KeyReturned => f.write_str("KeyReturned"),
            Self::NotInBackup { at_ms } => {
                f.debug_struct("NotInBackup").field("at_ms", at_ms).finish()
            }
        }
    }
}

impl fmt::Debug for crate::key_pool::SessionFetch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unasked => f.write_str("Unasked"),
            Self::InFlight { kept } => f.debug_struct("InFlight").field("kept", kept).finish(),
            Self::KeyReturned => f.write_str("KeyReturned"),
            Self::NotInBackup { at_ms } => {
                f.debug_struct("NotInBackup").field("at_ms", at_ms).finish()
            }
            Self::NoBackup => f.write_str("NoBackup"),
            Self::Failed => f.write_str("Failed"),
        }
    }
}

impl fmt::Debug for crate::key_pool::FetchStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FetchStep")
            .field("record", &self.record)
            .field("fetch", &self.fetch)
            .finish()
    }
}

impl fmt::Debug for crate::key_pool::DownloadPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DownloadPlan")
            .field("one_shot", &self.one_shot)
            .field("own_row_fetch", &self.own_row_fetch)
            .finish()
    }
}

impl fmt::Debug for crate::key_pool::ReceivedKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReceivedKey")
            .field("room", &self.room)
            .field("session_len", &self.session.len())
            .finish()
    }
}

impl fmt::Debug for crate::key_pool::PendingRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingRow")
            .field("requester", &self.requester)
            .field("room", &self.room)
            .field("session_len", &self.session.len())
            .finish()
    }
}

impl fmt::Debug for crate::key_pool::TakenRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TakenRow")
            .field("row", &self.row)
            .field("own", &self.own)
            .finish()
    }
}

impl fmt::Debug for crate::key_pool::OwnRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OwnRecord")
            .field("own", &self.own())
            .field("epoch", &self.epoch())
            .finish()
    }
}

debug_model!(
    crate::key_pool::MemberModel => "MemberModel",
    crate::key_pool::PoolModel => "PoolModel",
    crate::key_pool::ProfileFactsModel => "ProfileFactsModel",
    crate::key_pool::PermitModel => "PermitModel",
    crate::key_pool::KeyModel => "KeyModel",
    crate::key_pool::RowModel => "RowModel",
    crate::key_pool::TakenModel => "TakenModel",
    crate::key_pool::OwnRecordModel => "OwnRecordModel",
    crate::key_pool::OwnReadModel => "OwnReadModel",
);

// A pending invite names its room and user by the shell's interned keys, and
// a verification flow's types are states and actions: none holds a Matrix
// identifier.
debug_variants!(crate::invite::InvitePhase { InFlight, Failed });

impl fmt::Debug for crate::invite::PendingInvite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingInvite")
            .field("room", &self.room)
            .field("user", &self.user)
            .field("phase", &self.phase)
            .finish()
    }
}

impl fmt::Debug for crate::invite::InviteInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UserInvite { room, user } => f
                .debug_struct("UserInvite")
                .field("room", room)
                .field("user", user)
                .finish(),
            Self::UserRetry { key } => f.debug_struct("UserRetry").field("key", key).finish(),
            Self::UserWithoutHistory { key } => f
                .debug_struct("UserWithoutHistory")
                .field("key", key)
                .finish(),
            Self::Outcome { key, ok } => f
                .debug_struct("Outcome")
                .field("key", key)
                .field("ok", ok)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::invite::InviteAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Send {
                key,
                room,
                user,
                share,
            } => f
                .debug_struct("Send")
                .field("key", key)
                .field("room", room)
                .field("user", user)
                .field("share", share)
                .finish(),
            Self::ReportFailed { key, room, user } => f
                .debug_struct("ReportFailed")
                .field("key", key)
                .field("room", room)
                .field("user", user)
                .finish(),
            Self::OutOfKeys => f.write_str("OutOfKeys"),
        }
    }
}

impl fmt::Debug for crate::invite::PendingInvites {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingInvites")
            .field("next_key", &self.next_key())
            .finish_non_exhaustive()
    }
}

debug_model!(crate::invite::InvitesModel => "InvitesModel");
debug_model!(crate::timing::QueueModel => "QueueModel");
debug_model!(crate::timing::QueueCall => "QueueCall");

debug_variants!(crate::key_verification::RequestPhase {
    Created,
    Requested,
    Ready,
    Transitioned,
    Done,
    Cancelled
});

impl fmt::Debug for crate::key_verification::SasPhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Created => f.write_str("Created"),
            Self::Started => f.write_str("Started"),
            Self::Accepted => f.write_str("Accepted"),
            Self::KeysExchanged { emoji } => f
                .debug_struct("KeysExchanged")
                .field("emoji", emoji)
                .finish(),
            Self::Confirmed => f.write_str("Confirmed"),
            Self::Done => f.write_str("Done"),
            Self::Cancelled => f.write_str("Cancelled"),
        }
    }
}

impl fmt::Debug for crate::key_verification::FlowStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Created => f.write_str("Created"),
            Self::Requested => f.write_str("Requested"),
            Self::Ready => f.write_str("Ready"),
            Self::OtherMethod => f.write_str("OtherMethod"),
            Self::SasCreated => f.write_str("SasCreated"),
            Self::SasStarted => f.write_str("SasStarted"),
            Self::SasAccepted => f.write_str("SasAccepted"),
            Self::Emoji { shown } => f.debug_struct("Emoji").field("shown", shown).finish(),
            Self::Confirmed => f.write_str("Confirmed"),
            Self::SasDone => f.write_str("SasDone"),
            Self::Done => f.write_str("Done"),
            Self::Cancelled => f.write_str("Cancelled"),
        }
    }
}

debug_variants!(crate::key_verification::FlowAction {
    Accept,
    StartSas,
    AcceptSas,
    Confirm,
    Cancel
});

// Cross-verification (KV-9 to KV-12). A user ID and a key print their
// lengths, and an account its `acct-id`'s number.
debug_variants!(crate::key_verification::CrossRefusal {
    Unread,
    SameAccount,
    SameUser,
    NotListed,
    Unconfirmed,
    NoKey,
    KeysDiffer,
});

impl fmt::Debug for crate::key_verification::CrossPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CrossPair")
            .field("a", &self.a)
            .field("b", &self.b)
            .finish()
    }
}

impl fmt::Debug for crate::key_verification::CrossFacts<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CrossFacts")
            .field("signer", &self.signer)
            .field("signed", &self.signed)
            .field("signer_user_len", &self.signer_user.len())
            .field("signed_user_len", &self.signed_user.len())
            .field("pairs", &self.pairs.map(<[_]>::len))
            .field("signer_policy", &self.signer_policy)
            .field("signed_policy", &self.signed_policy)
            .field("linkage_confirmed", &self.linkage_confirmed)
            .finish()
    }
}

impl fmt::Debug for crate::key_verification::CrossQueryPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CrossQueryPermit")
            .field("signer", &self.signer())
            .field("signed", &self.signed())
            .finish()
    }
}

impl fmt::Debug for crate::key_verification::CrossSignPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CrossSignPermit")
            .field("signer", &self.signer())
            .field("signed", &self.signed())
            .field("key_len", &self.key().len())
            .finish()
    }
}

// No flow between own accounts (KV-13 to KV-17). The permit's user ID
// prints its length.
debug_variants!(crate::key_verification::PartyKind {
    SameUser,
    OwnAccount,
    Unread,
    Other
});
debug_variants!(crate::key_verification::RequestStep {
    KeyQuery,
    DirectRoom,
    Request
});

impl fmt::Debug for crate::key_verification::Party {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Party").field(&self.kind()).finish()
    }
}

impl fmt::Debug for crate::key_verification::RequestPermit<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestPermit")
            .field("other_len", &self.other().len())
            .finish_non_exhaustive()
    }
}

// Messages whose key came late (KV-18 to KV-22): flags, kinds and a time,
// which name nobody.
debug_variants!(crate::key_verification::FlowSeen { Never, Runs, Ended });

impl fmt::Debug for crate::key_verification::LateKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Request {
                to_me,
                flow,
                beside,
            } => f
                .debug_struct("Request")
                .field("to_me", to_me)
                .field("flow", flow)
                .field("beside", beside)
                .finish(),
            Self::Step { flow } => f.debug_struct("Step").field("flow", flow).finish(),
            Self::Other => f.write_str("Other"),
        }
    }
}

impl fmt::Debug for crate::key_verification::LateMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LateMessage")
            .field("opened", &self.opened)
            .field("own", &self.own)
            .field("kind", &self.kind)
            .field("sent_ms", &self.sent_ms)
            .finish()
    }
}

impl fmt::Debug for crate::key_verification::ActionSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ActionSet")
            .field("accept", &self.accept)
            .field("start_sas", &self.start_sas)
            .field("accept_sas", &self.accept_sas)
            .field("confirm", &self.confirm)
            .field("cancel", &self.cancel)
            .finish()
    }
}

// The key pool's coordinator (KS-30 to KS-36). The rows an asker has seen are
// event IDs: their count is written and nothing of them. The other types are
// states and flags and hold no identifier.
impl fmt::Debug for crate::key_pool::SeenRows {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SeenRows")
            .field("rows", &self.count())
            .finish()
    }
}

debug_variants!(crate::key_pool::PoolResult {
    Nothing,
    Shown,
    Hidden,
});
debug_variants!(crate::key_pool::RowStanding {
    Own,
    Pooled,
    Hidden,
    Waiting,
});

impl fmt::Debug for crate::key_pool::OwnDecryption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decrypted => f.write_str("Decrypted"),
            Self::Failed(reason) => f.debug_tuple("Failed").field(reason).finish(),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

impl fmt::Debug for crate::key_pool::EnabledRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(enabled) => f.debug_tuple("Value").field(enabled).finish(),
            Self::Failed => f.write_str("Failed"),
            Self::Unresolved => f.write_str("Unresolved"),
        }
    }
}

debug_variants!(crate::key_pool::PoolConfirm { Ask, Allow });

impl fmt::Debug for crate::key_pool::ConfirmRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(confirm) => f.debug_tuple("Value").field(confirm).finish(),
            Self::Failed => f.write_str("Failed"),
            Self::Unresolved => f.write_str("Unresolved"),
        }
    }
}

debug_variants!(crate::key_pool::RowKind {
    Message,
    Undecryptable,
    Change,
    Other,
    Virtual,
    Module,
    Fallback,
    Undrawn,
});
debug_variants!(crate::key_pool::ActorState {
    Running,
    TokenRejected,
    Stopped,
});

impl fmt::Debug for crate::key_pool::Availability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Availability")
            .field("signed_in", &self.signed_in)
            .field("unlocked", &self.unlocked)
            .finish()
    }
}

// The key pool's bookkeeping (KS-37 to KS-40). An ask holds accounts, which
// may be written, but its counts say enough; a record and a step are flags.
impl fmt::Debug for crate::key_pool::RowAsk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RowAsk")
            .field("named", &self.named())
            .field("listed", &self.listed())
            .finish()
    }
}

impl fmt::Debug for crate::key_pool::AskStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ask { candidate, rest } => f
                .debug_struct("Ask")
                .field("candidate", candidate)
                .field("rest", rest)
                .finish(),
            Self::Ended(end) => f.debug_tuple("Ended").field(end).finish(),
        }
    }
}

debug_variants!(crate::key_pool::AskEnd {
    NotWaiting,
    Exhausted,
});
debug_variants!(crate::key_pool::PoolSwitch {
    Unchanged,
    TurnedOn,
    TurnedOff,
});

impl fmt::Debug for crate::key_pool::ActorRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ActorRecord")
            .field("seated", &self.seated())
            .field("token_rejected", &self.token_rejected())
            .finish()
    }
}

debug_variants!(crate::key_pool::ActorEvent {
    SeatTaken,
    TokenRejected,
    Stopped,
});

impl fmt::Debug for crate::key_pool::ActorStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ActorStep")
            .field("record", &self.record)
            .field("forget_own_rows", &self.forget_own_rows)
            .field("recheck_results", &self.recheck_results)
            .field("ask_waiting", &self.ask_waiting)
            .finish()
    }
}

debug_model!(crate::key_pool::AskModel => "AskModel");

// The feature gate (GT-1 to GT-13). Flag names, capability keys and event
// types are text a server or a room supplies: their lengths and counts are
// written, never the text. Versions, tiers and reasons are numbers and names.
impl fmt::Debug for crate::gate::SpecVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "v{}.{}", self.major, self.minor)
    }
}

debug_variants!(crate::gate::TransportNeeds {
    HttpOnly,
    MediaOutsideHttp,
    Webview,
});

impl fmt::Debug for crate::gate::ServerRequirement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ClientOnly { stable_since } => f
                .debug_struct("ClientOnly")
                .field("stable_since", stable_since)
                .finish(),
            Self::Tiered {
                version,
                stable_flag,
                unstable_flag,
            } => f
                .debug_struct("Tiered")
                .field("version", version)
                .field("stable_flag", &stable_flag.is_some())
                .field("unstable_flag", &unstable_flag.is_some())
                .finish(),
        }
    }
}

debug_variants!(crate::gate::RoomFeature {
    ExtensibleEvents,
    PrivilegedCreators,
});

impl fmt::Debug for crate::gate::RoomPredicate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CanSend(_) => f.write_str("CanSend(..)"),
            Self::CanSendState(_) => f.write_str("CanSendState(..)"),
            Self::RoomVersionFeature(feature) => {
                f.debug_tuple("RoomVersionFeature").field(feature).finish()
            }
            Self::IsSpace => f.write_str("IsSpace"),
            Self::Encrypted => f.write_str("Encrypted"),
            Self::All(parts) => f.debug_tuple("All").field(parts).finish(),
            Self::Any(parts) => f.debug_tuple("Any").field(parts).finish(),
        }
    }
}

impl fmt::Debug for crate::gate::CoreGate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CoreGate")
            .field("server", &self.server)
            .field("capability", &self.capability.is_some())
            .field("transport", &self.transport)
            .field("room", &self.room)
            .finish()
    }
}

impl fmt::Debug for crate::gate::AdvertisedFlag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AdvertisedFlag")
            .field("name_len", &self.name.len())
            .field("enabled", &self.enabled)
            .finish()
    }
}

impl fmt::Debug for crate::gate::Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Capability")
            .field("key_len", &self.key.len())
            .field("enabled", &self.enabled)
            .finish()
    }
}

impl fmt::Debug for crate::gate::ServerFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerFacts")
            .field("versions", &self.versions)
            .field("unstable_features", &self.unstable_features.len())
            .field("capabilities", &self.capabilities.len())
            .field("policy", &self.policy)
            .finish()
    }
}

impl fmt::Debug for crate::gate::SendLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SendLevel")
            .field("event_type_len", &self.event_type.len())
            .field("state", &self.state)
            .field("level", &self.level)
            .finish()
    }
}

impl fmt::Debug for crate::gate::RoomFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomFacts")
            .field("creators_unlimited", &self.creators_unlimited)
            .field("is_creator", &self.is_creator)
            .field("power", &self.power)
            .field("levels", &self.levels.len())
            .field("extensible_events", &self.extensible_events)
            .field("encrypted", &self.encrypted)
            .field("is_space", &self.is_space)
            .finish()
    }
}

debug_variants!(crate::gate::ServerTier {
    Spec,
    StableFlag,
    Unstable,
    Unsupported,
});

impl fmt::Debug for crate::gate::GateReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Flag => f.write_str("Flag"),
            Self::NetworkPolicy => f.write_str("NetworkPolicy"),
            Self::Server => f.write_str("Server"),
            Self::Capability => f.write_str("Capability"),
            Self::Room => f.write_str("Room"),
            Self::Active(tier) => f.debug_tuple("Active").field(tier).finish(),
        }
    }
}

impl fmt::Debug for crate::gate::Resolution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Resolution")
            .field("active", &self.active)
            .field("tier", &self.tier)
            .field("reason", &self.reason)
            .finish()
    }
}

debug_variants!(crate::gate::NameSet { Stable, Unstable });

// The gate's wiring (GT-8 to GT-13): flags, a settings generation and the
// names of states.
impl fmt::Debug for crate::gate::FlagRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(value) => f.debug_tuple("Value").field(value).finish(),
            Self::NotBoolean => f.write_str("NotBoolean"),
            Self::Unresolved => f.write_str("Unresolved"),
        }
    }
}

impl fmt::Debug for crate::gate::Arrivals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Arrivals")
            .field("server", &self.server)
            .field("room", &self.room)
            .field("settings", &self.settings)
            .finish()
    }
}

debug_variants!(crate::gate::GateScope { Account, Room });

impl fmt::Debug for crate::gate::GateChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GateChange")
            .field("start_services", &self.start_services)
            .field("stop_services", &self.stop_services)
            .field("notify", &self.notify)
            .finish()
    }
}

impl fmt::Debug for crate::gate::ShownRoom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShownRoom")
            .field("account", &self.account)
            .field("room", &self.room)
            .finish()
    }
}

impl fmt::Debug for crate::gate::RoomDrop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomDrop")
            .field("room", &self.room)
            .field("unwatch", &self.unwatch)
            .field("tell_hooks", &self.tell_hooks)
            .field("close", &self.close)
            .finish()
    }
}

impl fmt::Debug for crate::gate::ReadyStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReadyStep")
            .field("ready", &self.ready)
            .field("run_hooks", &self.run_hooks)
            .finish()
    }
}

debug_variants!(crate::gate::SyncPhase {
    Starting,
    Syncing,
    Offline,
    Error,
    TokenRejected,
    Stopped,
});

impl fmt::Debug for crate::gate::SettingsMemo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SettingsMemo").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::gate::IdentifierUse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IdentifierUse")
            .field("receives", &self.receives)
            .field("sends", &self.sends)
            .field("migrates_unstable", &self.migrates_unstable)
            .finish()
    }
}

// The poll tally (PL-1 to PL-12). Users and answers are the shell's interned
// keys, and who voted for what is still not written: a poll, a response and
// a tally print counts.
impl fmt::Debug for crate::poll::Poll {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Poll")
            .field("answers", &self.answers.len())
            .field("max_selections", &self.max_selections)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::poll::PollEnd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PollEnd")
            .field("ts", &self.ts)
            .field("can_redact", &self.can_redact)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::poll::PollResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PollResponse")
            .field("ts", &self.ts)
            .field("selections", &self.selections.len())
            .finish_non_exhaustive()
    }
}

debug_variants!(crate::poll::PollKind {
    Disclosed,
    Undisclosed,
    Unknown,
});

impl fmt::Debug for crate::poll::PollTally {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PollTally")
            .field("closed", &self.closed_at.is_some())
            .field("answers", &self.votes.len())
            .field("voters", &self.voters.len())
            .finish()
    }
}

debug_variants!(crate::poll::BallotRefusal {
    Closed,
    UnknownAnswer,
    Full,
});
debug_variants!(crate::poll::DraftFault {
    NoQuestion,
    NoAnswers,
    TooManyAnswers,
    BlankAnswer,
    NoSelections,
    TooManySelections,
});
debug_variants!(crate::poll::Backfill {
    Loading,
    Complete,
    Failed,
});

// A poll's back-fill watch (PL-20 to PL-25): where the back-fill stands and
// counters.
impl fmt::Debug for crate::poll::RetryWait {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RetryWait")
            .field("secs", &self.secs)
            .field("failure", &self.failure)
            .finish()
    }
}

impl fmt::Debug for crate::poll::BackfillWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BackfillWatch")
            .field("standing", &self.standing())
            .field("run", &self.run())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::poll::BackfillModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BackfillModel").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::poll::BackfillEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BackfillEvent").finish_non_exhaustive()
    }
}

// The watch on a return of sync (PL-26 to PL-28): seconds and a counter.
impl fmt::Debug for crate::poll::ReturnWait {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReturnWait")
            .field("secs", &self.secs)
            .field("run", &self.run)
            .finish()
    }
}

impl fmt::Debug for crate::poll::BackfillStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BackfillStep").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::poll::VoteRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loading => f.write_str("Loading"),
            Self::Incomplete => f.write_str("Incomplete"),
            Self::Ballot(refusal) => f.debug_tuple("Ballot").field(refusal).finish(),
        }
    }
}

// The poll form (PO-1 to PO-10): keys it gave out itself, and whether a field
// holds text. It never holds the text.
impl fmt::Debug for crate::poll::PollField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Question => f.write_str("Question"),
            Self::Answer(row) => f.debug_tuple("Answer").field(row).finish(),
        }
    }
}

impl fmt::Debug for crate::poll::PollForm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PollForm")
            .field("rows", &self.rows())
            .field("answers", &self.answers())
            .field("several", &self.several())
            .field("max_selections", &self.max_selections())
            .finish()
    }
}

impl fmt::Debug for crate::poll::PollFormModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PollFormModel").finish_non_exhaustive()
    }
}

// Attachment decisions (AT-1 to AT-8). A poll's question and answers, a
// caption and an original file name are the user's: kinds are named and
// lengths counted, no such text is written. A permit's name, `body` and
// `filename` may be an original name or a caption, so it prints none of
// them.
impl fmt::Debug for crate::attachment::Generated<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::VoiceMessage => f.write_str("VoiceMessage"),
            Self::Location => f.write_str("Location"),
            Self::LocationAttachment => f.write_str("LocationAttachment"),
            Self::PollFallback { answers, .. } => f
                .debug_struct("PollFallback")
                .field("answers", &answers.len())
                .finish_non_exhaustive(),
            Self::PollEnd => f.write_str("PollEnd"),
        }
    }
}

debug_variants!(crate::attachment::Stem {
    Image,
    Video,
    Audio,
    VoiceMessage,
    File,
});
debug_variants!(crate::attachment::MimeKey {
    Jpeg,
    Png,
    Gif,
    Webp,
    Heic,
    Avif,
    Mp4,
    Webm,
    QuickTime,
    Ogg,
    Mp3,
    M4a,
    Flac,
    Wav,
    Pdf,
    Zip,
    Text,
    Svg,
});

impl fmt::Debug for crate::attachment::Sniffed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sniffed")
            .field("stem", &self.stem)
            .field("mime", &self.mime)
            .finish()
    }
}

debug_variants!(crate::attachment::FindingKind {
    Location,
    Device,
    Person,
    Time,
    Software,
    Thumbnail,
    Embedded,
    Pictures,
    Unknown,
});

impl fmt::Debug for crate::attachment::Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Finding")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .finish()
    }
}

impl fmt::Debug for crate::attachment::Inventory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Inventory")
            .field("findings", &self.findings)
            .field("parse_ok", &self.parse_ok)
            .finish()
    }
}

debug_variants!(crate::attachment::Unstrippable { Ask, Refuse });

impl fmt::Debug for crate::attachment::UploadDest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Room(room) => f.debug_tuple("Room").field(room).finish(),
            Self::ProfileAvatar => f.write_str("ProfileAvatar"),
            Self::RoomAvatar(room) => f.debug_tuple("RoomAvatar").field(room).finish(),
            Self::UserImagePack => f.write_str("UserImagePack"),
            Self::RoomImagePack(room) => f.debug_tuple("RoomImagePack").field(room).finish(),
        }
    }
}

debug_variants!(crate::attachment::NameMode {
    Neutral,
    Random,
    Hash,
    Original
});

/// Neither the bytes, which are the name that is sent, nor the original
/// name.
impl fmt::Debug for crate::attachment::NameSources<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NameSources")
            .field("original_len", &self.original.len())
            .finish_non_exhaustive()
    }
}

/// The way, and of the original name its length: no name can be read from
/// it.
impl fmt::Debug for crate::attachment::Naming<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Neutral => f.write_str("Neutral"),
            Self::Random(_) => f.write_str("Random"),
            Self::Hash(_) => f.write_str("Hash"),
            Self::Original(original) => f
                .debug_struct("Original")
                .field("len", &original.len())
                .finish(),
        }
    }
}

impl fmt::Debug for crate::attachment::Upload<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Upload")
            .field("acct", &self.acct)
            .field("dest", &self.dest)
            .field("item", &self.item)
            .field("sniffed", &self.sniffed)
            .field("caption_len", &self.caption.map(str::len))
            .field("naming", &self.naming)
            .finish()
    }
}

impl fmt::Debug for crate::attachment::NotClean {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ParseFailed => f.write_str("ParseFailed"),
            Self::Refused => f.write_str("Refused"),
            Self::Unconfirmed { finding } => f
                .debug_struct("Unconfirmed")
                .field("finding", finding)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::attachment::AttachmentPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AttachmentPermit")
            .field("acct", &self.acct())
            .field("dest", &self.dest())
            .field("item", &self.item())
            .finish_non_exhaustive()
    }
}

// The processing step's decisions (AT-9 to AT-17).
debug_variants!(crate::attachment::Action {
    ReEncode,
    Strip,
    AsIs,
    Ask,
    Refuse
});
debug_variants!(crate::attachment::SvgAttribute {
    Keep,
    Drop,
    Empty,
    Declarations,
    Picture
});
debug_variants!(crate::attachment::Class {
    Raster,
    Converted,
    Drawn,
    Tagged,
    Opaque
});

impl fmt::Debug for crate::attachment::ActionFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ActionFacts")
            .field("mime", &self.mime)
            .field("animated", &self.animated)
            .field("strip", &self.strip)
            .field("original_quality", &self.original_quality)
            .field("unstrippable", &self.unstrippable)
            .field("decoder", &self.decoder)
            .finish()
    }
}

debug_variants!(crate::attachment::Verdict { Keep, Drop, End });

// An application extension's bytes come from the file, so only their
// number is written.
impl fmt::Debug for crate::attachment::GifBlock<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GifBlock")
            .field("introducer", &self.introducer)
            .field("label", &self.label)
            .field("application_len", &self.application.len())
            .finish()
    }
}

debug_variants!(crate::attachment::Transform {
    Upright,
    FlipHorizontal,
    Rotate180,
    FlipVertical,
    Rotate90FlipH,
    Rotate90,
    Rotate270FlipH,
    Rotate270
});

// The size and the format of a re-encoded image (AT-20 to AT-23).
impl fmt::Debug for crate::attachment::Pixels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pixels")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish()
    }
}
debug_variants!(crate::attachment::ScaleRefusal {
    Empty,
    Unread,
    Zero
});
debug_variants!(crate::attachment::Encoding { Jpeg, Webp });

// Account state (AS-1 to AS-8): the names of the States diagram, with
// `Error` and `Stopped`, and the sync service's reports.
debug_variants!(crate::account_state::AccountState {
    Locked,
    Starting,
    WaitingForTor,
    Syncing,
    Offline,
    Error,
    Paused,
    Unsupported,
    SoftLoggedOut,
    SignedOut,
    Stopped,
});
debug_variants!(crate::account_state::SyncReport {
    Idle,
    Running,
    Offline,
    Error,
    Terminated,
});
// Sync restarts (SY-1 to SY-10): delays and a count, which name nothing.
impl fmt::Debug for crate::sync_restart::RestartBounds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RestartBounds")
            .field("first_ms", &self.first_ms)
            .field("cap_ms", &self.cap_ms)
            .field("wake_ms", &self.wake_ms)
            .finish()
    }
}

impl fmt::Debug for crate::sync_restart::Restarts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Restarts")
            .field("failures", &self.failures())
            .finish()
    }
}

impl fmt::Debug for crate::sync_restart::RestartPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Keep => f.write_str("Keep"),
            Self::After { ms } => f.debug_struct("After").field("ms", ms).finish(),
        }
    }
}

// Kept sends (SQ-1 to SQ-9): a count, a delay and the kind of a report, which
// name no room, message or error.
impl fmt::Debug for crate::send_queue::SendReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sent => f.write_str("Sent"),
            Self::Failed { recoverable } => f
                .debug_struct("Failed")
                .field("recoverable", recoverable)
                .finish(),
            Self::Missed => f.write_str("Missed"),
            Self::Other => f.write_str("Other"),
        }
    }
}

impl fmt::Debug for crate::send_queue::Resends {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Resends")
            .field("failures", &self.failures())
            .finish()
    }
}

impl fmt::Debug for crate::send_queue::ResendPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Keep => f.write_str("Keep"),
            Self::After { ms } => f.debug_struct("After").field("ms", ms).finish(),
        }
    }
}

// The wider machine's inputs and answers (AS-9 to AS-15).
debug_variants!(crate::account_state::BridgeReport { Down, Ready });
debug_variants!(crate::account_state::SignInAgain {
    Resumes,
    Replaces,
    Refused,
});

// Device names (DN-1 to DN-8): a verdict names a position of the avoid
// list, never a string of it.
impl fmt::Debug for crate::device_name::Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Clear => f.write_str("Clear"),
            Self::Flagged(position) => f.debug_tuple("Flagged").field(position).finish(),
        }
    }
}

// A typed name (DN-9 to DN-18): a flag names a position of the avoid list,
// an ask and a permit print the length of their name, never the name, and
// none prints the account.
impl fmt::Debug for crate::device_name::NameRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OtherAccount => f.write_str("OtherAccount"),
            Self::Empty => f.write_str("Empty"),
            Self::TooLong => f.write_str("TooLong"),
            Self::Blank => f.write_str("Blank"),
            Self::Flagged(flag) => f.debug_tuple("Flagged").field(&flag.entry()).finish(),
        }
    }
}

impl fmt::Debug for crate::device_name::NameAsk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NameAsk")
            .field("name_len", &self.name().len())
            .field("confirmed", &self.confirmed())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::device_name::NameFlag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NameFlag")
            .field("entry", &self.entry())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::device_name::DialogStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Warning => f.write_str("Warning"),
            Self::Naming => f.write_str("Naming"),
            Self::Flagged(entry) => f.debug_tuple("Flagged").field(entry).finish(),
            Self::Sending => f.write_str("Sending"),
            Self::Question => f.write_str("Question"),
            Self::Removing => f.write_str("Removing"),
        }
    }
}

impl fmt::Debug for crate::device_name::NameDialog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NameDialog")
            .field("stage", &self.stage())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::device_name::NamePermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NamePermit")
            .field("name_len", &self.name().len())
            .finish()
    }
}

// Taking a name away (DN-19 to DN-21). No name enters these types: they say
// whether one was found. An ask and a permit print no account.
debug_variants!(crate::device_name::NameFound {
    Absent,
    Empty,
    Named,
});
debug_variants!(crate::device_name::RequestEnd {
    Answered,
    Unanswered,
});

impl fmt::Debug for crate::device_name::RemovalOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoName { already } => f.debug_struct("NoName").field("already", already).finish(),
            Self::EmptyName { already } => f
                .debug_struct("EmptyName")
                .field("already", already)
                .finish(),
            Self::StillNamed => f.write_str("StillNamed"),
            Self::NotSent => f.write_str("NotSent"),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

impl fmt::Debug for crate::device_name::RemovalAsk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemovalAsk").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::device_name::RemovalPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemovalPermit").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::device_name::RemovalRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemovalRead").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::device_name::RemovalRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemovalRequest")
            .field("empty", &self.display_name().is_some())
            .finish()
    }
}

impl fmt::Debug for crate::device_name::RemovalStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(read) => f.debug_tuple("Read").field(read).finish(),
            Self::Send(request) => f.debug_tuple("Send").field(request).finish(),
            Self::End(outcome) => f.debug_tuple("End").field(outcome).finish(),
        }
    }
}

// The rich-text sanitizer (HS-1 to HS-8). Tags, attributes, link targets,
// languages, reasons, sources and alternative texts are message content:
// kinds are named and lengths counted, no such text is written.
impl fmt::Debug for crate::rich_text::Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.red, self.green, self.blue)
    }
}

impl fmt::Debug for crate::rich_text::Theme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Theme")
            .field("background", &self.background)
            .field("high_contrast", &self.high_contrast)
            .finish()
    }
}

// The theme contrast check (BC-1 to BC-5): token names and colours, which
// come from a theme file and name nobody.
debug_variants!(crate::theme::Need { Text, NonText });

impl fmt::Debug for crate::theme::Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Background => f.write_str("Background"),
            Self::Surface => f.write_str("Surface"),
            Self::SurfaceRaised => f.write_str("SurfaceRaised"),
            Self::Overlay => f.write_str("Overlay"),
            Self::Text => f.write_str("Text"),
            Self::TextMuted => f.write_str("TextMuted"),
            Self::TextDisabled => f.write_str("TextDisabled"),
            Self::Link => f.write_str("Link"),
            Self::FocusRing => f.write_str("FocusRing"),
            Self::Border => f.write_str("Border"),
            Self::Accent => f.write_str("Accent"),
            Self::HintLabelText => f.write_str("HintLabelText"),
            Self::HintLabelBackground => f.write_str("HintLabelBackground"),
        }
    }
}

impl fmt::Debug for crate::theme::ThemeColours {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThemeColours")
            .field("background", &self.background)
            .field("surface", &self.surface)
            .field("surface_raised", &self.surface_raised)
            .field("overlay", &self.overlay)
            .field("text", &self.text)
            .field("text_muted", &self.text_muted)
            .field("text_disabled", &self.text_disabled)
            .field("link", &self.link)
            .field("focus_ring", &self.focus_ring)
            .field("border", &self.border)
            .field("accent", &self.accent)
            .field("hint_label_text", &self.hint_label_text)
            .field("hint_label_background", &self.hint_label_background)
            .finish()
    }
}

impl fmt::Debug for crate::theme::ContrastFinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ContrastFinding")
            .field("fore", &self.fore)
            .field("back", &self.back)
            .field("need", &self.need)
            .finish()
    }
}

impl fmt::Debug for crate::rich_text::Limits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Limits")
            .field("max_depth", &self.max_depth)
            .field("max_spans", &self.max_spans)
            .field("max_text", &self.max_text)
            .finish()
    }
}

impl fmt::Debug for crate::rich_text::HtmlAttr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HtmlAttr")
            .field("name_len", &self.name.len())
            .field("value_len", &self.value.len())
            .finish()
    }
}

impl fmt::Debug for crate::rich_text::HtmlToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open { tag, attrs } => f
                .debug_struct("Open")
                .field("tag_len", &tag.len())
                .field("attrs", &attrs.len())
                .finish(),
            Self::Close => f.write_str("Close"),
            Self::Text(text) => f.debug_tuple("Text").field(&text.len()).finish(),
        }
    }
}

impl fmt::Debug for crate::rich_text::Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Paragraph => f.write_str("Paragraph"),
            Self::Heading(level) => f.debug_tuple("Heading").field(level).finish(),
            Self::Quote => f.write_str("Quote"),
            Self::BulletList => f.write_str("BulletList"),
            Self::OrderedList { start } => {
                f.debug_struct("OrderedList").field("start", start).finish()
            }
            Self::Item => f.write_str("Item"),
            Self::CodeBlock => f.write_str("CodeBlock"),
            Self::Table => f.write_str("Table"),
            Self::Row => f.write_str("Row"),
            Self::Cell { header } => f.debug_struct("Cell").field("header", header).finish(),
            Self::Caption => f.write_str("Caption"),
            Self::Details => f.write_str("Details"),
            Self::Summary => f.write_str("Summary"),
            Self::Bold => f.write_str("Bold"),
            Self::Italic => f.write_str("Italic"),
            Self::Underline => f.write_str("Underline"),
            Self::Strike => f.write_str("Strike"),
            Self::Code { language } => f
                .debug_struct("Code")
                .field("language_len", &language.as_ref().map(String::len))
                .finish(),
            Self::Superscript => f.write_str("Superscript"),
            Self::Subscript => f.write_str("Subscript"),
            Self::Link { href } => f
                .debug_struct("Link")
                .field("href_len", &href.len())
                .finish(),
            Self::MatrixLink { href } => f
                .debug_struct("MatrixLink")
                .field("href_len", &href.len())
                .finish(),
            Self::AppLink { href } => f
                .debug_struct("AppLink")
                .field("href_len", &href.len())
                .finish(),
            Self::Colour { colour } => f.debug_struct("Colour").field("colour", colour).finish(),
            Self::Spoiler { reason } => f
                .debug_struct("Spoiler")
                .field("reason_len", &reason.as_ref().map(String::len))
                .finish(),
        }
    }
}

impl fmt::Debug for crate::rich_text::RichToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open { kind, source } => f
                .debug_struct("Open")
                .field("kind", kind)
                .field("source", source)
                .finish(),
            Self::Close => f.write_str("Close"),
            Self::Text { source, len } => f
                .debug_struct("Text")
                .field("source", source)
                .field("len", len)
                .finish(),
            Self::Break { source } => f.debug_struct("Break").field("source", source).finish(),
            Self::Rule { source } => f.debug_struct("Rule").field("source", source).finish(),
            Self::Image { source, src, alt } => f
                .debug_struct("Image")
                .field("source", source)
                .field("src_len", &src.len())
                .field("alt_len", &alt.as_ref().map(String::len))
                .finish(),
        }
    }
}

impl fmt::Debug for crate::rich_text::RichText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RichText")
            .field("tokens", &self.tokens().len())
            .field("shortened", &self.shortened())
            .finish()
    }
}

// A line's parts (OL-1 to OL-8): positions, lengths and styles, no text.
impl fmt::Debug for crate::rich_line::LineStyle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LineStyle")
            .field("bold", &self.bold)
            .field("italic", &self.italic)
            .field("strike", &self.strike)
            .field("code", &self.code)
            .field("mention", &self.mention)
            .field("spoiler", &self.spoiler)
            .finish()
    }
}

impl fmt::Debug for crate::rich_line::LinePart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text { source, len, style } => f
                .debug_struct("Text")
                .field("source", source)
                .field("len", len)
                .field("style", style)
                .finish(),
            Self::Image { at, style } => f
                .debug_struct("Image")
                .field("at", at)
                .field("style", style)
                .finish(),
            Self::Table { style } => f.debug_struct("Table").field("style", style).finish(),
            Self::Space { spoiler } => f.debug_struct("Space").field("spoiler", spoiler).finish(),
        }
    }
}

debug_variants!(crate::rich_line::LineShows {
    Parts,
    Body,
    LeftOut
});

impl fmt::Debug for crate::rich_line::RichLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RichLine")
            .field("parts", &self.parts().len())
            .field("cut", &self.cut())
            .field("shows", &self.shows())
            .finish()
    }
}

// The thread rules (TH-1 to TH-13): counts, flags and names of states.
impl fmt::Debug for crate::thread_rules::UnreadCounts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UnreadCounts")
            .field("messages", &self.messages)
            .field("notifications", &self.notifications)
            .field("mentions", &self.mentions)
            .finish()
    }
}

debug_variants!(crate::thread_rules::Subscription {
    Unavailable,
    Unknown,
    Unsubscribed,
    Subscribed,
});
debug_variants!(crate::thread_rules::ThreadNotify {
    Subscribed,
    All,
    Mentions,
});

impl fmt::Debug for crate::thread_rules::ThreadFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThreadFacts")
            .field("subscription", &self.subscription)
            .field("participated", &self.participated)
            .field("mentioned", &self.mentioned)
            .field("counts", &self.counts)
            .finish()
    }
}

debug_variants!(crate::thread_rules::ThreadMark {
    None,
    Quiet,
    Unread,
    Mention,
});

impl fmt::Debug for crate::thread_rules::ThreadBadge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThreadBadge")
            .field("mark", &self.mark)
            .field("count", &self.count)
            .field("mentions", &self.mentions)
            .finish()
    }
}

impl fmt::Debug for crate::thread_rules::RoomBadge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomBadge")
            .field("unread", &self.unread)
            .field("count", &self.count)
            .field("mentions", &self.mentions)
            .field("called", &self.called)
            .finish()
    }
}

debug_variants!(crate::thread_rules::ThreadFilter { All, Mine });
debug_variants!(crate::thread_rules::UnreadMove { Next, Prev });

impl fmt::Debug for crate::thread_rules::ThreadListFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThreadListFacts")
            .field("held", &self.held)
            .field("first_page_ended", &self.first_page_ended)
            .field("failed", &self.failed)
            .finish()
    }
}

impl fmt::Debug for crate::thread_rules::WaitingMove {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WaitingMove")
            .field("thread", &self.thread)
            .field("step", &self.step)
            .finish()
    }
}

impl fmt::Debug for crate::thread_rules::UnreadPress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Show(place) => f.debug_tuple("Show").field(place).finish(),
            Self::Nothing => f.write_str("Nothing"),
            Self::Ask => f.write_str("Ask"),
            Self::Wait => f.write_str("Wait"),
        }
    }
}

debug_variants!(crate::thread_rules::UnreadDrop {
    Left,
    NoList,
    Failed,
    Draft,
    NoneUnread
});

impl fmt::Debug for crate::thread_rules::UnreadLook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Idle => f.write_str("Idle"),
            Self::Waits => f.write_str("Waits"),
            Self::Show(place) => f.debug_tuple("Show").field(place).finish(),
            Self::Dropped(reason) => f.debug_tuple("Dropped").field(reason).finish(),
        }
    }
}

impl fmt::Debug for crate::thread_rules::UnreadWait {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UnreadWait").finish_non_exhaustive()
    }
}

// Space hierarchy paging (SH-1 to SH-7): interned accounts, interned space
// keys and the shell's room identities, which name nothing.
impl fmt::Debug for crate::space::BrowserContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BrowserContext")
            .field("account", &self.account)
            .field("space", &self.space)
            .finish()
    }
}

impl fmt::Debug for crate::space::HierarchyPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HierarchyPermit")
            .field("account", &self.account())
            .field("space", &self.space())
            .finish()
    }
}

impl fmt::Debug for crate::space::ChildLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChildLink")
            .field("parent", &self.parent)
            .field("child", &self.child)
            .field("listed_by", &self.listed_by)
            .finish()
    }
}

impl fmt::Debug for crate::space::JoinedRooms {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JoinedRooms")
            .field("account", &self.account)
            .field("rooms", &self.rooms.len())
            .finish()
    }
}

// The rooms a space's browser lists (CH-1 to CH-7): interned keys.
debug_variants!(crate::space_list::Source { Own, Page, Kept });

impl fmt::Debug for crate::space_list::HeldRoom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeldRoom")
            .field("room", &self.room)
            .field("membership", &self.membership)
            .finish()
    }
}

impl fmt::Debug for crate::space_list::ListRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ListRow")
            .field("room", &self.room)
            .field("from", &self.from)
            .finish()
    }
}

impl fmt::Debug for crate::space_list::SpaceRows {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpaceRows")
            .field("rows", &self.rows)
            .field("waiting", &self.waiting)
            .finish()
    }
}

// The sending-account checks (SA-1 to SA-8): interned accounts, rooms and
// threads, `acct-id` numbers and flags.
debug_variants!(crate::send::ReceiptKind { Read, Typing });

impl fmt::Debug for crate::send::PanelContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PanelContext")
            .field("account", &self.account)
            .field("acct", &self.acct)
            .field("room", &self.room)
            .field("thread", &self.thread)
            .finish()
    }
}

impl fmt::Debug for crate::send::FocusFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FocusFacts")
            .field("panel", &self.panel)
            .field("composer_focused", &self.composer_focused)
            .field("draft_nonempty", &self.draft_nonempty)
            .field("at_tail", &self.at_tail)
            .field("window_active", &self.window_active)
            .field("covered", &self.covered)
            .finish()
    }
}

impl fmt::Debug for crate::send::ReceiptPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReceiptPermit")
            .field("account", &self.account())
            .field("room", &self.room())
            .field("thread", &self.thread())
            .field("kind", &self.kind())
            .finish()
    }
}

impl fmt::Debug for crate::send::OwnReceipt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OwnReceipt")
            .field("room", &self.room())
            .field("thread", &self.thread())
            .field("kind", &self.kind())
            .finish()
    }
}

impl fmt::Debug for crate::send::TypingStop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TypingStop")
            .field("account", &self.account())
            .finish()
    }
}

debug_variants!(crate::send::TypingEnd {
    End,
    NoneOn,
    NotOwnAccount,
});

impl fmt::Debug for crate::send::ReadMark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReadMark")
            .field("context", &self.context)
            .field("newest", &self.newest)
            .finish()
    }
}

impl fmt::Debug for crate::send::TypingOn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TypingOn")
            .field("account", &self.account)
            .field("acct", &self.acct)
            .field("room", &self.room)
            .finish()
    }
}

impl fmt::Debug for crate::send::ReceiptAsks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReceiptAsks")
            .field("read", &self.read)
            .field("stop_typing", &self.stop_typing)
            .field("typing", &self.typing)
            .finish()
    }
}

impl fmt::Debug for crate::send::ReceiptWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReceiptWatch").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::send::SendContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SendContext")
            .field("account", &self.account)
            .field("room", &self.room)
            .finish()
    }
}

impl fmt::Debug for crate::send::SendFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SendFacts")
            .field("account", &self.account)
            .field("room", &self.room)
            .field("relation", &self.relation)
            .field("confirmed_for", &self.confirmed_for)
            .finish()
    }
}

debug_variants!(crate::send::ConfirmSend {
    Never,
    FirstInSession,
    Always,
});
debug_variants!(crate::send::Refusal {
    NotOwnAccount,
    NotJoined,
    CrossContext,
    SettingUnread,
});

impl fmt::Debug for crate::send::ConfirmRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(confirm) => f.debug_tuple("Value").field(confirm).finish(),
            Self::Failed => f.write_str("Failed"),
            Self::Absent => f.write_str("Absent"),
        }
    }
}

impl fmt::Debug for crate::send::PrivacyRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(value) => f.debug_tuple("Value").field(value).finish(),
            Self::Failed => f.write_str("Failed"),
            Self::Absent => f.write_str("Absent"),
        }
    }
}

debug_variants!(crate::send::ReceiptSetting {
    None,
    Private,
    Public,
});
debug_variants!(crate::send::ReceiptGoes {
    Nowhere,
    Private,
    Public,
});

impl fmt::Debug for crate::send::ReceiptRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(setting) => f.debug_tuple("Value").field(setting).finish(),
            Self::Failed => f.write_str("Failed"),
            Self::Absent => f.write_str("Absent"),
        }
    }
}

impl fmt::Debug for crate::send::TypingStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TypingStep")
            .field("stop", &self.stop)
            .field("start", &self.start)
            .finish()
    }
}

impl fmt::Debug for crate::send::SendSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SendSession")
            .field("confirmed", &self.confirmed())
            .finish()
    }
}

impl fmt::Debug for crate::send::SendPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SendPermit")
            .field("account", &self.account())
            .field("room", &self.room())
            .finish()
    }
}

impl fmt::Debug for crate::send::SendAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Permit(permit) => f.debug_tuple("Permit").field(permit).finish(),
            Self::NeedsConfirmation => f.write_str("NeedsConfirmation"),
            Self::Refused(refusal) => f.debug_tuple("Refused").field(refusal).finish(),
        }
    }
}

// What waits behind a panel's confirmation, and what was refused (SA-15):
// the sends are the shell's own values, written as the shell writes them.
impl<T: fmt::Debug> fmt::Debug for crate::send::Held<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Held")
            .field("waits", &self.waits)
            .field("refused", &self.refused)
            .finish()
    }
}

// The notification decision (NT-1 to NT-9). A sender's name and a message's
// text are the user's correspondents' words: only their lengths are written.
debug_variants!(crate::notify::ContentLevel {
    Generic,
    Sender,
    Full,
});

impl fmt::Debug for crate::notify::ThreadReply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThreadReply")
            .field("mode", &self.mode)
            .field("subscription", &self.subscription)
            .finish()
    }
}

impl fmt::Debug for crate::notify::EventFacts<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventFacts")
            .field("account", &self.account)
            .field("room", &self.room)
            .field("event", &self.event)
            .field("sender", &self.sender)
            .field("encrypted", &self.encrypted)
            .field("push_notify", &self.push_notify)
            .field("push_highlight", &self.push_highlight)
            .field("thread", &self.thread)
            .field("sender_name", &self.sender_name.len())
            .field("body", &self.body.len())
            .field("room_name", &self.room_name.len())
            .finish()
    }
}

impl fmt::Debug for crate::notify::NotifySettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NotifySettings")
            .field("enabled", &self.enabled)
            .field("content", &self.content)
            .field("images", &self.images)
            .field("show_account", &self.show_account)
            .field("from_own_accounts", &self.from_own_accounts)
            .field("encrypted_text", &self.encrypted_text)
            .field("show_room", &self.show_room)
            .field("do_not_disturb", &self.do_not_disturb)
            .finish()
    }
}

debug_variants!(crate::notify::Silence {
    PushRules,
    Thread,
    Disabled,
    DoNotDisturb,
    OwnAccount,
    AlreadyNamed,
});

impl fmt::Debug for crate::notify::Named {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Named")
            .field("account", &self.account)
            .field("room", &self.room)
            .field("label", &self.label)
            .finish()
    }
}

impl fmt::Debug for crate::notify::SharedEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedEvent")
            .field("room", &self.room)
            .field("id", &self.id)
            .finish()
    }
}

debug_variants!(crate::notify::TitleReader { Desktop, Snapshot });

impl fmt::Debug for crate::notify::AccountNames {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountNames").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::notify::Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Shown")
            .field("event", &self.event)
            .field("account", &self.account)
            .field("room", &self.room)
            .field("content", &self.content)
            .field("images", &self.images)
            .field("show_account", &self.show_account)
            .field("encrypted_text", &self.encrypted_text)
            .field("show_room", &self.show_room)
            .finish()
    }
}

impl fmt::Debug for crate::notify::Notification<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Notification")
            .field("accounts", &self.accounts)
            .field("sender", &self.sender.map(str::len))
            .field("text", &self.text.len())
            .field("room", &self.room.map(str::len))
            .field("image", &self.image)
            .field("opens", &self.opens)
            .field("record", &self.record)
            .finish()
    }
}

impl fmt::Debug for crate::notify::NotifyAnswer<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Silent(reason) => f.debug_tuple("Silent").field(reason).finish(),
            Self::Show(notification) => f.debug_tuple("Show").field(notification).finish(),
            Self::Merge(notification) => f.debug_tuple("Merge").field(notification).finish(),
        }
    }
}

impl fmt::Debug for crate::notify::AccountCounts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountCounts")
            .field("highlights", &self.highlights)
            .field("muted", &self.muted)
            .finish()
    }
}

// What the notification path decides around the decision (NT-10 to
// NT-15): states, kinds and flags. A posted title and body hold labels, a
// sender's name and message text, so `Posted` prints their lengths.
debug_variants!(crate::notify::ListState {
    Init,
    SettingUp,
    Recovering,
    Running,
    Error,
    Terminated,
});
debug_variants!(crate::notify::FlaggedAs { Sync, Stripped });

impl fmt::Debug for crate::notify::Passed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Flagged(flagged) => f.debug_tuple("Flagged").field(flagged).finish(),
            Self::State(state) => f.debug_tuple("State").field(state).finish(),
        }
    }
}

impl fmt::Debug for crate::notify::NotifySession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NotifySession").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::notify::SessionStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionStep")
            .field("session", &self.session)
            .field("reports", &self.reports)
            .finish()
    }
}

// What is known of a gap in a room's sync and what its requests brought
// (NT-27 to NT-29): flags and a time.
impl fmt::Debug for crate::notify::FetchedEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FetchedEvent")
            .field("known", &self.known)
            .field("sent", &self.sent)
            .finish()
    }
}

impl fmt::Debug for crate::notify::GapFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GapFacts")
            .field("cut", &self.cut)
            .field("newest_sent", &self.newest_sent)
            .field("newest_known", &self.newest_known)
            .field("room_known", &self.room_known)
            .field("muted", &self.muted)
            .field("failed_since", &self.failed_since)
            .finish()
    }
}

debug_variants!(crate::notify::RoomEncryption {
    Encrypted,
    NotEncrypted,
    Unknown,
});

// "Do not disturb" and the process's delivery (NT-17, NT-19): times on a
// monotonic clock, a length and names.
impl fmt::Debug for crate::notify::DoNotDisturb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Off => f.write_str("Off"),
            Self::UntilExit => f.write_str("UntilExit"),
            Self::Timed { set_at, minutes } => f
                .debug_struct("Timed")
                .field("set_at", set_at)
                .field("minutes", minutes)
                .finish(),
        }
    }
}

debug_variants!(crate::notify::Delivery { System, Withheld });

impl<T: fmt::Debug> fmt::Debug for crate::notify::Read<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(value) => f.debug_tuple("Value").field(value).finish(),
            Self::Failed => f.write_str("Failed"),
            Self::Absent => f.write_str("Absent"),
        }
    }
}

impl fmt::Debug for crate::notify::NotifyReads {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NotifyReads")
            .field("enabled", &self.enabled)
            .field("content", &self.content)
            .field("images", &self.images)
            .field("show_account", &self.show_account)
            .field("from_own_accounts", &self.from_own_accounts)
            .field("threads_notify", &self.threads_notify)
            .field("encrypted_text", &self.encrypted_text)
            .field("show_room", &self.show_room)
            .finish()
    }
}

impl fmt::Debug for crate::notify::AsRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AsRead")
            .field("settings", &self.settings)
            .field("threads_notify", &self.threads_notify)
            .finish()
    }
}

impl fmt::Debug for crate::notify::Posted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Posted")
            .field("title", &self.title.len())
            .field("body", &self.body.len())
            .finish()
    }
}

// The navigator's lists, space edits and how a room is drawn (RL-7, RL-8,
// RL-10 to RL-26): interned accounts, rooms, spaces and pictures, power
// levels and flags.
impl fmt::Debug for crate::room_list::Tab {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Outside => f.write_str("Outside"),
            Self::Direct => f.write_str("Direct"),
            Self::Space(space) => f.debug_tuple("Space").field(space).finish(),
        }
    }
}

impl fmt::Debug for crate::room_list::TabStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Wait => f.write_str("Wait"),
            Self::Keep => f.write_str("Keep"),
            Self::Browse(tab) => f.debug_tuple("Browse").field(tab).finish(),
        }
    }
}

debug_variants!(crate::room_list::StripStep { Hold, Show });

debug_variants!(crate::room_list::Membership {
    Joined,
    Left,
    Invited,
    Knocked,
    Banned,
});

impl fmt::Debug for crate::room_list::RoomFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomFacts")
            .field("room", &self.room)
            .field("left", &self.left)
            .field("is_space", &self.is_space)
            .field("direct", &self.direct)
            .finish()
    }
}

impl fmt::Debug for crate::room_list::RoomFace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomFace")
            .field("person", &self.person)
            .field("picture", &self.picture)
            .finish()
    }
}

impl fmt::Debug for crate::room_list::SpaceList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpaceList")
            .field("space", &self.space)
            .field("top_level", &self.top_level)
            .field("rooms", &self.rooms.len())
            .finish()
    }
}

impl fmt::Debug for crate::room_list::EditorFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EditorFacts")
            .field("account", &self.account)
            .field("joined", &self.joined)
            .field("power", &self.power)
            .field("required", &self.required)
            .field("creators_unlimited", &self.creators_unlimited)
            .field("is_creator", &self.is_creator)
            .finish()
    }
}

impl fmt::Debug for crate::room_list::SpaceEditPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpaceEditPermit")
            .field("account", &self.account())
            .field("space", &self.space())
            .finish()
    }
}

debug_variants!(crate::room_list::ParentAsk {
    ChildOnly,
    Canonical,
});

debug_variants!(crate::room_list::AddRefusal { Space, Parent });

impl fmt::Debug for crate::room_list::SpaceAddPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpaceAddPermit")
            .field("account", &self.account())
            .field("space", &self.space())
            .field("child", &self.child())
            .field("parent", &self.parent())
            .finish()
    }
}

impl fmt::Debug for crate::room_list::AddModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AddModel").finish_non_exhaustive()
    }
}

// The registry check (RG-1 to RG-11). A key's name is one kyubi's own code
// declares, and still only its length is written, as for the gate's names.
debug_variants!(crate::registry::EventKind {
    MessageLike,
    State,
    RoomAccountData,
    GlobalAccountData,
    ToDevice,
    Ephemeral,
});
debug_variants!(crate::registry::RendererSlot {
    Content,
    EventType,
    MsgType,
});

impl fmt::Debug for crate::registry::KeyKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Module => f.write_str("Module"),
            Self::Event(kind) => f.debug_tuple("Event").field(kind).finish(),
            Self::Action => f.write_str("Action"),
            Self::Renderer(slot) => f.debug_tuple("Renderer").field(slot).finish(),
            Self::Command => f.write_str("Command"),
            Self::Binding => f.write_str("Binding"),
        }
    }
}

impl fmt::Debug for crate::registry::RegistryKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegistryKey")
            .field("kind", &self.kind)
            .field("name_len", &self.name.len())
            .field("context_len", &self.context.len())
            .finish()
    }
}

impl fmt::Debug for crate::registry::Duplicate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Duplicate")
            .field("index", &self.index)
            .field("first", &self.first)
            .field("kind", &self.kind)
            .finish()
    }
}

impl fmt::Debug for crate::registry::RegistryCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegistryCheck")
            .field("kept", &self.kept.len())
            .field("duplicates", &self.duplicates)
            .finish()
    }
}

debug_variants!(crate::registry::RegistryOutcome {
    Clean,
    FirstWins,
    Refuse,
});

// The modules' key contexts and key groups (RG-13 to RG-16): positions and
// a name's length, never the name.
impl fmt::Debug for crate::registry::ModuleName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModuleName")
            .field("module", &self.module)
            .field("name_len", &self.name.len())
            .finish()
    }
}

impl fmt::Debug for crate::registry::Twice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Twice")
            .field("at", &self.at)
            .field("first", &self.first)
            .finish()
    }
}

impl fmt::Debug for crate::registry::CoreDefined {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CoreDefined")
            .field("at", &self.at)
            .field("core", &self.core)
            .finish()
    }
}

impl fmt::Debug for crate::registry::ContextCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ContextCheck")
            .field("declared_twice", &self.declared_twice)
            .field("core_defined", &self.core_defined)
            .field("groups_twice", &self.groups_twice)
            .field("unknown", &self.unknown)
            .finish()
    }
}

debug_variants!(crate::registry::ContextOutcome {
    Clean,
    Diagnostic,
    Refuse,
});

// The timeline filter (EF-1 to EF-10). An event's type may come from the
// wire: lengths and counts are written, never a type string.
debug_variants!(crate::timeline::EventRole {
    Item,
    Aggregation,
    Hidden,
});

impl fmt::Debug for crate::timeline::EventTypeEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventTypeEntry")
            .field("kind", &self.kind)
            .field("name_len", &self.name.len())
            .field("role", &self.role)
            .field("module", &self.module)
            .finish()
    }
}

impl fmt::Debug for crate::timeline::EventFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventFacts")
            .field("kind", &self.kind)
            .field("event_type_len", &self.event_type.len())
            .finish()
    }
}

impl fmt::Debug for crate::timeline::ClaimSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClaimSet").finish_non_exhaustive()
    }
}

debug_variants!(crate::timeline::DiffKind {
    Append,
    Clear,
    PushFront,
    PushBack,
    PopFront,
    PopBack,
    Insert,
    Set,
    Remove,
    Truncate,
    Reset,
});

// The renderer choice (RN-1 to RN-11): shapes, flags and names of states. A
// key's name may be a type or a `msgtype` from the wire, so its length is
// written.
debug_variants!(crate::renderer::RowShape {
    Typed,
    OtherMessageLike,
    OtherState,
    UnknownMsgType,
});

impl fmt::Debug for crate::renderer::RendererKey<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RendererKey")
            .field("slot", &self.slot)
            .field("name_len", &self.name.len())
            .finish()
    }
}

impl fmt::Debug for crate::renderer::Holder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => f.write_str("None"),
            Self::Core => f.write_str("Core"),
            Self::Module { active } => f.debug_struct("Module").field("active", active).finish(),
        }
    }
}

debug_variants!(crate::renderer::FallbackReason {
    NoRenderer,
    Inactive,
    ParseFailed,
});

impl fmt::Debug for crate::renderer::Rendering {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Renderer => f.write_str("Renderer"),
            Self::Fallback(reason) => f.debug_tuple("Fallback").field(reason).finish(),
        }
    }
}

debug_variants!(crate::renderer::UnsupportedEvents { Show, Stub, Hide });
debug_variants!(crate::renderer::UnsupportedRead {
    Nothing,
    Show,
    Stub,
    Hide,
    Unknown,
});

impl fmt::Debug for crate::renderer::FallbackFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FallbackFacts")
            .field("state", &self.state)
            .field("replaces", &self.replaces)
            .field("has_body", &self.has_body)
            .field("text", &self.text.len())
            .finish()
    }
}

impl fmt::Debug for crate::renderer::FallbackRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Body => f.write_str("Body"),
            Self::Text(index) => f.debug_tuple("Text").field(index).finish(),
            Self::MessageStub => f.write_str("MessageStub"),
            Self::StateStub => f.write_str("StateStub"),
            Self::Hidden => f.write_str("Hidden"),
        }
    }
}

// A fallback row's formatted text and the source panel (RN-12 and RN-13):
// kinds and flags, never a text or a source.
debug_variants!(crate::renderer::TextKind { Plain, Html, Other });

impl fmt::Debug for crate::renderer::ParsedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotIn => f.write_str("NotIn"),
            Self::Nothing => f.write_str("Nothing"),
            Self::Text { spoiler } => f.debug_struct("Text").field("spoiler", spoiler).finish(),
        }
    }
}

debug_variants!(crate::renderer::FormattedText {
    AsIs,
    Pending,
    Empty,
    Masked,
    Clear,
});
debug_variants!(crate::renderer::MirrorRow {
    Absent,
    WithoutSource,
    WithSource,
});
debug_variants!(crate::renderer::SourceShown {
    Nothing,
    Mirror,
    Taken,
});

// The rows that take the spoiler toggle (RN-14 and RN-15).
impl fmt::Debug for crate::renderer::RowDrawer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeline => f.write_str("Timeline"),
            Self::Renderer => f.write_str("Renderer"),
            Self::Fallback { reason, row } => f
                .debug_struct("Fallback")
                .field("reason", reason)
                .field("row", row)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::renderer::SpoilerText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => f.write_str("None"),
            Self::FormattedBody => f.write_str("FormattedBody"),
            Self::Representation(index) => f.debug_tuple("Representation").field(index).finish(),
        }
    }
}

// The composer's draft (SL-1 to SL-5): offsets into the draft, never its
// text.
impl fmt::Debug for crate::composer::Draft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Message => f.write_str("Message"),
            Self::Escaped => f.write_str("Escaped"),
            Self::Command { name_end, rest } => f
                .debug_struct("Command")
                .field("name_end", name_end)
                .field("rest", rest)
                .finish(),
        }
    }
}

// The draft's mentions and edits (SL-6 to SL-9): offsets and lengths, never
// the draft's text.
impl fmt::Debug for crate::composer::Mention {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Mention")
            .field("start", &self.start)
            .field("end", &self.end)
            .finish()
    }
}

impl fmt::Debug for crate::composer::DraftEdit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DraftEdit")
            .field("start", &self.start)
            .field("end", &self.end)
            .field("inserted", &self.inserted)
            .field("mention", &self.mention)
            .finish()
    }
}

impl fmt::Debug for crate::composer::Edited {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Edited")
            .field("start", &self.start)
            .field("end", &self.end)
            .field("len", &self.len)
            .field("mentions", &self.mentions)
            .finish()
    }
}

debug_variants!(crate::composer::EditFault {
    Mentions,
    Range,
    EmptyMention,
    TooLong,
});

// What `escape` in the composer finds and does (SL-10, SL-11).
impl fmt::Debug for crate::composer::ComposerState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ComposerState")
            .field("completing", &self.completing)
            .field("editing", &self.editing)
            .field("replying", &self.replying)
            .finish()
    }
}

debug_variants!(crate::composer::EscapeStep {
    CloseMenu,
    CancelEdit,
    CancelReply,
    Leave,
});

// What `enter` in the composer finds and does (SL-12, SL-13): a key, counts
// and places in a completion menu.
debug_variants!(crate::composer::EnterKey {
    Enter,
    SecondaryEnter,
});

impl fmt::Debug for crate::composer::CompletionMenu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CompletionMenu")
            .field("entries", &self.entries)
            .field("selected", &self.selected)
            .finish()
    }
}

impl fmt::Debug for crate::composer::EnterStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Accept { entry } => f.debug_struct("Accept").field("entry", entry).finish(),
            Self::Send => f.write_str("Send"),
        }
    }
}

// Whose composer gets a text typed outside every field (SL-14, SL-15): what
// has the keys, never the text.
debug_variants!(crate::composer::Writes {
    Open,
    Closed,
    Nothing,
});

impl fmt::Debug for crate::composer::TypedOutside {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TypedOutside")
            .field("types_through", &self.types_through)
            .field("taken", &self.taken)
            .field("blank", &self.blank)
            .field("focused", &self.focused)
            .field("docked", &self.docked)
            .field("beside", &self.beside)
            .field("beside_taken", &self.beside_taken)
            .finish()
    }
}

debug_variants!(crate::composer::TypedInto {
    Focused,
    Beside,
    Refused,
    Nowhere,
});

// A module's own declaration (RG-9, RG-10): classes, kinds and flags.
debug_variants!(crate::registry::DeclaredClass {
    Homeserver,
    OtherHomeserver,
    ThirdParty,
    OperatingSystem,
});
debug_variants!(crate::registry::DeclaredSwitch {
    None,
    ModuleFlag,
    OtherSetting,
});

impl fmt::Debug for crate::registry::DeclaredEgress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeclaredEgress")
            .field("class", &self.class)
            .field("transport", &self.transport)
            .field("switch", &self.switch)
            .finish()
    }
}

debug_variants!(crate::registry::Maturity {
    Spec,
    Accepted,
    Experimental,
});
debug_variants!(crate::registry::FlagMerge {
    Replace,
    TightenOnly,
});

impl fmt::Debug for crate::registry::ModuleDeclaration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModuleDeclaration")
            .field("maturity", &self.maturity)
            .field("transport", &self.transport)
            .field("egress", &self.egress)
            .field("flag_default_on", &self.flag_default_on)
            .field("flag_merge", &self.flag_merge)
            .finish()
    }
}

impl fmt::Debug for crate::registry::DeclarationFaults {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeclarationFaults")
            .field("switch_missing", &self.switch_missing)
            .field("switch_misplaced", &self.switch_misplaced)
            .field("udp_over_http_only", &self.udp_over_http_only)
            .field("webview_undeclared", &self.webview_undeclared)
            .field("sensitive_flag_on", &self.sensitive_flag_on)
            .field("sensitive_flag_loose", &self.sensitive_flag_loose)
            .field("experimental_flag_on", &self.experimental_flag_on)
            .finish()
    }
}

debug_variants!(crate::registry::EntryQuery {
    ThirdParty,
    Udp,
    SwitchMissing,
    SwitchMisplaced,
    FlaggedThirdPartyTcp,
    FlaggedThirdPartyUdp,
});

// A module's flag as the shell found it (RG-12): kinds and flags.
debug_variants!(crate::registry::FlagDefault { On, Off, Unread });
debug_variants!(crate::registry::RegisteredMerge {
    Replace,
    DeepMerge,
    Union,
    TightenOnly,
});

impl fmt::Debug for crate::registry::FlagRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("Missing"),
            Self::Registered { default, merge } => f
                .debug_struct("Registered")
                .field("default", default)
                .field("merge", merge)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::registry::FlagFields {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FlagFields")
            .field("default_on", &self.default_on)
            .field("merge", &self.merge)
            .finish()
    }
}

// Where a space child's preview comes from (SH-8).
debug_variants!(crate::space::PreviewSource { Store, Summary });

// A space browser's lists and rows (SH-9 to SH-13): the numbers lists are
// paged under and interned room keys.
impl fmt::Debug for crate::space::ListPaging {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Idle { end } => f.debug_struct("Idle").field("end", end).finish(),
            Self::Loading => f.write_str("Loading"),
            Self::Failed => f.write_str("Failed"),
        }
    }
}

impl fmt::Debug for crate::space::Expanded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Expanded")
            .field("number", &self.number)
            .field("parent", &self.parent)
            .finish()
    }
}

impl fmt::Debug for crate::space::ShownRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShownRow")
            .field("list", &self.list)
            .field("room", &self.room)
            .finish()
    }
}

impl fmt::Debug for crate::space::HeldBy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Own => f.write_str("Own"),
            Self::Expansion(number) => f.debug_tuple("Expansion").field(number).finish(),
        }
    }
}

impl fmt::Debug for crate::space::CollapseTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CollapseTarget")
            .field("number", &self.number)
            .field("selects_parent", &self.selects_parent)
            .finish()
    }
}

debug_variants!(crate::space::ExpandAnswer {
    Expand,
    AlreadyShown,
    NotASpace,
});

// What `Open` and `Join` do with a browser's selected row (SH-15): a flag
// and a membership.
impl fmt::Debug for crate::space::SelectedChild {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SelectedChild")
            .field("is_space", &self.is_space)
            .field("membership", &self.membership)
            .finish()
    }
}

debug_variants!(crate::space::OpenAnswer {
    NothingSelected,
    Browser,
    Timeline,
    AskJoin,
});

debug_variants!(crate::space::JoinAnswer {
    NothingSelected,
    AlreadyJoined,
    AskJoin,
});

// Announcements (AN-1 to AN-8): interned keys, counts and times.
impl fmt::Debug for crate::announce::Focus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Focus")
            .field("account", &self.account)
            .field("room", &self.room)
            .finish()
    }
}

impl fmt::Debug for crate::announce::Heard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Message {
                account,
                room,
                sender,
            } => f
                .debug_struct("Message")
                .field("account", account)
                .field("room", room)
                .field("sender", sender)
                .finish(),
            Self::SendFailed { account } => f
                .debug_struct("SendFailed")
                .field("account", account)
                .finish(),
            Self::TorLost { account } => {
                f.debug_struct("TorLost").field("account", account).finish()
            }
            Self::Typing { account, room } => f
                .debug_struct("Typing")
                .field("account", account)
                .field("room", room)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::announce::Held {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Held")
            .field("account", &self.account)
            .field("room", &self.room)
            .field("count", &self.count)
            .field("sender", &self.sender)
            .field("one_sender", &self.one_sender)
            .finish()
    }
}

impl fmt::Debug for crate::announce::Waiting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Waiting")
            .field("last_polite_ms", &self.last_polite_ms)
            .field("held", &self.held)
            .finish()
    }
}

impl fmt::Debug for crate::announce::Announcement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Messages { count, sender } => f
                .debug_struct("Messages")
                .field("count", count)
                .field("sender", sender)
                .finish(),
            Self::SendFailed => f.write_str("SendFailed"),
            Self::TorLost => f.write_str("TorLost"),
        }
    }
}

debug_variants!(crate::announce::Politeness { Polite, Assertive });

// The rows a batch of timeline changes carries (AN-9): kinds, flags and
// interned keys.
debug_variants!(crate::announce::RowShows {
    Message,
    Undecryptable,
    Other,
    Virtual,
    Typed,
    OtherMessageLike,
    OtherState,
    UnknownMsgType,
});
debug_variants!(crate::announce::RowOrigin {
    Remote,
    Sending,
    Sent,
    Failed,
});
debug_variants!(crate::announce::RowDivider {
    Day,
    ReadMarker,
    Start,
});

impl fmt::Debug for crate::announce::CarriedRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CarriedRow")
            .field("diff", &self.diff)
            .field("key", &self.key)
            .field("shows", &self.shows)
            .field("own", &self.own)
            .field("origin", &self.origin)
            .field("sender", &self.sender)
            .finish()
    }
}

impl fmt::Debug for crate::announce::HeldRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeldRow")
            .field("key", &self.key)
            .field("origin", &self.origin)
            .field("divider", &self.divider)
            .finish()
    }
}

impl fmt::Debug for crate::announce::KeyMove {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyMove")
            .field("from", &self.from)
            .field("to", &self.to)
            .finish()
    }
}

impl fmt::Debug for crate::announce::SendRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SendRow")
            .field("key", &self.key)
            .field("origin", &self.origin)
            .finish()
    }
}

// When an account lost its Tor connection (AN-11).
impl fmt::Debug for crate::announce::TorWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TorWatch").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::announce::TorStepped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TorStepped")
            .field("watch", &self.watch)
            .field("lost", &self.lost)
            .finish()
    }
}

debug_variants!(crate::pins::PinEdit { Pin, Unpin });

impl fmt::Debug for crate::room_tree::TreeRoom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TreeRoom")
            .field("room", &self.room)
            .field("space", &self.space)
            .finish()
    }
}

impl fmt::Debug for crate::room_tree::SpaceChildren {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpaceChildren")
            .field("space", &self.space)
            .field("children", &self.children.len())
            .finish()
    }
}

impl fmt::Debug for crate::room_tree::TreeRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TreeRow")
            .field("room", &self.room)
            .field("space", &self.space)
            .field("depth", &self.depth)
            .field("open", &self.open)
            .field("parent", &self.parent)
            .finish()
    }
}

debug_variants!(crate::room_tree::Presence {
    None,
    Background,
    Visible
});

// The navigator's orders and the line of a room's latest message (RO-1 to
// RO-10). A room's name is content: its length is written, never its text.
debug_variants!(crate::room_order::RoomOrder {
    Recent,
    Name,
    Space
});

debug_variants!(crate::room_order::WriteScope { Account, Profile });

debug_variants!(crate::room_order::LatestSays {
    Message,
    Emote,
    Happening,
    Invitation
});

debug_variants!(crate::room_order::LatestNames {
    Nobody,
    Before,
    Begins
});

debug_variants!(crate::room_order::LatestTips {
    Always,
    AsRows,
    Never
});

// A space's own order (SO-1 to SO-8). A state names no space, and a user's
// own values are not written.
debug_variants!(crate::space_order::OrderNotice {
    Nothing,
    Refused,
    Overruled
});

impl fmt::Debug for crate::space_order::ChangePlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Space => f.write_str("Space"),
            Self::File(scope) => f.debug_tuple("File").field(scope).finish(),
        }
    }
}

impl fmt::Debug for crate::space_order::SpaceOrder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpaceOrder").finish_non_exhaustive()
    }
}

debug_model!(crate::space_order::SpaceOrderModel => "SpaceOrderModel");

// The rails (RA-1 to RA-16): the shell's own numbers, never an ID. An order is
// a text that another client may have written, so its length alone is.
debug_variants!(crate::rail_order::SpaceTab {
    Automatic,
    Shown,
    Hidden
});

impl fmt::Debug for crate::rail_order::RailSpace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RailSpace")
            .field("space", &self.space)
            .field("top_level", &self.top_level)
            .field("choice", &self.choice)
            .field("order_len", &self.order.as_ref().map(Vec::len))
            .finish()
    }
}

impl fmt::Debug for crate::rail_order::ArrangedSpace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArrangedSpace")
            .field("space", &self.space)
            .field("top_level", &self.top_level)
            .field("choice", &self.choice)
            .field("kept_len", &self.kept.as_ref().map(Vec::len))
            .field("shared_len", &self.shared.as_ref().map(Vec::len))
            .field("sent_len", &self.sent.as_ref().map(Vec::len))
            .finish()
    }
}

impl fmt::Debug for crate::rail_order::KeptOrder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unchanged => f.write_str("Unchanged"),
            Self::Keep(order) => f.debug_struct("Keep").field("len", &order.len()).finish(),
            Self::Drop => f.write_str("Drop"),
        }
    }
}

impl fmt::Debug for crate::rail_order::ShareOrderPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShareOrderPermit")
            .field("space", &self.space())
            .field("order_len", &self.order().len())
            .finish()
    }
}

impl fmt::Debug for crate::rail_order::OrderWrite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OrderWrite")
            .field("kept", &self.kept)
            .field("share", &self.share)
            .finish()
    }
}

debug_model!(
    crate::rail_order::RailSpaceModel => "RailSpaceModel",
    crate::rail_order::ArrangedModel => "ArrangedModel",
    crate::rail_order::KeptModel => "KeptModel",
    crate::rail_order::ShareModel => "ShareModel",
    crate::rail_order::ShareIssue => "ShareIssue",
);

impl fmt::Debug for crate::room_order::NamedRoom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NamedRoom")
            .field("room", &self.room)
            .field("space", &self.space)
            .field("name", &self.name.len())
            .finish()
    }
}

impl fmt::Debug for crate::announce::Announcer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Announcer").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::announce::Stepped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stepped")
            .field("say", &self.say)
            .field("wake_in_ms", &self.wake_in_ms)
            .finish_non_exhaustive()
    }
}

// kyubi-ctl's decisions (CT-1 to CT-12): flags, process IDs, times and
// places in a list. The texts are automation refs, state names, action
// names and roles, never a Matrix identifier or a message's text; they are
// written by their length all the same, as the other texts of the core.
debug_variants!(crate::ctl::EnvRoot {
    Unset,
    Empty,
    Value
});

impl fmt::Debug for crate::ctl::RootGiven {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RootGiven")
            .field("data_root", &self.data_root)
            .field("fixture", &self.fixture)
            .field("instance", &self.instance)
            .field("launch", &self.launch)
            .field("environment", &self.environment)
            .finish()
    }
}

debug_variants!(crate::ctl::RootSource {
    DataRoot,
    Named,
    Environment,
    Scan,
});

debug_variants!(crate::ctl::RootRefusal {
    DataRootWithName,
    LaunchWithDataRoot,
});

impl fmt::Debug for crate::ctl::DiscoveryFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiscoveryFile")
            .field("pid", &self.pid)
            .field("started_at", &self.started_at)
            .finish()
    }
}

debug_variants!(crate::ctl::RootSeen {
    NoDiscovery,
    Silent,
    Answered,
});

impl fmt::Debug for crate::ctl::ScanChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Use(place) => f.debug_tuple("Use").field(place).finish(),
            Self::NoInstance => f.write_str("NoInstance"),
            Self::AmbiguousInstance => f.write_str("AmbiguousInstance"),
        }
    }
}

impl fmt::Debug for crate::ctl::Scan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Scan")
            .field("live", &self.live)
            .field("choice", &self.choice)
            .finish()
    }
}

impl fmt::Debug for crate::ctl::FocusSeen<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FocusSeen")
            .field("group_len", &self.group.len())
            .field("panel", &self.panel)
            .field("view_len", &self.view.map(<[u8]>::len))
            .finish()
    }
}

impl fmt::Debug for crate::ctl::FocusRef<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Group(id) => f.debug_struct("Group").field("len", &id.len()).finish(),
            Self::Panel { id, view } => f
                .debug_struct("Panel")
                .field("id", id)
                .field("view_len", &view.map(<[u8]>::len))
                .finish(),
            Self::Other => f.write_str("Other"),
        }
    }
}

impl fmt::Debug for crate::ctl::AccountSeen<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountSeen")
            .field("reference_len", &self.reference.len())
            .field("state_len", &self.state.len())
            .finish()
    }
}

impl fmt::Debug for crate::ctl::ActionSeen<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ActionSeen")
            .field("name_len", &self.name.len())
            .field("available", &self.available)
            .finish()
    }
}

impl fmt::Debug for crate::ctl::NodeSeen<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NodeSeen")
            .field("role_len", &self.role.len())
            .field("in_panel", &self.in_panel)
            .finish()
    }
}

impl fmt::Debug for crate::ctl::PanelSeen<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PanelSeen")
            .field("id", &self.id)
            .field("view_len", &self.view.len())
            .finish()
    }
}

impl fmt::Debug for crate::ctl::LoginSeen<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginSeen")
            .field("id_len", &self.id.len())
            .field("state_len", &self.state.len())
            .finish()
    }
}

impl fmt::Debug for crate::ctl::Dialogs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Dialogs")
            .field("open", &self.open)
            .field("blocking", &self.blocking)
            .finish()
    }
}

// The timeline's list (TL-1 to TL-19): places, counts, interned row keys
// and flags.
impl fmt::Debug for crate::timeline_list::ListRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ListRow")
            .field("key", &self.key)
            .field("kind", &self.kind)
            .finish()
    }
}

impl fmt::Debug for crate::timeline_list::ListDiff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Append { count } => f.debug_struct("Append").field("count", count).finish(),
            Self::Clear => f.write_str("Clear"),
            Self::PushFront => f.write_str("PushFront"),
            Self::PushBack => f.write_str("PushBack"),
            Self::PopFront => f.write_str("PopFront"),
            Self::PopBack => f.write_str("PopBack"),
            Self::Insert { index } => f.debug_struct("Insert").field("index", index).finish(),
            Self::Set { index } => f.debug_struct("Set").field("index", index).finish(),
            Self::Remove { index } => f.debug_struct("Remove").field("index", index).finish(),
            Self::Truncate { length } => {
                f.debug_struct("Truncate").field("length", length).finish()
            }
            Self::Reset { count } => f.debug_struct("Reset").field("count", count).finish(),
        }
    }
}

impl fmt::Debug for crate::timeline_list::ListCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Splice { start, end, count } => f
                .debug_struct("Splice")
                .field("start", start)
                .field("end", end)
                .field("count", count)
                .finish(),
            Self::Replace { index } => f.debug_struct("Replace").field("index", index).finish(),
            Self::Reset { count } => f.debug_struct("Reset").field("count", count).finish(),
            Self::Nothing => f.write_str("Nothing"),
            Self::Unfit => f.write_str("Unfit"),
        }
    }
}

impl fmt::Debug for crate::timeline_list::ListStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ListStep")
            .field("call", &self.call)
            .field("len", &self.len)
            .finish()
    }
}

debug_variants!(crate::timeline_list::Move {
    Next,
    Prev,
    Oldest,
    Newest,
});

debug_variants!(crate::timeline_list::PageMove {
    HalfDown,
    HalfUp,
    Down,
    Up,
});

impl fmt::Debug for crate::timeline_list::Screen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Screen")
            .field("first", &self.first)
            .field("end", &self.end)
            .finish()
    }
}

impl fmt::Debug for crate::timeline_list::Selected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Selected")
            .field("place", &self.place)
            .field("newest", &self.newest)
            .finish()
    }
}

impl fmt::Debug for crate::timeline_list::PageSeen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PageSeen")
            .field("first_visible", &self.first_visible)
            .field("selected", &self.selected)
            .finish()
    }
}

impl fmt::Debug for crate::timeline_list::PageOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loaded { reached_start } => f
                .debug_struct("Loaded")
                .field("reached_start", reached_start)
                .finish(),
            Self::Failed => f.write_str("Failed"),
        }
    }
}

impl fmt::Debug for crate::timeline_list::PageWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PageWatch").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::timeline_list::NewerSeen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewerSeen")
            .field("visible_end", &self.visible_end)
            .field("selected", &self.selected)
            .finish()
    }
}

impl fmt::Debug for crate::timeline_list::NewerOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loaded { reached_end } => f
                .debug_struct("Loaded")
                .field("reached_end", reached_end)
                .finish(),
            Self::Failed => f.write_str("Failed"),
        }
    }
}

impl fmt::Debug for crate::timeline_list::NewerWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewerWatch").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::timeline_list::EventTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pinned(key) => f.debug_tuple("Pinned").field(key).finish(),
            Self::Thread(key) => f.debug_tuple("Thread").field(key).finish(),
            Self::Link(number) => f.debug_tuple("Link").field(number).finish(),
        }
    }
}

debug_variants!(crate::timeline_list::EventLoad {
    Asked,
    Shown,
    Failed
});

impl fmt::Debug for crate::timeline_list::EventPanel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventPanel")
            .field("account", &self.account)
            .field("room", &self.room)
            .field("target", &self.target)
            .field("number", &self.number)
            .field("load", &self.load)
            .finish()
    }
}

impl fmt::Debug for crate::timeline_list::EventOpen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Held { number, ask } => f
                .debug_struct("Held")
                .field("number", number)
                .field("ask", ask)
                .finish(),
            Self::New { number } => f.debug_struct("New").field("number", number).finish(),
            Self::Refused => f.write_str("Refused"),
        }
    }
}

// What a file gives away (MX-1 to MX-15): kinds, settings, a size and counts.
// No value a file holds comes to the core, so none can be written here. The
// files a queue holds are left out of what it writes.
debug_variants!(crate::exposure::TraceKind {
    Place,
    Time,
    Serial,
    Person,
    Software,
    Thumbnail,
    Other,
    Camera,
    Lens,
    Exposure
});
debug_variants!(crate::exposure::CheckOwn {
    Never,
    Downloaded,
    Fetch
});
debug_variants!(crate::exposure::Look { No, Here, Fetch });
debug_variants!(crate::exposure::End {
    Arrived,
    TooLarge,
    Failed
});
debug_variants!(crate::exposure::TagGroup {
    Image,
    Exif,
    Gps,
    Interop,
    Thumbnail
});
debug_variants!(crate::exposure::TrackTag {
    Make,
    Model,
    Software,
    CreateDate,
    DurationMs,
    Width,
    Height,
    Place,
    Author,
    Unknown
});

impl fmt::Debug for crate::exposure::Checks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Checks").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::exposure::Tried {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::No => f.write_str("No"),
            Self::Running => f.write_str("Running"),
            Self::Done => f.write_str("Done"),
            Self::Failed { check } => f.debug_struct("Failed").field("check", check).finish(),
        }
    }
}

impl fmt::Debug for crate::exposure::Asker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Drawn { newest } => f.debug_struct("Drawn").field("newest", newest).finish(),
            Self::Older { check, runs } => f
                .debug_struct("Older")
                .field("check", check)
                .field("runs", runs)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::exposure::LookFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LookFacts")
            .field("own", &self.own)
            .field("asked", &self.asked)
            .field("check_own", &self.check_own)
            .field("mark", &self.mark)
            .field("may_delete", &self.may_delete)
            .field("image", &self.image)
            .field("size", &self.size)
            .field("loads", &self.loads)
            .field("pending", &self.pending)
            .finish()
    }
}

impl fmt::Debug for crate::exposure::Tally {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tally")
            .field("looked", &self.looked)
            .field("places", &self.places)
            .field("others", &self.others)
            .finish()
    }
}

// The log viewer's query (LV-1 to LV-16). Names, targets, tags and terms
// are printed as lengths: a term is what the user typed.
debug_variants!(crate::log_filter::Level {
    Error,
    Warn,
    Info,
    Debug,
    Trace
});

debug_variants!(crate::log_filter::Key {
    Level,
    Name,
    Target,
    Acct,
    Age,
    Since,
    Has
});

debug_variants!(crate::log_filter::Problem {
    LoneMinus,
    EmptyValue,
    UnknownLevel,
    NotANumber,
    BadUnit,
    TooLarge
});

impl fmt::Debug for crate::log_filter::Shape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Shape")
            .field("seq", &self.seq)
            .field("time_ms", &self.time_ms)
            .field("level", &self.level)
            .field("target", &self.target.len())
            .field("name", &self.name.len())
            .field("span_fields", &self.span_fields.len())
            .field("fields", &self.fields.len())
            .field("account", &self.account.as_ref().map(Vec::len))
            .finish()
    }
}

impl fmt::Debug for crate::log_filter::Test {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use crate::log_filter::Test;
        match self {
            Test::Level(level) => f.debug_tuple("Level").field(level).finish(),
            Test::Name(p) => f.debug_tuple("Name").field(&p.len()).finish(),
            Test::Target(p) => f.debug_tuple("Target").field(&p.len()).finish(),
            Test::Account(t) => f.debug_tuple("Account").field(&t.len()).finish(),
            Test::NoAccount => f.write_str("NoAccount"),
            Test::Age(ms) => f.debug_tuple("Age").field(ms).finish(),
            Test::Since(n) => f.debug_tuple("Since").field(n).finish(),
            Test::Has(name) => f.debug_tuple("Has").field(&name.len()).finish(),
            Test::Word(w) => f.debug_tuple("Word").field(&w.len()).finish(),
        }
    }
}

impl fmt::Debug for crate::log_filter::Term {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Term")
            .field("negated", &self.negated)
            .field("test", &self.test)
            .finish()
    }
}

impl fmt::Debug for crate::log_filter::Query {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Query").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::log_filter::Malformed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Malformed")
            .field("term", &self.term)
            .field("text", &self.text.len())
            .field("problem", &self.problem)
            .finish()
    }
}

impl fmt::Debug for crate::log_filter::Parsed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Parsed")
            .field("query", &self.query)
            .field("malformed", &self.malformed)
            .finish()
    }
}

// A piece of an identifier as drawn (IE-1 to IE-7). Its texts are an
// identifier's: their lengths are printed, never the texts.
impl fmt::Debug for crate::id_escape::Piece {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Piece")
            .field("escaped", &self.escaped)
            .field("drawn_len", &self.drawn.len())
            .field("original_len", &self.original.len())
            .finish()
    }
}

// A character of a text as the emoji runs read it (EP-1 to EP-8). Its code
// is a message's: the flags are printed, never the code.
impl fmt::Debug for crate::emoji::EmojiChar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EmojiChar")
            .field("emoji", &self.emoji)
            .field("presentation", &self.presentation)
            .field("starts_cluster", &self.starts_cluster)
            .finish_non_exhaustive()
    }
}

debug_variants!(crate::emoji::TextKind { Prose, ReactionKey });
debug_variants!(crate::emoji::EmojiSetting {
    System,
    Twemoji,
    OpenMoji,
    Noto,
    Blobmoji
});
debug_variants!(crate::emoji::Face {
    Text,
    System,
    Twemoji,
    OpenMoji,
    Noto,
    Blobmoji
});

impl fmt::Debug for crate::emoji::EmojiPlatform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EmojiPlatform")
            .field("bundled_colour", &self.bundled_colour)
            .field("system_flags", &self.system_flags)
            .finish()
    }
}

impl fmt::Debug for crate::emoji::Run {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Run")
            .field("chars", &self.chars)
            .field("face", &self.face)
            .finish()
    }
}

// A setting as the settings editor's search reads it (SE-1 to SE-6): its
// text's length and its number of tags.
impl fmt::Debug for crate::settings_search::SettingEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SettingEntry")
            .field("text_len", &self.text.len())
            .field("tags", &self.tags.len())
            .finish()
    }
}

debug_variants!(crate::log_order::Column {
    Time,
    Level,
    Account,
    Event,
    Source,
    Details
});

impl fmt::Debug for crate::log_order::Sort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sort")
            .field("column", &self.column)
            .field("descending", &self.descending)
            .finish()
    }
}

// A row of the log table (LO-1 to LO-8). Its texts are the user's values in
// the clear (D155): their lengths are printed, never the texts.
impl fmt::Debug for crate::log_order::LogRow<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LogRow")
            .field("seq", &self.seq)
            .field("level", &self.level)
            .field("account", &self.account.map(<[u8]>::len))
            .field("event", &self.event.len())
            .field("source", &self.source.len())
            .field("details", &self.details.len())
            .finish()
    }
}

// A read receipt (RD-4 to RD-6). Its time says when somebody read a message:
// whether there is one is printed, never the time.
impl fmt::Debug for crate::readers::Receipt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Receipt")
            .field("user", &self.user)
            .field("timed", &self.at.is_some())
            .finish()
    }
}

impl fmt::Debug for crate::readers::Readers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Readers")
            .field("order", &self.order)
            .field("faces", &self.faces)
            .finish()
    }
}

// Profiles (PF-1 to PF-24): interned values, places, times and answers, which
// name nothing.
debug_variants!(crate::profiles::Phase {
    Inactive,
    Active,
    Stopping
});

debug_variants!(crate::profiles::ShowStep {
    Already,
    Switched,
    Started,
    Refused
});

impl fmt::Debug for crate::profiles::Wanted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unset => f.write_str("Unset"),
            Self::Unknown => f.write_str("Unknown"),
            Self::Known(p) => f.debug_tuple("Known").field(p).finish(),
        }
    }
}

impl fmt::Debug for crate::profiles::Start {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Last => f.write_str("Last"),
            Self::Ask => f.write_str("Ask"),
            Self::Named(wanted) => f.debug_tuple("Named").field(wanted).finish(),
        }
    }
}

impl fmt::Debug for crate::profiles::Launch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Activate(p) => f.debug_tuple("Activate").field(p).finish(),
            Self::Ask => f.write_str("Ask"),
            Self::Refuse => f.write_str("Refuse"),
        }
    }
}

impl fmt::Debug for crate::profiles::UnloadStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused => f.write_str("Refused"),
            Self::Stop {
                next,
                shown_changes,
            } => f
                .debug_struct("Stop")
                .field("next", next)
                .field("shown_changes", shown_changes)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::profiles::MoveStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused => f.write_str("Refused"),
            Self::Go { stop, start } => f
                .debug_struct("Go")
                .field("stop", stop)
                .field("start", start)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::profiles::ProfileDraw {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProfileDraw")
            .field("profile", &self.profile)
            .field("seed", &self.seed)
            .finish()
    }
}

impl fmt::Debug for crate::profiles::ProfileStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProfileStep")
            .field("profile", &self.profile)
            .field("at", &self.at)
            .finish()
    }
}

impl fmt::Debug for crate::profiles::Exit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Direct => f.write_str("Direct"),
            Self::Proxy(n) => f.debug_tuple("Proxy").field(n).finish(),
            Self::Isolated => f.write_str("Isolated"),
        }
    }
}

impl fmt::Debug for crate::profiles::AccountFate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unchosen => f.write_str("Unchosen"),
            Self::Move(it) => f.debug_tuple("Move").field(it).finish(),
            Self::Remove => f.write_str("Remove"),
        }
    }
}

impl fmt::Debug for crate::profiles::LeavingAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LeavingAccount")
            .field("fate", &self.fate)
            .field("keys_at_stake", &self.keys_at_stake)
            .field("loss_confirmed", &self.loss_confirmed)
            .finish()
    }
}

impl fmt::Debug for crate::profiles::RenameFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RenameFacts")
            .field("name_changes", &self.name_changes)
            .field("accounts_busy", &self.accounts_busy)
            .finish()
    }
}

impl fmt::Debug for crate::profiles::DeletionFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeletionFacts")
            .field("is_default", &self.is_default)
            .field("extended", &self.extended)
            .field("accounts_busy", &self.accounts_busy)
            .finish()
    }
}

impl fmt::Debug for crate::profiles::WorkRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => f.write_str("Busy"),
            Self::IsDefault => f.write_str("IsDefault"),
            Self::Extended => f.write_str("Extended"),
            Self::Stopping => f.write_str("Stopping"),
            Self::AccountsBusy => f.write_str("AccountsBusy"),
            Self::Unsettled { left } => f.debug_struct("Unsettled").field("left", left).finish(),
            Self::NotConnected => f.write_str("NotConnected"),
            Self::MoveToItself => f.write_str("MoveToItself"),
            Self::MoveToStopping => f.write_str("MoveToStopping"),
            Self::KeyLossUnconfirmed => f.write_str("KeyLossUnconfirmed"),
        }
    }
}

impl fmt::Debug for crate::profiles::WorkStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disconnect => f.write_str("Disconnect"),
            Self::Copy => f.write_str("Copy"),
            Self::WriteRegistry => f.write_str("WriteRegistry"),
            Self::References => f.write_str("References"),
            Self::DropOld => f.write_str("DropOld"),
            Self::TakeCopyAway => f.write_str("TakeCopyAway"),
            Self::Reconnect { shown, renamed } => f
                .debug_struct("Reconnect")
                .field("shown", shown)
                .field("renamed", renamed)
                .finish(),
            Self::Remove {
                account,
                loss_confirmed,
            } => f
                .debug_struct("Remove")
                .field("account", account)
                .field("loss_confirmed", loss_confirmed)
                .finish(),
            Self::MoveAll => f.write_str("MoveAll"),
            Self::EraseLayout => f.write_str("EraseLayout"),
            Self::ClearStart => f.write_str("ClearStart"),
            Self::EraseSettings => f.write_str("EraseSettings"),
            Self::MoveAccount => f.write_str("MoveAccount"),
        }
    }
}

impl fmt::Debug for crate::profiles::StepEnd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failed => f.write_str("Failed"),
            Self::Done { left } => f.debug_struct("Done").field("left", left).finish(),
        }
    }
}

impl fmt::Debug for crate::profiles::WorkHalt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failed(it) => f.debug_tuple("Failed").field(it).finish(),
            Self::NotInactive => f.write_str("NotInactive"),
            Self::TargetStopping => f.write_str("TargetStopping"),
            Self::AccountsLeft { left } => {
                f.debug_struct("AccountsLeft").field("left", left).finish()
            }
        }
    }
}

impl fmt::Debug for crate::profiles::WorkEnd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Renamed {
                references_left,
                old_left,
                not_reconnected,
            } => f
                .debug_struct("Renamed")
                .field("references_left", references_left)
                .field("old_left", old_left)
                .field("not_reconnected", not_reconnected)
                .finish(),
            Self::NotRenamed {
                why,
                copy_left,
                not_reconnected,
            } => f
                .debug_struct("NotRenamed")
                .field("why", why)
                .field("copy_left", copy_left)
                .field("not_reconnected", not_reconnected)
                .finish(),
            Self::Deleted { moved } => f.debug_struct("Deleted").field("moved", moved).finish(),
            Self::DeletedWithAccountsLeft { left, moved } => f
                .debug_struct("DeletedWithAccountsLeft")
                .field("left", left)
                .field("moved", moved)
                .finish(),
            Self::NotDeleted { why, moved } => f
                .debug_struct("NotDeleted")
                .field("why", why)
                .field("moved", moved)
                .finish(),
            Self::Moved => f.write_str("Moved"),
            Self::NotMoved => f.write_str("NotMoved"),
            Self::GivenUp { step, moved } => f
                .debug_struct("GivenUp")
                .field("step", step)
                .field("moved", moved)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::profiles::RenameRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RenameRun")
            .field("was", &self.was)
            .field("step", &self.step)
            .field("so_far", &self.so_far)
            .finish()
    }
}

impl fmt::Debug for crate::profiles::WorkTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkTicket")
            .field("profile", &self.profile())
            .field("step", &self.step())
            .finish()
    }
}

impl fmt::Debug for crate::profiles::RenameStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LabelOnly => f.write_str("LabelOnly"),
            Self::Do(it) => f.debug_tuple("Do").field(it).finish(),
        }
    }
}

impl fmt::Debug for crate::profiles::WorkNext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Do(it) => f.debug_tuple("Do").field(it).finish(),
            Self::Ended(it) => f.debug_tuple("Ended").field(it).finish(),
            Self::NotRunning => f.write_str("NotRunning"),
        }
    }
}

impl fmt::Debug for crate::profiles::Work {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Work")
            .field("running", &self.running())
            .finish()
    }
}

impl fmt::Debug for crate::profiles::Profiles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Profiles")
            .field("active", &self.active())
            .finish()
    }
}

// When an account is connected (CW-1 to CW-18): variants, flags, counts and
// interned values. What a wait is drawn from, how long it is and when a
// profile ended are not printed: they say when the user was at the machine.
debug_variants!(crate::connect_when::StartMode {
    Auto,
    Paused,
    OnDemand,
    Unread
});

debug_variants!(crate::connect_when::Resting {
    ByHand,
    EachTime,
    UntilTurnedTo,
    ModeUnread
});

debug_variants!(crate::connect_when::Cause {
    Connect,
    FocusMoved,
    PanelOpened,
    Chosen,
    FocusFell,
    WindowRestored,
    WindowActivated,
    Notification,
    PointerOver,
    Timer
});

debug_model!(
    crate::connect_when::Held => "Held",
    crate::connect_when::Event => "Event",
    crate::connect_when::apart::Kept => "Kept",
    crate::connect_when::apart::Step => "Step",
);

impl fmt::Debug for crate::connect_when::Begin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Starts => f.write_str("Starts"),
            Self::Locked => f.write_str("Locked"),
            Self::Rests(why) => f.debug_tuple("Rests").field(why).finish(),
        }
    }
}

impl fmt::Debug for crate::connect_when::Act {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PausedByHand => f.write_str("PausedByHand"),
            Self::PausedByItself => f.write_str("PausedByItself"),
            Self::Connected { keys } => f.debug_struct("Connected").field("keys", keys).finish(),
            Self::SignedIn { same_device } => f
                .debug_struct("SignedIn")
                .field("same_device", same_device)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::connect_when::Standing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Standing")
            .field("state", &self.state)
            .field("enabled", &self.enabled)
            .finish()
    }
}

impl fmt::Debug for crate::connect_when::IdleFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IdleFacts")
            .field("state", &self.state)
            .field("mode", &self.mode)
            .field("limit_minutes", &self.limit_minutes)
            .field("focused", &self.focused)
            .field("busy", &self.busy)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::connect_when::IdleStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Never => "Never",
            Self::Pause => "Pause",
            Self::LookIn(_) => "LookIn",
        })
    }
}

impl fmt::Debug for crate::connect_when::apart::WaitDraw {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WaitDraw")
            .field("from_minutes", &self.from_minutes)
            .field("to_minutes", &self.to_minutes)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::connect_when::apart::Ended {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ended")
            .field("profile", &self.profile)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::connect_when::apart::Waiting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Waiting")
            .field("profile", &self.profile)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::connect_when::apart::AskStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Already => f.write_str("Already"),
            Self::Switched => f.write_str("Switched"),
            Self::Started { ends } => f.debug_struct("Started").field("ends", ends).finish(),
            Self::Refused => f.write_str("Refused"),
            Self::Ask(others) => f.debug_tuple("Ask").field(others).finish(),
            Self::Waits { disconnect, ends } => f
                .debug_struct("Waits")
                .field("disconnect", &disconnect.len())
                .field("ends", ends)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::connect_when::apart::Held {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nobody => f.write_str("Nobody"),
            Self::ForAnother(p) => f.debug_tuple("ForAnother").field(p).finish(),
            Self::For(p, _) => f.debug_tuple("For").field(p).finish_non_exhaustive(),
        }
    }
}

impl fmt::Debug for crate::connect_when::apart::Connections {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Connections")
            .field("table", self.table())
            .finish_non_exhaustive()
    }
}

debug_variants!(crate::wrong_account::Act {
    Message,
    Reaction,
    Poll,
    Pin,
    Invite,
    SpaceEdit,
    NewRoom,
    Join,
    Leave,
    Report,
    Verify,
    ReadReceipt,
    Typing,
});
debug_variants!(crate::wrong_account::ActRefusal { ReadOnly, Unread });
debug_variants!(crate::wrong_account::PasteCheck {
    OtherAccount,
    OtherProfile,
    Never
});
debug_variants!(crate::wrong_account::PasteAnswer { Paste, Ask });

impl fmt::Debug for crate::wrong_account::ActAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Allowed => f.write_str("Allowed"),
            Self::Private => f.write_str("Private"),
            Self::Withheld => f.write_str("Withheld"),
            Self::Refused(why) => f.debug_tuple("Refused").field(why).finish(),
        }
    }
}

impl fmt::Debug for crate::wrong_account::PasteRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(check) => f.debug_tuple("Value").field(check).finish(),
            Self::Failed => f.write_str("Failed"),
        }
    }
}

// A copy or a composer (WA-5): the shell's key of a profile, never its name,
// and an `acct-id`.
impl fmt::Debug for crate::wrong_account::Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Place")
            .field("profile", &self.profile)
            .field("account", &self.account)
            .finish()
    }
}

// A copy's note (WA-7). Which accounts were allowed to paste it links them:
// how many is printed, never which.
impl fmt::Debug for crate::wrong_account::CopyNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CopyNote")
            .field("from", &self.from)
            .field("allowed", &self.allowed.len())
            .finish()
    }
}

// A message a search found (MS-5). Its time says when somebody sent a
// message, so it is left out; the number is the shell's own.
impl fmt::Debug for crate::message_search::Hit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Hit")
            .field("message", &self.message)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::message_search::Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Span")
            .field("start", &self.start)
            .field("end", &self.end)
            .finish()
    }
}

// An edit of a message (MS-9), without its time, as a hit is.
impl fmt::Debug for crate::message_search::EditSeen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EditSeen")
            .field("valid", &self.valid)
            .finish_non_exhaustive()
    }
}

// Days, moments and what is left of a query (MS-15 to MS-18) are what the user
// typed, so only what they ask for in general is said.
impl fmt::Debug for crate::message_search::Day {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Day").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::message_search::Period {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Period").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::message_search::Narrowing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Narrowing")
            .field("narrows", &self.narrows)
            .field("first", &self.first.is_some())
            .field("end", &self.end.is_some())
            .field("unread", &self.unread)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::message_search::Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Account => "Account",
            Self::Room => "Room",
        })
    }
}

impl fmt::Debug for crate::message_search::Stretch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stretch")
            .field("from", &self.from.is_some())
            .field("until", &self.until.is_some())
            .finish()
    }
}

// The results of several accounts (MS-19), as a hit is.
impl fmt::Debug for crate::message_search::Joined {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Joined")
            .field("hits", &self.hits)
            .field("different", &self.different)
            .finish()
    }
}

// How much accounts found (MS-21): counts.
impl fmt::Debug for crate::message_search::Tally {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tally")
            .field("found", &self.found)
            .field("listed", &self.listed)
            .finish()
    }
}

impl fmt::Debug for crate::message_search::Total {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Total")
            .field("most", &self.most)
            .field("exact", &self.exact)
            .finish()
    }
}

// A piece of a copy (PC-1 to PC-9): byte offsets and a flag, no text.
impl fmt::Debug for crate::copied::Piece {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Piece")
            .field("from", &self.from)
            .field("to", &self.to)
            .field("masked", &self.masked)
            .finish()
    }
}

// A paste (PM-1 to PM-5) and the shape of a formatted copy (FC-1 to FC-12):
// flags, counts and places, no text.
debug_variants!(crate::rich_paste::PutIn { Markdown, Text });
debug_variants!(crate::formatted_copy::CopyShape {
    Plain,
    Inline,
    Blocks
});

impl fmt::Debug for crate::rich_paste::PasteInto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PasteInto")
            .field("plain", &self.plain)
            .field("composer", &self.composer)
            .field("markdown", &self.markdown)
            .field("command", &self.command)
            .field("code", &self.code)
            .finish()
    }
}

impl fmt::Debug for crate::rich_paste::Found {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Refused => f.write_str("Refused"),
            Self::Read {
                formatted,
                faithful,
            } => f
                .debug_struct("Read")
                .field("formatted", formatted)
                .field("faithful", faithful)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::rich_paste::Beside {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Beside")
            .field("text", &self.text)
            .field("ends", &self.ends)
            .finish()
    }
}

impl fmt::Debug for crate::formatted_copy::PartFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PartFacts")
            .field("bare", &self.bare)
            .field("marked", &self.marked)
            .finish()
    }
}

impl fmt::Debug for crate::formatted_copy::Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open { part, level } => f
                .debug_struct("Open")
                .field("part", part)
                .field("level", level)
                .finish(),
            Self::Part { part } => f.debug_struct("Part").field("part", part).finish(),
            Self::Close => f.write_str("Close"),
        }
    }
}

// The command language (CL-1 to CL-22). A table is the command's own; an
// offset into the draft, a place in the table or in the mentions and a name of
// a mistake say nothing of the text.
debug_variants!(crate::command::Takes { Nothing, One, Many });
debug_variants!(crate::command::Target {
    User,
    Room,
    Pattern,
    Bare
});

impl fmt::Debug for crate::command::Flag<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Flag")
            .field("long", &String::from_utf8_lossy(self.long))
            .field("short", &self.short.map(char::from))
            .field("takes", &self.takes)
            .finish()
    }
}

impl fmt::Debug for crate::command::Arguments {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => f.write_str("None"),
            Self::People { least, most } => f
                .debug_struct("People")
                .field("least", least)
                .field("most", most)
                .finish(),
            Self::Rooms { least, most } => f
                .debug_struct("Rooms")
                .field("least", least)
                .field("most", most)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::command::Follows {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Message { needed } => f.debug_struct("Message").field("needed", needed).finish(),
            Self::Reason { needed, flag } => f
                .debug_struct("Reason")
                .field("needed", needed)
                .field("flag", flag)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::command::Table<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Table")
            .field("flags", &self.flags)
            .field("arguments", &self.arguments)
            .field("follows", &self.follows)
            .finish()
    }
}

impl fmt::Debug for crate::command::Holds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text => f.write_str("Text"),
            Self::Mention(place) => f.debug_tuple("Mention").field(place).finish(),
            Self::Mixed => f.write_str("Mixed"),
        }
    }
}

impl fmt::Debug for crate::command::Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Span")
            .field("start", &self.start)
            .field("end", &self.end)
            .field("holds", &self.holds)
            .finish()
    }
}

impl fmt::Debug for crate::command::Given {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Given")
            .field("flag", &self.flag)
            .field("value", &self.value)
            .finish()
    }
}

impl fmt::Debug for crate::command::Reading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reading")
            .field("flags", &self.flags)
            .field("args", &self.args)
            .field("rest", &self.rest)
            .finish()
    }
}

impl fmt::Debug for crate::command::MistakeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (name, flag) = match self {
            Self::UnknownFlag => ("UnknownFlag", None),
            Self::AmbiguousFlag => ("AmbiguousFlag", None),
            Self::MissingValue { flag } => ("MissingValue", Some(flag)),
            Self::UnwantedValue { flag } => ("UnwantedValue", Some(flag)),
            Self::RepeatedFlag { flag } => ("RepeatedFlag", Some(flag)),
            Self::DashValue { flag } => ("DashValue", Some(flag)),
            Self::UnclosedQuote { flag } => ("UnclosedQuote", Some(flag)),
            Self::TextBehindQuote { flag } => ("TextBehindQuote", Some(flag)),
            Self::FlagInReason => ("FlagInReason", None),
            Self::ReasonTwice { flag } => ("ReasonTwice", Some(flag)),
            Self::TooMany => ("TooMany", None),
            Self::NoPlace => ("NoPlace", None),
            Self::MissingArguments => ("MissingArguments", None),
            Self::MissingMessage => ("MissingMessage", None),
            Self::MissingReason => ("MissingReason", None),
            Self::Malformed => ("Malformed", None),
        };
        match flag {
            Some(flag) => f.debug_struct(name).field("flag", flag).finish(),
            None => f.write_str(name),
        }
    }
}

impl fmt::Debug for crate::command::Mistake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Mistake")
            .field("kind", &self.kind)
            .field("span", &self.span)
            .finish()
    }
}

impl fmt::Debug for crate::command::Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Flag { start } => f.debug_struct("Flag").field("start", start).finish(),
            Self::Value { flag, start } => f
                .debug_struct("Value")
                .field("flag", flag)
                .field("start", start)
                .finish(),
            Self::Argument { start } => f.debug_struct("Argument").field("start", start).finish(),
            Self::Between { argument } => f
                .debug_struct("Between")
                .field("argument", argument)
                .finish(),
            Self::Rest { start } => f.debug_struct("Rest").field("start", start).finish(),
        }
    }
}

impl fmt::Debug for crate::command::Spot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Spot")
            .field("place", &self.place)
            .field("open", &self.open)
            .finish()
    }
}

impl fmt::Debug for crate::command::Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Name")
            .field("start", &self.start)
            .field("end", &self.end)
            .finish()
    }
}

// The person panel's decisions (PV-1 to PV-39): flags, names, places in the
// profile's list and the numbers the shell gives rooms, which say nothing of who
// the person is or which rooms they are.
impl fmt::Debug for crate::person::Cause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Opened => "Opened",
            Self::Refreshed => "Refreshed",
            Self::Restored => "Restored",
            Self::KeysAsked => "KeysAsked",
        })
    }
}

debug_variants!(crate::person::OthersAsk {
    Never,
    OnRefresh,
    Always
});

impl fmt::Debug for crate::person::PersonFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PersonFacts")
            .field("own", &self.own)
            .field("mutual_offered", &self.mutual_offered)
            .field("devices_followed", &self.devices_followed)
            .finish()
    }
}

impl fmt::Debug for crate::person::PersonAsk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PersonAsk")
            .field("profile", &self.profile)
            .field("mutual", &self.mutual)
            .field("devices", &self.devices)
            .finish()
    }
}

impl fmt::Debug for crate::person::RoomSeen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomSeen")
            .field("joined", &self.joined)
            .field("here", &self.here)
            .field("said", &self.said)
            .finish()
    }
}

impl fmt::Debug for crate::person::SendTo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::All => "All",
            Self::CrossSigned => "CrossSigned",
            Self::Verified => "Verified",
        })
    }
}

impl fmt::Debug for crate::person::OwnIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Missing => "Missing",
            Self::Unverified => "Unverified",
            Self::Verified => "Verified",
        })
    }
}

impl fmt::Debug for crate::person::OwnerIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Missing => "Missing",
            Self::Current => "Current",
            Self::Changed => "Changed",
        })
    }
}

impl fmt::Debug for crate::person::Trust {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unset => "Unset",
            Self::Verified => "Verified",
            Self::Ignored => "Ignored",
            Self::Blocked => "Blocked",
        })
    }
}

impl fmt::Debug for crate::person::PersonDevice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PersonDevice")
            .field("this", &self.this)
            .field("own_user", &self.own_user)
            .field("signed", &self.signed)
            .field("verified", &self.verified)
            .field("trust", &self.trust)
            .field("dehydrated", &self.dehydrated)
            .finish()
    }
}

impl fmt::Debug for crate::person::Unsent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoOwnIdentity => "NoOwnIdentity",
            Self::OwnUnverified => "OwnUnverified",
            Self::OwnerChanged => "OwnerChanged",
        })
    }
}

impl fmt::Debug for crate::person::DeviceReads {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Reads => f.write_str("Reads"),
            Self::NotSigned => f.write_str("NotSigned"),
            Self::NotVerified => f.write_str("NotVerified"),
            Self::Blocked => f.write_str("Blocked"),
            Self::IdentityChanged => f.write_str("IdentityChanged"),
            Self::OnRequest => f.write_str("OnRequest"),
            Self::NothingSent(why) => f.debug_tuple("NothingSent").field(why).finish(),
        }
    }
}

impl fmt::Debug for crate::person::Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Bio => "Bio",
            Self::Other => "Other",
        })
    }
}

debug_variants!(crate::device_trust::DeviceTrust {
    Blocked,
    NotSigned,
    OwnerChanged,
    OwnUnverified,
    Signed,
    Verified
});
debug_variants!(crate::device_trust::ThisDevice {
    Unknown,
    Verified,
    NotVerified
});

debug_variants!(crate::own_master::OwnRefusal {
    OtherUser,
    NotOneKey,
    OtherPerson,
    OtherComparison,
    OtherKey,
    OnlySent,
    NoEvidence
});
debug_variants!(crate::own_master::Came {
    Made,
    Recovered,
    Found,
    Sent
});
debug_variants!(crate::own_master::Verdict {
    Trusted,
    NotTrusted,
    Disagree
});
debug_variants!(crate::trust_chain::Payload {
    RoomKey,
    History,
    WholeKey,
    Secret,
    Nothing,
    Unknown
});
debug_variants!(crate::trust_chain::GiveRefusal {
    NoRule,
    Blocked,
    NoOwnMaster,
    NotOwn,
    OwnerChanged,
    NotSigned,
    NotVerified
});
debug_variants!(crate::trust_chain::Sender {
    Verified,
    Changed,
    Signed,
    Unknown
});

// Keys, user IDs and device IDs are identifiers: none is written out.
debug_model!(
    crate::own_master::Key => "Key",
    crate::own_master::NamedKey => "NamedKey",
    crate::own_master::Held => "Held",
    crate::own_master::Arrival => "Arrival",
    crate::own_master::Comparison<'_> => "Comparison",
    crate::own_master::OwnFacts<'_> => "OwnFacts",
    crate::own_master::OwnMaster => "OwnMaster",
    crate::trust_chain::Says<'_> => "Says",
    crate::trust_chain::SaysModel => "SaysModel",
    crate::trust_chain::Checked<'_> => "Checked",
    crate::trust_chain::Recipient<'_> => "Recipient",
    crate::trust_chain::Owner => "Owner",
    crate::trust_chain::Heard<'_> => "Heard",
);

debug_variants!(crate::inbox::Tab {
    Messages,
    Invites,
    Requests,
    Removals
});

impl fmt::Debug for crate::person::Local {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Local")
            .field("gone", &self.gone)
            .field("online", &self.online)
            .field("itself", &self.itself)
            .field("same_server", &self.same_server)
            .field("follows", &self.follows)
            .finish()
    }
}

impl fmt::Debug for crate::person::Through {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Through")
            .field("rooms", &self.rooms)
            .field("names", &self.names)
            .finish()
    }
}

impl fmt::Debug for crate::person::LookFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LookFacts")
            .field("online", &self.online)
            .field("own", &self.own)
            .field("mutual_offered", &self.mutual_offered)
            .field("follows", &self.follows)
            .field("names", &self.names)
            .field("rooms", &self.rooms)
            .finish()
    }
}

impl fmt::Debug for crate::person::LookAsk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LookAsk")
            .field("mutual", &self.mutual)
            .field("names", &self.names)
            .finish()
    }
}

impl fmt::Debug for crate::person::In {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("In")
            .field("room", &self.room)
            .field("account", &self.account)
            .field("person", &self.person)
            .finish()
    }
}

impl fmt::Debug for crate::person::SharedRoom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedRoom")
            .field("room", &self.room)
            .field("opens", &self.opens)
            .field("accounts", &self.accounts)
            .finish()
    }
}

debug_variants!(crate::person::BlockAct { Set, Lift });
debug_variants!(crate::person::DevicesAsked {
    Not,
    Answered,
    Failed
});
debug_variants!(crate::person::BlockFailure {
    Offline,
    RequestFailed,
    NotListed,
    Store
});

impl fmt::Debug for crate::person::Held {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable => f.write_str("Unreadable"),
            Self::Missing => f.write_str("Missing"),
            Self::Known(trust) => f.debug_tuple("Known").field(trust).finish(),
        }
    }
}

impl fmt::Debug for crate::person::BlockStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Done => f.write_str("Done"),
            Self::Dropped => f.write_str("Dropped"),
            Self::SetBlocked => f.write_str("SetBlocked"),
            Self::SetUnset => f.write_str("SetUnset"),
            Self::AskDevices => f.write_str("AskDevices"),
            Self::GiveUp(why) => f.debug_tuple("GiveUp").field(why).finish(),
        }
    }
}

debug_variants!(crate::inbox::Filter {
    All,
    Mentions,
    Direct,
    Threads,
    Invites
});

impl fmt::Debug for crate::inbox::View {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("View")
            .field("tab", &self.tab)
            .field("filter", &self.filter)
            .field("show_read", &self.show_read)
            .finish()
    }
}

impl fmt::Debug for crate::inbox::Turn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tab(tab) => f.debug_tuple("Tab").field(tab).finish(),
            Self::NextTab => f.write_str("NextTab"),
            Self::PrevTab => f.write_str("PrevTab"),
            Self::Filter(filter) => f.debug_tuple("Filter").field(filter).finish(),
            Self::NextFilter => f.write_str("NextFilter"),
            Self::PrevFilter => f.write_str("PrevFilter"),
            Self::ShowRead => f.write_str("ShowRead"),
        }
    }
}

// The inbox's messages, rooms, groups and rows (IB-1 to IB-21): interned
// keys, counts, flags and times.
impl fmt::Debug for crate::inbox::Note {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Note")
            .field("event", &self.event)
            .field("account", &self.account)
            .field("room", &self.room)
            .field("mention", &self.mention)
            .field("loud", &self.loud)
            .field("thread", &self.thread)
            .field("at", &self.at)
            .field("done", &self.done)
            .field("stands", &self.stands)
            .field("out", &self.out)
            .finish()
    }
}

impl fmt::Debug for crate::inbox::InboxRoom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InboxRoom")
            .field("account", &self.account)
            .field("room", &self.room)
            .field("direct", &self.direct)
            .field("invited", &self.invited)
            .field("muted", &self.muted)
            .field("silenced", &self.silenced)
            .field("mentions_only", &self.mentions_only)
            .field("whole", &self.whole)
            .field("further", &self.further)
            .field("unread", &self.unread)
            .field("missing", &self.missing)
            .field("missing_mentions", &self.missing_mentions)
            .field("at", &self.at)
            .finish()
    }
}

impl fmt::Debug for crate::inbox::Receipt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Whole => f.write_str("Whole"),
            Self::Main => f.write_str("Main"),
            Self::Thread(root) => f.debug_tuple("Thread").field(root).finish(),
        }
    }
}

impl fmt::Debug for crate::inbox::Group {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Group")
            .field("room", &self.room)
            .field("unread", &self.unread)
            .field("mention", &self.mention)
            .field("mentions", &self.mentions)
            .field("notes", &self.notes)
            .field("more", &self.more)
            .field("further", &self.further)
            .field("opens", &self.opens)
            .finish()
    }
}

impl fmt::Debug for crate::inbox::Waiting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Waiting")
            .field("count", &self.count)
            .field("mention", &self.mention)
            .finish()
    }
}

impl fmt::Debug for crate::inbox::Answers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Answers")
            .field("lets_in", &self.lets_in)
            .field("turns_down", &self.turns_down)
            .field("bans", &self.bans)
            .field("off", &self.off)
            .finish()
    }
}

debug_variants!(crate::inbox::Settle {
    Moved,
    Chosen,
    Pressed
});

impl fmt::Debug for crate::inbox::Row {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Room { account, room } => f
                .debug_struct("Room")
                .field("account", account)
                .field("room", room)
                .finish(),
            Self::Note { event } => f.debug_struct("Note").field("event", event).finish(),
            Self::More { account, room } => f
                .debug_struct("More")
                .field("account", account)
                .field("room", room)
                .finish(),
            Self::Older { account, room } => f
                .debug_struct("Older")
                .field("account", account)
                .field("room", room)
                .finish(),
            Self::Bans => f.write_str("Bans"),
            Self::Unchecked => f.write_str("Unchecked"),
            Self::Request { room, user } => f
                .debug_struct("Request")
                .field("room", room)
                .field("user", user)
                .finish(),
        }
    }
}

// Rooms an account was put out of (IB-26 to IB-29): interned keys, times and
// flags. Who did it and why is not in these types.
debug_variants!(crate::inbox::removal::Hand {
    Own,
    Profile,
    Other,
    Unknown
});
debug_variants!(crate::inbox::removal::How {
    Removed,
    Banned,
    Ended
});

impl fmt::Debug for crate::inbox::removal::Heard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Heard")
            .field("room", &self.room)
            .field("event", &self.event)
            .field("at", &self.at)
            .field("before", &self.before)
            .field("now", &self.now)
            .field("by", &self.by)
            .field("recent", &self.recent)
            .finish()
    }
}

impl fmt::Debug for crate::inbox::removal::Removal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Removal")
            .field("room", &self.room)
            .field("event", &self.event)
            .field("at", &self.at)
            .field("how", &self.how)
            .field("seen", &self.seen)
            .field("lifted", &self.lifted)
            .finish()
    }
}

impl fmt::Debug for crate::inbox::removal::Stepped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stepped")
            .field("list", &self.list)
            .field("told", &self.told)
            .field("notifies", &self.notifies)
            .finish()
    }
}

// The bans from rooms an account was never in (IB-30, IB-31): as above.
impl fmt::Debug for crate::inbox::other_bans::Sorted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sorted")
            .field("told", &self.told)
            .field("quiet", &self.quiet)
            .field("notifies", &self.notifies)
            .finish()
    }
}

impl fmt::Debug for crate::inbox::other_bans::OtherBan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OtherBan")
            .field("at", &self.at)
            .field("seen", &self.seen)
            .field("muted", &self.muted)
            .finish()
    }
}

// Deletions of the account's own messages (IB-35, IB-36): interned keys,
// numbers for a person and a reason, flags and times.
debug_variants!(crate::inbox::deletions::Kind {
    Message,
    Unclear,
    Other,
});

impl fmt::Debug for crate::inbox::deletions::Deleted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Deleted")
            .field("room", &self.room)
            .field("event", &self.event)
            .field("deletion", &self.deletion)
            .field("at", &self.at)
            .field("by", &self.by)
            .field("own", &self.own)
            .field("kind", &self.kind)
            .field("already", &self.already)
            .field("lists", &self.lists)
            .field("person", &self.person)
            .field("reason", &self.reason)
            .finish()
    }
}

impl fmt::Debug for crate::inbox::deletions::Deletion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Deletion")
            .field("room", &self.room)
            .field("event", &self.event)
            .field("deletion", &self.deletion)
            .field("at", &self.at)
            .field("person", &self.person)
            .field("reason", &self.reason)
            .field("run", &self.run)
            .field("seen", &self.seen)
            .finish()
    }
}

impl fmt::Debug for crate::inbox::deletions::Told {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Told")
            .field("list", &self.list)
            .field("new", &self.new)
            .finish()
    }
}

impl fmt::Debug for crate::inbox::deletions::Run {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Run")
            .field("places", &self.places)
            .field("room", &self.room)
            .field("at", &self.at)
            .field("key", &self.key)
            .field("seen", &self.seen)
            .finish()
    }
}

// Looking for what waits after a start (IB-15 to IB-18): places, counts and
// flags, and the interned roots of threads.
debug_variants!(crate::inbox::look::LookNext { Ask, Done, Further });

impl fmt::Debug for crate::inbox::look::RoomCount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Notifying(count) => f.debug_tuple("Notifying").field(count).finish(),
            Self::Mentions(count) => f.debug_tuple("Mentions").field(count).finish(),
        }
    }
}

impl fmt::Debug for crate::inbox::look::LookRoom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LookRoom")
            .field("muted", &self.muted)
            .field("level", &self.level)
            .field("homeserver", &self.homeserver)
            .field("beyond_mentions", &self.beyond_mentions)
            .field("encrypted", &self.encrypted)
            .field("newest", &self.newest)
            .field("counted", &self.counted)
            .field("mentions", &self.mentions)
            .finish()
    }
}

impl fmt::Debug for crate::inbox::look::ToLook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ToLook")
            .field("now", &self.now)
            .field("left", &self.left)
            .finish()
    }
}

impl fmt::Debug for crate::inbox::look::Walked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Walked")
            .field("whole", &self.whole)
            .field("main", &self.main)
            .field("thread_read", &self.thread_read)
            .field("own", &self.own)
            .field("thread", &self.thread)
            .finish()
    }
}

impl fmt::Debug for crate::inbox::look::Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Unread")
            .field("events", &self.events)
            .field("main_read", &self.main_read)
            .field("whole_read", &self.whole_read)
            .finish()
    }
}

impl fmt::Debug for crate::inbox::look::Look {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Look")
            .field("requests", &self.requests)
            .field("budget", &self.budget)
            .field("failed", &self.failed)
            .field("start_reached", &self.start_reached)
            .field("whole_read", &self.whole_read)
            .field("main_read", &self.main_read)
            .field("threads_apart", &self.threads_apart)
            .field("counted", &self.counted)
            .field("found", &self.found)
            .field("mentions", &self.mentions)
            .finish()
    }
}

// An identity reset (IR-1 to IR-19): stages, commands and answers, which name
// nothing and hold no password and no key.
debug_variants!(crate::identity_reset::ResetStep {
    Sign,
    DeleteBackup,
    SetUpRecovery
});
debug_variants!(crate::identity_reset::ServerAnswer {
    Taken,
    WantsPassword,
    WantsApproval,
    WantsOther,
    Failed
});
debug_variants!(crate::identity_reset::CheckAnswer {
    Taken,
    WrongPassword,
    NotApproved,
    Stopped,
    Failed
});
debug_variants!(crate::identity_reset::StepAnswer {
    Done,
    Failed,
    BackupInTheWay
});
debug_variants!(crate::identity_reset::UserMove {
    Confirm,
    Password,
    Approved,
    Cancel,
    Retry
});
debug_variants!(crate::identity_reset::Authentication {
    Password,
    Approval,
    Other
});
debug_variants!(crate::identity_reset::Given { Password, Approval });
debug_variants!(crate::identity_reset::CheckEnd {
    Done,
    Refused,
    TimedOut,
    Failed
});
debug_variants!(crate::identity_reset::Recovery {
    Unknown,
    Disabled,
    Enabled,
    Incomplete
});
debug_variants!(crate::identity_reset::RecoveryAct {
    SetUp,
    UseKey,
    NewKey,
    VerifyDevice
});
debug_variants!(crate::identity_reset::ActRefusal {
    Resetting,
    NoRecovery
});
debug_variants!(crate::identity_reset::Why {
    Busy,
    Verifying,
    Recovering
});
debug_variants!(crate::identity_reset::Cause {
    Cancelled,
    WantsOther,
    Failed
});

// Asking for the keys of the account's own user (IR-20 to IR-26).
debug_variants!(crate::identity_reset::OwnDevice {
    Unknown,
    Unverified,
    Verified
});
debug_variants!(crate::identity_reset::OwnKeysInput {
    Read,
    Online,
    WaitOver,
    Answered
});
debug_variants!(crate::identity_reset::OwnKeysWork {
    Nothing,
    Waiting,
    Asking
});

impl fmt::Debug for crate::identity_reset::OwnKeysFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OwnKeysFacts")
            .field("device", &self.device)
            .field("holds_key", &self.holds_key)
            .field("reset", &self.reset)
            .finish()
    }
}

impl fmt::Debug for crate::identity_reset::OwnKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OwnKeys")
            .field("asked", &self.asked)
            .field("owed", &self.owed)
            .field("work", &self.work)
            .finish()
    }
}

impl fmt::Debug for crate::identity_reset::OwnKeysAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Wait { ms } => f.debug_struct("Wait").field("ms", ms).finish(),
            Self::Ask { may_sign } => f.debug_struct("Ask").field("may_sign", may_sign).finish(),
            Self::DropRequest => f.write_str("DropRequest"),
        }
    }
}

impl fmt::Debug for crate::identity_reset::Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Idle => f.write_str("Idle"),
            Self::Asking { cancelled } => f
                .debug_struct("Asking")
                .field("cancelled", cancelled)
                .finish(),
            Self::Password => f.write_str("Password"),
            Self::Approval => f.write_str("Approval"),
            Self::CheckingPassword { cancelled } => f
                .debug_struct("CheckingPassword")
                .field("cancelled", cancelled)
                .finish(),
            Self::CheckingApproval { cancelled } => f
                .debug_struct("CheckingApproval")
                .field("cancelled", cancelled)
                .finish(),
            Self::Signing => f.write_str("Signing"),
            Self::DeletingBackup => f.write_str("DeletingBackup"),
            Self::SettingUpRecovery => f.write_str("SettingUpRecovery"),
            Self::Stopped { at } => f.debug_struct("Stopped").field("at", at).finish(),
        }
    }
}

impl fmt::Debug for crate::identity_reset::ResetInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Confirm {
                verifying,
                recovering,
            } => f
                .debug_struct("Confirm")
                .field("verifying", verifying)
                .field("recovering", recovering)
                .finish(),
            Self::Asked(answer) => f.debug_tuple("Asked").field(answer).finish(),
            Self::PasswordGiven => f.write_str("PasswordGiven"),
            Self::Approved => f.write_str("Approved"),
            Self::Checked(answer) => f.debug_tuple("Checked").field(answer).finish(),
            Self::Cancel => f.write_str("Cancel"),
            Self::StepDone { step, answer } => f
                .debug_struct("StepDone")
                .field("step", step)
                .field("answer", answer)
                .finish(),
            Self::Retry => f.write_str("Retry"),
        }
    }
}

impl fmt::Debug for crate::identity_reset::Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Finished => f.write_str("Finished"),
            Self::Unchanged(cause) => f.debug_tuple("Unchanged").field(cause).finish(),
        }
    }
}

impl fmt::Debug for crate::identity_reset::ResetAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ask => f.write_str("Ask"),
            Self::SendPassword => f.write_str("SendPassword"),
            Self::AwaitApproval => f.write_str("AwaitApproval"),
            Self::StopWaiting => f.write_str("StopWaiting"),
            Self::Sign => f.write_str("Sign"),
            Self::DeleteBackup => f.write_str("DeleteBackup"),
            Self::SetUpRecovery => f.write_str("SetUpRecovery"),
            Self::Refuse(why) => f.debug_tuple("Refuse").field(why).finish(),
            Self::End(outcome) => f.debug_tuple("End").field(outcome).finish(),
        }
    }
}

impl fmt::Debug for crate::identity_reset::AskEnd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Done => f.write_str("Done"),
            Self::Wants(wanted) => f.debug_tuple("Wants").field(wanted).finish(),
            Self::Failed => f.write_str("Failed"),
        }
    }
}

// Whether a key was read, never the key.
impl fmt::Debug for crate::identity_reset::StoredKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unread => "Unread",
            Self::Missing => "Missing",
            Self::Key(_) => "Key(..)",
        })
    }
}

impl fmt::Debug for crate::identity_reset::StoreReads {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoreReads")
            .field("before", &self.before)
            .field("now", &self.now)
            .field("private", &self.private)
            .finish()
    }
}

impl fmt::Debug for crate::identity_reset::AuthStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthStage")
            .field("password", &self.password)
            .field("completed", &self.completed)
            .finish()
    }
}

impl fmt::Debug for crate::identity_reset::SaferWays {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SaferWays")
            .field("device", &self.device)
            .field("key", &self.key)
            .finish()
    }
}

// Sending to several rooms (BR-1 to BR-21). The numbers are interned and name
// nothing, but a list of targets ties accounts together: a selection, a plan, a
// question and a run print how many they hold, never which.
impl fmt::Debug for crate::broadcast::Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Target")
            .field("account", &self.account)
            .field("room", &self.room)
            .field("thread", &self.thread)
            .finish()
    }
}

impl fmt::Debug for crate::broadcast::PanelAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PanelAt")
            .field("group", &self.group)
            .field("active", &self.active)
            .field("shown", &self.shown)
            .field("target", &self.target)
            .finish()
    }
}

impl fmt::Debug for crate::broadcast::Relations {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Relations")
            .field("group", &self.group)
            .field("shown", &self.shown)
            .field("open", &self.open)
            .finish()
    }
}

impl fmt::Debug for crate::broadcast::TargetFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TargetFacts")
            .field("joined", &self.joined)
            .field("space", &self.space)
            .field("upgraded", &self.upgraded)
            .field("encrypted", &self.encrypted)
            .field("may_send_message", &self.may_send_message)
            .field("may_send_encrypted", &self.may_send_encrypted)
            .field("threads_active", &self.threads_active)
            .field("kept_out", &self.kept_out)
            .field("online", &self.online)
            .finish()
    }
}

impl fmt::Debug for crate::broadcast::Told {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Told")
            .field("room", &self.room)
            .field("read", &self.read)
            .finish()
    }
}

impl fmt::Debug for crate::broadcast_spaces::Listing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Listing")
            .field("space", &self.space)
            .field("child", &self.child)
            .finish()
    }
}

impl fmt::Debug for crate::broadcast_spaces::SpaceSays {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpaceSays")
            .field("space", &self.space)
            .field("keep_out", &self.keep_out)
            .finish()
    }
}

impl fmt::Debug for crate::broadcast_spaces::WithSpaces {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WithSpaces")
            .field("read", &self.read)
            .field("by_space", &self.by_space)
            .finish()
    }
}

impl fmt::Debug for crate::broadcast::Calls {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Calls")
            .field("people", &self.people)
            .field("everyone", &self.everyone)
            .finish()
    }
}

impl fmt::Debug for crate::broadcast::Barred {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use crate::broadcast::Barred;
        match self {
            Barred::NotJoined => f.write_str("NotJoined"),
            Barred::Space => f.write_str("Space"),
            Barred::Upgraded => f.write_str("Upgraded"),
            Barred::CannotSend => f.write_str("CannotSend"),
            Barred::NoThreads => f.write_str("NoThreads"),
            Barred::KeptOut(why) => f.debug_tuple("KeptOut").field(why).finish(),
            Barred::Offline => f.write_str("Offline"),
        }
    }
}

debug_variants!(crate::broadcast::KeepsOut { Set, Unread });
debug_variants!(crate::broadcast::Checks { None, Some, All });
debug_variants!(crate::broadcast::ConfirmAccounts { Ask, Allow });
debug_variants!(crate::broadcast::Refusal {
    Running,
    Empty,
    OutsideProfile,
    Changed
});
debug_variants!(crate::broadcast::Progress {
    Waiting,
    Sending,
    Sent,
    Failed
});

impl fmt::Debug for crate::broadcast::Listed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Listed")
            .field("target", &self.target())
            .field("barred", &self.barred())
            .finish()
    }
}

impl fmt::Debug for crate::broadcast::Share {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Share")
            .field("account", &self.account)
            .field("targets", &self.targets)
            .finish()
    }
}

impl fmt::Debug for crate::broadcast::Selection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Selection")
            .field("targets", &self.targets().len())
            .finish()
    }
}

impl fmt::Debug for crate::broadcast::Plan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Plan")
            .field("targets", &self.targets().len())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::broadcast::Question {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Question")
            .field("accounts", &self.shares().len())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::broadcast::Planned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ready(plan) => f.debug_tuple("Ready").field(plan).finish(),
            Self::Ask(question) => f.debug_tuple("Ask").field(question).finish(),
            Self::Refused(refusal) => f.debug_tuple("Refused").field(refusal).finish(),
        }
    }
}

impl fmt::Debug for crate::broadcast::Heard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sent(target) => f.debug_tuple("Sent").field(target).finish(),
            Self::Failed(target) => f.debug_tuple("Failed").field(target).finish(),
            Self::Hold => f.write_str("Hold"),
            Self::Stop => f.write_str("Stop"),
        }
    }
}

impl fmt::Debug for crate::broadcast::Next {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Send(target) => f.debug_tuple("Send").field(target).finish(),
            Self::Wait => f.write_str("Wait"),
            Self::Done => f.write_str("Done"),
        }
    }
}

impl fmt::Debug for crate::broadcast::Tally {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tally")
            .field("sent", &self.sent)
            .field("failed", &self.failed)
            .field("sending", &self.sending)
            .field("waiting", &self.waiting)
            .finish()
    }
}

impl fmt::Debug for crate::broadcast::Run {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Run")
            .field("tally", &self.tally())
            .field("held", &self.held())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::broadcast::Flags {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pick { text } => f.debug_struct("Pick").field("text", text).finish(),
            Self::Relations { wanted, text } => f
                .debug_struct("Relations")
                .field("wanted", wanted)
                .field("text", text)
                .finish(),
            Self::Bad { from, to } => f
                .debug_struct("Bad")
                .field("from", from)
                .field("to", to)
                .finish(),
        }
    }
}

debug_model!(
    crate::broadcast::PlanModel => "PlanModel",
    crate::broadcast::PlanIssue => "PlanIssue",
    crate::broadcast::RunModel => "RunModel",
    crate::broadcast::FlagsModel => "FlagsModel",
);

// How far an add got and what it undoes (AA-1 to AA-3): names and flags, which
// hold nothing of the account.
impl fmt::Debug for crate::add_account::Reached {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Nothing => "Nothing",
            Self::Stores => "Stores",
            Self::Sent => "Sent",
            Self::Accepted => "Accepted",
            Self::Recorded => "Recorded",
            Self::Published => "Published",
        })
    }
}

impl fmt::Debug for crate::add_account::Undo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Undo")
            .field("sign_out", &self.sign_out)
            .field("remove_entry", &self.remove_entry)
            .field("delete_stores", &self.delete_stores)
            .finish()
    }
}

impl fmt::Debug for crate::add_account::Left {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Nothing => "Nothing",
            Self::Unknown => "Unknown",
            Self::Device => "Device",
            Self::Kept => "Kept",
        })
    }
}

// A place in a list, and no user ID (AA-6).
impl fmt::Debug for crate::add_account::HeldAs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::At(place) => f.debug_tuple("At").field(place).finish(),
            Self::NotHeld => f.write_str("NotHeld"),
            Self::CannotTell => f.write_str("CannotTell"),
        }
    }
}

impl fmt::Debug for crate::add_account::PageStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open => f.write_str("Open"),
            Self::AskFirst => f.write_str("AskFirst"),
            Self::ShowOnly { new_identity } => f
                .debug_struct("ShowOnly")
                .field("new_identity", new_identity)
                .finish(),
            Self::Refuse => f.write_str("Refuse"),
        }
    }
}

impl fmt::Debug for crate::add_account::HopWarnings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HopWarnings")
            .field("resolves_name", &self.resolves_name)
            .field("clear_hop", &self.clear_hop)
            .finish()
    }
}

impl fmt::Debug for crate::add_account::BrowserMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Sso => "Sso",
            Self::OAuth => "OAuth",
            Self::AskOAuth => "AskOAuth",
            Self::Nothing => "Nothing",
        })
    }
}

impl fmt::Debug for crate::status_bar::Tone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Fine => "Fine",
            Self::Waiting => "Waiting",
            Self::Trouble => "Trouble",
        })
    }
}

// The accounts the status bar draws (BA-6 to BA-8): places and a count.
impl fmt::Debug for crate::status_bar::DrawnAccounts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DrawnAccounts")
            .field("places", &self.places)
            .field("more", &self.more)
            .finish()
    }
}

// A press on a view's button (BA-10 and BA-11): a region and how it is drawn.
impl fmt::Debug for crate::status_bar::ViewPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ViewPlace")
            .field("region", &self.region)
            .field("visibility", &self.visibility)
            .field("on_screen", &self.on_screen)
            .field("overlay", &self.overlay)
            .finish()
    }
}

impl fmt::Debug for crate::status_bar::ViewPress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open => f.write_str("Open"),
            Self::Hide(region) => f.debug_tuple("Hide").field(region).finish(),
            Self::Leave => f.write_str("Leave"),
        }
    }
}

// Timed mutes, quiet hours and reasons (QT-1 to QT-12). A mute's end is a
// time the user chose: it names nothing.
impl fmt::Debug for crate::quiet::Mute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Until(end) => f.debug_tuple("Until").field(end).finish(),
            Self::Always => f.write_str("Always"),
        }
    }
}

impl fmt::Debug for crate::quiet::Length {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Minutes(minutes) => f.debug_tuple("Minutes").field(minutes).finish(),
            Self::At(end) => f.debug_tuple("At").field(end).finish(),
            Self::Always => f.write_str("Always"),
        }
    }
}

debug_variants!(crate::quiet::Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
});

impl fmt::Debug for crate::quiet::QuietHours {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QuietHours")
            .field("on", &self.on)
            .field("from", &self.from)
            .field("to", &self.to)
            .field("days", &self.days)
            .field("whole_days", &self.whole_days)
            .finish()
    }
}

impl fmt::Debug for crate::quiet::LocalTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocalTime")
            .field("day", &self.day)
            .field("minute", &self.minute)
            .finish()
    }
}

impl fmt::Debug for crate::quiet::QuietFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QuietFacts")
            .field("room", &self.room)
            .field("account", &self.account)
            .field("hours", &self.hours)
            .field("now", &self.now)
            .field("at", &self.at)
            .finish()
    }
}

impl fmt::Debug for crate::quiet::Quiet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RoomMuted(mute) => f.debug_tuple("RoomMuted").field(mute).finish(),
            Self::AccountMuted(mute) => f.debug_tuple("AccountMuted").field(mute).finish(),
            Self::QuietHours => f.write_str("QuietHours"),
        }
    }
}

impl fmt::Debug for crate::quiet::Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rule(silence) => f.debug_tuple("Rule").field(silence).finish(),
            Self::Quiet(quiet) => f.debug_tuple("Quiet").field(quiet).finish(),
            Self::OnScreen => f.write_str("OnScreen"),
        }
    }
}

impl fmt::Debug for crate::quiet::QuietAnswer<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Silent(reason) => f.debug_tuple("Silent").field(reason).finish(),
            Self::Show(notification) => f.debug_tuple("Show").field(notification).finish(),
            Self::Merge(notification) => f.debug_tuple("Merge").field(notification).finish(),
        }
    }
}

impl fmt::Debug for crate::quiet::RoomCount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomCount")
            .field("highlights", &self.highlights)
            .field("mute", &self.mute)
            .finish()
    }
}

impl fmt::Debug for crate::quiet::Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shown => f.write_str("Shown"),
            Self::Silent(reason) => f.debug_tuple("Silent").field(reason).finish(),
        }
    }
}

debug_variants!(crate::quiet::PushRule {
    Unknown,
    Notifies,
    NoRule,
    AllOff,
    RoomMuted,
    RoomMentionsOnly,
    SenderMuted,
    Notice,
    Edit,
    Reaction,
    Membership,
    Other,
});

debug_variants!(crate::quiet::RuleKind {
    Override,
    Content,
    PostContent,
    Room,
    Sender,
    Underride,
});

debug_variants!(crate::quiet::KnownRule {
    Master,
    Notice,
    Edit,
    Reaction,
    Membership,
    Other,
});

impl fmt::Debug for crate::quiet::RuleFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RuleFacts")
            .field("kind", &self.kind)
            .field("known", &self.known)
            .field("names_the_room", &self.names_the_room)
            .field("notifies", &self.notifies)
            .finish()
    }
}

debug_variants!(crate::quiet::RoomMode {
    Every,
    Mentions,
    Nothing,
});

impl fmt::Debug for crate::quiet::MessageFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MessageFacts")
            .field("own", &self.own)
            .field("decided", &self.decided)
            .field("rule", &self.rule)
            .finish()
    }
}

impl fmt::Debug for crate::quiet::Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Notified => f.write_str("Notified"),
            Self::Silent(reason) => f.debug_tuple("Silent").field(reason).finish(),
            Self::Own => f.write_str("Own"),
            Self::Rule(rule) => f.debug_tuple("Rule").field(rule).finish(),
            Self::NeverDecided => f.write_str("NeverDecided"),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

debug_variants!(crate::quiet::RoomPush {
    Unknown,
    Every,
    Mentions,
    Nothing,
    AllOff,
});

impl fmt::Debug for crate::quiet::Outlook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Every => f.write_str("Every"),
            Self::Mentions => f.write_str("Mentions"),
            Self::Silent(reason) => f.debug_tuple("Silent").field(reason).finish(),
            Self::Off(push) => f.debug_tuple("Off").field(push).finish(),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

// Editing and deleting messages (ME-1 to ME-12). The draft an edit puts aside
// is the user's text: that there is one is printed, never the draft.
debug_variants!(crate::message_edit::MessageKind {
    Text,
    Emote,
    Media,
    Other,
});
debug_variants!(crate::message_edit::Standing {
    Held,
    Sending,
    Failed,
});
debug_variants!(crate::message_edit::EditDraft {
    Body,
    Rebuilt,
    Refused,
});
debug_variants!(crate::message_edit::Submit {
    Leave,
    AskDelete,
    Send,
});
debug_variants!(crate::message_edit::Deletion {
    No,
    Discard,
    Redact,
});

// The place is one in the shell's list of requests and names nothing.
impl fmt::Debug for crate::message_edit::Holding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Request(place) => f.debug_tuple("Request").field(place).finish(),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

impl fmt::Debug for crate::message_edit::Forwarded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File { caption } => f.debug_struct("File").field("caption", caption).finish(),
            Self::Text => f.write_str("Text"),
            Self::Elsewhere => f.write_str("Elsewhere"),
            Self::Nothing => f.write_str("Nothing"),
        }
    }
}

debug_variants!(crate::message_edit::Placed {
    Draft,
    Review,
    Editing,
    Waits,
    Reviewing,
    Nothing,
});

impl<D> fmt::Debug for crate::message_edit::Mode<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Message => f.write_str("Message"),
            Self::Edit { row, held: _ } => f
                .debug_struct("Edit")
                .field("row", row)
                .finish_non_exhaustive(),
        }
    }
}

// Completion, the emoji grid and stored drafts (CM-1 to CM-13). An offset
// into the draft and a place in the grid say nothing of the text.
debug_variants!(crate::completion::Completes {
    People,
    Rooms,
    Emoji,
    Command,
});
debug_variants!(crate::completion::MenuStep { Next, Previous });
debug_variants!(crate::completion::GridStep {
    Left,
    Right,
    Up,
    Down,
});
debug_variants!(crate::completion::LoadStep { Show, Keep });
debug_variants!(crate::completion::StoreStep {
    Nothing,
    Later,
    WriteNow,
    ClearNow,
});
debug_variants!(crate::completion::MirrorStep {
    Leave,
    Held,
    Wait,
    Write,
});

impl fmt::Debug for crate::completion::Trigger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Trigger")
            .field("kind", &self.kind)
            .field("start", &self.start)
            .field("query", &self.query)
            .finish()
    }
}

impl fmt::Debug for crate::completion::GridPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GridPlace")
            .field("row", &self.row)
            .field("column", &self.column)
            .finish()
    }
}

// Joining and leaving a room (JL-1 to JL-7): names of asks and answers, an
// interned room, a join rule, and counts of members.
debug_variants!(crate::membership::Ask {
    Accept,
    Decline,
    Leave,
    Withdraw
});
debug_variants!(crate::membership::LeaveWay {
    WithTheSdk,
    ThisRoomOnly
});
debug_variants!(crate::membership::Refusal {
    UnknownRoom,
    NotInvited,
    NotJoined,
    NotKnocked
});

impl fmt::Debug for crate::membership::Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refuse(refusal) => f.debug_tuple("Refuse").field(refusal).finish(),
            Self::Confirm => f.write_str("Confirm"),
            Self::Join => f.write_str("Join"),
            Self::Leave(permit) => f.debug_tuple("Leave").field(permit).finish(),
        }
    }
}

impl fmt::Debug for crate::membership::LeavePermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LeavePermit")
            .field("room", &self.room())
            .field("way", &self.way())
            .finish()
    }
}

debug_variants!(crate::membership::JoinRule {
    Public,
    Knock,
    Restricted,
    KnockRestricted,
    Invite,
    Private,
    Other
});
debug_variants!(crate::membership::Return {
    Freely,
    FromAnotherRoom,
    ByAsking,
    ByInvitation
});

impl fmt::Debug for crate::membership::Others {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Others")
            .field("joined", &self.joined)
            .field("managers", &self.managers)
            .field("own_manages", &self.own_manages)
            .finish()
    }
}

impl fmt::Debug for crate::membership::LeaveNotice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LeaveNotice")
            .field("again", &self.again)
            .field("empties", &self.empties)
            .field("last_manager", &self.last_manager)
            .finish()
    }
}

impl fmt::Debug for crate::membership::Offers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Offers")
            .field("accept", &self.accept)
            .field("decline", &self.decline)
            .field("leave", &self.leave)
            .field("withdraw", &self.withdraw)
            .finish()
    }
}

debug_variants!(crate::switcher::PlaceKind {
    Room,
    Direct,
    Space,
    Panel,
    View
});

// A place's name and words are a user's text: their lengths are printed.
impl fmt::Debug for crate::switcher::Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Place")
            .field("kind", &self.kind)
            .field("name_len", &self.name.len())
            .field("words_len", &self.words.len())
            .field("mentions", &self.mentions)
            .field("unread", &self.unread)
            .finish()
    }
}

// A command's title may name an account, a room or a space: counts and lengths
// are printed.
impl fmt::Debug for crate::command_search::Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Command")
            .field("title_words", &self.title.len())
            .field("hidden_words", &self.hidden.len())
            .field("text_len", &self.text.len())
            .finish()
    }
}

// A message, as its head reads it (MH-2). Its time says when somebody wrote:
// whether there is one is printed, never the time.
impl fmt::Debug for crate::message_heads::Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Message")
            .field("sender", &self.sender)
            .field("look", &self.look)
            .field("timed", &self.sent_at.is_some())
            .field("opens", &self.opens)
            .field("closes", &self.closes)
            .finish()
    }
}

impl fmt::Debug for crate::message_heads::Row {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Row")
            .field("drawn", &self.drawn)
            .field("message", &self.message)
            .finish()
    }
}

// When a message was sent or arrived (TI-2). It says when somebody wrote, so
// neither the time nor the day is printed.
impl fmt::Debug for crate::message_times::Moment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Moment").finish_non_exhaustive()
    }
}

// A message, as its time is read (TI-2): whether there are times, never one
// of them.
impl fmt::Debug for crate::message_times::Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Message")
            .field("server", &self.server)
            .field("timed", &self.sent.is_some())
            .field("reached", &self.reached.is_some())
            .finish()
    }
}

impl fmt::Debug for crate::message_times::What {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Day(_) => f.write_str("Day"),
            Self::Message(message) => f.debug_tuple("Message").field(message).finish(),
            Self::Other => f.write_str("Other"),
        }
    }
}

impl fmt::Debug for crate::message_times::Row {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Row")
            .field("drawn", &self.drawn)
            .field("what", &self.what)
            .finish()
    }
}

impl fmt::Debug for crate::message_times::RowTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RowTime")
            .field("late", &self.late)
            .field("dated", &self.dated)
            .field("rule", &self.rule)
            .finish()
    }
}

// Since when this device has been connected (TI-14). It says when the computer
// was on, so neither time is printed.
impl fmt::Debug for crate::message_arrivals::Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Link").finish_non_exhaustive()
    }
}

// When an event came in (TI-15), without the time, for the same reason.
impl fmt::Debug for crate::message_arrivals::Came {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Came")
            .field("live", &self.live)
            .finish_non_exhaustive()
    }
}

// An event a room's record holds (TI-17), without the hash of its ID.
impl fmt::Debug for crate::message_arrivals::Known {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Known")
            .field("came", &self.came)
            .finish_non_exhaustive()
    }
}

// An event of an answer (TI-15), without the hash of its ID or its time.
impl fmt::Debug for crate::message_arrivals::Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Event")
            .field("timed", &self.sent.is_some())
            .finish_non_exhaustive()
    }
}

// Where an address stands in a message's text (MT-1): two places, no text.
impl fmt::Debug for crate::message_text::Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Address")
            .field("from", &self.from)
            .field("to", &self.to)
            .finish()
    }
}

debug_variants!(crate::message_text::NameKind { Uri, User, Room });

// Where a Matrix name stands in a message's text, and what kind it is (MT-9):
// two places and a variant, no text.
impl fmt::Debug for crate::message_text::MatrixName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MatrixName")
            .field("from", &self.from)
            .field("to", &self.to)
            .field("kind", &self.kind)
            .finish()
    }
}

// App links (KL-1 to KL-8). A link is part of a message, and what its key
// says a stranger wrote: its length is printed, not its text.
impl fmt::Debug for crate::app_link::SettingKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SettingKey")
            .field("len", &self.as_str().len())
            .finish()
    }
}

impl fmt::Debug for crate::app_link::AppLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Setting { key } => f.debug_struct("Setting").field("key", key).finish(),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

// Links from outside (KL-13 to KL-17) name rooms and people, so a text is
// printed as its length (D30, D711).
impl fmt::Debug for crate::outside_link::Opens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Matrix => f.write_str("Matrix"),
            // The key in it is a stranger's words too.
            Self::Kyubi { .. } => f.write_str("Kyubi"),
        }
    }
}

impl fmt::Debug for crate::outside_link::OutsideLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutsideLink")
            .field("len", &self.text().len())
            .field("opens", self.opens())
            .finish()
    }
}

impl fmt::Debug for crate::outside_link::StartRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Arguments => "Arguments",
            Self::Link => "Link",
        })
    }
}

impl fmt::Debug for crate::outside_link::StartAsk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ordinary => f.write_str("Ordinary"),
            Self::Open { link } => f.debug_struct("Open").field("link", link).finish(),
            Self::Refused { reason } => f.debug_struct("Refused").field("reason", reason).finish(),
        }
    }
}

impl fmt::Debug for crate::outside_link::Arrival {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Asks => "Asks",
            Self::Waits => "Waits",
            Self::Unknown => "Unknown",
            Self::Dropped => "Dropped",
        })
    }
}

impl fmt::Debug for crate::outside_link::Question<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Question")
            .field("number", &self.number)
            .field("link", self.link)
            .field("accounts", &self.accounts.len())
            .field("takes_keys", &self.takes_keys)
            .finish()
    }
}

// The number of an account says which one of the person's is meant.
impl fmt::Debug for crate::outside_link::LinkAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::As { .. } => "As",
            Self::Open => "Open",
            Self::Dismiss => "Dismiss",
        })
    }
}

impl fmt::Debug for crate::outside_link::Answered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Dismissed => f.write_str("Dismissed"),
            Self::Opens { link, account } => f
                .debug_struct("Opens")
                .field("link", link)
                .field("as_account", &account.is_some())
                .finish(),
        }
    }
}

impl fmt::Debug for crate::outside_link::LinkQuestion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinkQuestion")
            .field("shown", &self.shown())
            .finish_non_exhaustive()
    }
}

// What the system is told about links (KL-18, KL-22 to KL-25): a command holds a path
// with the user's name, and the user's list says which programs they have, so a text
// is printed as its length.
debug_variants!(crate::link_registration::EntryName {
    KyubiLink,
    Capabilities,
    RegisteredApplication,
    DesktopFile,
    SchemeClass
});
debug_variants!(crate::link_registration::Entry {
    Missing,
    Right,
    Differs,
    Other
});
debug_variants!(crate::link_command::LinkSystem { Windows, Linux });
debug_variants!(crate::link_list::LinkScheme { Matrix, Kyubi });
debug_variants!(crate::link_list::LinkList { Added, Default });

impl fmt::Debug for crate::link_registration::Held<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("Missing"),
            Self::Text { text } => f.debug_struct("Text").field("len", &text.len()).finish(),
            Self::Unknown => f.write_str("Unknown"),
            Self::Symlink => f.write_str("Symlink"),
        }
    }
}

impl fmt::Debug for crate::link_registration::Registrar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Registrar")
            .field("system", &self.system)
            .field("source", &self.source)
            .field("automation", &self.automation)
            .field("changeable", &self.changeable)
            .field("command", &self.command)
            .finish()
    }
}

impl fmt::Debug for crate::link_list::ListEdit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Keep => f.write_str("Keep"),
            Self::Replace { at, line } => f
                .debug_struct("Replace")
                .field("at", at)
                .field("len", &line.len())
                .finish(),
            Self::Insert { at, line } => f
                .debug_struct("Insert")
                .field("at", at)
                .field("len", &line.len())
                .finish(),
            Self::Append { header, line } => f
                .debug_struct("Append")
                .field("header_len", &header.len())
                .field("len", &line.len())
                .finish(),
            Self::Remove { at } => f.debug_struct("Remove").field("at", at).finish(),
        }
    }
}

impl fmt::Debug for crate::link_registration::Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Keep => "Keep",
            Self::Write => "Write",
            Self::Remove => "Remove",
        })
    }
}

impl fmt::Debug for crate::link_registration::SchemeSteps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SchemeSteps")
            .field("choice", &self.choice)
            .field("opener", &self.opener)
            .field("other_opens", &self.other_opens)
            .finish()
    }
}

// Moderation (MO-1 to MO-23): interned keys, power levels and answers. A
// level says nothing of who holds it. The names of permissions hold types of
// events, which a room may choose, so lengths and counts are printed (D30).
impl fmt::Debug for crate::moderation::Power {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Creator => f.write_str("Creator"),
            Self::Level(level) => f.debug_tuple("Level").field(level).finish(),
        }
    }
}

impl fmt::Debug for crate::moderation::Own {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Own")
            .field("joined", &self.joined)
            .field("power", &self.power)
            .finish()
    }
}

impl fmt::Debug for crate::moderation::Person {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Person")
            .field("own", &self.own)
            .field("membership", &self.membership)
            .field("power", &self.power)
            .field("listed", &self.listed)
            .finish()
    }
}

impl fmt::Debug for crate::moderation::Needs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Needs")
            .field("invite", &self.invite)
            .field("kick", &self.kick)
            .field("ban", &self.ban)
            .field("power_levels", &self.power_levels)
            .finish()
    }
}

impl fmt::Debug for crate::moderation::Act {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invite => f.write_str("Invite"),
            Self::Remove => f.write_str("Remove"),
            Self::Ban => f.write_str("Ban"),
            Self::Unban => f.write_str("Unban"),
            Self::SetLevel(level) => f.debug_tuple("SetLevel").field(level).finish(),
        }
    }
}

impl fmt::Debug for crate::moderation::Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInRoom => f.write_str("NotInRoom"),
            Self::Yourself => f.write_str("Yourself"),
            Self::Creator => f.write_str("Creator"),
            Self::Level(level) => f.debug_tuple("Level").field(level).finish(),
            Self::Rank => f.write_str("Rank"),
            Self::AboveOwn => f.write_str("AboveOwn"),
            Self::NotThere => f.write_str("NotThere"),
            Self::AlreadyIn => f.write_str("AlreadyIn"),
            Self::IsBanned => f.write_str("IsBanned"),
            Self::AlreadyBanned => f.write_str("AlreadyBanned"),
            Self::NotBanned => f.write_str("NotBanned"),
            Self::Unchanged => f.write_str("Unchanged"),
            Self::NotAsking => f.write_str("NotAsking"),
        }
    }
}

debug_variants!(crate::moderation::Lasting {
    Equal,
    OwnLevel,
    NoUnban
});

impl fmt::Debug for crate::moderation::ActQuestion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ActQuestion")
            .field("room", &self.room)
            .field("user", &self.user)
            .field("act", &self.act)
            .field("membership", &self.membership)
            .field("lasting", &self.lasting)
            .finish()
    }
}

impl fmt::Debug for crate::moderation::Asked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Asked")
            .field("agreed", &self.agreed)
            .field("many", &self.many)
            .field("pattern", &self.pattern)
            .field("yes", &self.yes)
            .finish()
    }
}

impl fmt::Debug for crate::moderation::ActPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ActPermit")
            .field("room", &self.room())
            .field("user", &self.user())
            .field("act", &self.act())
            .finish()
    }
}

impl fmt::Debug for crate::moderation::ActStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refuse(refusal) => f.debug_tuple("Refuse").field(refusal).finish(),
            Self::Ask(question) => f.debug_tuple("Ask").field(question).finish(),
            Self::Do(permit) => f.debug_tuple("Do").field(permit).finish(),
        }
    }
}

debug_variants!(crate::moderation::History {
    World,
    Shared,
    Invited,
    Joined,
    Other
});

impl fmt::Debug for crate::moderation::Edit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name => f.write_str("Name"),
            Self::Topic => f.write_str("Topic"),
            Self::Picture => f.write_str("Picture"),
            Self::Addresses => f.write_str("Addresses"),
            Self::Encrypt => f.write_str("Encrypt"),
            Self::Join(rule) => f.debug_tuple("Join").field(rule).finish(),
            Self::History(history) => f.debug_tuple("History").field(history).finish(),
            Self::Listed(listed) => f.debug_tuple("Listed").field(listed).finish(),
        }
    }
}

impl fmt::Debug for crate::moderation::RoomNow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomNow")
            .field("encrypted", &self.encrypted)
            .field("join", &self.join)
            .field("history", &self.history)
            .field("listed", &self.listed)
            .finish()
    }
}

impl fmt::Debug for crate::moderation::EditRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInRoom => f.write_str("NotInRoom"),
            Self::Level(level) => f.debug_tuple("Level").field(level).finish(),
            Self::Unchanged => f.write_str("Unchanged"),
        }
    }
}

debug_variants!(crate::moderation::Warning {
    CannotUndo,
    AnyoneJoins,
    AnyoneReads
});

impl fmt::Debug for crate::moderation::EditPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EditPermit")
            .field("room", &self.room())
            .field("edit", &self.edit())
            .finish()
    }
}

impl fmt::Debug for crate::moderation::EditStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refuse(refusal) => f.debug_tuple("Refuse").field(refusal).finish(),
            Self::Ask(warning) => f.debug_tuple("Ask").field(warning).finish(),
            Self::Do(permit) => f.debug_tuple("Do").field(permit).finish(),
        }
    }
}

impl fmt::Debug for crate::moderation::LevelEdit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LevelEdit")
            .field("old", &self.old)
            .field("new", &self.new)
            .finish()
    }
}

debug_variants!(crate::moderation::LevelRefusal {
    HeldAbove,
    AboveOwn
});

impl fmt::Debug for crate::moderation::Need {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Need")
            .field("name_len", &self.name.len())
            .field("before", &self.before)
            .field("after", &self.after)
            .finish()
    }
}

impl fmt::Debug for crate::moderation::LevelsAgreed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LevelsAgreed")
            .field("room", &self.room)
            .field("opens_count", &self.opens.len())
            .field("own_falls", &self.own_falls)
            .finish()
    }
}

impl fmt::Debug for crate::moderation::LevelsPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LevelsPermit")
            .field("room", &self.room())
            .field("default", &self.default())
            .field("edits", self.edits())
            .finish()
    }
}

impl fmt::Debug for crate::moderation::LevelsStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refuse(refusal) => f.debug_tuple("Refuse").field(refusal).finish(),
            Self::Entry(at, why) => f.debug_tuple("Entry").field(at).field(why).finish(),
            Self::Ask(opened, own_falls) => {
                f.debug_tuple("Ask").field(opened).field(own_falls).finish()
            }
            Self::Do(permit) => f.debug_tuple("Do").field(permit).finish(),
        }
    }
}

// The entries of a server access list and a host's name are names of servers,
// so counts and lengths are printed and never the text (D30).
impl fmt::Debug for crate::moderation::server_acl::ServerAcl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerAcl")
            .field("allow_count", &self.allow.len())
            .field("deny_count", &self.deny.len())
            .field("ip_literals", &self.ip_literals)
            .finish()
    }
}

impl fmt::Debug for crate::moderation::server_acl::Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Host")
            .field("name_len", &self.name.len())
            .field("ip", &self.ip)
            .finish()
    }
}

impl fmt::Debug for crate::moderation::server_acl::AclEdit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AclEdit")
            .field("allow_add_count", &self.allow_add.len())
            .field("allow_remove_count", &self.allow_remove.len())
            .field("deny_add_count", &self.deny_add.len())
            .field("deny_remove_count", &self.deny_remove.len())
            .field("ip_literals", &self.ip_literals)
            .finish()
    }
}

debug_variants!(crate::moderation::server_acl::EntryFault {
    Empty,
    Port,
    Character
});

debug_variants!(crate::moderation::server_acl::AclHalf { Allow, Deny });

impl fmt::Debug for crate::moderation::server_acl::ServersAgreed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServersAgreed")
            .field("room", &self.room)
            .field("names_count", &self.names.len())
            .finish()
    }
}

impl fmt::Debug for crate::moderation::server_acl::AclPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AclPermit")
            .field("room", &self.room())
            .field("list", self.list())
            .finish()
    }
}

impl fmt::Debug for crate::moderation::server_acl::AclStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refuse(refusal) => f.debug_tuple("Refuse").field(refusal).finish(),
            Self::Entry(half, at, fault) => f
                .debug_tuple("Entry")
                .field(half)
                .field(at)
                .field(fault)
                .finish(),
            Self::ShutsOutOwn => f.write_str("ShutsOutOwn"),
            Self::Ask(out) => f.debug_tuple("Ask").field(out).finish(),
            Self::Do(permit) => f.debug_tuple("Do").field(permit).finish(),
        }
    }
}

// Saved layouts (SV-1 to SV-6): reasons and indices, never a name.
debug_variants!(crate::saved_layouts::NameFault {
    Empty,
    TooLong,
    Spaces,
    Reserved
});

impl fmt::Debug for crate::saved_layouts::SaveStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(fault) => f.debug_tuple("Refused").field(fault).finish(),
            Self::Full => f.write_str("Full"),
            Self::Add => f.write_str("Add"),
            Self::Ask(at) => f.debug_tuple("Ask").field(at).finish(),
            Self::Replace(at) => f.debug_tuple("Replace").field(at).finish(),
        }
    }
}

impl fmt::Debug for crate::saved_layouts::RenameStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone => f.write_str("Gone"),
            Self::Refused(fault) => f.debug_tuple("Refused").field(fault).finish(),
            Self::Taken(at) => f.debug_tuple("Taken").field(at).finish(),
            Self::Rename => f.write_str("Rename"),
        }
    }
}

impl fmt::Debug for crate::saved_layouts::Named {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Reserved(at) => f.debug_tuple("Reserved").field(at).finish(),
            Self::Saved(at) => f.debug_tuple("Saved").field(at).finish(),
            Self::Nothing => f.write_str("Nothing"),
        }
    }
}

// Text files (TF-1 to TF-21): kinds, sizes and places, never the text.
debug_variants!(crate::text_file::TextClaim {
    Nothing,
    Text,
    Markdown
});
debug_variants!(crate::text_file::TextFetch {
    Stored,
    Fetch,
    NotLoaded,
    TooLarge,
    NotText
});
debug_variants!(crate::text_file::TextCode {
    Utf8,
    Utf16Le,
    Utf16Be
});
debug_variants!(crate::text_file::CharShown { Itself, Tab, Named });
debug_variants!(crate::text_file::MarkdownView {
    Rendered,
    TooLarge,
    TooDeep,
    TooMuchHtml
});

impl fmt::Debug for crate::text_file::SentText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SentText")
            .field("claimed", &self.claimed)
            .field("refused", &self.refused)
            .field("pending", &self.pending)
            .field("size", &self.size)
            .field("opened", &self.opened)
            .finish()
    }
}

impl fmt::Debug for crate::text_file::TextRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextRow")
            .field("from", &self.from)
            .field("to", &self.to)
            .field("line", &self.line)
            .field("first", &self.first)
            .finish()
    }
}

impl fmt::Debug for crate::text_file::RowModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RowModel").finish_non_exhaustive()
    }
}

// The privacy audit (PD-1 to PD-20). What stands for an address, a name or a
// server, and the time a device was seen, are not printed, and neither is the
// number an account or a device has beyond this start of the app (D22, D30).
debug_variants!(crate::privacy_audit::Severity { High, Medium, Info });

debug_variants!(crate::privacy_audit::Shared {
    Address,
    Name,
    Server
});

debug_variants!(crate::privacy_audit::DeviceName {
    Unnamed,
    Reveals,
    Software,
    Other
});

debug_variants!(crate::privacy_audit::Section {
    Between,
    Devices,
    Profile,
    Settings
});

debug_variants!(crate::privacy_audit::OwnValue {
    Keep,
    Remove,
    SetDefault
});

debug_variants!(crate::privacy_audit::Kind {
    Address,
    Name,
    Server,
    SharedRooms,
    RoomsElsewhere,
    KeyPool,
    Device,
    TimeZone,
    Bound,
    PlainChats,
    Pictures,
    HomeNetwork,
    Relaxed,
    NoPassphrase
});

debug_model!(
    crate::privacy_audit::FindingModel => "FindingModel",
    crate::privacy_audit::ListedModel => "ListedModel",
    crate::privacy_audit::MarkModel => "MarkModel",
    crate::privacy_audit::PlaceValues => "PlaceValues",
);

impl fmt::Debug for crate::privacy_audit::AccountFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountFacts")
            .field("has_address", &self.address.is_some())
            .field("has_name", &self.name.is_some())
            .field("timezone", &self.timezone)
            .field("bound", &self.bound)
            .field("plain_chats", &self.plain_chats)
            .field("places", &self.places)
            .field("others", &self.others)
            .field("pool", &self.pool)
            .field("sighting", &self.sighting)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::privacy_audit::Elsewhere {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Elsewhere")
            .field("servers_count", &self.servers.len())
            .field("addresses_count", &self.addresses.len())
            .field("names_count", &self.names.len())
            .finish()
    }
}

impl fmt::Debug for crate::privacy_audit::RoomFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomFacts")
            .field("accounts", &self.accounts)
            .field("elsewhere", &self.elsewhere)
            .finish()
    }
}

impl fmt::Debug for crate::privacy_audit::DeviceFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceFacts")
            .field("account", &self.account)
            .field("this", &self.this)
            .field("name", &self.name)
            .field("has_seen", &self.seen.is_some())
            .field("signed", &self.signed)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::privacy_audit::SettingAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SettingAt")
            .field("looser", &self.looser)
            .field("rooms", &self.rooms)
            .finish()
    }
}

impl fmt::Debug for crate::privacy_audit::SettingFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SettingFacts")
            .field("accounts", &self.accounts)
            .finish()
    }
}

impl fmt::Debug for crate::privacy_audit::Facts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Facts")
            .field("accounts_count", &self.accounts.len())
            .field("elsewhere", &self.elsewhere)
            .field("rooms_count", &self.rooms.len())
            .field("devices_count", &self.devices.len())
            .field("settings_count", &self.settings.len())
            .field("passphrase", &self.passphrase)
            .finish()
    }
}

impl fmt::Debug for crate::privacy_audit::Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Common {
                what,
                accounts,
                elsewhere,
            } => f
                .debug_struct("Common")
                .field("what", what)
                .field("accounts", accounts)
                .field("elsewhere", elsewhere)
                .finish(),
            Self::SharedRooms { accounts, rooms } => f
                .debug_struct("SharedRooms")
                .field("accounts", accounts)
                .field("rooms", rooms)
                .finish(),
            Self::RoomsElsewhere { account, rooms } => f
                .debug_struct("RoomsElsewhere")
                .field("account", account)
                .field("rooms", rooms)
                .finish(),
            Self::KeyPool { accounts } => f
                .debug_struct("KeyPool")
                .field("accounts", accounts)
                .finish(),
            Self::Device {
                device,
                account,
                name,
                stale,
                unsigned,
            } => f
                .debug_struct("Device")
                .field("device", device)
                .field("account", account)
                .field("name", name)
                .field("stale", stale)
                .field("unsigned", unsigned)
                .finish(),
            Self::TimeZone { account } => f
                .debug_struct("TimeZone")
                .field("account", account)
                .finish(),
            Self::Bound { account, count } => f
                .debug_struct("Bound")
                .field("account", account)
                .field("count", count)
                .finish(),
            Self::PlainChats { account, count } => f
                .debug_struct("PlainChats")
                .field("account", account)
                .field("count", count)
                .finish(),
            Self::Pictures {
                account,
                places,
                others,
            } => f
                .debug_struct("Pictures")
                .field("account", account)
                .field("places", places)
                .field("others", others)
                .finish(),
            Self::HomeNetwork { account, marked } => f
                .debug_struct("HomeNetwork")
                .field("account", account)
                .field("marked", marked)
                .finish(),
            Self::Relaxed {
                setting,
                accounts,
                room_accounts,
                in_rooms,
            } => f
                .debug_struct("Relaxed")
                .field("setting", setting)
                .field("accounts", accounts)
                .field("room_accounts", room_accounts)
                .field("in_rooms", in_rooms)
                .finish(),
            Self::NoPassphrase => f.write_str("NoPassphrase"),
        }
    }
}

impl fmt::Debug for crate::privacy_audit::Listed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Listed")
            .field("finding", &self.finding)
            .field("severity", &self.severity)
            .finish()
    }
}

impl fmt::Debug for crate::privacy_audit::Places {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Places")
            .field("application", &self.application)
            .field("base", &self.base)
            .field("profile", &self.profile)
            .field("account", &self.account)
            .field("command_line", &self.command_line)
            .field("session", &self.session)
            .field("policy", &self.policy)
            .finish()
    }
}

impl fmt::Debug for crate::privacy_audit::Undoing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Undoing")
            .field("profile", &self.profile)
            .field("account", &self.account)
            .field("held", &self.held)
            .finish()
    }
}

impl fmt::Debug for crate::privacy_audit::Mark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Mark")
            .field("kind", &self.kind)
            .field("accounts_count", &self.accounts.len())
            .field("room_accounts_count", &self.room_accounts.len())
            .field("severity", &self.severity)
            .field("count", &self.count)
            .field("others", &self.others)
            .field("name", &self.name)
            .field("stale", &self.stale)
            .field("unsigned", &self.unsigned)
            .finish_non_exhaustive()
    }
}

debug_variants!(crate::levels::Level {
    All,
    Mentions,
    Quiet,
    Mute
});
debug_variants!(crate::levels::LevelFrom {
    Room,
    Homeserver,
    Direct,
    Outer
});
debug_variants!(crate::levels::everyone::RoomMentions { Mention, Ordinary });
debug_variants!(crate::levels::quoted::Counted {
    Not,
    Quote,
    Everyone,
    Own
});
debug_variants!(crate::levels::sign::Sign {
    All,
    Mentions,
    Quiet,
    Silent
});
debug_variants!(crate::levels::Matched {
    Nothing,
    Ordinary,
    Loud
});

impl fmt::Debug for crate::levels::LevelFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LevelFacts")
            .field("own", &self.own)
            .field("rule", &self.rule)
            .field("follows", &self.follows)
            .field("direct", &self.direct)
            .field("direct_level", &self.direct_level)
            .field("outer", &self.outer)
            .field("account_muted", &self.account_muted)
            .field("pinned", &self.pinned)
            .finish()
    }
}

impl fmt::Debug for crate::levels::Unset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Unset")
            .field("default", &self.default)
            .field("other", &self.other)
            .field("leaves", &self.leaves)
            .finish()
    }
}

impl fmt::Debug for crate::levels::RoomLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomLevel")
            .field("level", &self.level)
            .field("from", &self.from)
            .finish()
    }
}

// The message a reply answers (RP-1 to RP-12): what became of it and the
// shell's own number for it, never an event, a name or a text.
debug_variants!(crate::replied::Found {
    Readable,
    Undecryptable,
    Deleted
});

impl fmt::Debug for crate::replied::Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Found(found) => f.debug_tuple("Found").field(found).finish(),
            Self::Refused => f.write_str("Refused"),
            Self::Failed => f.write_str("Failed"),
        }
    }
}

impl fmt::Debug for crate::replied::Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Looking => f.write_str("Looking"),
            Self::NotAsked => f.write_str("NotAsked"),
            Self::Asked { again } => f.debug_struct("Asked").field("again", again).finish(),
            Self::Readable => f.write_str("Readable"),
            Self::Undecryptable => f.write_str("Undecryptable"),
            Self::Deleted => f.write_str("Deleted"),
            Self::Refused => f.write_str("Refused"),
            Self::Failed => f.write_str("Failed"),
        }
    }
}

impl fmt::Debug for crate::replied::Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Device(found) => f.debug_tuple("Device").field(found).finish(),
            Self::Turn { busy } => f.debug_struct("Turn").field("busy", busy).finish(),
            Self::Press { busy } => f.debug_struct("Press").field("busy", busy).finish(),
            Self::Answer(answer) => f.debug_tuple("Answer").field(answer).finish(),
            Self::Online => f.write_str("Online"),
            Self::Deleted => f.write_str("Deleted"),
            Self::Key => f.write_str("Key"),
        }
    }
}

impl fmt::Debug for crate::replied::Replied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Replied").field(&self.stage()).finish()
    }
}

impl fmt::Debug for crate::replied::Quoted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Quoted")
            .field("number", &self.number)
            .field("stage", &self.stage)
            .finish()
    }
}

debug_variants!(crate::replied::QuoteShown {
    Loading,
    Own,
    Pooled,
    Undecryptable,
    Deleted,
    Ignored,
    Refused,
    Failed
});
debug_variants!(crate::replied::DraftStep {
    Send,
    AskFirst,
    Wait,
    Refuse
});
debug_variants!(crate::replied::ReplyBell {
    Hidden,
    Notifies,
    Silent
});

// Sealed settings (SD-1 to SD-8): what was found and what is done, no text.
debug_variants!(crate::sealed_settings::SealedFound {
    Missing,
    Opened,
    Unopened
});
debug_variants!(crate::sealed_settings::EditWish { Live, Done, GiveUp });
debug_variants!(crate::sealed_settings::DiskText {
    Gone,
    Unreadable,
    Same,
    Good,
    Bad
});
debug_variants!(crate::sealed_settings::EditStep {
    Wait,
    Take,
    Refuse,
    Rewrite,
    End
});

impl fmt::Debug for crate::sealed_settings::PlainFound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => f.write_str("None"),
            Self::Whole { same } => f.debug_struct("Whole").field("same", same).finish(),
            Self::Broken => f.write_str("Broken"),
        }
    }
}

impl fmt::Debug for crate::sealed_settings::AccountSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Sealed { drop_plain } => f
                .debug_struct("Sealed")
                .field("drop_plain", drop_plain)
                .finish(),
            Self::Move => f.write_str("Move"),
            Self::Unread => f.write_str("Unread"),
        }
    }
}

// Editing an account (AE-1 to AE-13): policies, stages and answers. A device's
// number and what was typed for the word are left out.
debug_variants!(crate::account_edit::RestartRefusal {
    Busy,
    NoTor,
    Unchanged,
    NotAllowed
});
debug_variants!(crate::account_edit::NoDevices {
    OwnMissing,
    OwnChosen,
    NoneListed
});
debug_variants!(crate::account_edit::Deed {
    SignOutDevices,
    Deactivate
});
debug_variants!(crate::account_edit::DeedOutcome {
    Done,
    Refused,
    NoWay,
    Unknown,
    Cancelled
});
debug_variants!(crate::account_edit::ErrorCode {
    UnknownToken,
    UserDeactivated,
    Other
});
debug_variants!(crate::account_edit::Way { Here, Page, NoPage });

impl fmt::Debug for crate::account_edit::RestartAsk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NewCircuit => f.write_str("NewCircuit"),
            Self::Change { to, same_endpoint } => f
                .debug_struct("Change")
                .field("to", to)
                .field("same_endpoint", same_endpoint)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::account_edit::RestartAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Restart { write } => f.debug_struct("Restart").field("write", write).finish(),
            Self::Refused(why) => f.debug_tuple("Refused").field(why).finish(),
        }
    }
}

impl fmt::Debug for crate::account_edit::AfterStop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Start(policy) => f.debug_tuple("Start").field(policy).finish(),
            Self::StayStopped => f.write_str("StayStopped"),
        }
    }
}

impl fmt::Debug for crate::account_edit::SignOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::One(_) => "One",
            Self::Others => "Others",
        })
    }
}

impl fmt::Debug for crate::account_edit::ListedDevice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ListedDevice")
            .field("own", &self.own)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::account_edit::Course {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Course")
            .field("deed", &self.deed())
            .field("stage", &self.stage())
            .finish()
    }
}

impl fmt::Debug for crate::account_edit::DeedAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Send(deed) => f.debug_tuple("Send").field(deed).finish(),
            Self::SendWithPassword(deed) => f.debug_tuple("SendWithPassword").field(deed).finish(),
        }
    }
}

impl fmt::Debug for crate::account_edit::SignOutWarnings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignOutWarnings")
            .field("keys", &self.keys)
            .field("identity", &self.identity)
            .finish()
    }
}

impl fmt::Debug for crate::account_edit::DeedStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asked => f.write_str("Asked"),
            Self::Sent => f.write_str("Sent"),
            Self::Password { wrong } => f.debug_struct("Password").field("wrong", wrong).finish(),
            Self::SentWithPassword => f.write_str("SentWithPassword"),
            Self::Ended(outcome) => f.debug_tuple("Ended").field(outcome).finish(),
        }
    }
}

impl fmt::Debug for crate::account_edit::DeedInput<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Confirm { .. } => f.write_str("Confirm"),
            Self::PasswordGiven => f.write_str("PasswordGiven"),
            Self::Cancel => f.write_str("Cancel"),
            Self::Answer(end) => f.debug_tuple("Answer").field(end).finish(),
        }
    }
}

impl fmt::Debug for crate::account_edit::DeedEnd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Done => f.write_str("Done"),
            Self::Wants(what) => f.debug_tuple("Wants").field(what).finish(),
            Self::Error { status, code } => f
                .debug_struct("Error")
                .field("status", status)
                .field("code", code)
                .finish(),
            Self::NoAnswer => f.write_str("NoAnswer"),
        }
    }
}

impl fmt::Debug for crate::privacy_audit::devices::DeviceSeen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceSeen").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::privacy_audit::devices::Renewed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Listed { at, signed, named } => f
                .debug_struct("Listed")
                .field("at", at)
                .field("signed", signed)
                .field("named", named)
                .finish(),
            Self::New { at } => f.debug_struct("New").field("at", at).finish(),
        }
    }
}

// The badge of the log's button (LU-1 to LU-5): counts and a flag.
impl fmt::Debug for crate::log_badge::LogCounts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LogCounts")
            .field("warnings", &self.warnings)
            .field("errors", &self.errors)
            .finish()
    }
}

impl fmt::Debug for crate::log_badge::LogBadge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LogBadge")
            .field("warnings", &self.warnings)
            .field("errors", &self.errors)
            .field("count", &self.count)
            .field("loud", &self.loud)
            .finish()
    }
}

// Encrypted room state (ST-1 to ST-9): decisions without a value.
debug_variants!(crate::encrypted_state::Reading {
    Taken,
    OtherSender,
    NotState,
    OtherState,
    StaysPlain
});
debug_variants!(crate::encrypted_state::Sealed {
    Absent,
    Open,
    Locked,
    Void
});
debug_variants!(crate::encrypted_state::Plain {
    Absent,
    Older,
    Newer
});
debug_variants!(crate::encrypted_state::Shown {
    Nothing,
    Plain,
    PlainMarked,
    Sealed,
    SealedDespitePlain,
    Locked,
    PlainWhileLocked
});
debug_variants!(crate::encrypted_state::Sending {
    Plain,
    Sealed,
    Refused
});
debug_variants!(crate::encrypted_state::Resending {
    Again,
    NotEncrypted,
    Nothing,
    Picture,
    NotAllowed,
    Locked
});
debug_variants!(crate::encrypted_state::History {
    Shared,
    Invited,
    Joined
});
debug_variants!(crate::encrypted_state::AfterInvite { Never, Now, Later });

// The taskbar's icon (TB-1 to TB-7): interned rooms, counts and flags.
debug_variants!(crate::taskbar::BadgeStyle { Number, Dot, Off });
debug_variants!(crate::taskbar::BadgeProfiles { Active, Shown });
debug_variants!(crate::taskbar::FlashStyle {
    Brief,
    UntilOpened,
    Off
});
debug_variants!(crate::taskbar::FlashAct {
    Nothing,
    Brief,
    UntilOpened,
    Stop
});

impl fmt::Debug for crate::taskbar::RoomUnread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomUnread")
            .field("room", &self.room)
            .field("count", &self.count)
            .field("muted", &self.muted)
            .finish()
    }
}

impl fmt::Debug for crate::taskbar::ProfileUnread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProfileUnread")
            .field("shown", &self.shown)
            .field("total", &self.total)
            .field("unread", &self.unread)
            .finish()
    }
}

impl fmt::Debug for crate::taskbar::Badge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Dot => f.write_str("Dot"),
            Self::Count(count) => f.debug_tuple("Count").field(count).finish(),
        }
    }
}

impl fmt::Debug for crate::taskbar::Overlay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Dot => f.write_str("Dot"),
            Self::Digit(digit) => f.debug_tuple("Digit").field(digit).finish(),
            Self::OverNine => f.write_str("OverNine"),
        }
    }
}

impl fmt::Debug for crate::taskbar::Attention {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Attention")
            .field("asked", &self.asked)
            .field("total", &self.total)
            .finish()
    }
}

impl fmt::Debug for crate::taskbar::FlashEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Notified {
                is_new,
                window_active,
                style,
            } => f
                .debug_struct("Notified")
                .field("is_new", is_new)
                .field("window_active", window_active)
                .field("style", style)
                .finish(),
            Self::Activated => f.write_str("Activated"),
            Self::Total(total) => f.debug_tuple("Total").field(total).finish(),
        }
    }
}

// Smooth scrolling (GL-1 to GL-10): ways, times and a panel's number.
impl fmt::Debug for crate::glide::Way {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Way")
            .field("across", &self.across)
            .field("down", &self.down)
            .finish()
    }
}

impl fmt::Debug for crate::glide::Turn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Turn")
            .field("now", &self.now)
            .field("over", &self.over)
            .field("by", &self.by)
            .field("asked", &self.asked)
            .field("less_motion", &self.less_motion)
            .finish()
    }
}

impl fmt::Debug for crate::glide::Jump {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Jump")
            .field("now", &self.now)
            .field("last", &self.last)
            .field("from", &self.from)
            .field("to", &self.to)
            .field("view", &self.view)
            .field("measured", &self.measured)
            .field("asked", &self.asked)
            .field("less_motion", &self.less_motion)
            .finish()
    }
}

impl fmt::Debug for crate::glide::Glide {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Glide")
            .field("began", &self.began)
            .field("over", &self.over)
            .field("whole", &self.whole)
            .field("owed", &self.owed)
            .finish()
    }
}

impl fmt::Debug for crate::glide::Turned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Turned")
            .field("glide", &self.glide)
            .field("passes", &self.passes)
            .finish()
    }
}

impl fmt::Debug for crate::glide::Stepped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stepped")
            .field("glide", &self.glide)
            .field("way", &self.way)
            .finish()
    }
}

// Encrypted databases (DB-1 to DB-7): variants and flags, which name no
// file.
debug_variants!(crate::database::FileSeen {
    Missing,
    Empty,
    Plain,
    Other,
    Unreadable
});

debug_variants!(crate::database::FirstStep {
    OpenWithKey,
    MoveFirst,
    DoNotOpen
});

debug_variants!(crate::database::Beside {
    Absent,
    Empty,
    Filled,
    Unknown
});

debug_variants!(crate::database::Unmet {
    NotAlone,
    LeftBeside,
    BesideNotFlushed,
    CopyNotIntact,
    CopyDiffers,
    CopyNotFlushed,
    CopyNotEncrypted
});

debug_variants!(crate::database::OpenWith {
    WithKey,
    WithoutKey,
    NotAtAll
});

debug_variants!(crate::database::Registered {
    WithKey,
    Moving,
    WithoutKey
});

debug_variants!(crate::database::Place {
    Outside,
    Inside,
    Unknown
});

debug_variants!(crate::database::ConnectionStep {
    LeaveAlone,
    UseKey,
    OpenWithoutKey,
    Refuse
});

impl fmt::Debug for crate::database::MoveFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MoveFacts")
            .field("original_held", &self.original_held)
            .field("log", &self.log)
            .field("journal", &self.journal)
            .field("beside_flushed", &self.beside_flushed)
            .field("copy_intact", &self.copy_intact)
            .field("copy_same", &self.copy_same)
            .field("copy_flushed", &self.copy_flushed)
            .field("copy_seen", &self.copy_seen)
            .finish()
    }
}

impl fmt::Debug for crate::database::ReplacePermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReplacePermit")
    }
}

impl fmt::Debug for crate::database::MoveEnd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Replace(permit) => f.debug_tuple("Replace").field(permit).finish(),
            Self::Keep(unmet) => f.debug_tuple("Keep").field(unmet).finish(),
        }
    }
}

// The move of the data folder (DM-1 to DM-8): variants and a flag, which name
// no folder.
debug_variants!(crate::data_move::Place {
    Missing,
    Bare,
    Holds,
    Unusable,
    Stays
});

impl fmt::Debug for crate::data_move::MoveStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MoveOld => f.write_str("MoveOld"),
            Self::CopyAside => f.write_str("CopyAside"),
            Self::DeleteAside => f.write_str("DeleteAside"),
            Self::UseNew { old_left } => f
                .debug_struct("UseNew")
                .field("old_left", old_left)
                .finish(),
            Self::UseOld => f.write_str("UseOld"),
            Self::Stop => f.write_str("Stop"),
        }
    }
}

// Image packs (IP-1 to IP-7): the shell's own numbers, flags and places, never
// a room, a state key or a name.
impl fmt::Debug for crate::image_packs::PackSeen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PackSeen")
            .field("room", &self.room)
            .field("key", &self.key)
            .field("place", &self.place)
            .field("older", &self.older)
            .finish()
    }
}

impl fmt::Debug for crate::image_packs::PackUse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PackUse")
            .field("emoji", &self.emoji)
            .field("stickers", &self.stickers)
            .finish()
    }
}

impl fmt::Debug for crate::image_packs::PictureName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Title { from, to } => f
                .debug_struct("Title")
                .field("from", from)
                .field("to", to)
                .finish(),
            Self::Alt { from, to } => f
                .debug_struct("Alt")
                .field("from", from)
                .field("to", to)
                .finish(),
            Self::Unnamed => f.write_str("Unnamed"),
        }
    }
}

// A broadcast's message in the send queue (BQ-1 to BQ-8): flags and reasons,
// never a transaction ID.
debug_variants!(crate::broadcast_queue::Refusal { HeldUp, Stopped });
debug_variants!(crate::broadcast_queue::Failure {
    NotSent,
    HeldUp,
    Stopped,
    Lost,
    NoAnswer
});
debug_variants!(crate::broadcast_queue::Taken { Out, Gone, Refused });

impl fmt::Debug for crate::broadcast_queue::Waiting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Waiting")
            .field("own", &self.own)
            .field("failed", &self.failed)
            .finish()
    }
}

impl fmt::Debug for crate::broadcast_queue::Admission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Take => f.write_str("Take"),
            Self::StartAndTake => f.write_str("StartAndTake"),
            Self::Refused(why) => f.debug_tuple("Refused").field(why).finish(),
        }
    }
}

impl fmt::Debug for crate::broadcast_queue::Heard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sent { own } => f.debug_struct("Sent").field("own", own).finish(),
            Self::Cancelled { own } => f.debug_struct("Cancelled").field("own", own).finish(),
            Self::Failed { own, enabled } => f
                .debug_struct("Failed")
                .field("own", own)
                .field("enabled", enabled)
                .finish(),
            Self::Other => f.write_str("Other"),
            Self::Lost => f.write_str("Lost"),
            Self::Elapsed => f.write_str("Elapsed"),
            Self::Stopping => f.write_str("Stopping"),
        }
    }
}

impl fmt::Debug for crate::broadcast_queue::Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Wait => f.write_str("Wait"),
            Self::Ended(end) => f.debug_tuple("Ended").field(end).finish(),
            Self::TakeOut(unsent) => f.debug_tuple("TakeOut").field(unsent).finish(),
        }
    }
}

impl fmt::Debug for crate::broadcast_queue::Unsent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Unsent")
    }
}

impl fmt::Debug for crate::broadcast_queue::End {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sent => f.write_str("Sent"),
            Self::Cancelled => f.write_str("Cancelled"),
            Self::Failed(removed) => f.debug_tuple("Failed").field(&removed.why()).finish(),
            Self::StillQueued => f.write_str("StillQueued"),
        }
    }
}

impl fmt::Debug for crate::broadcast_queue::Removed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Removed").field(&self.why()).finish()
    }
}

impl fmt::Debug for crate::broadcast_queue::Settled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Settled")
            .field("end", &self.end)
            .field("restart", &self.restart)
            .finish()
    }
}

// Background tasks (BT-1 to BT-21): kinds, states, flags, counts and times.
// What a task is about never comes into the core.
debug_variants!(crate::tasks::Kind {
    People,
    Rooms,
    Settings,
    Messages,
    Broadcast,
    Save,
    Images,
    Fetch
});
debug_variants!(crate::tasks::Item {
    Waiting,
    Out,
    Done,
    Refused,
    Failed,
    Unclear,
    NotSent
});
debug_variants!(crate::tasks::Wish { Go, Hold, End });
debug_variants!(crate::tasks::Over {
    Done,
    Missed,
    Stopped,
    Cut
});

debug_variants!(crate::tasks::Shows {
    AtOnce,
    OnceSlow,
    Never,
});

impl fmt::Debug for crate::tasks::Limits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Limits")
            .field("after_ms", &self.after_ms)
            .field("at_once_from", &self.at_once_from)
            .field("marked_read_from", &self.marked_read_from)
            .field("files_from", &self.files_from)
            .field("keep_ended", &self.keep_ended)
            .finish()
    }
}

impl fmt::Debug for crate::tasks::Does {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Does")
            .field("kind", &self.kind)
            .field("reads", &self.reads)
            .field("steps", &self.steps)
            .field("bytes", &self.bytes)
            .finish()
    }
}

impl fmt::Debug for crate::tasks::Can {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Can")
            .field("hold", &self.hold)
            .field("end", &self.end)
            .finish()
    }
}

impl fmt::Debug for crate::tasks::Phase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Running => f.write_str("Running"),
            Self::Holding => f.write_str("Holding"),
            Self::Held => f.write_str("Held"),
            Self::Ending => f.write_str("Ending"),
            Self::Over(over) => f.debug_tuple("Over").field(over).finish(),
        }
    }
}

impl fmt::Debug for crate::tasks::Offers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Offers")
            .field("hold", &self.hold)
            .field("go_on", &self.go_on)
            .field("end", &self.end)
            .field("again", &self.again)
            .finish()
    }
}

impl fmt::Debug for crate::tasks::Tally {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tally")
            .field("waiting", &self.waiting)
            .field("out", &self.out)
            .field("done", &self.done)
            .field("refused", &self.refused)
            .field("failed", &self.failed)
            .field("unclear", &self.unclear)
            .field("not_sent", &self.not_sent)
            .finish()
    }
}

impl fmt::Debug for crate::tasks::Work {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Work")
            .field("kind", &self.kind())
            .field("phase", &self.phase())
            .field("tally", &self.tally())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::tasks::Gate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Go => f.write_str("Go"),
            Self::Hold => f.write_str("Hold"),
            Self::Wait(ms) => f.debug_tuple("Wait").field(ms).finish(),
            Self::End => f.write_str("End"),
        }
    }
}

impl fmt::Debug for crate::tasks::PutOff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PutOff")
            .field("until_ms", &self.until_ms)
            .field("again", &self.again)
            .finish()
    }
}

impl fmt::Debug for crate::tasks::Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry")
            .field("shows", &self.shows)
            .field("began_ms", &self.began_ms)
            .field("over", &self.over)
            .field("seen", &self.seen)
            .finish()
    }
}

impl fmt::Debug for crate::tasks::Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Summary")
            .field("active", &self.active)
            .field("missed", &self.missed)
            .finish()
    }
}

debug_model!(
    crate::tasks::Act => "Act",
    crate::tasks::WorkModel => "WorkModel",
);

// A long message (LM-1 to LM-12): counts, settings and answers, never the text.
debug_variants!(crate::long_message::LongMode {
    Automatic,
    Ask,
    Off
});
debug_variants!(crate::long_message::Choice {
    Unsaid,
    Message,
    File
});
debug_variants!(crate::long_message::Decides {
    Default,
    Application,
    Profile,
    Account,
    Narrower,
    Stronger
});
debug_variants!(crate::long_message::Encryption {
    Encrypted,
    Clear,
    Unknown
});
debug_variants!(crate::long_message::KeepIn {
    Profile,
    Account,
    Room
});
debug_variants!(crate::long_message::Kept { Automatic, Off });
debug_variants!(crate::long_message::FileKind { Markdown, Text });

impl fmt::Debug for crate::long_message::ModeRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(mode) => f.debug_tuple("Value").field(mode).finish(),
            Self::Failed => f.write_str("Failed"),
        }
    }
}

impl fmt::Debug for crate::long_message::Limits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Limits")
            .field("chars", &self.chars)
            .field("lines", &self.lines)
            .finish()
    }
}

impl fmt::Debug for crate::long_message::Draft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Draft")
            .field("chars", &self.chars)
            .field("lines", &self.lines)
            .field("fits", &self.fits)
            .field("loses", &self.loses)
            .finish()
    }
}

impl fmt::Debug for crate::long_message::Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Message => f.write_str("Message"),
            Self::File => f.write_str("File"),
            Self::Ask { message } => f.debug_struct("Ask").field("message", message).finish(),
        }
    }
}

// Changes of the room (CG-1 to CG-15): the shell's own numbers and places,
// never a name, a path or a value of a content.
debug_variants!(crate::changes::DeletedShown { All, Own, Nothing });

debug_variants!(crate::changes::DeletedBy {
    Author,
    Other,
    Unsaid,
    Awaited,
    Refused,
});

debug_variants!(crate::changes::Look {
    Shown,
    Collapsed,
    Hidden
});

debug_model!(
    crate::changes::ToggledModel => "ToggledModel",
    crate::changes::ToldModel => "ToldModel",
);

impl fmt::Debug for crate::changes::LookRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LookRead")
            .field("membership", &self.membership)
            .field("look", &self.look)
            .finish()
    }
}

impl fmt::Debug for crate::changes::Stands {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Change(look) => f.debug_tuple("Change").field(look).finish(),
            Self::Drawn => f.write_str("Drawn"),
        }
    }
}

impl fmt::Debug for crate::changes::RunRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RunRow")
            .field("key", &self.key)
            .field("stands", &self.stands)
            .finish()
    }
}

impl fmt::Debug for crate::changes::Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut run = |name: &str, last: &usize, changes: &usize| {
            f.debug_struct(name)
                .field("last", last)
                .field("changes", changes)
                .finish()
        };
        match self {
            Self::Closed { last, changes } => run("Closed", last, changes),
            Self::Opened { last, changes } => run("Opened", last, changes),
            Self::Absent => f.write_str("Absent"),
            Self::Apart => f.write_str("Apart"),
            Self::Within { head } => f.debug_struct("Within").field("head", head).finish(),
            Self::Below { head } => f.debug_struct("Below").field("head", head).finish(),
        }
    }
}

impl fmt::Debug for crate::changes::Toggled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Toggled")
            .field("open", &self.open)
            .field("head", &self.head)
            .field("opened", &self.opened)
            .finish()
    }
}

impl fmt::Debug for crate::changes::Deed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Deed")
            .field("deed", &self.deed)
            .field("who", &self.who)
            .finish()
    }
}

impl fmt::Debug for crate::changes::Told {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Told")
            .field("deed", &self.deed)
            .field("named", &self.named)
            .field("others", &self.others)
            .field("times", &self.times)
            .finish()
    }
}

impl fmt::Debug for crate::changes::Leaf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Leaf")
            .field("path", &self.path)
            .field("item", &self.item)
            .field("value", &self.value)
            .finish()
    }
}

impl fmt::Debug for crate::changes::Differs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Differs")
            .field("before", &self.before)
            .field("after", &self.after)
            .finish()
    }
}

// Reactions (RX-1 to RX-7): the shell's own numbers and places, never a key or
// a user ID.
impl fmt::Debug for crate::reactions::SentKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SentKey")
            .field("meaning", &self.meaning)
            .field("people", &self.people)
            .finish()
    }
}

impl fmt::Debug for crate::reactions::MergedReaction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MergedReaction")
            .field("keys", &self.keys)
            .field("people", &self.people)
            .field("own", &self.own)
            .finish()
    }
}

impl fmt::Debug for crate::reactions::Press {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Send => f.write_str("Send"),
            Self::TakeBack { keys } => f.debug_struct("TakeBack").field("keys", keys).finish(),
        }
    }
}

// Vim keys (VI-1 to VI-22). A key, a find, a piece and a cell can hold a
// character of the draft, so none is written; places, counts, the names of
// registers and of brackets are.
debug_variants!(crate::vim::Mode {
    Insert,
    Normal,
    Visual,
    VisualLine,
    Replace
});
debug_variants!(crate::vim::Operator {
    Delete,
    Change,
    Yank,
    Indent,
    Outdent,
    Swap,
    Lower,
    Upper
});
debug_variants!(crate::vim::InsertAt {
    Caret,
    After,
    FirstText,
    LineEnd,
    Below,
    Above
});
impl fmt::Debug for crate::vim::Then {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use crate::vim::Then;
        f.write_str(match self {
            Then::Nothing => "Nothing",
            Then::Undo => "Undo",
            Then::Redo => "Redo",
            Then::Repeat => "Repeat",
            Then::Send => "Send",
            Then::Palette => "Palette",
            Then::Search => "Search",
            Then::Leave => "Leave",
            Then::Above { rows } => {
                return f.debug_struct("Above").field("rows", rows).finish();
            }
        })
    }
}
debug_variants!(crate::vim::Reach {
    Before,
    Through,
    Lines
});

impl fmt::Debug for crate::vim::Cell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cell")
            .field("class", &self.class)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::vim::Find {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Find")
            .field("back", &self.back)
            .field("till", &self.till)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::vim::Motion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Left => f.write_str("Left"),
            Self::Right => f.write_str("Right"),
            Self::Up => f.write_str("Up"),
            Self::Down => f.write_str("Down"),
            Self::LineStart => f.write_str("LineStart"),
            Self::FirstText => f.write_str("FirstText"),
            Self::LineEnd => f.write_str("LineEnd"),
            Self::TextStart => f.write_str("TextStart"),
            Self::TextEnd => f.write_str("TextEnd"),
            Self::Word { big } => f.debug_struct("Word").field("big", big).finish(),
            Self::WordEnd { big } => f.debug_struct("WordEnd").field("big", big).finish(),
            Self::WordBack { big } => f.debug_struct("WordBack").field("big", big).finish(),
            Self::ParaNext => f.write_str("ParaNext"),
            Self::ParaBack => f.write_str("ParaBack"),
            Self::Match => f.write_str("Match"),
            Self::Find(find) => f.debug_tuple("Find").field(find).finish(),
            Self::FindAgain { back } => f.debug_struct("FindAgain").field("back", back).finish(),
        }
    }
}

impl fmt::Debug for crate::vim::Object {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Word { big } => f.debug_struct("Word").field("big", big).finish(),
            Self::Quote(mark) => f.debug_tuple("Quote").field(mark).finish(),
            Self::Bracket(open) => f.debug_tuple("Bracket").field(open).finish(),
        }
    }
}

impl fmt::Debug for crate::vim::Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Motion(motion) => f.debug_tuple("Motion").field(motion).finish(),
            Self::Lines => f.write_str("Lines"),
            Self::Object { object, around } => f
                .debug_struct("Object")
                .field("object", object)
                .field("around", around)
                .finish(),
            Self::Selection => f.write_str("Selection"),
        }
    }
}

impl fmt::Debug for crate::vim::Act {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Move(motion) => f.debug_tuple("Move").field(motion).finish(),
            Self::Operate(operator, target) => f
                .debug_tuple("Operate")
                .field(operator)
                .field(target)
                .finish(),
            Self::Select { object, around } => f
                .debug_struct("Select")
                .field("object", object)
                .field("around", around)
                .finish(),
            Self::Put { before } => f.debug_struct("Put").field("before", before).finish(),
            Self::Insert(at) => f.debug_tuple("Insert").field(at).finish(),
            Self::ReplaceWith(_) => f.write_str("ReplaceWith(..)"),
            Self::SwapCase => f.write_str("SwapCase"),
            Self::Join => f.write_str("Join"),
            Self::Undo => f.write_str("Undo"),
            Self::Redo => f.write_str("Redo"),
            Self::Repeat => f.write_str("Repeat"),
            Self::Visual { lines } => f.debug_struct("Visual").field("lines", lines).finish(),
            Self::SwapEnds => f.write_str("SwapEnds"),
            Self::Overtype => f.write_str("Overtype"),
            Self::Escape => f.write_str("Escape"),
            Self::Send => f.write_str("Send"),
            Self::Palette => f.write_str("Palette"),
            Self::Search => f.write_str("Search"),
        }
    }
}

impl fmt::Debug for crate::vim::Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Command")
            .field("count", &self.count)
            .field("register", &self.register)
            .field("act", &self.act)
            .finish()
    }
}

impl fmt::Debug for crate::vim::Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Char(_) => f.write_str("Char(..)"),
            Self::Escape => f.write_str("Escape"),
            Self::Enter => f.write_str("Enter"),
            Self::Backspace => f.write_str("Backspace"),
            Self::Delete => f.write_str("Delete"),
            Self::Left => f.write_str("Left"),
            Self::Right => f.write_str("Right"),
            Self::Up => f.write_str("Up"),
            Self::Down => f.write_str("Down"),
            Self::Home => f.write_str("Home"),
            Self::End => f.write_str("End"),
            Self::Redo => f.write_str("Redo"),
            Self::Other => f.write_str("Other"),
        }
    }
}

impl fmt::Debug for crate::vim::Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Start => f.write_str("Start"),
            Self::Register => f.write_str("Register"),
            Self::G => f.write_str("G"),
            Self::Find { back, till } => f
                .debug_struct("Find")
                .field("back", back)
                .field("till", till)
                .finish(),
            Self::Replace => f.write_str("Replace"),
            Self::Object { around } => f.debug_struct("Object").field("around", around).finish(),
        }
    }
}

impl fmt::Debug for crate::vim::Pending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pending")
            .field("count", &self.count)
            .field("register", &self.register)
            .field("op", &self.op)
            .field("op_count", &self.op_count)
            .field("stage", &self.stage)
            .finish()
    }
}

impl fmt::Debug for crate::vim::Press {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Wait(pending) => f.debug_tuple("Wait").field(pending).finish(),
            Self::Cancel => f.write_str("Cancel"),
            Self::Do(command) => f.debug_tuple("Do").field(command).finish(),
            Self::NotMine => f.write_str("NotMine"),
        }
    }
}

impl fmt::Debug for crate::vim::Goal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Column(column) => f.debug_tuple("Column").field(column).finish(),
            Self::End => f.write_str("End"),
        }
    }
}

impl fmt::Debug for crate::vim::Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Place")
            .field("mode", &self.mode)
            .field("caret", &self.caret)
            .field("anchor", &self.anchor)
            .field("goal", &self.goal)
            .finish()
    }
}

impl fmt::Debug for crate::vim::Piece {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Old(at) => f.debug_tuple("Old").field(at).finish(),
            Self::Swap(at) => f.debug_tuple("Swap").field(at).finish(),
            Self::Lower(at) => f.debug_tuple("Lower").field(at).finish(),
            Self::Upper(at) => f.debug_tuple("Upper").field(at).finish(),
            Self::New(_) => f.write_str("New(..)"),
            Self::Put(at) => f.debug_tuple("Put").field(at).finish(),
        }
    }
}

impl fmt::Debug for crate::vim::Edit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Edit")
            .field("from", &self.from)
            .field("to", &self.to)
            .field("with", &self.with)
            .finish()
    }
}

impl fmt::Debug for crate::vim::Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Span")
            .field("from", &self.from)
            .field("to", &self.to)
            .field("lines", &self.lines)
            .finish()
    }
}

impl fmt::Debug for crate::vim::Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Outcome")
            .field("edit", &self.edit)
            .field("yank", &self.yank)
            .field("place", &self.place)
            .field("then", &self.then)
            .finish()
    }
}

impl fmt::Debug for crate::vim::Stores {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stores")
            .field("named", &self.named)
            .field("zero", &self.zero)
            .field("unnamed", &self.unnamed)
            .field("clipboard", &self.clipboard)
            .finish()
    }
}

impl fmt::Debug for crate::vim::Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unnamed => f.write_str("Unnamed"),
            Self::Named(name) => f.debug_tuple("Named").field(name).finish(),
            Self::Clipboard => f.write_str("Clipboard"),
            Self::Nothing => f.write_str("Nothing"),
        }
    }
}

impl fmt::Debug for crate::vim::Again {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Keep => f.write_str("Keep"),
            Self::Nothing => f.write_str("Nothing"),
            Self::Do(command) => f.debug_tuple("Do").field(command).finish(),
        }
    }
}

impl fmt::Debug for crate::vim::Steps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Steps")
            .field("back", &self.back)
            .field("ahead", &self.ahead)
            .finish()
    }
}

impl fmt::Debug for crate::vim::Mark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Mark(..)")
    }
}

impl fmt::Debug for crate::vim::Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Change").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::vim::Done {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Done").finish_non_exhaustive()
    }
}

// The keys when another tab is shown (TK-1 to TK-6): parts of a tab, which
// name nothing.
debug_variants!(crate::tab_keys::TabKeys {
    Typing,
    Commands,
    Messages,
    List
});

// Which avatars load (AV-1 to AV-10): interned numbers, which name nothing.
debug_variants!(crate::avatar_queue::Tell {
    Ask,
    Still,
    Nothing
});

impl fmt::Debug for crate::avatar_queue::Want {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Want")
            .field("avatar", &self.avatar)
            .field("room", &self.room)
            .field("asks", &self.asks)
            .finish()
    }
}

impl fmt::Debug for crate::avatar_queue::Ask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ask")
            .field("want", &self.want)
            .field("anew", &self.anew)
            .finish()
    }
}

impl fmt::Debug for crate::avatar_queue::Run {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Run")
            .field("want", &self.want)
            .field("number", &self.number)
            .finish()
    }
}

// The room's sidebar (RB-1 to RB-7): which list and a flag, which name
// nothing.
debug_variants!(crate::room_sidebar::SidebarList { Members, Threads });
debug_variants!(crate::room_sidebar::SidebarPlace {
    Beside,
    Over,
    Hidden
});

impl fmt::Debug for crate::room_sidebar::RoomSidebar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomSidebar")
            .field("list", &self.list)
            .field("keys", &self.keys)
            .finish()
    }
}

// The commands of bots (BO-1 to BO-15): places, numbers that the shell gave
// out, and flags, which name nothing.
debug_variants!(crate::bot_command::Fill { One, Many, Text });
debug_variants!(crate::bot_command::Written { Name, Local, Whole });

impl fmt::Debug for crate::bot_command::BrokenWords {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed => f.write_str("Malformed"),
            Self::Unclosed { before, start } => f
                .debug_struct("Unclosed")
                .field("before", before)
                .field("start", start)
                .finish(),
            Self::Behind { before, start, at } => f
                .debug_struct("Behind")
                .field("before", before)
                .field("start", start)
                .field("at", at)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::bot_command::Share {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Share")
            .field("from", &self.from)
            .field("to", &self.to)
            .finish()
    }
}

impl fmt::Debug for crate::bot_command::Misfit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing { parameter } => f
                .debug_struct("Missing")
                .field("parameter", parameter)
                .finish(),
            Self::TooMany { word } => f.debug_struct("TooMany").field("word", word).finish(),
        }
    }
}

impl fmt::Debug for crate::bot_command::Reach {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reach")
            .field("first", &self.first)
            .field("last", &self.last)
            .finish()
    }
}

impl fmt::Debug for crate::bot_command::Shape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Shape")
            .field("array", &self.array)
            .field("boolean", &self.boolean)
            .field("text", &self.text)
            .field("default_true", &self.default_true)
            .finish()
    }
}

impl fmt::Debug for crate::bot_command::Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Literal { equal, text } => f
                .debug_struct("Literal")
                .field("equal", equal)
                .field("text", text)
                .finish(),
            Self::Integer => f.write_str("Integer"),
            Self::Boolean => f.write_str("Boolean"),
            Self::User => f.write_str("User"),
            Self::RoomAlias => f.write_str("RoomAlias"),
            Self::Room => f.write_str("Room"),
            Self::Event => f.write_str("Event"),
            Self::ServerName => f.write_str("ServerName"),
            Self::Text => f.write_str("Text"),
        }
    }
}

impl fmt::Debug for crate::bot_command::WordFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WordFacts")
            .field("quoted", &self.quoted)
            .field("mentioned", &self.mentioned)
            .field("mixed", &self.mixed)
            .field("integer", &self.integer)
            .field("boolean", &self.boolean)
            .field("user", &self.user)
            .field("room_alias", &self.room_alias)
            .field("room", &self.room)
            .field("event", &self.event)
            .field("server_name", &self.server_name)
            .finish()
    }
}

impl fmt::Debug for crate::bot_command::ParameterFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParameterFacts")
            .field("key", &self.key)
            .field("optional", &self.optional)
            .field("readable", &self.readable)
            .field("default_fits", &self.default_fits)
            .field("typable", &self.typable)
            .finish()
    }
}

impl fmt::Debug for crate::bot_command::BotCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BotCommand")
            .field("bot", &self.bot)
            .field("local", &self.local)
            .field("name", &self.name)
            .finish()
    }
}

impl fmt::Debug for crate::bot_command::Asked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Plain => f.write_str("Plain"),
            Self::Local(local) => f.debug_tuple("Local").field(local).finish(),
            Self::Bot(bot) => f.debug_tuple("Bot").field(bot).finish(),
            Self::Nobody => f.write_str("Nobody"),
        }
    }
}

impl fmt::Debug for crate::bot_command::Described {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Described")
            .field("command", &self.command)
            .field("joined", &self.joined)
            .field("usable", &self.usable)
            .finish()
    }
}

impl fmt::Debug for crate::bot_command::Resolved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Own => f.write_str("Own"),
            Self::Bot(at) => f.debug_tuple("Bot").field(at).finish(),
            Self::Ambiguous => f.write_str("Ambiguous"),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

// The buttons of bots (BB-1 to BB-12): places, numbers that the shell gave out,
// and flags, which name nothing.
debug_variants!(crate::bot_button::Given {
    Nothing,
    Fits,
    Misfit
});
debug_variants!(crate::bot_button::Why {
    NoAction,
    UnknownAction,
    ForOthers,
    Shared,
    Outdated,
    Changed,
    Address,
    Unreadable,
    NotOnServer,
    CannotWrite,
    UnderWay
});
debug_variants!(crate::bot_button::Stand {
    OnItsWay,
    TakeOut,
    Over
});

impl fmt::Debug for crate::bot_button::ButtonFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ButtonFacts")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("icon", &self.icon)
            .field("row", &self.row)
            .finish()
    }
}

impl fmt::Debug for crate::bot_button::Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Place")
            .field("at", &self.at)
            .field("row", &self.row)
            .finish()
    }
}

impl fmt::Debug for crate::bot_button::Placed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Placed")
            .field("buttons", &self.buttons)
            .field("more", &self.more)
            .finish()
    }
}

impl fmt::Debug for crate::bot_button::Deed<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Unknown => f.write_str("Unknown"),
            Self::Link { opens } => f.debug_struct("Link").field("opens", opens).finish(),
            Self::Copy => f.write_str("Copy"),
            Self::Command {
                parameters,
                given,
                hidden,
            } => f
                .debug_struct("Command")
                .field("parameters", parameters)
                .field("given", given)
                .field("hidden", hidden)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::bot_button::Audience {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Everybody => f.write_str("Everybody"),
            Self::Named { me } => f.debug_struct("Named").field("me", me).finish(),
        }
    }
}

impl fmt::Debug for crate::bot_button::PressFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PressFacts")
            .field("audience", &self.audience)
            .field("pooled", &self.pooled)
            .field("latest", &self.latest)
            .field("deleted", &self.deleted)
            .field("same_button", &self.same_button)
            .field("same_revision", &self.same_revision)
            .field("on_server", &self.on_server)
            .field("joined", &self.joined)
            .field("may_send", &self.may_send)
            .field("read_only", &self.read_only)
            .field("under_way", &self.under_way)
            .finish()
    }
}

impl fmt::Debug for crate::bot_button::Press {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Off(why) => f.debug_tuple("Off").field(why).finish(),
            Self::Open => f.write_str("Open"),
            Self::Copy => f.write_str("Copy"),
            Self::Form => f.write_str("Form"),
            Self::Send { hidden } => f.debug_struct("Send").field("hidden", hidden).finish(),
        }
    }
}

impl fmt::Debug for crate::bot_button::Gap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchForm => f.write_str("NoSuchForm"),
            Self::Missing { field } => f.debug_struct("Missing").field("field", field).finish(),
            Self::Misfit { field } => f.debug_struct("Misfit").field("field", field).finish(),
        }
    }
}

impl fmt::Debug for crate::bot_button::Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Waits => f.write_str("Waits"),
            Self::Failed { recoverable } => f
                .debug_struct("Failed")
                .field("recoverable", recoverable)
                .finish(),
            Self::Sent => f.write_str("Sent"),
            Self::Gone => f.write_str("Gone"),
        }
    }
}

// Animated pictures (AM-1 to AM-11): a setting, facts of yes and no, a
// declared type and a size, which name nothing.
debug_variants!(crate::animation::AnimatedImages {
    Always,
    Hover,
    Never
});
debug_variants!(crate::animation::Motion {
    Plays,
    Holds,
    Still
});
debug_variants!(crate::animation::PicturePart {
    Image,
    Sticker,
    Emoji
});
debug_variants!(crate::animation::FileStep {
    Nothing,
    Fetch,
    WaitsForPress,
    TooLarge
});
debug_variants!(crate::animation::ImageKind {
    Gif,
    Apng,
    Png,
    WebP,
    Jpeg,
    Other
});

impl fmt::Debug for crate::animation::PlayFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlayFacts")
            .field("viewer", &self.viewer)
            .field("setting", &self.setting)
            .field("pressed", &self.pressed)
            .field("pointed", &self.pointed)
            .field("selected", &self.selected)
            .field("active", &self.active)
            .field("covered", &self.covered)
            .field("on_screen", &self.on_screen)
            .field("reduced_motion", &self.reduced_motion)
            .finish()
    }
}

impl fmt::Debug for crate::animation::FileFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileFacts")
            .field("motion", &self.motion)
            .field("tried", &self.tried)
            .field("pressed", &self.pressed)
            .field("rested", &self.rested)
            .field("size", &self.size)
            .field("loads", &self.loads)
            .field("local", &self.local)
            .finish()
    }
}

impl fmt::Debug for crate::animation::MoveFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MoveFacts")
            .field("stated", &self.stated)
            .field("learned", &self.learned)
            .field("part", &self.part)
            .field("kind", &self.kind)
            .finish()
    }
}

// Changed identities (CK-1 to CK-10): flags, places in a list and the shell's
// own numbers, never a user ID or a key.
debug_variants!(crate::identity_change::Standing {
    Fine,
    Reset,
    Broken,
    Lapsed
});
debug_variants!(crate::identity_change::Outgoing {
    Message,
    Edit,
    File,
    Sticker,
    Poll,
    Vote,
    SendAgain,
    SealedState,
    Reaction,
    Deletion,
    Pin,
    Invite,
    Verification,
    Other,
});
debug_variants!(crate::identity_change::Hold { Broken, Lapsed });
debug_variants!(crate::identity_change::Owed { Broken, Lapsed });
debug_variants!(crate::identity_change::Answer {
    Dismiss,
    GoOn,
    VerifyAgain
});

impl fmt::Debug for crate::identity_change::Settlement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Remember => f.write_str("Remember"),
            Self::Withdraw => f.write_str("Withdraw"),
            Self::Owe(owed) => f.debug_tuple("Owe").field(owed).finish(),
        }
    }
}

impl fmt::Debug for crate::identity_change::IdentityFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IdentityFacts")
            .field("known", &self.known)
            .field("verified", &self.verified)
            .field("was_verified", &self.was_verified)
            .field("new_key", &self.new_key)
            .field("own_verified", &self.own_verified)
            .field("owed", &self.owed)
            .finish()
    }
}

impl fmt::Debug for crate::identity_change::Seen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Seen")
            .field("key", &self.key)
            .field("standing", &self.standing)
            .finish()
    }
}

impl fmt::Debug for crate::identity_change::Notice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Broken(at) => f.debug_tuple("Broken").field(at).finish(),
            Self::Lapsed(who) => f.debug_tuple("Lapsed").field(who).finish(),
            Self::Reset(who) => f.debug_tuple("Reset").field(who).finish(),
        }
    }
}

// Which browser a link opens in (LB-1 to LB-14): the shell's own numbers and
// flags, which name nothing.
debug_variants!(crate::link_browser::Leaves {
    Nothing,
    Proxy,
    Tor
});
debug_variants!(crate::link_browser::Running {
    No,
    TakesLinks,
    TakesNone,
    Unknown
});
debug_variants!(crate::link_browser::Start {
    Launch,
    CopyInstead
});
debug_model!(crate::link_browser::LinkKind => "LinkKind");

impl fmt::Debug for crate::link_browser::Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::System => f.write_str("System"),
            Self::Browser(key) => f.debug_tuple("Browser").field(key).finish(),
        }
    }
}

impl fmt::Debug for crate::link_browser::Browser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Browser")
            .field("key", &self.key)
            .field("tor", &self.tor)
            .field("shown", &self.shown)
            .finish()
    }
}

impl fmt::Debug for crate::link_browser::Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ask => f.write_str("Ask"),
            Self::Last => f.write_str("Last"),
            Self::System => f.write_str("System"),
            Self::Browser(key) => f.debug_tuple("Browser").field(key).finish(),
        }
    }
}

impl fmt::Debug for crate::link_browser::Click {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Click")
            .field("policy", &self.policy)
            .field("system", &self.system)
            .field("rule", &self.rule)
            .field("agreed", &self.agreed)
            .field("last", &self.last)
            .field("doubtful", &self.doubtful)
            .field("ask", &self.ask)
            .field("pooled", &self.pooled)
            .finish()
    }
}

impl fmt::Debug for crate::link_browser::Decision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InApp => f.write_str("InApp"),
            Self::Refuse => f.write_str("Refuse"),
            Self::CopyOnly => f.write_str("CopyOnly"),
            Self::AskSystem { leaves } => {
                f.debug_struct("AskSystem").field("leaves", leaves).finish()
            }
            Self::Open { with } => f.debug_struct("Open").field("with", with).finish(),
            Self::Ask { marked, leaves } => f
                .debug_struct("Ask")
                .field("marked", marked)
                .field("leaves", leaves)
                .finish(),
        }
    }
}

debug_variants!(crate::topic::TopicForm { Plain, Html, Other });

// A form of a room's topic (TP-2): its kind and whether it has text, no text.
impl fmt::Debug for crate::topic::TopicText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TopicText")
            .field("form", &self.form)
            .field("blank", &self.blank)
            .finish()
    }
}

impl fmt::Debug for crate::topic::TopicShown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unset => f.write_str("Unset"),
            Self::Topic => f.write_str("Topic"),
            Self::Form(at) => f.debug_tuple("Form").field(at).finish(),
        }
    }
}

// The picture of a Tor circuit (TR-1 to TR-10): kinds, places and counts, never
// a relay, its address or its country (D1350).
debug_variants!(crate::tor_circuit::Hop {
    Relay,
    Bridge,
    Onion
});
debug_variants!(crate::tor_circuit::Said {
    Nothing,
    Unseen,
    NotConnected,
    Asking,
    NoneInUse,
    Circuits
});

impl fmt::Debug for crate::tor_circuit::StopKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Computer => f.write_str("Computer"),
            Self::Entry => f.write_str("Entry"),
            Self::Bridge => f.write_str("Bridge"),
            Self::Middle => f.write_str("Middle"),
            Self::Meeting => f.write_str("Meeting"),
            Self::Exit => f.write_str("Exit"),
            Self::OnionRelays => f.write_str("OnionRelays"),
            Self::Homeserver { onion } => {
                f.debug_struct("Homeserver").field("onion", onion).finish()
            }
        }
    }
}

impl fmt::Debug for crate::tor_circuit::Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stop")
            .field("kind", &self.kind)
            .field("hop", &self.hop)
            .finish()
    }
}

impl fmt::Debug for crate::tor_circuit::Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Answer")
            .field("run", &self.run)
            .field("circuits", &self.circuits)
            .field("age_ms", &self.age_ms)
            .finish()
    }
}

// The quick reactions (QR-1 to QR-10): the shell's own numbers, places and
// counts, never an emoji.
debug_variants!(crate::quick_reactions::Counting {
    Count,
    Skip,
    Forget
});

impl fmt::Debug for crate::emoji_search::Match {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Match")
            .field("entry", &self.entry)
            .field("near", &self.near)
            .finish()
    }
}

impl fmt::Debug for crate::quick_reactions::Use {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Use")
            .field("key", &self.key)
            .field("count", &self.count)
            .finish()
    }
}

impl fmt::Debug for crate::quick_reactions::Offered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Offered")
            .field("key", &self.key)
            .field("nth", &self.nth)
            .finish()
    }
}

impl fmt::Debug for crate::quick_reactions::MenuPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Quick(cell) => f.debug_tuple("Quick").field(cell).finish(),
            Self::Entry(entry) => f.debug_tuple("Entry").field(entry).finish(),
        }
    }
}

// How a sum is spelled (SU-1 to SU-7): places in a text, never the text.
debug_variants!(crate::sums::Put { Inch, FluidOunce });

impl fmt::Debug for crate::sums::Edit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Edit")
            .field("start", &self.start)
            .field("end", &self.end)
            .field("put", &self.put)
            .finish()
    }
}

impl fmt::Debug for crate::sums::Spelled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Comma { at } => f.debug_struct("Comma").field("at", at).finish(),
            Self::Sum { edits } => f.debug_struct("Sum").field("edits", edits).finish(),
        }
    }
}

impl fmt::Debug for crate::sums::Asked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Asked")
            .field("amount_end", &self.amount_end)
            .field("target", &self.target)
            .finish()
    }
}

// What a redacted copy of an event's source shows (RC-1 to RC-12): kinds, places
// in a text and how far a time is from the event's own, never the text.
debug_variants!(crate::source_copy::Treat {
    Constant,
    Text,
    Html,
    Other,
    Count,
    Time,
    Removed,
    Unknown
});

debug_model!(
    crate::source_copy::Place => "Place",
    crate::source_copy::Lists => "Lists",
);

impl fmt::Debug for crate::source_copy::Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Known(treat) => f.debug_tuple("Known").field(treat).finish(),
            Self::Id => f.write_str("Id"),
            Self::Unlisted => f.write_str("Unlisted"),
        }
    }
}

impl fmt::Debug for crate::source_copy::Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("Null"),
            Self::Bool => f.write_str("Bool"),
            Self::Number => f.write_str("Number"),
            Self::EmptyString => f.write_str("EmptyString"),
            Self::String { known } => f.debug_struct("String").field("known", known).finish(),
            Self::Container => f.write_str("Container"),
        }
    }
}

impl fmt::Debug for crate::source_copy::Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AsIs => f.write_str("AsIs"),
            Self::Kind => f.write_str("Kind"),
            Self::Removed => f.write_str("Removed"),
            Self::Elapsed => f.write_str("Elapsed"),
            Self::StandIn => f.write_str("StandIn"),
            Self::Pieces { html } => f.debug_struct("Pieces").field("html", html).finish(),
            Self::Inside => f.write_str("Inside"),
        }
    }
}

impl fmt::Debug for crate::source_copy::Distance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Same => f.write_str("Same"),
            Self::After { seconds } => f.debug_struct("After").field("seconds", seconds).finish(),
            Self::Before { seconds } => f.debug_struct("Before").field("seconds", seconds).finish(),
            Self::LongAfter => f.write_str("LongAfter"),
            Self::LongBefore => f.write_str("LongBefore"),
        }
    }
}

impl fmt::Debug for crate::source_copy::What {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shape => f.write_str("Shape"),
            Self::Fixed => f.write_str("Fixed"),
            Self::Markup => f.write_str("Markup"),
            Self::Name { index } => f.debug_struct("Name").field("index", index).finish(),
            Self::Word => f.write_str("Word"),
            Self::InTag => f.write_str("InTag"),
        }
    }
}

impl fmt::Debug for crate::source_copy::Piece {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Piece")
            .field("start", &self.start)
            .field("end", &self.end)
            .field("what", &self.what)
            .finish()
    }
}

// What an address says (AF-1 to AF-11). An address and a network's number are
// not printed (D22, D980), only what kind each is.
debug_variants!(crate::address_facts::NetworkKind {
    Home,
    Vpn,
    Hosting,
    Other,
    NotPublic,
    Unknown
});

debug_variants!(crate::address_facts::Sighting { Home, Unexpected });

debug_variants!(crate::address_facts::Marking {
    Marked,
    Already,
    Full
});

debug_model!(
    crate::address_facts::RangeModel => "RangeModel",
    crate::address_facts::Table => "Table",
    crate::address_facts::Place => "Place",
);

impl fmt::Debug for crate::address_facts::Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::V4(_) => "V4(..)",
            Self::V6(_) => "V6(..)",
        })
    }
}

impl fmt::Debug for crate::address_facts::HomeNetworks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HomeNetworks")
            .field("count", &self.numbers().len())
            .finish()
    }
}

// The ticks of a list (component 174): whether there are any, never which.
debug_variants!(crate::ticks::Takes {
    Ticked,
    Selected,
    Nobody
});

debug_variants!(crate::ticks::MenuBy { Pointer, Key });

debug_variants!(crate::ticks::AllBox {
    Empty,
    Partial,
    Full
});

debug_variants!(crate::ticks::React {
    Add,
    TakeBack,
    Leave
});

debug_model!(
    crate::ticks::RangeModel => "RangeModel",
    crate::ticks::TicksModel => "TicksModel",
);

impl fmt::Debug for crate::ticks::Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tick(at) => f.debug_tuple("Tick").field(at).finish(),
            Self::Draw(to) => f.debug_tuple("Draw").field(to).finish(),
            Self::Move(at) => f.debug_tuple("Move").field(at).finish(),
            Self::All => f.write_str("All"),
            Self::Clear => f.write_str("Clear"),
        }
    }
}

impl fmt::Debug for crate::ticks::Counts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Counts")
            .field("ticked", &self.ticked)
            .field("hidden", &self.hidden)
            .field("all", &self.all)
            .finish()
    }
}

impl fmt::Debug for crate::ticks::Reactable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reactable")
            .field("may_add", &self.may_add)
            .field("may_take_back", &self.may_take_back)
            .field("own", &self.own)
            .finish()
    }
}

impl fmt::Debug for crate::ticks::Ticks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ticks")
            .field("any", &self.any())
            .field("range_start", &self.range_start())
            .field("lost", &self.is_lost())
            .finish_non_exhaustive()
    }
}

// Deleting many messages (DL-1 to DL-10): numbers, times and flags. Whose the
// messages are and which never comes into the core.
debug_variants!(crate::own_member::Which { Name, Picture });
debug_variants!(crate::own_member::Refusal { NotJoined, Blank });

/// How long the texts are and never what they say: they name a person.
impl fmt::Debug for crate::own_member::Wanted<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::This(text) => f.debug_tuple("This").field(&text.len()).finish(),
            Self::AccountOwn(own) => f
                .debug_tuple("AccountOwn")
                .field(&own.map(str::len))
                .finish(),
        }
    }
}

/// As [`Wanted`](crate::own_member::Wanted): no text.
impl fmt::Debug for crate::own_member::Step<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Write(value) => f.debug_tuple("Write").field(&value.map(str::len)).finish(),
            Self::Same => f.write_str("Same"),
            Self::Refused(refusal) => f.debug_tuple("Refused").field(refusal).finish(),
        }
    }
}

debug_variants!(crate::sweep::RangeProblem {
    Missing,
    Both,
    BadPast,
    BadLast
});
debug_variants!(crate::sweep::Sort {
    Message,
    Edit,
    Other
});
debug_variants!(crate::sweep::Look {
    Take,
    Alone,
    WithItsMessage,
    Skip
});
debug_variants!(crate::sweep::DeleteRefusal { Gone, NotAllowed });

impl fmt::Debug for crate::sweep::Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Range")
            .field("since", &self.since())
            .field("last", &self.last())
            .finish()
    }
}

impl fmt::Debug for crate::sweep::Fact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fact")
            .field("named", &self.named)
            .field("state", &self.state)
            .field("deleted", &self.deleted)
            .field("sort", &self.sort)
            .field("typed", &self.typed)
            .field("at_ms", &self.at_ms)
            .finish()
    }
}

impl fmt::Debug for crate::sweep::Found {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Found")
            .field("key", &self.key)
            .field("of", &self.of)
            .field("look", &self.look)
            .finish()
    }
}

impl fmt::Debug for crate::sweep::Sweep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sweep")
            .field("over", &self.over())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::sweep::DeletePermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeletePermit")
            .field("at", &self.at())
            .finish()
    }
}

impl fmt::Debug for crate::sweep::DeleteStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refuse(refusal) => f.debug_tuple("Refuse").field(refusal).finish(),
            Self::Ask => f.write_str("Ask"),
            Self::Do(permit) => f.debug_tuple("Do").field(permit).finish(),
        }
    }
}

// Cleaning up (CU-1 to CU-13): the shell's own numbers, times and flags. A
// reading prints how much it holds, and not who came.
impl fmt::Debug for crate::cleanup::Came {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Done => f.write_str("Done"),
            Self::Refused(why) => f.debug_tuple("Refused").field(why).finish(),
            Self::Not => f.write_str("Not"),
        }
    }
}

impl fmt::Debug for crate::cleanup::Acted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Acted")
            .field("room", &self.room)
            .field("user", &self.user)
            .field("came", &self.came)
            .finish()
    }
}

impl fmt::Debug for crate::cleanup::Wrote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Wrote")
            .field("room", &self.room)
            .field("user", &self.user)
            .finish()
    }
}

impl fmt::Debug for crate::cleanup::Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Change")
            .field("user", &self.user)
            .field("at_ms", &self.at_ms)
            .field("in_now", &self.in_now)
            .field("before", &self.before)
            .field("replaces", &self.replaces)
            .field("own", &self.own)
            .field("power", &self.power)
            .field("named", &self.named)
            .finish()
    }
}

debug_variants!(crate::cleanup::Before {
    Absent,
    Unreadable,
    In,
    NotIn
});

impl fmt::Debug for crate::cleanup::Seen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Seen")
            .field("user", &self.user)
            .field("at_ms", &self.at_ms)
            .field("in_now", &self.in_now)
            .field("was_in", &self.was_in)
            .field("kept_out", &self.kept_out)
            .finish()
    }
}

impl fmt::Debug for crate::cleanup::Newcomers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Newcomers")
            .field("entered", &self.entered)
            .field("unclear", &self.unclear)
            .finish()
    }
}

impl fmt::Debug for crate::cleanup::Arrivals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Arrivals")
            .field("over", &self.over())
            .finish_non_exhaustive()
    }
}

// Asking to join (KN-1 to KN-14). A reason is what somebody wrote, so only its
// length is printed; a watch holds who asked, which nobody needs in a log.
debug_variants!(crate::knocking::WayIn {
    Open,
    Invitation,
    Waiting,
    Barred,
    Ask,
    Join,
    Closed
});
debug_variants!(crate::knocking::Refusal {
    AlreadyIn,
    Invited,
    AlreadyAsked,
    Banned,
    ReasonTooLong
});
debug_variants!(crate::knocking::Outcome {
    LetIn,
    Joined,
    TurnedDown,
    Banned,
    Withdrawn,
    Ended
});
debug_variants!(crate::knocking::Listing {
    Hidden,
    Listed,
    Told
});
debug_variants!(crate::knocking::Stage { Listening, Told });

impl fmt::Debug for crate::knocking::KnockPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KnockPermit")
            .field("room", &self.room())
            .field(
                "reason_chars",
                &self.reason().map(|reason| reason.chars().count()),
            )
            .finish()
    }
}

impl fmt::Debug for crate::knocking::KnockStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refuse(refusal) => f.debug_tuple("Refuse").field(refusal).finish(),
            Self::Confirm => f.write_str("Confirm"),
            Self::Send(permit) => f.debug_tuple("Send").field(permit).finish(),
        }
    }
}

impl fmt::Debug for crate::knocking::Watch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Watch").finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::knocking::ShownReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShownReason")
            .field("chars", &self.text.chars().count())
            .field("cut", &self.cut)
            .finish()
    }
}

// The message index (MI-1 to MI-8): how much is known of an event, and its
// kind, which name nothing.
debug_variants!(crate::message_index::Held {
    Nothing,
    Unreadable,
    Read,
    Gone
});
debug_variants!(crate::message_index::Seen {
    Unreadable,
    Read,
    Gone
});
debug_variants!(crate::message_index::Kind {
    Message,
    Sticker,
    Poll
});

// The decoding process (DC-1 to DC-13): variants, flags, sizes and counts,

// Sharing history (HX-1 to HX-20). Rooms, people, bundles and sessions are the
// shell's interned keys, and the rest are names and counts, which name nothing.
debug_variants!(crate::history_share::HistoryVisibility {
    WorldReadable,
    Shared,
    Invited,
    Joined,
    Unknown
});
debug_variants!(crate::history_share::OwnSigning {
    NoIdentity,
    DeviceNotSigned,
    DeviceSigned
});
debug_variants!(crate::history_share::PersonIdentity {
    Missing,
    Changed,
    Replaced,
    NotVerified,
    Verified
});
debug_variants!(crate::history_share::ShareRefusal {
    Yourself,
    AccountsNotRead,
    OwnAccount,
    NotJoined,
    EncryptionUnknown,
    NotEncrypted,
    HistoryUnknown,
    HistoryClosed,
    OnlyInvited,
    PersonNotHere,
    NoOwnIdentity,
    ThisDeviceNotSigned,
    NoIdentity,
    IdentityChanged,
    VerifiedPeopleOnly,
    NoSignedDevice,
    DevicesBlocked,
    BackupNotRead,
    NoKeys
});
debug_variants!(crate::history_share::SameName {
    Nobody,
    NotRead,
    Somebody
});
debug_variants!(crate::history_share::SenderDevice {
    Unknown,
    NotSigned,
    Signed
});
debug_variants!(crate::history_share::KnownAs {
    Replaced,
    NotVerified,
    Verified
});
debug_variants!(crate::history_share::OfferRefusal {
    OwnAccount,
    AccountsNotRead,
    NotJoined,
    SenderNotHere,
    Ignored,
    DeviceUnknown,
    DeviceNotSigned,
    IdentityChanged
});
debug_variants!(crate::history_share::OfferPhase {
    Waiting,
    Fetching,
    Failed,
    Dismissed
});
debug_variants!(crate::history_share::FetchEnd {
    Done,
    FailedForNow,
    FailedForGood
});
debug_variants!(crate::history_share::ShieldCode {
    AuthenticityNotGuaranteed,
    UnknownDevice,
    UnsignedDevice,
    UnverifiedIdentity,
    VerificationViolation,
    MismatchedSender,
    SentInClear
});
debug_variants!(crate::history_share::ShieldLook { Nothing, Grey, Red });
debug_variants!(crate::history_share::SharedWords {
    CannotTell,
    SaysFromYou
});

impl fmt::Debug for crate::history_share::Mentions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Mentions")
            .field("room", &self.room)
            .field("person", &self.person)
            .field("not_signed", &self.not_signed)
            .field("blocked", &self.blocked)
            .field("same_name", &self.same_name)
            .field("not_verified", &self.not_verified)
            .field("replaced", &self.replaced)
            .finish()
    }
}

impl fmt::Debug for crate::history_share::ShareYes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAsked => f.write_str("NotAsked"),
            Self::Answered(said) => f.debug_tuple("Answered").field(said).finish(),
            Self::Skipped => f.write_str("Skipped"),
        }
    }
}

impl fmt::Debug for crate::history_share::SharePermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharePermit")
            .field("room", &self.room())
            .field("person", &self.person())
            .finish()
    }
}

impl fmt::Debug for crate::history_share::ShareAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(why) => f.debug_tuple("Refused").field(why).finish(),
            Self::Ask(mentions) => f.debug_tuple("Ask").field(mentions).finish(),
            Self::Go(permit) => f.debug_tuple("Go").field(permit).finish(),
        }
    }
}

impl fmt::Debug for crate::history_share::Offer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Offer")
            .field("key", &self.key)
            .field("room", &self.room)
            .field("sender", &self.sender)
            .field("bundle", &self.bundle)
            .field("known", &self.known)
            .field("phase", &self.phase)
            .field("declined", &self.declined)
            .finish()
    }
}

impl fmt::Debug for crate::history_share::SavedOffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SavedOffer")
            .field("room", &self.room)
            .field("sender", &self.sender)
            .field("bundle", &self.bundle)
            .field("known", &self.known)
            .field("dismissed", &self.dismissed)
            .field("declined", &self.declined)
            .finish()
    }
}

impl fmt::Debug for crate::history_share::ShownOffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShownOffer")
            .field("offer", &self.offer)
            .field("known_as", &self.known_as)
            .finish()
    }
}

impl fmt::Debug for crate::history_share::Offers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Offers")
            .field("next", &self.next_key())
            .field("offers", &self.offers())
            .finish()
    }
}

impl fmt::Debug for crate::history_share::OfferAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Fetch {
                key,
                room,
                sender,
                bundle,
            } => f
                .debug_struct("Fetch")
                .field("key", key)
                .field("room", room)
                .field("sender", sender)
                .field("bundle", bundle)
                .finish(),
            Self::Refused { key, why } => f
                .debug_struct("Refused")
                .field("key", key)
                .field("why", why)
                .finish(),
            Self::ShowAgain { key, known_as } => f
                .debug_struct("ShowAgain")
                .field("key", key)
                .field("known_as", known_as)
                .finish(),
            Self::Ended {
                key,
                room,
                sender,
                end,
            } => f
                .debug_struct("Ended")
                .field("key", key)
                .field("room", room)
                .field("sender", sender)
                .field("end", end)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::history_share::BundleAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyKeys => f.write_str("TooManyKeys"),
            Self::NothingUsable => f.write_str("NothingUsable"),
            Self::Take(places) => f.debug_tuple("Take").field(&places.len()).finish(),
        }
    }
}

// Sharing a space's history ahead (HA-1 to HA-17). Rooms, spaces, people,
// identity keys and sessions are the shell's interned keys, and the rest are
// names, times and counts, which name nothing.
debug_variants!(crate::history_ahead::AfterJoin {
    WhenTheyJoin,
    WithMyNextMessage,
    Ask,
    Never
});
debug_variants!(crate::history_ahead::NotNoted {
    TooManyRooms,
    RoomTwice,
    Full
});
debug_variants!(crate::history_ahead::Occasion {
    Ahead,
    TheyJoined,
    UserWrites
});

impl fmt::Debug for crate::history_ahead::ListedRoom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ListedRoom")
            .field("room", &self.room)
            .field("ticked", &self.ticked)
            .finish()
    }
}

impl fmt::Debug for crate::history_ahead::InviteList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InviteList")
            .field("rooms", &self.rooms)
            .field("left_out", &self.left_out)
            .finish()
    }
}

impl fmt::Debug for crate::history_ahead::Invitation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Invitation")
            .field("person", &self.person)
            .field("space", &self.space)
            .field("identity", &self.identity)
            .field("after_join", &self.after_join)
            .finish()
    }
}

impl fmt::Debug for crate::history_ahead::Note {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Note")
            .field("key", &self.key)
            .field("person", &self.person)
            .field("space", &self.space)
            .field("identity", &self.identity)
            .field("after_join", &self.after_join)
            .field("invited_ms", &self.invited_ms)
            .field("joined", &self.joined)
            .finish()
    }
}

impl fmt::Debug for crate::history_ahead::RoomStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotTicked => f.write_str("NotTicked"),
            Self::ToSend => f.write_str("ToSend"),
            Self::Sent { upload, at_ms } => f
                .debug_struct("Sent")
                .field("upload", upload)
                .field("at_ms", at_ms)
                .finish(),
            Self::Missed => f.write_str("Missed"),
        }
    }
}

impl fmt::Debug for crate::history_ahead::RoomNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomNote")
            .field("note", &self.note)
            .field("room", &self.room)
            .field("stage", &self.stage)
            .finish()
    }
}

impl fmt::Debug for crate::history_ahead::Settled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Settled")
            .field("person", &self.person)
            .field("room", &self.room)
            .finish()
    }
}

impl fmt::Debug for crate::history_ahead::Went {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Went")
            .field("upload", &self.upload)
            .field("session", &self.session)
            .finish()
    }
}

impl fmt::Debug for crate::history_ahead::SavedNotes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SavedNotes")
            .field("next", &self.next)
            .field("notes", &self.notes)
            .field("rooms", &self.rooms)
            .field("settled", &self.settled)
            .field("went", &self.went)
            .finish()
    }
}

impl fmt::Debug for crate::history_ahead::NotesInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Passed => f.write_str("Passed"),
            Self::SpaceChanged {
                person,
                space,
                membership,
                ours,
            } => f
                .debug_struct("SpaceChanged")
                .field("person", person)
                .field("space", space)
                .field("membership", membership)
                .field("ours", ours)
                .finish(),
            Self::NotNow { person, room } => f
                .debug_struct("NotNow")
                .field("person", person)
                .field("room", room)
                .finish(),
            Self::Shared { person, room } => f
                .debug_struct("Shared")
                .field("person", person)
                .field("room", room)
                .finish(),
            Self::Stopped { note } => f.debug_struct("Stopped").field("note", note).finish(),
            Self::CannotGo { note, room } => f
                .debug_struct("CannotGo")
                .field("note", note)
                .field("room", room)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::history_ahead::AheadRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoNote => f.write_str("NoNote"),
            Self::NotTicked => f.write_str("NotTicked"),
            Self::Done => f.write_str("Done"),
            Self::Missed => f.write_str("Missed"),
            Self::NotChosen => f.write_str("NotChosen"),
            Self::ClockBehind => f.write_str("ClockBehind"),
            Self::NotInSpace => f.write_str("NotInSpace"),
            Self::NotOfSpace => f.write_str("NotOfSpace"),
            Self::Banned => f.write_str("Banned"),
            Self::Ignored => f.write_str("Ignored"),
            Self::OtherIdentity => f.write_str("OtherIdentity"),
            Self::Share(why) => f.debug_tuple("Share").field(why).finish(),
            Self::AsksFirst => f.write_str("AsksFirst"),
        }
    }
}

impl fmt::Debug for crate::history_ahead::AheadAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(why) => f.debug_tuple("Refused").field(why).finish(),
            Self::Go(permit) => f.debug_tuple("Go").field(permit).finish(),
        }
    }
}

impl fmt::Debug for crate::history_ahead::Lacking {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lacking")
            .field("note", &self.note)
            .field("person", &self.person)
            .field("space", &self.space)
            .field("sessions", &self.sessions)
            .field("last_ms", &self.last_ms)
            .finish()
    }
}

impl fmt::Debug for crate::history_ahead::AcceptedSpace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcceptedSpace")
            .field("space", &self.space)
            .field("by", &self.by)
            .field("identity", &self.identity)
            .field("still_in", &self.still_in)
            .finish()
    }
}

impl fmt::Debug for crate::history_ahead::Unasked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ask => f.write_str("Ask"),
            Self::WhenOpened => f.write_str("WhenOpened"),
            Self::Take(known_as) => f.debug_tuple("Take").field(known_as).finish(),
        }
    }
}

impl fmt::Debug for crate::history_ahead::AheadPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AheadPermit")
            .field("note", &self.note())
            .field("room", &self.room())
            .field("person", &self.person())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::history_ahead::Notes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Notes")
            .field("saved", &self.saved())
            .finish()
    }
}

impl fmt::Debug for crate::history_share::SdkShield {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Grey(code) => f.debug_tuple("Grey").field(code).finish(),
            Self::Red(code) => f.debug_tuple("Red").field(code).finish(),
        }
    }
}

impl fmt::Debug for crate::history_share::RowSays {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RowSays")
            .field("look", &self.look)
            .field("reason", &self.reason)
            .field("shared", &self.shared)
            .finish()
    }
}

// The decoding process (DC-1 to DC-10): variants, flags, sizes and counts,
// which name no account, room or file. Permits show nothing.
debug_variants!(crate::decoding::Unfit {
    OtherProtocol,
    NotConfined,
    NoReport
});

debug_variants!(crate::decoding::Unanswered {
    Ended,
    TookTooLong,
    Refused
});

impl fmt::Debug for crate::decoding::NextStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::AskAgain(_) => "AskAgain",
            Self::GiveUp => "GiveUp",
        })
    }
}

impl fmt::Debug for crate::decoding::Again {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Again")
    }
}

impl fmt::Debug for crate::decoding::ProcessReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProcessReport")
            .field("protocol", &self.protocol)
            .field("reads_files", &self.reads_files)
            .field("writes_files", &self.writes_files)
            .field("network", &self.network)
            .field("programs", &self.programs)
            .field("parent", &self.parent)
            .field("new_code", &self.new_code)
            .finish()
    }
}

impl fmt::Debug for crate::decoding::DecodePermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DecodePermit")
    }
}

impl fmt::Debug for crate::decoding::Bound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shorter(side) => f.debug_tuple("Shorter").field(side).finish(),
            Self::Longer(side) => f.debug_tuple("Longer").field(side).finish(),
            Self::File(most) => f.debug_tuple("File").field(most).finish(),
        }
    }
}

impl fmt::Debug for crate::decoding::Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Request")
            .field("bound", &self.bound())
            .field("bytes", &self.bytes())
            .field("again", &self.again())
            .finish()
    }
}

// A received drawing (DS-1 to DS-7): a size and a length.
impl fmt::Debug for crate::decoding::drawing::DrawingRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DrawingRequest")
            .field("side", &self.side())
            .field("bytes", &self.bytes())
            .field("limit_ms", &self.limit_ms())
            .finish()
    }
}

// The limits of received media (BL-1 to BL-7): numbers of settings.
impl fmt::Debug for crate::media_limits::MediaNumbers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MediaNumbers")
            .field("auto_mb", &self.auto_mb)
            .field("largest_mb", &self.largest_mb)
            .field("svg_mb", &self.svg_mb)
            .field("svg_seconds", &self.svg_seconds)
            .field("text_preview_kb", &self.text_preview_kb)
            .field("text_mb", &self.text_mb)
            .finish()
    }
}

impl fmt::Debug for crate::media_limits::MediaLimits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MediaLimits")
            .field("auto_bytes", &self.auto_bytes())
            .field("largest_bytes", &self.largest_bytes())
            .field("svg_bytes", &self.svg_bytes())
            .field("svg_ms", &self.svg_ms())
            .field("text_preview_bytes", &self.text_preview_bytes())
            .field("text_bytes", &self.text_bytes())
            .finish()
    }
}

debug_variants!(crate::decoding::code_block::BlockState {
    Unasked,
    Asked,
    Ready,
    Held,
    Failed
});
debug_variants!(crate::decoding::code_block::Stands { Drawing, Code });
debug_variants!(crate::decoding::code_block::Offer {
    Nothing,
    ShowCode,
    ShowDrawing,
    Draw,
    DrawAgain
});
debug_variants!(crate::decoding::code_block::KeyPress {
    Drawings,
    Code,
    Again,
    Nothing
});

impl fmt::Debug for crate::decoding::code_block::BlockFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BlockFacts")
            .field("masked", &self.masked)
            .field("state", &self.state)
            .field("code_asked", &self.code_asked)
            .finish()
    }
}

impl fmt::Debug for crate::decoding::code_block::BlockShown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BlockShown")
            .field("stands", &self.stands)
            .field("offer", &self.offer)
            .finish()
    }
}

impl fmt::Debug for crate::decoding::code_block::Pressed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pressed")
            .field("code_asked", &self.code_asked)
            .field("draws", &self.draws)
            .finish()
    }
}

impl fmt::Debug for crate::decoding::code_block::DrawingPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DrawingPlace")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("rows", &self.rows)
            .finish()
    }
}

impl fmt::Debug for crate::decoding::Starts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Starts")
            .field("failures", &self.failures())
            .finish()
    }
}

// Fetching old messages (HF-1 to HF-18): settings, line numbers and moments,
// which name no room and no message.
debug_variants!(crate::history::Top { Blank, Met, Apart });
debug_variants!(crate::history::Next { None, Same, Other });
debug_variants!(crate::history::After {
    GoesOn,
    Joined,
    Began,
    Edge,
    NoSuchGap
});
debug_variants!(crate::history::Asked {
    Given,
    Fresh,
    Context
});
debug_variants!(crate::history::Trouble {
    Refused,
    Token,
    Later
});

impl fmt::Debug for crate::history::Depth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Off => f.write_str("Off"),
            Self::Arriving => f.write_str("Arriving"),
            Self::Days(days) => f.debug_tuple("Days").field(days).finish(),
            Self::Everything => f.write_str("Everything"),
        }
    }
}

impl fmt::Debug for crate::history::Floor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Since(moment) => f.debug_tuple("Since").field(moment).finish(),
            Self::All => f.write_str("All"),
        }
    }
}

impl fmt::Debug for crate::history::Cover {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Whole => f.write_str("Whole"),
            Self::Since(moment) => f.debug_tuple("Since").field(moment).finish(),
        }
    }
}

impl fmt::Debug for crate::history::Turn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fetch(place) => f.debug_tuple("Fetch").field(place).finish(),
            Self::Wait(wait_ms) => f.debug_tuple("Wait").field(wait_ms).finish(),
            Self::Rest => f.write_str("Rest"),
        }
    }
}

impl fmt::Debug for crate::history::Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Failed")
            .field("at_ms", &self.at_ms)
            .field("failures", &self.failures)
            .finish()
    }
}

impl fmt::Debug for crate::history::GapAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GapAt")
            .field("line", &self.line)
            .field("reached_ms", &self.reached_ms)
            .finish()
    }
}

impl fmt::Debug for crate::history::Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Record").finish_non_exhaustive()
    }
}

// The tabs of a group (TO-1 to TO-3): pixels of the window, which name
// nothing.
impl fmt::Debug for crate::tab_row::Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}..{}", self.from, self.to)
    }
}

impl fmt::Debug for crate::tab_row::Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Place")
            .field("across", &self.across)
            .field("down", &self.down)
            .finish()
    }
}

// Fonts a theme brings.
debug_variants!(crate::theme_fonts::Answer { Yes, No });
debug_variants!(crate::theme_fonts::Cleaning {
    NotYet,
    Underway,
    Ready,
    Refused
});
debug_variants!(crate::theme_fonts::FontStep {
    Ask,
    Clean,
    Wait,
    Draw,
    KeepOwn,
    Unusable
});
debug_variants!(crate::theme_fonts::FontSource {
    Theme,
    Kyubi,
    System
});

impl fmt::Debug for crate::theme_fonts::FontPlaces {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FontPlaces")
            .field("theme", &self.theme)
            .field("kyubi", &self.kyubi)
            .field("system", &self.system)
            .finish()
    }
}

// Previews of rooms not joined (RV-1 to RV-13): names of requests, acts and
// answers, flags, counts, places, and the shell's own numbers for previews,
// events and people.
debug_variants!(crate::room_preview::Request {
    Summary,
    Newest,
    Older
});
debug_variants!(crate::room_preview::Act {
    Open,
    Reload,
    Older
});

impl fmt::Debug for crate::room_preview::Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Summary { open } => f.debug_struct("Summary").field("open", open).finish(),
            Self::Page { events, rows, more } => f
                .debug_struct("Page")
                .field("events", events)
                .field("rows", rows)
                .field("more", more)
                .finish(),
            Self::Refused => f.write_str("Refused"),
            Self::Failed => f.write_str("Failed"),
        }
    }
}

debug_variants!(crate::room_preview::SummaryNow {
    Waiting,
    Refused,
    Failed,
    Closed,
    Open
});

impl fmt::Debug for crate::room_preview::MessagesNow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Waiting => f.write_str("Waiting"),
            Self::NotGiven => f.write_str("NotGiven"),
            Self::Failed => f.write_str("Failed"),
            Self::Held { events, rows, more } => f
                .debug_struct("Held")
                .field("events", events)
                .field("rows", rows)
                .field("more", more)
                .finish(),
        }
    }
}

impl fmt::Debug for crate::room_preview::Preview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Preview")
            .field("under_way", &self.under_way())
            .field("page_room", &self.page_room())
            .field("older_left", &self.older_left())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::room_preview::PreviewPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreviewPermit")
            .field("preview", &self.preview())
            .field("request", &self.request())
            .field("limit", &self.limit())
            .finish()
    }
}

debug_variants!(crate::room_preview::Class {
    Text,
    Sticker,
    Poll,
    Encrypted,
    Other
});

impl fmt::Debug for crate::room_preview::Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Message { class } => f.debug_struct("Message").field("class", class).finish(),
            Self::Deleted => f.write_str("Deleted"),
            Self::Edit { of, class } => f
                .debug_struct("Edit")
                .field("of", of)
                .field("class", class)
                .finish(),
            Self::Other => f.write_str("Other"),
        }
    }
}

impl fmt::Debug for crate::room_preview::Seen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Seen")
            .field("id", &self.id)
            .field("sender", &self.sender)
            .field("kind", &self.kind)
            .field("ignored", &self.ignored)
            .finish()
    }
}

impl fmt::Debug for crate::room_preview::Drawn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Drawn")
            .field("event", &self.event)
            .field("text", &self.text)
            .finish()
    }
}

debug_variants!(crate::room_preview::Says {
    Joined,
    Loading,
    NoSuchRoom,
    SummaryFailed,
    MembersOnly,
    NotGiven,
    MessagesFailed,
    Empty,
    NoneYet,
    Shown
});

// The playing process (VP-1 to VP-9): what it is asked for and what it sent,
// as sizes and counts. None names an account, a room or a file.
impl fmt::Debug for crate::playing::Asked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open => f.write_str("Open"),
            Self::Next { width, height } => f
                .debug_struct("Next")
                .field("width", width)
                .field("height", height)
                .finish(),
            Self::Seek => f.write_str("Seek"),
        }
    }
}

impl fmt::Debug for crate::playing::Heard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Need { len } => f.debug_struct("Need").field("len", len).finish(),
            Self::Opened => f.write_str("Opened"),
            Self::Refused => f.write_str("Refused"),
            Self::Picture { width, height } => f
                .debug_struct("Picture")
                .field("width", width)
                .field("height", height)
                .finish(),
            Self::Sound { frames } => f.debug_struct("Sound").field("frames", frames).finish(),
            Self::End => f.write_str("End"),
            Self::There => f.write_str("There"),
            Self::Interrupted => f.write_str("Interrupted"),
        }
    }
}

impl fmt::Debug for crate::playing::Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Give { most } => f.debug_struct("Give").field("most", most).finish(),
            Self::Done { follows } => f.debug_struct("Done").field("follows", follows).finish(),
            Self::Wrong => f.write_str("Wrong"),
        }
    }
}

impl fmt::Debug for crate::playing::Share {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bytes { len } => f.debug_struct("Bytes").field("len", len).finish(),
            Self::NoMore => f.write_str("NoMore"),
            Self::Wait => f.write_str("Wait"),
        }
    }
}

impl fmt::Debug for crate::playing::Patience {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Patience")
            .field("ends_at_ms", &self.ends_at_ms())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::playing::Playing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Playing")
    }
}

// Profile network map (NM-1 to NM-13): interned IDs and counters only.
debug_variants!(crate::network_map::NodeKind {
    Account,
    Space,
    Room,
    Person
});

impl fmt::Debug for crate::network_map::NodeRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NodeRef")
            .field("kind", &self.kind)
            .field("id", &self.id)
            .finish()
    }
}

debug_variants!(crate::network_map::SpaceEdgeKind { Canonical, Listed });
debug_variants!(crate::network_map::SizeMode {
    Dual,
    Members,
    Activity
});
debug_variants!(crate::network_map::ActivityWindow {
    Hours24,
    Days7,
    Days30,
    All
});
debug_variants!(crate::network_map::LabelMode { Auto, All, None });
debug_variants!(crate::network_map::StepDir {
    Next,
    Prev,
    SpaceNext,
    SpacePrev
});

impl fmt::Debug for crate::network_map::ParentClaim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParentClaim")
            .field("space", &self.space)
            .field("canonical", &self.canonical)
            .field("sender_level", &self.sender_level)
            .finish()
    }
}

impl fmt::Debug for crate::network_map::RoomObs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomObs")
            .field("account", &self.account)
            .field("room", &self.room)
            .field("is_space", &self.is_space)
            .field("members", &self.members)
            .field("msgs_in_window", &self.msgs_in_window)
            .field("observed_span_days", &self.observed_span_days)
            .field("child_level", &self.child_level)
            .field("children", &self.children)
            .field("parents", &self.parents)
            .finish()
    }
}

impl fmt::Debug for crate::network_map::PersonObs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PersonObs")
            .field("account", &self.account)
            .field("person", &self.person)
            .field("room", &self.room)
            .field("msgs_in_window", &self.msgs_in_window)
            .finish()
    }
}

impl fmt::Debug for crate::network_map::AccountObs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountObs")
            .field("account", &self.account)
            .field("user_id", &self.user_id)
            .finish()
    }
}

impl fmt::Debug for crate::network_map::Filter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Filter")
            .field("account", &self.account)
            .field("window", &self.window)
            .field("show_hierarchy", &self.show_hierarchy)
            .field("show_people", &self.show_people)
            .field("max_people_per_room", &self.max_people_per_room)
            .field("max_people_total", &self.max_people_total)
            .field("kept", &self.kept)
            .finish()
    }
}

impl fmt::Debug for crate::network_map::GraphNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraphNode")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("seen_by", &self.seen_by)
            .field("members", &self.members)
            .field("msgs_in_window", &self.msgs_in_window)
            .field("msgs_per_day_tenths", &self.msgs_per_day_tenths)
            .field("member_score", &self.member_score)
            .field("activity_score", &self.activity_score)
            .finish()
    }
}

impl fmt::Debug for crate::network_map::SpaceEdge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpaceEdge")
            .field("parent", &self.parent)
            .field("child", &self.child)
            .field("kind", &self.kind)
            .field("has_opposite", &self.has_opposite)
            .finish()
    }
}

impl fmt::Debug for crate::network_map::MemberEdge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemberEdge")
            .field("member", &self.member)
            .field("member_kind", &self.member_kind)
            .field("room", &self.room)
            .field("msgs_in_window", &self.msgs_in_window)
            .finish()
    }
}

impl fmt::Debug for crate::network_map::NetworkGraph {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NetworkGraph")
            .field("nodes", &self.nodes)
            .field("space_edges", &self.space_edges)
            .field("member_edges", &self.member_edges)
            .finish()
    }
}

impl fmt::Debug for crate::network_map::OpenDecision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OpenAs(account) => f.debug_tuple("OpenAs").field(account).finish(),
            Self::ChooseAccount(accounts) => {
                f.debug_tuple("ChooseAccount").field(accounts).finish()
            }
            Self::Unavailable => f.write_str("Unavailable"),
        }
    }
}

// The settings of several rooms (MR-1 to MR-15): interned keys, the shell's
// own numbers and the words of settings, never a text of a room.
impl fmt::Debug for crate::several_rooms::Setting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Topic => f.write_str("Topic"),
            Self::Encryption => f.write_str("Encryption"),
            Self::Join => f.write_str("Join"),
            Self::History => f.write_str("History"),
            Self::Listed => f.write_str("Listed"),
            Self::DefaultLevel => f.write_str("DefaultLevel"),
            Self::Level(permission) => f.debug_tuple("Level").field(permission).finish(),
            Self::Own(setting) => f.debug_tuple("Own").field(setting).finish(),
        }
    }
}

impl fmt::Debug for crate::several_rooms::Subject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Subject")
            .field("setting", &self.setting)
            .field("only_rooms", &self.only_rooms)
            .finish()
    }
}

impl fmt::Debug for crate::several_rooms::Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::On(on) => f.debug_tuple("On").field(on).finish(),
            Self::Join(rule) => f.debug_tuple("Join").field(rule).finish(),
            Self::History(history) => f.debug_tuple("History").field(history).finish(),
            Self::Level(level) => f.debug_tuple("Level").field(level).finish(),
            Self::Other(value) => f.debug_tuple("Other").field(value).finish(),
        }
    }
}

impl fmt::Debug for crate::several_rooms::Held {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Without => f.write_str("Without"),
            Self::Unread => f.write_str("Unread"),
            Self::Is(value) => f.debug_tuple("Is").field(value).finish(),
        }
    }
}

impl fmt::Debug for crate::several_rooms::Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Field")
            .field("setting", &self.setting)
            .field("held", &self.held)
            .finish()
    }
}

impl fmt::Debug for crate::several_rooms::RoomFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomFacts")
            .field("room", &self.room)
            .field("space", &self.space)
            .field("let_in", &self.let_in)
            .field("fields", &self.fields)
            .finish()
    }
}

impl fmt::Debug for crate::several_rooms::Edited {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Edited")
            .field("new", &self.new)
            .field("allowed", &self.allowed)
            .field("left_out", &self.left_out)
            .finish()
    }
}

impl fmt::Debug for crate::several_rooms::Row {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Row")
            .field("subject", &self.subject)
            .field("edited", &self.edited)
            .finish()
    }
}

impl fmt::Debug for crate::several_rooms::Agreement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Same(value) => f.debug_tuple("Same").field(value).finish(),
            Self::Different => f.write_str("Different"),
            Self::Unclear => f.write_str("Unclear"),
            Self::Nowhere => f.write_str("Nowhere"),
        }
    }
}

impl fmt::Debug for crate::several_rooms::Group {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Group")
            .field("value", &self.value)
            .field("rooms", &self.rooms)
            .finish()
    }
}

impl fmt::Debug for crate::several_rooms::SettingState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SettingState")
            .field("agreement", &self.agreement)
            .field("groups", &self.groups)
            .field("unread", &self.unread)
            .field("without", &self.without)
            .finish()
    }
}

debug_variants!(crate::several_rooms::Why {
    Unread,
    Unsettable,
    NoSpace,
    NamesNone,
    Forbidden
});

impl fmt::Debug for crate::several_rooms::Fate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Change => f.write_str("Change"),
            Self::LeftOut => f.write_str("LeftOut"),
            Self::Same => f.write_str("Same"),
            Self::Cannot(why) => f.debug_tuple("Cannot").field(why).finish(),
            Self::Without => f.write_str("Without"),
        }
    }
}

impl fmt::Debug for crate::several_rooms::Pair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pair")
            .field("room", &self.room)
            .field("space", &self.space)
            .field("setting", &self.setting)
            .field("old", &self.old)
            .field("new", &self.new)
            .field("let_in", &self.let_in)
            .field("fate", &self.fate)
            .finish()
    }
}

impl fmt::Debug for crate::several_rooms::Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Line")
            .field("room", &self.room)
            .field("setting", &self.setting)
            .field("old", &self.old)
            .field("new", &self.new)
            .field("let_in", &self.let_in)
            .finish()
    }
}

impl fmt::Debug for crate::several_rooms::RoomChanges {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomChanges")
            .field("room", &self.room())
            .field("lines", &self.lines())
            .finish()
    }
}

debug_variants!(crate::several_rooms::Stop {
    Another,
    Unread,
    Spaces
});

impl fmt::Debug for crate::several_rooms::Checked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Checked")
            .field("done", &self.done)
            .field("next", &self.next)
            .finish()
    }
}

impl fmt::Debug for crate::several_rooms::Next {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Over => f.write_str("Over"),
            Self::Go(clear) => f.debug_tuple("Go").field(clear).finish(),
            Self::Stop(halt) => f.debug_tuple("Stop").field(halt).finish(),
        }
    }
}

impl fmt::Debug for crate::several_rooms::Halt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Halt")
            .field("line", &self.line)
            .field("why", &self.why)
            .field("left", &self.left)
            .finish()
    }
}

impl fmt::Debug for crate::several_rooms::Clear {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Clear").field(&self.lines()).finish()
    }
}

impl fmt::Debug for crate::several_rooms::Plan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Plan")
            .field("pairs", &self.pairs())
            .field("changes", &self.changes())
            .field("rooms", &self.rooms())
            .field("spaces", &self.spaces())
            .finish()
    }
}

impl fmt::Debug for crate::several_rooms::EditWrite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("EditWrite").field(&self.line()).finish()
    }
}

impl fmt::Debug for crate::several_rooms::LevelsWrite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("LevelsWrite").field(&self.lines()).finish()
    }
}

impl fmt::Debug for crate::several_rooms::OwnWrite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("OwnWrite").field(&self.line()).finish()
    }
}

// VPN exits (VX-1 to VX-10). Which server an account leaves by, and in which
// country, is not written: an endpoint and a country are only named.
debug_variants!(crate::vpn_exits::ExitList { Mullvad, Ivpn, Own });
debug_variants!(crate::vpn_exits::ExitChange {
    ByHand,
    WhenConnecting,
    Unread
});
debug_variants!(crate::vpn_exits::FetchLists {
    Never,
    WhenAsked,
    Unread
});

debug_variants!(crate::vpn_exits::Moment {
    Activated,
    Otherwise
});
debug_variants!(crate::vpn_exits::Intake {
    TooLarge,
    NothingUsable,
    Taken
});

impl fmt::Debug for crate::vpn_exits::Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Endpoint")
    }
}

impl fmt::Debug for crate::vpn_exits::Country {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Country")
    }
}

impl fmt::Debug for crate::vpn_exits::Exit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Exit")
            .field("up", &self.up)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::vpn_exits::Other {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Other")
            .field("now", &self.now)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::vpn_exits::Rules {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read {
                only,
                never,
                different,
            } => f
                .debug_struct("Read")
                .field("only", &only.len())
                .field("never", &never.len())
                .field("different", different)
                .finish(),
            Self::Unread => f.write_str("Unread"),
        }
    }
}

// The wish to choose a profile (CP-1 to CP-5). A link prints as above.
impl fmt::Debug for crate::choose_profile::Brought {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Link(link) => f.debug_tuple("Link").field(link).finish(),
            Self::Profiles => f.write_str("Profiles"),
        }
    }
}

impl fmt::Debug for crate::choose_profile::Showing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locked => f.write_str("Locked"),
            Self::Profile => f.write_str("Profile"),
            Self::List { fills } => f.debug_struct("List").field("fills", fills).finish(),
            Self::Question => f.write_str("Question"),
        }
    }
}

debug_variants!(crate::choose_profile::OnWish {
    Waits,
    Opens,
    Stays
});

debug_variants!(crate::task_line::Rank {
    Awaited,
    Asked,
    Behind
});

impl fmt::Debug for crate::task_line::May {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Go => f.write_str("Go"),
            Self::Wait(ms) => f.debug_tuple("Wait").field(ms).finish(),
            Self::Stand => f.write_str("Stand"),
            Self::Gone => f.write_str("Gone"),
        }
    }
}

impl fmt::Debug for crate::task_line::Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Line")
            .field("until_ms", &self.until_ms())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for crate::room_upgrade::UpgradePermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UpgradePermit")
            .field("room", &self.room())
            .field("version", &self.version())
            .field("creators", &self.creators())
            .finish()
    }
}
