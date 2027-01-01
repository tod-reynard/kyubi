// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The jump to the first unread message, `timeline::GoToUnread` (`g u`,
//! Q470), and the way there, or to the message a reply answers, through the
//! account. Which message is the first unread one is the reader's, in
//! `reading.rs`.

use gpui::{Context, Window};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::links::LinkedEvent;
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::account::unread::{UnreadCommand, place_reply};
use tokio::sync::oneshot;

use super::page_turns::AskedBy;
use super::reading::{GONE, top_of};
use super::staged::InPlace as _;
use super::{PanelId, PanelKind, Workspace};

impl Workspace {
    /// `timeline::GoToUnread`: goes to the first message the account had not
    /// read when the focused room opened, which the line stands over. Where
    /// the timeline has not loaded the one before it, that opens in an event
    /// panel (D68).
    pub(super) fn go_to_unread(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return;
        };
        let p = panel.raw();
        let rows = self.read_rows(account, room, cx);
        let (line, held) = self.reading(p).map_or((None, None), |reading| {
            // A line whose row has gone leads to where the receipt stood.
            let line = reading.line();
            let held = (line.is_some() || reading.awaits_mark(&rows)).then(|| reading.held());
            (line, held.flatten())
        });
        if let Some(at) = line.and_then(|key| rows.iter().position(|row| row.key == key))
            && let Some(row) = rows.get(at)
        {
            // Two calls on the list, shown as one jump.
            let list = self.lists.list(p).cloned();
            let before = list.as_ref().and_then(|list| self.jump_begins(list));
            let went = self.jump_to_row(panel, RowKey(row.key), None, AskedBy::Press, cx);
            if let Some(list) = &list {
                if went {
                    list.scroll_to(top_of(at));
                }
                self.jump_ends(before, list, false, cx);
            }
            if went {
                self.status = None;
                self.went_to_first(p, cx);
            } else {
                self.status = Some(GONE.into());
            }
            cx.notify();
            return;
        }
        let Some(event) = held else {
            self.status = Some("No unread messages".into());
            cx.notify();
            return;
        };
        let (done, answer) = place_reply();
        let asked = Command::Unread(UnreadCommand::Place { room, event, done });
        self.go_where(panel, (account, room), None, (asked, answer), window, cx);
    }

    /// Asks the account of `panel` where a message is, and goes
    /// there: to what the reply `from` answers or, without one, to the last
    /// message that was read.
    pub(super) fn go_where(
        &mut self,
        panel: PanelId,
        (account, room): (usize, RoomKey),
        from: Option<RowKey>,
        (asked, answer): (Command, oneshot::Receiver<Option<LinkedEvent>>),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let sent = self
            .accounts
            .get(account)
            .is_some_and(|m| m.handle.command(asked).is_ok());
        if !sent {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        let at = self.panel_at(panel);
        cx.spawn_in(window, async move |this, cx| {
            let place = answer.await;
            let _went = this.in_place(cx, |this, window, cx| {
                // The user went elsewhere while the answer was under way.
                if this.layout.focused_panel() != panel || !this.still_shows(at, cx) {
                    return;
                }
                this.status = None;
                match place {
                    Ok(Some(LinkedEvent::Row(row))) => {
                        let there = match this.panel_kind(panel) {
                            PanelKind::Thread(..) => this.jump_in_thread(row, cx),
                            PanelKind::Event(..) => this.jump_in_event(row, cx),
                            _ => {
                                let from = from.map(|k| k.0);
                                this.jump_to_row(panel, row, from, AskedBy::Later, cx)
                            }
                        };
                        if !there {
                            this.status = Some(GONE.into());
                        }
                    }
                    Ok(Some(event @ LinkedEvent::NotLoaded(_))) => {
                        if from.is_none() {
                            this.status = Some("The last message you read".into());
                            this.went_to_first(panel.raw(), cx);
                        }
                        this.go_to_linked(account, room, Some(event), window, cx);
                    }
                    Ok(None) if from.is_some() => {
                        this.status = Some("Refused: that message is no reply".into());
                    }
                    Ok(None) => this.status = Some("No unread messages".into()),
                    Err(_gone) => {
                        this.status = Some("Refused: the account is not connected".into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
