// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The message an action acts on, in whichever panel shows messages: a
//! timeline panel, a thread panel or an event panel.
//!
//! An action that names no panel and no row, as a key or the palette
//! dispatches it, acts on the focused panel's selected row, through the
//! account that panel is bound to (D11). A click names both. Each of the
//! three panels keeps its rows and its selection in its own place; this
//! file is the one that knows where.

use eyeball_im::Vector;
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::rows::{RoomKey, RowKey, TimelineRow};
use kyubi_matrix::account::threads::ThreadKey;

use super::focused::EVENT_VIEW;
use super::threads::THREAD_VIEW;
use super::{PanelKind, Workspace};

/// Whose rows a panel that shows messages draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shows {
    /// The room's timeline.
    Room,
    /// One thread's.
    Thread(ThreadKey),
    /// An event and its context, by the event panel's number.
    Event(u64),
}

/// A panel that shows messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct MessagePanel {
    /// The panel, by `PanelId`.
    pub(super) panel: u64,
    /// The account it is bound to.
    pub(super) account: usize,
    /// The room.
    pub(super) room: RoomKey,
    /// Whose rows it draws.
    pub(super) shows: Shows,
}

/// One row of a panel that shows messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PanelRow {
    /// The panel.
    pub(super) at: MessagePanel,
    /// The row's key.
    pub(super) row: RowKey,
    /// Its place among the panel's rows, drawn or not, oldest first.
    pub(super) place: usize,
}

impl Workspace {
    /// What `panel` shows, if it shows messages.
    pub(super) fn message_panel(&self, panel: PanelId) -> Option<MessagePanel> {
        let (account, room, shows) = match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => (account, room, Shows::Room),
            PanelKind::Thread(account, room, thread) => (account, room, Shows::Thread(thread)),
            PanelKind::Event(account, room, focus) => (account, room, Shows::Event(focus)),
            _ => return None,
        };
        Some(MessagePanel {
            panel: panel.raw(),
            account,
            room,
            shows,
        })
    }

    /// The rows `at` draws, oldest first.
    pub(super) fn rows_of(&self, at: MessagePanel) -> Option<&Vector<TimelineRow>> {
        match at.shows {
            Shows::Room => self.accounts.get(at.account)?.timelines.get(&at.room),
            Shows::Thread(thread) => self.threads.rows(at.account, at.room, thread),
            Shows::Event(focus) => self.focused.rows(focus),
        }
    }

    /// The row selected in `at`.
    fn selected_row_in(&self, at: MessagePanel) -> Option<RowKey> {
        match at.shows {
            Shows::Room => self.timeline_ui.get(&at.panel)?.selected,
            Shows::Thread(_) => self.threads.selected_row(at.panel),
            Shows::Event(focus) => self.focused.selected(focus),
        }
    }

    /// Selects row `row` in `panel`, for the view tests.
    #[cfg(test)]
    pub(super) fn select_message(&mut self, panel: PanelId, row: RowKey) {
        match self.message_panel(panel).map(|at| at.shows) {
            Some(Shows::Room) => {
                self.timeline_ui.entry(panel.raw()).or_default().selected = Some(row);
            }
            Some(Shows::Thread(_)) => self.threads.select(panel.raw(), row),
            Some(Shows::Event(focus)) => self.focused.select(focus, row),
            None => {}
        }
    }

    /// The row an action acts on: row `row` of panel `panel`, or, where it
    /// names none, the selected row and the focused panel.
    pub(super) fn message_row(
        &self,
        panel: Option<u64>,
        row: Option<u64>,
    ) -> Result<PanelRow, &'static str> {
        let panel = match panel {
            Some(raw) => self
                .layout
                .panels()
                .into_iter()
                .find(|p| p.raw() == raw)
                .ok_or("Refused: no such panel")?,
            None => self.layout.focused_panel(),
        };
        let at = self
            .message_panel(panel)
            .ok_or("Refused: the focused panel shows no messages")?;
        let row = row
            .map(RowKey)
            .or_else(|| self.selected_row_in(at))
            .ok_or("Refused: no message selected")?;
        let place = self
            .rows_of(at)
            .and_then(|rows| rows.iter().position(|r| r.key == row))
            .ok_or("Refused: no such message")?;
        Ok(PanelRow { at, row, place })
    }

    /// The row `found` names.
    pub(super) fn row_at(&self, found: PanelRow) -> Option<&TimelineRow> {
        self.rows_of(found.at)?.get(found.place)
    }

    /// The list that draws the rows of `at`.
    pub(super) fn list_at(&self, at: MessagePanel) -> Option<&gpui::ListState> {
        match at.shows {
            Shows::Room => self.lists.list(at.panel),
            Shows::Thread(_) => self.threads.list_of(at.panel),
            Shows::Event(focus) => self.focused.list_of(focus),
        }
    }

    /// Measures `found` again in its panel's list, whose height an action
    /// changed.
    pub(super) fn remeasure_row(&self, found: PanelRow) {
        if let Some(list) = self.list_at(found.at) {
            list.remeasure_items(found.place..found.place + 1);
        }
    }

    /// Has `found` drawn in the next frame, for what is to be shown of it:
    /// scrolls to it if it is out of view, and stops a list that follows its
    /// newest row, unless that is the row, from going back there.
    pub(super) fn bring_near(&self, found: PanelRow) {
        let Some(list) = self.list_at(found.at) else {
            return;
        };
        if found.place + 1 < list.item_count() {
            list.pause_following_tail();
        }
        let view = list.viewport_bounds();
        let drawn = list.bounds_for_item(found.place);
        if drawn.is_none_or(|row| !row.intersects(&view)) {
            // Not `scroll_to_reveal_item`, which reads the rows' heights:
            // rows never drawn have none.
            list.scroll_to(gpui::ListOffset {
                item_ix: found.place,
                offset_in_item: gpui::px(0.),
            });
        }
    }

    /// The view name of `panel`, as its rows' `accessibility_id`s give it.
    pub(super) fn message_view(&self, panel: u64) -> &'static str {
        let shows = self
            .layout
            .panels()
            .into_iter()
            .find(|p| p.raw() == panel)
            .and_then(|p| self.message_panel(p))
            .map(|at| at.shows);
        match shows {
            Some(Shows::Thread(_)) => THREAD_VIEW,
            Some(Shows::Event(_)) => EVENT_VIEW,
            Some(Shows::Room) | None => "timeline",
        }
    }

    /// Forgets which rows' spoilers and `details` the panels that show
    /// `shows` of (`account`, `room`) have opened, and which drawings they
    /// show as code: its timeline is opened
    /// again, and a key may name another row there.
    pub(super) fn forget_revealed(&mut self, account: usize, room: RoomKey, shows: Shows) {
        for panel in self.layout.panels() {
            let at = self.message_panel(panel);
            if at.is_some_and(|at| (at.account, at.room, at.shows) == (account, room, shows))
                && let Some(ui) = self.timeline_ui.get_mut(&panel.raw())
            {
                ui.spoilers.clear();
                ui.details.clear();
                ui.codes.clear();
            }
        }
    }
}
