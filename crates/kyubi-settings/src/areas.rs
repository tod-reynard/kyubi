// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The one map of every setting: the areas, their sections and the order of
//! both (D1190;
//! [configuration.md, Where a setting goes](../../../docs/configuration.md#where-a-setting-goes)).
//!
//! A setting's key is `area.section.name`, so a settings file is laid out as
//! the settings editor is: an area is a heading in its sidebar, a section an
//! entry under it. A new section is a line here; a registry test fails while
//! one is missing. Nothing else says where a setting is listed.

/// A heading of the settings editor and the first word of its settings' keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    /// The first word of the keys.
    pub name: &'static str,
    /// The heading.
    pub title: &'static str,
    /// Its sections, in their order. An area without any is its own only
    /// section, and its keys are `area.name`.
    pub sections: &'static [AreaSection],
}

/// A section of an area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AreaSection {
    /// The second word of the keys.
    pub name: &'static str,
    /// Its heading.
    pub title: &'static str,
}

const fn section(name: &'static str, title: &'static str) -> AreaSection {
    AreaSection { name, title }
}

/// The area of the experiments, the only one without sections: each of its
/// settings goes away when its experiment ends (D651).
pub const LABS: &str = "labs";

/// Every area, in the order of the settings editor: what most people look for
/// first, and what few ever change last.
pub const AREAS: &[Area] = &[
    Area {
        name: "general",
        title: "General",
        sections: &[
            section("profile", "This profile"),
            section("start", "Starting Kyubi"),
            section("links", "Links"),
            section("outside_links", "Links from other programs"),
        ],
    },
    Area {
        name: "accounts",
        title: "Accounts",
        sections: &[
            section("names", "Names"),
            section("connection", "Connecting"),
        ],
    },
    Area {
        name: "appearance",
        title: "Appearance",
        sections: &[
            section("colours", "Theme and colours"),
            section("size", "Size"),
            section("accessibility", "Accessibility"),
            section("fonts", "Fonts"),
            section("icons", "Emoji and icons"),
            section("shape", "Shape"),
            section("window", "Window"),
            section("identity_colours", "Identity colours"),
            section("from", "Mix themes"),
            section("custom", "Your own colours"),
        ],
    },
    Area {
        name: "interface",
        title: "Interface",
        sections: &[
            section("navigator", "Navigator"),
            section("tabs", "Tabs"),
            section("panels", "Panels"),
            section("status_bar", "Status bar"),
            section("network_map", "Network map"),
            section("tasks", "Tasks"),
        ],
    },
    Area {
        name: "controls",
        title: "Keyboard and mouse",
        sections: &[section("keyboard", "Keyboard"), section("mouse", "Mouse")],
    },
    Area {
        name: "messages",
        title: "Messages",
        sections: &[
            section("timeline", "Timeline"),
            section("media", "Pictures and videos"),
            section("media_limits", "Size limits of media"),
            section("reactions", "Reactions"),
            section("threads", "Threads"),
            section("search", "Search"),
        ],
    },
    Area {
        name: "writing",
        title: "Writing",
        sections: &[
            section("composer", "Composer"),
            section("spelling", "Spell checking"),
            section("long_messages", "Long messages"),
            section("images", "Images you send"),
            section("several_rooms", "Sending to several rooms"),
        ],
    },
    Area {
        name: "notifications",
        title: "Notifications",
        sections: &[
            section("messages", "What notifies"),
            section("details", "What a notification shows"),
            section("quiet", "Quiet hours"),
            section("taskbar", "Taskbar icon"),
        ],
    },
    Area {
        name: "privacy",
        title: "Privacy",
        sections: &[
            section("activity", "Receipts and typing"),
            section("media", "Loading media and avatars"),
            section("people", "Looking at people"),
            section("tooltips", "Tooltips of links"),
            section("links", "Links you share"),
            section("attachments", "What attachments give away"),
            section("screen_capture", "Screen capture"),
            section("clipboard", "Clipboard"),
            section("timing", "Connection timing"),
        ],
    },
    Area {
        name: "security",
        title: "Security",
        sections: &[
            section("lock", "Passphrase and lock"),
            section("encryption", "Encryption"),
            section("key_pool", "Key pool"),
        ],
    },
    Area {
        name: "network",
        title: "Network",
        sections: &[
            section("tor", "Tor"),
            section("connections", "Connections"),
            section("vpn_exits", "VPN exits"),
        ],
    },
    Area {
        name: "advanced",
        title: "Advanced",
        sections: &[
            section("logs", "Logs"),
            section("decoding", "Decoding pictures"),
        ],
    },
    Area {
        name: LABS,
        title: "Labs",
        sections: &[],
    },
];

/// Where the settings of one prefix are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spot {
    /// The area.
    pub area: &'static Area,
    /// The area's place in [`AREAS`].
    pub area_at: usize,
    /// The section's heading; the area's own in one without sections.
    pub title: &'static str,
    /// The section's place in its area.
    pub section_at: usize,
}

/// Where the settings whose keys begin with `prefix`, as
/// [`SettingGroup::prefix`](crate::SettingGroup::prefix) has it, are listed:
/// `None` for one that [`AREAS`] does not have.
#[must_use]
pub fn spot(prefix: &str) -> Option<Spot> {
    let (first, rest) = prefix
        .split_once('.')
        .map_or((prefix, None), |(area, section)| (area, Some(section)));
    let area_at = AREAS.iter().position(|area| area.name == first)?;
    let area = AREAS.get(area_at)?;
    let (section_at, title) = match rest {
        None if area.sections.is_empty() => (0, area.title),
        None => return None,
        Some(name) => {
            let at = area.sections.iter().position(|s| s.name == name)?;
            (at, area.sections.get(at)?.title)
        }
    };
    Some(Spot {
        area,
        area_at,
        title,
        section_at,
    })
}
