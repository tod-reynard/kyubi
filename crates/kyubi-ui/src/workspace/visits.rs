// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tells an account that the user opened one of its rooms, or came back to
//! it, and that they left it
//! ([D1107](../../../../docs/architecture.md#decision-records)).
//!
//! After the first hour in a room the account waits for that before it fetches
//! keys that came with an invitation to the room's space: whoever sent them can
//! learn from it that the user is online. So a room that Kyubi puts on the
//! screen by itself, as at a start, doesn't count until the user presses a key,
//! or a button or the wheel in it. Nor does one that opens only once a
//! homeserver has answered.

use gpui::{
    IntoElement, MouseUpEvent, Pixels, Point, ScrollEvent, Styled as _, WeakEntity, Window, canvas,
};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::history_share::HistoryCommand;
use kyubi_matrix::account::rows::RoomKey;

use super::Workspace;

/// A room, with its account.
type Place = (usize, RoomKey);

/// Which room the user is known to look at.
#[derive(Default)]
pub(super) struct Visits {
    /// What the user did since the last frame, if anything: whether it went to
    /// what has the keys, and not to something beside it.
    acted: Option<bool>,
    /// The room the last frame showed with the keys in it.
    shown: Option<Place>,
    /// The room that was told last, while the user stays there.
    told: Option<Place>,
}

/// What a frame is to tell.
#[derive(Debug, Default, PartialEq, Eq)]
struct Step {
    /// The room the user is no longer in.
    left: Option<Place>,
    /// The room they went to.
    went: Option<Place>,
}

impl Visits {
    /// The user pressed a key, or did something with the mouse in what has the
    /// keys (`inside`) or beside it.
    pub(super) fn act(&mut self, inside: bool) {
        self.acted = Some(inside || self.acted == Some(true));
    }

    /// The user is somewhere else now, whether or not a frame shows it.
    fn leave(&mut self) -> Option<Place> {
        self.told.take()
    }

    /// What to tell in a frame that shows `room` with the keys in it.
    fn seen(&mut self, active: bool, room: Option<Place>) -> Step {
        // What they did beside a room counts for it only if it opened it.
        let opened = std::mem::replace(&mut self.shown, room) != room;
        let acted = self.acted.take().is_some_and(|inside| inside || opened);
        let left = if !active || self.told != room {
            self.told.take()
        } else {
            None
        };
        let went = room.filter(|_| active && acted && self.told.is_none());
        self.told = self.told.or(went);
        Step { left, went }
    }

    /// Account `account` has not heard where the user is, or has forgotten it.
    pub(super) fn forget(&mut self, account: usize) {
        self.told = self.told.filter(|(told, _)| *told != account);
    }
}

impl Workspace {
    /// Tells the account of the focused timeline's room, once for each time
    /// the user goes there, and when they leave it. For a frame that is drawn.
    pub(super) fn note_visit(&mut self, window: &Window) {
        let room = self
            .focused_timeline()
            .map(|(_, account, room)| (account, room));
        let step = self.visits.seen(window.is_window_active(), room);
        if let Some((account, room)) = step.left {
            let _sent = self.tell_visit(account, HistoryCommand::Left { room });
        }
        if let Some((account, room)) = step.went
            && !self.tell_visit(account, HistoryCommand::Visited { room })
        {
            // One that isn't connected hears it with the next key.
            self.visits.forget(account);
        }
    }

    /// The window is another program's or another profile's now, which no frame
    /// may show.
    pub(super) fn leave_room(&mut self) {
        if let Some((account, room)) = self.visits.leave() {
            let _sent = self.tell_visit(account, HistoryCommand::Left { room });
        }
    }

    /// Whether `at` is in the panel that has the keys.
    fn in_focus(&self, at: Point<Pixels>) -> bool {
        self.hints.panel_at(at) == Some(self.layout.focused_panel())
    }

    fn tell_visit(&self, account: usize, what: HistoryCommand) -> bool {
        let model = self.accounts.get(account).filter(|model| !model.removed);
        model.is_some_and(|model| model.handle.command(Command::ShareHistory(what)).is_ok())
    }

    /// Hears the buttons that go up and the wheel, before anything on the
    /// screen does. A click opens a room as the button goes up, and a frame may
    /// have been drawn since it went down, so that doesn't count.
    pub(super) fn visit_listener(this: WeakEntity<Self>) -> impl IntoElement {
        canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                let wheel = this.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() {
                        let at = event.position;
                        let _gone = this.update(cx, |this, _| this.visits.act(this.in_focus(at)));
                    }
                });
                window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                    // With that key the wheel zooms the window.
                    if phase.capture() && !event.modifiers.secondary(cx) {
                        let at = event.position;
                        let _gone = wheel.update(cx, |this, cx| {
                            if this.in_focus(at) {
                                this.visits.act(true);
                                if this.visits.told.is_none() {
                                    cx.notify();
                                }
                            }
                        });
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: Option<(usize, RoomKey)> = Some((0, RoomKey(1)));
    const TWO: Option<(usize, RoomKey)> = Some((0, RoomKey(2)));

    fn step(left: Option<Place>, went: Option<Place>) -> Step {
        Step { left, went }
    }

    /// A room that is there at a start is not told of until the user does
    /// something in it, and each way into a room, and out of it, tells once.
    #[test]
    fn a_room_is_told_when_the_user_goes_there() {
        let mut visits = Visits::default();
        assert_eq!(visits.seen(true, ONE), step(None, None), "Kyubi opened it");
        visits.act(true);
        assert_eq!(visits.seen(true, ONE), step(None, ONE));
        visits.act(true);
        assert_eq!(visits.seen(true, ONE), step(None, None), "they stay");
        visits.act(true);
        assert_eq!(visits.seen(true, TWO), step(ONE, TWO));
        assert_eq!(visits.seen(true, ONE), step(TWO, None), "nobody acted");
        visits.act(true);
        assert_eq!(visits.seen(true, ONE), step(None, ONE), "they came back");
        visits.act(true);
        assert_eq!(visits.seen(true, None), step(ONE, None));
        visits.act(true);
        assert_eq!(visits.seen(true, ONE), step(None, ONE));
        assert_eq!(visits.seen(false, ONE), step(ONE, None), "another window");
        assert_eq!(visits.seen(true, ONE), step(None, None));
        visits.act(true);
        assert_eq!(visits.seen(true, ONE), step(None, ONE));
    }

    /// The wheel or a button beside a room doesn't count for it, unless it opened
    /// the room.
    #[test]
    fn what_is_done_beside_a_room_does_not_count() {
        let mut visits = Visits::default();
        assert_eq!(visits.seen(true, ONE), step(None, None));
        visits.act(false);
        assert_eq!(visits.seen(true, ONE), step(None, None));
        visits.act(true);
        visits.act(false);
        assert_eq!(visits.seen(true, ONE), step(None, ONE), "one of them did");
        visits.act(false);
        assert_eq!(visits.seen(true, TWO), step(ONE, TWO), "it opened it");
        assert_eq!(visits.leave(), TWO);
        visits.act(false);
        assert_eq!(visits.seen(true, TWO), step(None, None));
        visits.act(true);
        assert_eq!(visits.seen(true, TWO), step(None, TWO));
    }

    /// An account that forgot where the user is hears it with the next key, and
    /// no other account's word is taken back.
    #[test]
    fn a_forgotten_room_is_told_again() {
        let mut visits = Visits::default();
        visits.act(true);
        assert_eq!(visits.seen(true, ONE), step(None, ONE));
        visits.forget(1);
        visits.act(true);
        assert_eq!(visits.seen(true, ONE), step(None, None));
        visits.forget(0);
        assert_eq!(visits.seen(true, ONE), step(None, None));
        visits.act(true);
        assert_eq!(visits.seen(true, ONE), step(None, ONE));
    }
}
