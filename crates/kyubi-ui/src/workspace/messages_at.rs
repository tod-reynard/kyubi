// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The messages of a panel, whether it shows a room's timeline or a thread:
//! where the panel's rows are, which one is selected, and the composer
//! beside them. `focused_row.rs` finds the message of an action in any panel
//! that shows messages, an event panel too, which has no composer.

use eyeball_im::Vector;
use gpui::{App, Context, Entity};
use gpui_base::input::TextareaState;
use kyubi_core::layout::PanelId;
use kyubi_core::timeline_list::ListRow;
use kyubi_matrix::account::drafts::DraftPlace;
use kyubi_matrix::account::rows::{RoomKey, RowKey, TimelineRow};
use kyubi_matrix::account::threads::ThreadKey;

use super::page_turns::AskedBy;
use super::{PanelKind, Workspace};

/// A panel of messages with a composer, and what it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct MessagesAt {
    /// The panel.
    pub(super) panel: PanelId,
    /// The account's index.
    pub(super) account: usize,
    /// The room.
    pub(super) room: RoomKey,
    /// The thread, in a thread panel.
    pub(super) thread: Option<ThreadKey>,
}

impl MessagesAt {
    /// The room or thread whose draft its composer shows.
    pub(super) const fn place(self) -> DraftPlace {
        DraftPlace {
            room: self.room,
            thread: self.thread,
        }
    }

    /// The panel's view in accessibility IDs.
    pub(super) fn view(self) -> &'static str {
        match self.thread {
            None => "timeline",
            Some(_) => super::threads::THREAD_VIEW,
        }
    }
}

impl Workspace {
    /// What `panel` shows, if it is a timeline or a thread panel.
    pub(super) fn messages_at(&self, panel: PanelId) -> Option<MessagesAt> {
        let (account, room, thread) = match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => (account, room, None),
            PanelKind::Thread(account, room, thread) => (account, room, Some(thread)),
            _ => return None,
        };
        Some(MessagesAt {
            panel,
            account,
            room,
            thread,
        })
    }

    /// [`Self::messages_at`] of the panel numbered `panel`.
    pub(super) fn messages_in(&self, panel: u64) -> Option<MessagesAt> {
        self.messages_at(self.panel_numbered(panel)?)
    }

    /// The loaded rows of `at`, oldest first.
    pub(super) fn rows_at(&self, at: MessagesAt) -> Option<&Vector<TimelineRow>> {
        match at.thread {
            None => self.accounts.get(at.account)?.timelines.get(&at.room),
            Some(thread) => self.threads.rows(at.account, at.room, thread),
        }
    }

    /// The rows of `at` as the selection reads them, each with its key and
    /// the kind the panel draws it by.
    pub(super) fn listed_at(&self, at: MessagesAt, cx: &App) -> Vec<ListRow> {
        match at.thread {
            None => self.list_rows(at.account, at.room, cx),
            Some(thread) => self.thread_list_rows(at.account, at.room, thread, cx),
        }
    }

    /// The panels that show the messages of `room` or of one of its threads.
    pub(super) fn message_panels(&self, account: usize, room: RoomKey) -> Vec<MessagesAt> {
        let panels = self.layout.panels().into_iter();
        panels
            .filter_map(|panel| self.messages_at(panel))
            .filter(|at| (at.account, at.room) == (account, room))
            .collect()
    }

    /// Row `key` of `at`, while it is loaded.
    pub(super) fn row_of(&self, at: MessagesAt, key: RowKey) -> Option<&TimelineRow> {
        self.rows_at(at)?.iter().find(|r| r.key == key)
    }

    /// Row `key` of `room`, where any of its timelines has it loaded: its own
    /// or that of a thread. No two rows of an account share a key.
    pub(super) fn loaded_row(
        &self,
        (account, room): (usize, RoomKey),
        key: RowKey,
    ) -> Option<&TimelineRow> {
        let own = self.accounts.get(account)?.timelines.get(&room);
        own.into_iter()
            .chain(self.threads.rows_in(account, room))
            .flatten()
            .find(|row| row.key == key)
    }

    /// The messages of the focused panel, a timeline or a thread panel.
    pub(super) fn focused_messages(&self) -> Option<MessagesAt> {
        self.messages_at(self.layout.focused_panel())
    }

    /// The selected row of the focused panel, a timeline or a thread panel.
    pub(super) fn focused_message(&self) -> Option<(MessagesAt, &TimelineRow)> {
        let at = self.focused_messages()?;
        Some((at, self.row_of(at, self.chosen_message(at)?)?))
    }

    /// [`Self::focused_message`], or none, with the reason in the status
    /// line.
    pub(super) fn chosen_in_focus(
        &mut self,
        cx: &mut Context<'_, Self>,
    ) -> Option<(MessagesAt, TimelineRow)> {
        let chosen = self.focused_message().map(|(at, row)| (at, row.clone()));
        if chosen.is_none() {
            self.refuse("Refused: select a message first", cx);
        }
        chosen
    }

    /// The key of the selected row of `at`.
    pub(super) fn chosen_message(&self, at: MessagesAt) -> Option<RowKey> {
        let panel = at.panel.raw();
        match at.thread {
            None => self.timeline_ui.get(&panel)?.selected,
            Some(_) => self.threads.selected_row(panel),
        }
    }

    /// Selects row `key` of `at` and brings it into view, where the panel
    /// lists it, as the press of a key or a click.
    pub(super) fn choose_message(
        &mut self,
        at: MessagesAt,
        key: RowKey,
        cx: &mut Context<'_, Self>,
    ) {
        match at.thread {
            None => {
                let _listed = self.select_key(at.panel, key, AskedBy::Press, cx);
            }
            Some(thread) => {
                self.select_in_thread(at, thread, key, cx);
                self.message_chosen(at, &self.listed_at(at, cx));
            }
        }
    }

    /// The composer of `at`.
    pub(super) fn composer_at(&self, at: MessagesAt) -> Option<Entity<TextareaState>> {
        match at.thread {
            None => self.composers.get(&at.panel.raw()).cloned(),
            Some(_) => self.thread_composer(at.panel),
        }
    }

    /// Whether the draft of `at`, sent from any panel, waits for the actor's
    /// answer.
    pub(super) fn sending_at(&self, at: MessagesAt) -> bool {
        self.drafts.sending(at.account, at.place())
    }
}
