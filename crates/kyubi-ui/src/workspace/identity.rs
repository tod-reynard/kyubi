// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Identity colours ([D116, D117](../../../../docs/architecture.md#decision-records),
//! [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#hashed-colours)):
//! which elements take the colour of the account, room or space they name,
//! each behind its own switch in `appearance.identity_colours`, and the
//! colour of the focused panel's border, by `interface.panels.focus_mark`.
//!
//! Which colour a seed gets is the core's (`kyubi_core::identity::identity_colour`,
//! through [`Tokens::hashed`](crate::theme::Tokens::hashed)), and so is
//! whether an element takes it (`element_paint`, UC-13) and which frame the
//! focused group has (`focus_frame`, UC-12). What is here reads the switches
//! and seeds, calls the core and draws its answer.

use gpui::Hsla;
use kyubi_core::identity::{Paint, element_paint};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::groups::{ChangeNames, FocusMark, IdentityColours};

use super::Workspace;
use super::avatars::Tile;
use crate::theme::Tokens;

/// One element that names an account, a room or a space, and can take its
/// identity colour (D116). Each is one switch of
/// `appearance.identity_colours`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Element {
    /// Every fallback avatar, of whatever and wherever (D499).
    Avatars,
    AccountRailOpenPanel,
    AccountRailIndicator,
    SpaceRailIndicator,
    SpaceRailUnread,
    RoomListSpaceName,
    RoomListSubspaceName,
    RoomListName,
    RoomListIndicator,
    RoomListUnread,
    TabName,
    TabIndicator,
    TabAccountIndicator,
    TitleBarName,
    TitleBarAccent,
    ComposerAccent,
    ComposerUserId,
    ComposerRoomAlias,
    TimelineNames,
    TimelineMentions,
    /// Names in the lines of a room's changes. Its setting also says when
    /// (D1407).
    ChangeNames,
    AccountMarker,
}

impl Element {
    /// Every element, in the order of the settings.
    pub(super) const ALL: [Self; 22] = [
        Self::Avatars,
        Self::AccountRailOpenPanel,
        Self::AccountRailIndicator,
        Self::SpaceRailIndicator,
        Self::SpaceRailUnread,
        Self::RoomListSpaceName,
        Self::RoomListSubspaceName,
        Self::RoomListName,
        Self::RoomListIndicator,
        Self::RoomListUnread,
        Self::TabName,
        Self::TabIndicator,
        Self::TabAccountIndicator,
        Self::TitleBarName,
        Self::TitleBarAccent,
        Self::ComposerAccent,
        Self::ComposerUserId,
        Self::ComposerRoomAlias,
        Self::TimelineNames,
        Self::TimelineMentions,
        Self::ChangeNames,
        Self::AccountMarker,
    ];

    /// The element's setting, under `appearance.identity_colours`.
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Avatars => "avatars",
            Self::AccountRailOpenPanel => "account_rail_open_panel",
            Self::AccountRailIndicator => "account_rail_indicator",
            Self::SpaceRailIndicator => "space_rail_indicator",
            Self::SpaceRailUnread => "space_rail_unread",
            Self::RoomListSpaceName => "room_list_space_name",
            Self::RoomListSubspaceName => "room_list_subspace_name",
            Self::RoomListName => "room_list_name",
            Self::RoomListIndicator => "room_list_indicator",
            Self::RoomListUnread => "room_list_unread",
            Self::TabName => "tab_name",
            Self::TabIndicator => "tab_indicator",
            Self::TabAccountIndicator => "tab_account_indicator",
            Self::TitleBarName => "title_bar_name",
            Self::TitleBarAccent => "title_bar_accent",
            Self::ComposerAccent => "composer_accent",
            Self::ComposerUserId => "composer_user_id",
            Self::ComposerRoomAlias => "composer_room_alias",
            Self::TimelineNames => "timeline_names",
            Self::TimelineMentions => "timeline_mentions",
            Self::ChangeNames => "change_names",
            Self::AccountMarker => "account_marker",
        }
    }

    /// Whether the element's switch is on in `switches`.
    pub(super) fn on(self, switches: &IdentityColours) -> bool {
        let s = switches;
        match self {
            Self::Avatars => s.avatars,
            Self::AccountRailOpenPanel => s.account_rail_open_panel,
            Self::AccountRailIndicator => s.account_rail_indicator,
            Self::SpaceRailIndicator => s.space_rail_indicator,
            Self::SpaceRailUnread => s.space_rail_unread,
            Self::RoomListSpaceName => s.room_list_space_name,
            Self::RoomListSubspaceName => s.room_list_subspace_name,
            Self::RoomListName => s.room_list_name,
            Self::RoomListIndicator => s.room_list_indicator,
            Self::RoomListUnread => s.room_list_unread,
            Self::TabName => s.tab_name,
            Self::TabIndicator => s.tab_indicator,
            Self::TabAccountIndicator => s.tab_account_indicator,
            Self::TitleBarName => s.title_bar_name,
            Self::TitleBarAccent => s.title_bar_accent,
            Self::ComposerAccent => s.composer_accent,
            Self::ComposerUserId => s.composer_user_id,
            Self::ComposerRoomAlias => s.composer_room_alias,
            Self::TimelineNames => s.timeline_names,
            Self::TimelineMentions => s.timeline_mentions,
            Self::ChangeNames => s.change_names != ChangeNames::Never,
            Self::AccountMarker => s.account_marker,
        }
    }
}

/// `interface.panels.focus_mark`'s value as the settings file writes it.
pub(super) fn focus_mark_name(mark: FocusMark) -> &'static str {
    match mark {
        FocusMark::Room => "room",
        FocusMark::Accent => "accent",
        FocusMark::Neutral => "neutral",
        FocusMark::Off => "off",
        FocusMark::Dim => "dim",
        FocusMark::TabOnly => "tab-only",
    }
}

/// How much of its colour the focused panel's frame shows over the theme's
/// ordinary border (D141): the rest is the border's.
pub(super) const FRAME_WEIGHT: f32 = 0.4;

/// The focused panel's frame in `colour`, the room's, the accent or the
/// text as the core's rule picks it (UC-12, D117), mixed `FRAME_WEIGHT`
/// into the theme's ordinary `border` so that it reads as a quiet edge
/// (D141), and in full in a high-contrast theme (D400). The mix is GPUI's own source-over blend of a fixed weight and
/// decides nothing, so it stays here with the drawing rather than in the
/// core (D15's rendering class); which colour it mixes is the core's.
pub(super) fn quiet_frame(t: &Tokens, colour: Hsla) -> Hsla {
    t.border.blend(Hsla {
        a: if t.high_contrast { 1. } else { FRAME_WEIGHT },
        ..colour
    })
}

/// The names in a change always or never in their colours, for tests.
#[cfg(test)]
const fn change_names(on: bool) -> ChangeNames {
    if on {
        ChangeNames::Always
    } else {
        ChangeNames::Never
    }
}

/// Every switch on, or every switch off, for tests.
#[cfg(test)]
pub(super) fn switches(on: bool) -> IdentityColours {
    IdentityColours {
        expand_palette: true,
        avatars: on,
        account_rail_open_panel: on,
        account_rail_indicator: on,
        space_rail_indicator: on,
        space_rail_unread: on,
        room_list_space_name: on,
        room_list_subspace_name: on,
        room_list_name: on,
        room_list_indicator: on,
        room_list_unread: on,
        tab_name: on,
        tab_indicator: on,
        tab_account_indicator: on,
        title_bar_name: on,
        title_bar_accent: on,
        composer_accent: on,
        composer_user_id: on,
        composer_room_alias: on,
        timeline_names: on,
        timeline_mentions: on,
        account_marker: on,
        change_names: change_names(on),
    }
}

/// `switches` with `element`'s alone set to `on`, and every other to the
/// opposite, for tests.
#[cfg(test)]
pub(super) fn only(element: Element, on: bool) -> IdentityColours {
    let mut all = switches(!on);
    let field = match element {
        Element::Avatars => &mut all.avatars,
        Element::AccountRailOpenPanel => &mut all.account_rail_open_panel,
        Element::AccountRailIndicator => &mut all.account_rail_indicator,
        Element::SpaceRailIndicator => &mut all.space_rail_indicator,
        Element::SpaceRailUnread => &mut all.space_rail_unread,
        Element::RoomListSpaceName => &mut all.room_list_space_name,
        Element::RoomListSubspaceName => &mut all.room_list_subspace_name,
        Element::RoomListName => &mut all.room_list_name,
        Element::RoomListIndicator => &mut all.room_list_indicator,
        Element::RoomListUnread => &mut all.room_list_unread,
        Element::TabName => &mut all.tab_name,
        Element::TabIndicator => &mut all.tab_indicator,
        Element::TabAccountIndicator => &mut all.tab_account_indicator,
        Element::TitleBarName => &mut all.title_bar_name,
        Element::TitleBarAccent => &mut all.title_bar_accent,
        Element::ComposerAccent => &mut all.composer_accent,
        Element::ComposerUserId => &mut all.composer_user_id,
        Element::ComposerRoomAlias => &mut all.composer_room_alias,
        Element::TimelineNames => &mut all.timeline_names,
        Element::TimelineMentions => &mut all.timeline_mentions,
        Element::AccountMarker => &mut all.account_marker,
        Element::ChangeNames => {
            all.change_names = change_names(on);
            return all;
        }
    };
    *field = on;
    all
}

impl Workspace {
    /// The identity colour `element` takes from `seed`, where its switch is
    /// on; none where it is off, and the element keeps the theme's colour.
    pub(super) fn identity(&self, element: Element, seed: u64) -> Option<Hsla> {
        self.paint(element.on(&self.identity_colours), Some(seed))
    }

    /// The identity colour of `seed` where the core paints with it (UC-13:
    /// the switch on and the seed known); none where the element keeps the
    /// theme's colour.
    fn paint(&self, on: bool, seed: Option<u64>) -> Option<Hsla> {
        match element_paint(on, seed) {
            Paint::Identity(seed) => Some(self.tokens.hashed(seed)),
            Paint::Theme => None,
        }
    }

    /// The colour seed of account `account`'s user ID (UC-7), from the ID
    /// itself as soon as either of the two that carry it is in: its stored
    /// session, read with its keys, or its own profile. None before either,
    /// and for a paused or locked account until its profile comes; until
    /// then its elements are neutral ([`Self::account_colour`]), never in a
    /// colour that is not its own (bug B87).
    pub(super) fn account_seed(&self, account: usize) -> Option<u64> {
        let model = self.accounts.get(account)?;
        model.drawn_id().map(kyubi_matrix::account::avatars::seed)
    }

    /// The identity colour `element` takes from account `account`, where
    /// its switch is on and its seed is known.
    pub(super) fn account_identity(&self, element: Element, account: usize) -> Option<Hsla> {
        self.paint(
            element.on(&self.identity_colours),
            self.account_seed(account),
        )
    }

    /// The colour of `element` of account `account`, drawn as a mark: its
    /// identity colour where its switch is on and its user ID known, and
    /// else the theme's muted text, a neutral grey, so an account is never
    /// drawn in a colour it will not keep (D127).
    pub(super) fn account_colour(&self, element: Element, account: usize) -> Hsla {
        self.account_identity(element, account)
            .unwrap_or(self.tokens.text_muted)
    }

    /// The colour seed of `room`, as `account` lists it.
    pub(super) fn room_seed(&self, account: usize, room: RoomKey) -> Option<u64> {
        let model = self.accounts.get(account)?;
        model.room_face(room).map(|face| face.seed)
    }

    /// The identity colour `element` takes from `room`, as `account` lists
    /// it, where its switch is on.
    pub(super) fn room_identity(
        &self,
        element: Element,
        account: usize,
        room: RoomKey,
    ) -> Option<Hsla> {
        self.paint(
            element.on(&self.identity_colours),
            self.room_seed(account, room),
        )
    }

    /// The tile of a fallback avatar of `seed`: its identity colour under
    /// the background's ink, or, with the switch of all avatars off (D499),
    /// a plain one.
    pub(super) fn fallback_tile(&self, seed: u64) -> Tile {
        let t = &self.tokens;
        let on = Element::Avatars.on(&self.identity_colours);
        match element_paint(on, Some(seed)) {
            Paint::Identity(seed) => Tile::coloured(t, t.hashed(seed)),
            Paint::Theme => Tile::plain(t),
        }
    }
}
