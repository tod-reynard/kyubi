// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The icon of a room's level at the end of its row in the navigator (D507).
//! Which one a room has is the core's `room_sign`; this file gives it a
//! drawing and words, and a press that opens the dialog of the levels.

use gpui::{
    Div, InteractiveElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, div,
};
use kyubi_core::levels::sign::{Sign, room_sign};
use kyubi_core::levels::{LevelFrom, RoomLevel};
use kyubi_matrix::account::rows::RoomKey;

use super::actions::Levels;
use super::words::level_label;
use crate::a11y::Pressable as _;
use crate::accounts::navigator::Select;
use crate::assets::{Icon, icon};
use crate::theme::{RADIUS_CONTROL, scaled};
use crate::workspace::Workspace;
use crate::workspace::key_tip::Words;
use crate::workspace::timeline_view::click_all;

/// An icon as `kyubi-ctl snapshot` names it.
pub(in crate::workspace) const fn sign_name(sign: Sign) -> &'static str {
    match sign {
        Sign::All => "all",
        Sign::Mentions => "mentions",
        Sign::Quiet => "quiet",
        Sign::Silent => "silent",
    }
}

const fn drawing(sign: Sign) -> Icon {
    match sign {
        Sign::All => Icon::BellRing,
        Sign::Mentions => Icon::Mention,
        Sign::Quiet => Icon::EyeOff,
        Sign::Silent => Icon::BellOff,
    }
}

/// What the row's label says of its icon, after everything else.
const fn spoken(sign: Sign) -> &'static str {
    match sign {
        Sign::All => "set to all messages",
        Sign::Mentions => "set to mentions and keywords",
        Sign::Quiet => "set to mentions and keywords without an unread dot",
        Sign::Silent => "muted",
    }
}

/// What the icon's tooltip says: the level, and whether it is set for the
/// room.
fn explained(known: Option<RoomLevel>, muted: bool) -> String {
    let set = known.and_then(|known| {
        let level = level_label(known.level);
        match known.from {
            LevelFrom::Room => Some(format!("{level}: set for this room")),
            LevelFrom::Homeserver => Some(format!("{level}: set for this room in another app")),
            LevelFrom::Direct | LevelFrom::Outer => None,
        }
    });
    match (muted, set) {
        (true, Some(set)) => format!("Muted for a while. {set}"),
        (true, None) => "Muted for a while".to_owned(),
        (false, Some(set)) => set,
        (false, None) => "Muted, as is set outside this room".to_owned(),
    }
}

impl Workspace {
    fn known_level(&self, account: usize, room: RoomKey) -> Option<RoomLevel> {
        let model = self.accounts.get(account)?;
        model.levels.get(&room).copied()
    }

    /// The icon of room `room` of account `account`.
    pub(in crate::workspace) fn room_sign(&self, account: usize, room: RoomKey) -> Option<Sign> {
        room_sign(
            self.known_level(account, room),
            self.room_is_muted(account, room),
        )
    }

    /// Draws `sign` for the row of `room` at `place` in navigator `p`, which
    /// `select` selects.
    pub(in crate::workspace) fn sign_button(
        &self,
        (p, place): (u64, &str),
        (account, room): (usize, RoomKey),
        sign: Sign,
        select: Select,
    ) -> Div {
        let t = &self.tokens;
        let words = explained(
            self.known_level(account, room),
            self.room_is_muted(account, room),
        );
        let id = format!("kyubi.panel.navigator.{p}.level.{place}");
        let button = div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label(SharedString::from(format!("Notifications… {words}")))
            .debug_selector(|| format!("navigator-{p}-level-{place}"))
            // The row under it opens the room.
            .pressable(
                id,
                click_all(p, vec![Box::new(select), Box::new(Levels::default())]),
            )
            .tooltip(self.key_tip(Words::say(words), Some(p), Box::new(Levels::default())))
            .cursor_pointer()
            .size(scaled(18.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_CONTROL)
            .hover(|d| d.bg(t.surface_raised))
            .child(icon(drawing(sign), 11.).text_color(t.text_muted));
        div().child(button)
    }

    /// A room entry's label with what its icon says.
    pub(in crate::workspace) fn label_with_sign(label: String, sign: Option<Sign>) -> SharedString {
        match sign {
            Some(sign) => format!("{label}, {}", spoken(sign)).into(),
            None => label.into(),
        }
    }
}
