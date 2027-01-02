// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The key that sends what is in a composer (`writing.composer.send_key`,
//! D1193). With `ctrl-enter`, the composer's key context has
//! [`ENTER_BREAKS`], under which the keymap leaves `enter` to the text
//! field, whose own `enter` starts a new line. `secondary-enter` sends
//! either way.

use gpui::App;
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_settings::groups::{Composer, SendKey};
use serde::Deserialize as _;

use super::{PanelKind, Workspace};

/// The setting's key.
pub(crate) const SEND_KEY: &str = "writing.composer.send_key";

/// What the key context of a composer has while `enter` starts a new line.
pub(super) const ENTER_BREAKS: &str = "enter_breaks";

impl Workspace {
    /// Whether `enter` starts a new line in panel `panel`'s composer. Until
    /// the room's value is read, the profile's counts.
    pub(super) fn enter_breaks(&self, panel: u64, cx: &App) -> bool {
        let Some(panel) = self.panel_numbered(panel) else {
            return false;
        };
        let read = match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => {
                self.features
                    .room_value(account, room, LookupFor::Room, SEND_KEY)
            }
            PanelKind::Thread(account, room, _) => {
                self.features
                    .room_value(account, room, LookupFor::Thread, SEND_KEY)
            }
            _ => return false,
        };
        let key = read.and_then(|value| SendKey::deserialize(value).ok());
        let key = key.or_else(|| Some(self.window_settings::<Composer>(cx)?.send_key));
        key == Some(SendKey::CtrlEnter)
    }
}
