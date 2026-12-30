// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tells an account that the user opened one of its rooms, or came back to
//! it ([D1107](../../../../docs/architecture.md#decision-records)).
//!
//! Only then does the account fetch keys that came with an accepted
//! invitation to the room's space: whoever sent them can learn from it that
//! the user is online. So a room that Kyubi puts on the screen by itself, as
//! at a start, doesn't count until the user presses a key or a button there.

use gpui::Window;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::history_share::HistoryCommand;
use kyubi_matrix::account::rows::RoomKey;

use super::Workspace;

/// Which room the user is known to look at.
#[derive(Default)]
pub(super) struct Visits {
    /// Whether a key or a button was pressed since the last frame.
    pressed: bool,
    /// The room that was told last, while the user stays there.
    told: Option<(usize, RoomKey)>,
}

impl Visits {
    /// The user pressed a key or a button in the window.
    pub(super) const fn press(&mut self) {
        self.pressed = true;
    }

    /// The room to tell of in a frame that shows `room` with the keys in it.
    fn seen(&mut self, active: bool, room: Option<(usize, RoomKey)>) -> Option<(usize, RoomKey)> {
        let pressed = std::mem::take(&mut self.pressed);
        if !active || self.told != room {
            self.told = None;
        }
        if !active || !pressed || self.told.is_some() {
            return None;
        }
        self.told = room;
        room
    }
}

impl Workspace {
    /// Tells the account of the focused timeline's room, once for each time
    /// the user goes there. For a frame that is drawn.
    pub(super) fn note_visit(&mut self, window: &Window) {
        let room = self
            .focused_timeline()
            .map(|(_, account, room)| (account, room));
        let active = window.is_window_active();
        let Some((account, room)) = self.visits.seen(active, room) else {
            return;
        };
        if let Some(model) = self.accounts.get(account).filter(|model| !model.removed) {
            let command = Command::ShareHistory(HistoryCommand::Visited { room });
            // An account that is not connected has nothing to fetch.
            let _stopped = model.handle.command(command);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: Option<(usize, RoomKey)> = Some((0, RoomKey(1)));
    const TWO: Option<(usize, RoomKey)> = Some((0, RoomKey(2)));

    /// A room that is there at a start is not told of until the user does
    /// something in it, and each way into a room tells once.
    #[test]
    fn a_room_is_told_when_the_user_goes_there() {
        let mut visits = Visits::default();
        assert_eq!(visits.seen(true, ONE), None, "Kyubi opened it");
        visits.press();
        assert_eq!(visits.seen(true, ONE), ONE);
        visits.press();
        assert_eq!(visits.seen(true, ONE), None, "they stay");
        visits.press();
        assert_eq!(visits.seen(true, TWO), TWO);
        assert_eq!(visits.seen(true, ONE), None, "nobody pressed anything");
        visits.press();
        assert_eq!(visits.seen(true, ONE), ONE, "they came back");
        visits.press();
        assert_eq!(visits.seen(true, None), None);
        visits.press();
        assert_eq!(visits.seen(true, ONE), ONE);
        assert_eq!(visits.seen(false, ONE), None, "another window is used");
        assert_eq!(visits.seen(true, ONE), None);
        visits.press();
        assert_eq!(visits.seen(true, ONE), ONE);
    }
}
