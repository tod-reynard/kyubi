// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! `Debug` and `Display` for the core's types, outside `verus!` (D30).
//!
//! Impls only: each writes fields or names variants and decides nothing.
//! The types hold interned keys and counters, never a Matrix identifier, so
//! the output carries none either.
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
        })
    }
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Stale => "the node or panel no longer exists",
            Self::NotTabGroup => "the node is not a tab group",
            Self::NotSplit => "the node is not a split",
            Self::StartPanel => "the start panel cannot be moved or copied",
            Self::LastPanel => "the start panel is the centre's only panel",
            Self::TooSmall => "the group is too small to split",
            Self::DepthLimit => "the layout is nested too deeply to split here",
            Self::Alone => "there is no other panel or group to act on",
            Self::NoSplit => "the group has no parent split",
            Self::LastExpanded => "the last expanded group cannot be collapsed",
            Self::EmptyDock => "the dock is empty",
            Self::NoDock => "there is no dock to act on",
            Self::NotNavigation => "the panel is neither a navigation panel nor a timeline",
            Self::SelfTarget => "the target group holds the link's own source",
            Self::Cycle => "the filter link would close a cycle",
            Self::Incompatible => "the two do not go together",
            Self::NothingClosed => "no panel has been closed",
            Self::NothingToUndo => "there is nothing to undo",
            Self::Exhausted => "the panel counter is exhausted",
            Self::Full => "the layout cannot hold another node",
            Self::OutOfRange => "the index is out of range",
            Self::OtherRegion => "the two groups are in different regions",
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
