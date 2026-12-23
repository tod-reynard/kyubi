// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The jump to the first unread message, `timeline::GoToUnread` (`g u`,
//! Q470).
//!
//! Kyubi's read receipt moves to the newest row as soon as a focused
//! timeline draws it, so by the time the user looks for what is new the
//! receipt no longer says where that starts. The workspace therefore asks
//! the account where its receipt stands whenever a room comes into focus:
//! its panel is focused, or the window is activated again. It asks before
//! the frame's receipt goes out, and an actor answers in order. Where the
//! core finds a row after the receipt's, that is the room's mark. Where it
//! finds none, everything was read, and an earlier mark stays, so a look at
//! another window does not lose the place in a long catch-up.
//!
//! The mark lives in memory only and is sent nowhere: `m.fully_read` is not
//! written. A thread has no mark yet.

use std::collections::HashMap;

use gpui::{Context, Window};
use kyubi_core::send::PanelContext;
use kyubi_core::timeline_list::{ListRow, Move, move_selection};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::links::LinkedEvent;
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::account::unread::{ReadUpTo, UnreadCommand, place_reply, receipt_reply};

use super::staged::InPlace as _;
use super::{PanelKind, Workspace};

/// Where the account stopped reading each open room.
#[derive(Default)]
pub(super) struct UnreadUi {
    /// The context in focus at the latest frame, in an active window, and
    /// whether its rows had arrived.
    reading: Option<(PanelContext, bool)>,
    /// The last event read before the unread ones, by its number, for each
    /// account and room.
    marks: HashMap<(usize, RoomKey), u64>,
}

/// What stands after a row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum After {
    /// The rows hold no such row.
    NoSuchRow,
    /// No row on which the selection may rest.
    Nothing,
    /// The first row on which the selection may rest.
    Row(RowKey),
}

/// What stands after the row `read`: the first row of the rest of the list
/// on which the core lets the selection rest (TL-6). The row itself may be
/// one on which it may not, such as a change of topic.
fn after(rows: &[ListRow], read: RowKey) -> After {
    let mut rest = rows.iter().enumerate().skip_while(|(_, r)| r.key != read.0);
    let Some((at, _)) = rest.next() else {
        return After::NoSuchRow;
    };
    let rest = rows.get(at + 1..).unwrap_or_default();
    move_selection(rest, None, None, Move::Oldest)
        .and_then(|to| rest.get(to.place))
        .map_or(After::Nothing, |row| After::Row(RowKey(row.key)))
}

impl UnreadUi {
    /// No room is being read, as when another workspace takes the window:
    /// the one in view is asked about again when the workspace comes back.
    pub(super) fn end_reading(&mut self) {
        self.reading = None;
    }

    /// Forgets account `index`, which left the window.
    pub(super) fn forget_account(&mut self, index: usize) {
        self.reading = None;
        self.marks.retain(|(account, _), _| *account != index);
    }
}

impl Workspace {
    /// Whether the room being read is that of `now` still. What lies over it
    /// for a while does not make it a room just come into focus.
    pub(super) fn still_reading(&self, now: Option<(PanelContext, bool)>) -> bool {
        let room = |reading: Option<(PanelContext, bool)>| reading.map(|(context, _)| context);
        room(self.unread.reading) == room(now)
    }

    /// Follows which room is being read, and whether its rows have arrived,
    /// `now`, and asks its account where its receipt stands when that
    /// changes. Runs before the frame's receipt goes out. A room just
    /// opened is asked about twice: the actor may not have its timeline
    /// yet at first, and a receipt may have gone out by the second time.
    pub(super) fn follow_reading(
        &mut self,
        now: Option<(PanelContext, bool)>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.unread.reading == now {
            return;
        }
        self.unread.reading = now;
        let PanelKind::Timeline(account, room) = self.panel_kind(self.layout.focused_panel())
        else {
            return;
        };
        if now.is_none() {
            return;
        }
        let (done, answer) = receipt_reply();
        let asked = UnreadCommand::Receipt { room, done };
        let sent = self
            .accounts
            .get(account)
            .is_some_and(|m| m.handle.command(Command::Unread(asked)).is_ok());
        if !sent {
            return;
        }
        cx.spawn(async move |this, cx| {
            if let Ok(Some(read)) = answer.await {
                let _marked = this.update(cx, |this, cx| this.had_read(account, room, read, cx));
            }
        })
        .detach();
    }

    /// Account `account` had read `room` up to `read` when it came into
    /// focus.
    fn had_read(
        &mut self,
        account: usize,
        room: RoomKey,
        read: ReadUpTo,
        cx: &mut Context<'_, Self>,
    ) {
        let open: Vec<(usize, RoomKey)> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| match self.panel_kind(p) {
                PanelKind::Timeline(account, room) => Some((account, room)),
                _ => None,
            })
            .collect();
        self.unread.marks.retain(|key, _| open.contains(key));
        let nothing_new = read
            .row
            .is_some_and(|row| after(&self.list_rows(account, room, cx), row) == After::Nothing);
        if !nothing_new && open.contains(&(account, room)) {
            self.unread.marks.insert((account, room), read.event);
        }
    }

    /// `timeline::GoToUnread`: selects the first message after the last one
    /// the account had read when the focused room came into focus. Where the
    /// timeline has not loaded that one, it opens in an event panel (D68).
    pub(super) fn go_to_unread(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return;
        };
        let Some(event) = self.unread.marks.get(&(account, room)).copied() else {
            self.status = Some("No unread messages".into());
            cx.notify();
            return;
        };
        let (done, answer) = place_reply();
        let asked = UnreadCommand::Place { room, event, done };
        let sent = self
            .accounts
            .get(account)
            .is_some_and(|m| m.handle.command(Command::Unread(asked)).is_ok());
        if !sent {
            self.status = Some("Refused: the account has stopped".into());
            cx.notify();
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let place = answer.await;
            let _went = this.in_place(cx, |this, window, cx| {
                // The user went elsewhere while the answer was under way.
                if this.layout.focused_panel() != panel
                    || this.panel_kind(panel) != PanelKind::Timeline(account, room)
                {
                    return;
                }
                match place {
                    Ok(Some(LinkedEvent::Row(read))) => {
                        match after(&this.list_rows(account, room, cx), read) {
                            After::Row(row) => {
                                this.status = None;
                                this.go_to_linked(
                                    account,
                                    room,
                                    Some(LinkedEvent::Row(row)),
                                    window,
                                    cx,
                                );
                            }
                            After::Nothing => this.status = Some("No unread messages".into()),
                            After::NoSuchRow => {
                                this.status =
                                    Some("Refused: that message is not here any more".into());
                            }
                        }
                    }
                    Ok(Some(event @ LinkedEvent::NotLoaded(_))) => {
                        this.status = Some("The last message you read".into());
                        this.go_to_linked(account, room, Some(event), window, cx);
                    }
                    Ok(None) => this.status = Some("No unread messages".into()),
                    Err(_gone) => this.status = Some("Refused: the account has stopped".into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
