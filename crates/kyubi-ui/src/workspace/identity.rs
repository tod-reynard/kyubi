// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Identity colours ([D116, D117](../../../../docs/architecture.md#decision-records),
//! [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#hashed-colours)):
//! which elements take the colour of the account, room or space they name,
//! each behind its own switch in `appearance.identity_colours`, and the
//! colour of the focused panel's border, `appearance.focus_border`.
//!
//! Which colour a seed gets is the core's (`kyubi_core::identity::identity_colour`,
//! through [`Tokens::hashed`](crate::theme::Tokens::hashed)), and so is
//! whether an element takes it (`element_paint`, UC-13) and which frame the
//! focused group has (`focus_frame`, UC-12). What is here reads the switches
//! and seeds, calls the core and draws its answer.

use gpui::Hsla;
use kyubi_core::identity::{Paint, element_paint};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::groups::{FocusBorder, IdentityColours};

use super::Workspace;
use crate::theme::Tokens;

/// One element that names an account, a room or a space, and can take its
/// identity colour (D116). Each is one switch of
/// `appearance.identity_colours`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Element {
    AccountRailAvatar,
    AccountRailOpenPanel,
    AccountRailIndicator,
    SpaceRailAvatar,
    SpaceRailIndicator,
    SpaceRailUnread,
    RoomListSpaceName,
    RoomListSpaceAvatar,
    RoomListSubspaceName,
    RoomListSubspaceAvatar,
    RoomListName,
    RoomListAvatar,
    RoomListIndicator,
    RoomListUnread,
    TabName,
    TabAvatar,
    TabAccountAvatar,
    TabIndicator,
    TabAccountIndicator,
    TitleBarName,
    TitleBarAvatar,
    TitleBarAccent,
    ComposerAccent,
    ComposerAvatar,
    ComposerUserId,
    ComposerRoomAlias,
    TimelineNames,
    TimelineAvatars,
    TimelineMentions,
    OnScreenAvatar,
    AccountManagerAvatar,
    VerificationAvatar,
    StatusBarAvatar,
    AccountMarker,
}

impl Element {
    /// Every element, in the order of the settings.
    pub(super) const ALL: [Self; 34] = [
        Self::AccountRailAvatar,
        Self::AccountRailOpenPanel,
        Self::AccountRailIndicator,
        Self::SpaceRailAvatar,
        Self::SpaceRailIndicator,
        Self::SpaceRailUnread,
        Self::RoomListSpaceName,
        Self::RoomListSpaceAvatar,
        Self::RoomListSubspaceName,
        Self::RoomListSubspaceAvatar,
        Self::RoomListName,
        Self::RoomListAvatar,
        Self::RoomListIndicator,
        Self::RoomListUnread,
        Self::TabName,
        Self::TabAvatar,
        Self::TabAccountAvatar,
        Self::TabIndicator,
        Self::TabAccountIndicator,
        Self::TitleBarName,
        Self::TitleBarAvatar,
        Self::TitleBarAccent,
        Self::ComposerAccent,
        Self::ComposerAvatar,
        Self::ComposerUserId,
        Self::ComposerRoomAlias,
        Self::TimelineNames,
        Self::TimelineAvatars,
        Self::TimelineMentions,
        Self::OnScreenAvatar,
        Self::AccountManagerAvatar,
        Self::VerificationAvatar,
        Self::StatusBarAvatar,
        Self::AccountMarker,
    ];

    /// The element's setting, under `appearance.identity_colours`.
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::AccountRailAvatar => "account_rail_avatar",
            Self::AccountRailOpenPanel => "account_rail_open_panel",
            Self::AccountRailIndicator => "account_rail_indicator",
            Self::SpaceRailAvatar => "space_rail_avatar",
            Self::SpaceRailIndicator => "space_rail_indicator",
            Self::SpaceRailUnread => "space_rail_unread",
            Self::RoomListSpaceName => "room_list_space_name",
            Self::RoomListSpaceAvatar => "room_list_space_avatar",
            Self::RoomListSubspaceName => "room_list_subspace_name",
            Self::RoomListSubspaceAvatar => "room_list_subspace_avatar",
            Self::RoomListName => "room_list_name",
            Self::RoomListAvatar => "room_list_avatar",
            Self::RoomListIndicator => "room_list_indicator",
            Self::RoomListUnread => "room_list_unread",
            Self::TabName => "tab_name",
            Self::TabAvatar => "tab_avatar",
            Self::TabAccountAvatar => "tab_account_avatar",
            Self::TabIndicator => "tab_indicator",
            Self::TabAccountIndicator => "tab_account_indicator",
            Self::TitleBarName => "title_bar_name",
            Self::TitleBarAvatar => "title_bar_avatar",
            Self::TitleBarAccent => "title_bar_accent",
            Self::ComposerAccent => "composer_accent",
            Self::ComposerAvatar => "composer_avatar",
            Self::ComposerUserId => "composer_user_id",
            Self::ComposerRoomAlias => "composer_room_alias",
            Self::TimelineNames => "timeline_names",
            Self::TimelineAvatars => "timeline_avatars",
            Self::TimelineMentions => "timeline_mentions",
            Self::OnScreenAvatar => "on_screen_avatar",
            Self::AccountManagerAvatar => "account_manager_avatar",
            Self::VerificationAvatar => "verification_avatar",
            Self::StatusBarAvatar => "status_bar_avatar",
            Self::AccountMarker => "account_marker",
        }
    }

    /// Whether the element's switch is on in `switches`.
    pub(super) fn on(self, switches: &IdentityColours) -> bool {
        let s = switches;
        match self {
            Self::AccountRailAvatar => s.account_rail_avatar,
            Self::AccountRailOpenPanel => s.account_rail_open_panel,
            Self::AccountRailIndicator => s.account_rail_indicator,
            Self::SpaceRailAvatar => s.space_rail_avatar,
            Self::SpaceRailIndicator => s.space_rail_indicator,
            Self::SpaceRailUnread => s.space_rail_unread,
            Self::RoomListSpaceName => s.room_list_space_name,
            Self::RoomListSpaceAvatar => s.room_list_space_avatar,
            Self::RoomListSubspaceName => s.room_list_subspace_name,
            Self::RoomListSubspaceAvatar => s.room_list_subspace_avatar,
            Self::RoomListName => s.room_list_name,
            Self::RoomListAvatar => s.room_list_avatar,
            Self::RoomListIndicator => s.room_list_indicator,
            Self::RoomListUnread => s.room_list_unread,
            Self::TabName => s.tab_name,
            Self::TabAvatar => s.tab_avatar,
            Self::TabAccountAvatar => s.tab_account_avatar,
            Self::TabIndicator => s.tab_indicator,
            Self::TabAccountIndicator => s.tab_account_indicator,
            Self::TitleBarName => s.title_bar_name,
            Self::TitleBarAvatar => s.title_bar_avatar,
            Self::TitleBarAccent => s.title_bar_accent,
            Self::ComposerAccent => s.composer_accent,
            Self::ComposerAvatar => s.composer_avatar,
            Self::ComposerUserId => s.composer_user_id,
            Self::ComposerRoomAlias => s.composer_room_alias,
            Self::TimelineNames => s.timeline_names,
            Self::TimelineAvatars => s.timeline_avatars,
            Self::TimelineMentions => s.timeline_mentions,
            Self::OnScreenAvatar => s.on_screen_avatar,
            Self::AccountManagerAvatar => s.account_manager_avatar,
            Self::VerificationAvatar => s.verification_avatar,
            Self::StatusBarAvatar => s.status_bar_avatar,
            Self::AccountMarker => s.account_marker,
        }
    }
}

/// `appearance.focus_border`'s value as the settings file writes it.
pub(super) fn focus_border_name(border: FocusBorder) -> &'static str {
    match border {
        FocusBorder::Room => "room",
        FocusBorder::Accent => "accent",
        FocusBorder::Neutral => "neutral",
        FocusBorder::Off => "off",
        FocusBorder::Dim => "dim",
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

/// Every switch on, or every switch off, for tests.
#[cfg(test)]
pub(super) fn switches(on: bool) -> IdentityColours {
    IdentityColours {
        account_rail_avatar: on,
        account_rail_open_panel: on,
        account_rail_indicator: on,
        space_rail_avatar: on,
        space_rail_indicator: on,
        space_rail_unread: on,
        room_list_space_name: on,
        room_list_space_avatar: on,
        room_list_subspace_name: on,
        room_list_subspace_avatar: on,
        room_list_name: on,
        room_list_avatar: on,
        room_list_indicator: on,
        room_list_unread: on,
        tab_name: on,
        tab_avatar: on,
        tab_account_avatar: on,
        tab_indicator: on,
        tab_account_indicator: on,
        title_bar_name: on,
        title_bar_avatar: on,
        title_bar_accent: on,
        composer_accent: on,
        composer_avatar: on,
        composer_user_id: on,
        composer_room_alias: on,
        timeline_names: on,
        timeline_avatars: on,
        timeline_mentions: on,
        on_screen_avatar: on,
        account_manager_avatar: on,
        verification_avatar: on,
        status_bar_avatar: on,
        account_marker: on,
    }
}

/// `switches` with `element`'s alone set to `on`, and every other to the
/// opposite, for tests.
#[cfg(test)]
pub(super) fn only(element: Element, on: bool) -> IdentityColours {
    let mut all = switches(!on);
    let field = match element {
        Element::AccountRailAvatar => &mut all.account_rail_avatar,
        Element::AccountRailOpenPanel => &mut all.account_rail_open_panel,
        Element::AccountRailIndicator => &mut all.account_rail_indicator,
        Element::SpaceRailAvatar => &mut all.space_rail_avatar,
        Element::SpaceRailIndicator => &mut all.space_rail_indicator,
        Element::SpaceRailUnread => &mut all.space_rail_unread,
        Element::RoomListSpaceName => &mut all.room_list_space_name,
        Element::RoomListSpaceAvatar => &mut all.room_list_space_avatar,
        Element::RoomListSubspaceName => &mut all.room_list_subspace_name,
        Element::RoomListSubspaceAvatar => &mut all.room_list_subspace_avatar,
        Element::RoomListName => &mut all.room_list_name,
        Element::RoomListAvatar => &mut all.room_list_avatar,
        Element::RoomListIndicator => &mut all.room_list_indicator,
        Element::RoomListUnread => &mut all.room_list_unread,
        Element::TabName => &mut all.tab_name,
        Element::TabAvatar => &mut all.tab_avatar,
        Element::TabAccountAvatar => &mut all.tab_account_avatar,
        Element::TabIndicator => &mut all.tab_indicator,
        Element::TabAccountIndicator => &mut all.tab_account_indicator,
        Element::TitleBarName => &mut all.title_bar_name,
        Element::TitleBarAvatar => &mut all.title_bar_avatar,
        Element::TitleBarAccent => &mut all.title_bar_accent,
        Element::ComposerAccent => &mut all.composer_accent,
        Element::ComposerAvatar => &mut all.composer_avatar,
        Element::ComposerUserId => &mut all.composer_user_id,
        Element::ComposerRoomAlias => &mut all.composer_room_alias,
        Element::TimelineNames => &mut all.timeline_names,
        Element::TimelineAvatars => &mut all.timeline_avatars,
        Element::TimelineMentions => &mut all.timeline_mentions,
        Element::OnScreenAvatar => &mut all.on_screen_avatar,
        Element::AccountManagerAvatar => &mut all.account_manager_avatar,
        Element::VerificationAvatar => &mut all.verification_avatar,
        Element::StatusBarAvatar => &mut all.status_bar_avatar,
        Element::AccountMarker => &mut all.account_marker,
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
        Self::timeline_entry(model, room).map(|entry| entry.face.seed)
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

    /// The tile and the ink of a fallback avatar of `seed` drawn as
    /// `element`: its identity colour under the background's ink, or, with
    /// the switch off, a plain raised tile under muted ink. An avatar drawn
    /// as no element of D116 (the member list's) always takes its colour,
    /// as D106 built it.
    pub(super) fn fallback_tile(&self, element: Option<Element>, seed: u64) -> (Hsla, Hsla) {
        let t = &self.tokens;
        let on = element.is_none_or(|element| element.on(&self.identity_colours));
        match element_paint(on, Some(seed)) {
            Paint::Identity(seed) => (t.hashed(seed), t.background),
            Paint::Theme => (t.surface_raised, t.text_muted),
        }
    }
}
