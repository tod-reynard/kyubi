// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading a room (D520, D521; [verification.md §119](../../../docs/verification.md#119-reading-a-room)):
//! a timeline opens at the first message its account has not read, under a
//! line that says "New messages", and buttons over the messages lead to the
//! newest one, to the next mention and back from a jump.
//!
//! Every choice is the core's (`kyubi_core::reading`). Each timeline panel
//! has a [`Reader`], which holds the core's [`Reading`] and what the panel
//! was like when that was last asked. This file tells it:
//!
//! - before each frame's receipt, which panels came before the reader: a
//!   panel that is new, a tab that came to the front, and a panel that got
//!   the focus, or whose window did ([`Workspace::follow_readers`]). The
//!   account is asked where its receipt stands, once there are rows, and the
//!   answer goes to the core. No receipt goes out from the panel until then
//!   ([`Workspace::shows_newest`]);
//! - each page of older rows that was answered and each batch, while the
//!   first new message is still to be found;
//! - what each layout drew ([`Workspace::note_drawn`]), and what the reader
//!   does: scrolling, selecting, sending, jumping.
//!
//! What is new lives in memory only and is sent nowhere: `m.fully_read` is
//! neither read nor written. Threads and event panels have no reader yet
//! (TODO.md).

use std::collections::HashMap;

use gpui::{
    AnyElement, Context, FollowMode, InteractiveElement as _, IntoElement as _, ListOffset,
    MouseButton, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};
use kyubi_core::reading::{Arrival, Buttons, Entry, Next, ReadRow, ReadUpTo, Reading, entry};
use kyubi_core::timeline_list::{PageOutcome, Screen};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::links::{LinkCommand, LinkedEvent};
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::account::unread::{
    ReceiptAnswer, ReceiptAt, UnreadCommand, place_reply, receipt_reply,
};
use tokio::sync::oneshot;

use super::page_turns::{Ask, AskedBy};
use super::staged::InPlace as _;
use super::timeline_list::{OnScreen, reveal_row, screen_of};
use super::{PanelId, PanelKind, Workspace};
use crate::accounts;
use crate::assets::Icon;
use crate::theme::scaled;

/// What the line over the first new message says.
const NEW_MESSAGES: &str = "New messages";

/// What stands over the messages while the first new one is looked for.
const LOOKING: &str = "Looking for where you stopped reading";

const FIRST_UNREAD: &str = "First unread message";

const GONE: &str = "Refused: that message is not here any more";
const STOPPED: &str = "Refused: the account has stopped";

/// The readers of the window's timeline panels.
#[derive(Default)]
pub(super) struct ReadersUi {
    /// Each timeline panel's, by `PanelId`.
    panels: HashMap<u64, Reader>,
    /// How many readers there have been, which numbers them.
    made: u64,
    /// Whether the window was active at the latest frame.
    active: bool,
}

/// Whether a panel that came before the reader asked where its account's
/// receipt stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    No,
    /// The answer is under way, asked for with the rows at this revision.
    Waits(u64),
    /// Nobody could say, or the answer was about newer rows than those at
    /// this revision. It is asked again when they change.
    Unanswered(u64),
}

/// What a layout was like when the core was last told of it.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Noted {
    /// The revision of the rows.
    revision: u64,
    screen: Screen,
    /// Whether the window was active.
    active: bool,
    /// [`Reader::changes`].
    changes: u64,
}

/// A reader as it was before its panel was opened for a message, to be
/// opened as if for none where that is not found.
#[derive(Clone, Copy)]
struct Sought {
    new: bool,
    from_behind: bool,
    placed: bool,
}

/// One timeline panel's reader.
struct Reader {
    /// Which reader it is, so that an answer finds the one that asked.
    number: u64,
    account: usize,
    room: RoomKey,
    /// What the core holds, once the account said where its receipt stands.
    reading: Option<Reading>,
    /// The panel came before the reader, which the core has not heard yet;
    /// and whether its tab was behind another until then.
    arriving: Option<bool>,
    asked: Asked,
    /// Whether the panel was on screen at the latest frame.
    front: bool,
    /// Whether it had the focus then, in an active window.
    focused: bool,
    /// Whether its view has its place: it was opened for a message, or the
    /// reader has acted since it came to the front.
    placed: bool,
    /// Whether it showed its newest message when its tab was left.
    left_at_newest: bool,
    /// Whether it did after the latest layout, for the receipt.
    at_newest: bool,
    /// What it was like before it was opened for a message, while that is
    /// looked for. It does not count as showing its newest message until
    /// then.
    landing: Option<Sought>,
    /// The row the line was last drawn over.
    line: Option<u64>,
    /// Whether the selected message is one the reader was led to, which is
    /// drawn as selected whoever has the keys.
    points_out: bool,
    /// What the buttons show.
    buttons: Buttons,
    /// Counts the changes to `reading` that no layout made.
    changes: u64,
    noted: Option<Noted>,
}

const NO_BUTTONS: Buttons = Buttons {
    first: false,
    back: false,
    mentions: 0,
    newest: false,
    new: 0,
};

/// Why an account is asked where its receipt, or the event it stood on, is.
#[derive(Clone, Copy)]
enum Why {
    /// The panel came before the reader.
    Arrives,
    /// The first new message is still to be found: rows came, or a page of
    /// older ones was answered.
    Looks(Option<PageOutcome>),
}

/// The account's answer, waited for.
enum Answer {
    Receipt(oneshot::Receiver<ReceiptAnswer>),
    /// Where the event with this number is.
    Place(u64, oneshot::Receiver<Option<LinkedEvent>>),
}

impl Answer {
    /// Where the receipt stands, or stood, and the newest row there was
    /// then, if it is known; none where nobody can say.
    async fn read(self) -> Option<(ReadUpTo, Option<RowKey>)> {
        let mut newest = None;
        let (event, row) = match self {
            Self::Receipt(answer) => {
                let answer = answer.await.ok()?;
                newest = answer.newest;
                match answer.at {
                    ReceiptAt::NotOpen => return None,
                    ReceiptAt::Never => return Some((ReadUpTo::Never, newest)),
                    ReceiptAt::Event(read) => (read.event, read.row),
                }
            }
            Self::Place(event, answer) => match answer.await.ok()?? {
                LinkedEvent::Row(row) => (event, Some(row)),
                LinkedEvent::NotLoaded(_) => (event, None),
            },
        };
        let read = match row {
            Some(key) => ReadUpTo::Row { key: key.0, event },
            None => ReadUpTo::Earlier { event },
        };
        Some((read, newest))
    }
}

impl ReadersUi {
    /// The reader of panel `panel`, which shows (`account`, `room`), a new
    /// one where it has none.
    fn of(&mut self, panel: u64, (account, room): (usize, RoomKey)) -> &mut Reader {
        self.panels
            .retain(|p, r| *p != panel || (r.account, r.room) == (account, room));
        let made = &mut self.made;
        self.panels.entry(panel).or_insert_with(|| {
            *made += 1;
            Reader {
                number: *made,
                account,
                room,
                reading: None,
                arriving: None,
                asked: Asked::No,
                front: false,
                focused: false,
                placed: false,
                left_at_newest: false,
                at_newest: false,
                landing: None,
                line: None,
                points_out: false,
                buttons: NO_BUTTONS,
                changes: 0,
                noted: None,
            }
        })
    }

    /// Forgets every panel's reader, for a newly loaded workspace whose
    /// panel numbers mean other panels (`layouts.rs`).
    pub(super) fn forget_panels(&mut self) {
        self.panels.clear();
    }

    /// No room is being read, as when another workspace takes the window:
    /// the one in view is asked about again when the workspace comes back.
    pub(super) fn end_reading(&mut self) {
        for reader in self.panels.values_mut() {
            reader.focused = false;
        }
    }

    /// Forgets account `index`, which left the window.
    pub(super) fn forget_account(&mut self, index: usize) {
        self.panels.retain(|_, reader| reader.account != index);
    }

    /// The row panel `panel` draws the line "New messages" over.
    pub(super) fn line(&self, panel: u64) -> Option<u64> {
        self.panels.get(&panel)?.line
    }

    /// Whether panel `panel` waits for the message it was opened for.
    #[cfg(test)]
    pub(super) fn seeks(&self, panel: u64) -> bool {
        let reader = self.panels.get(&panel);
        reader.is_some_and(|reader| reader.landing.is_some())
    }

    /// Whether panel `panel` draws its selected message as selected though
    /// its messages do not have the keys: a button or a link led there, and
    /// nothing else was selected since.
    pub(super) fn points_out(&self, panel: u64) -> bool {
        self.panels.get(&panel).is_some_and(|r| r.points_out)
    }

    /// Whether the message now selected in panel `panel` is one the reader
    /// was led to.
    pub(super) fn point_out(&mut self, panel: u64, led: bool) {
        if let Some(reader) = self.panels.get_mut(&panel) {
            reader.points_out = led;
        }
    }

    /// Moves the rows the readers of (`account`, `room`) hold to the keys
    /// `carried` names for them, before the core hears anything else of a
    /// timeline built again.
    pub(super) fn carry(&mut self, account: usize, room: RoomKey, carried: &HashMap<u64, u64>) {
        let moved: Vec<(u64, u64)> = carried.iter().map(|(from, to)| (*from, *to)).collect();
        for reader in self.panels.values_mut() {
            if (reader.account, reader.room) != (account, room) {
                continue;
            }
            if let Some(reading) = &mut reader.reading {
                reading.carried(&moved);
                reader.changes += 1;
            }
            reader.line = reader.line.map(|key| *carried.get(&key).unwrap_or(&key));
        }
    }
}

impl Workspace {
    /// The rows of (`account`, `room`) as the core's reader takes them.
    fn read_rows(&self, account: usize, room: RoomKey, cx: &gpui::App) -> Vec<ReadRow> {
        self.rows_as(account, room, cx, |row, kind| ReadRow {
            key: row.key.0,
            kind,
            own: row.own,
            mention: row.mention,
        })
    }

    /// The rows on screen of `panel` as its list's latest layout drew them;
    /// an empty view before its first and while that layout is stale.
    fn screen(&self, panel: u64) -> Screen {
        self.lists
            .on_screen(panel)
            .and_then(screen_of)
            .unwrap_or(Screen { first: 0, end: 0 })
    }

    /// Whether timeline panel `panel` counts as showing its newest message,
    /// for the account's read receipt (SA-2): by the core, and not while the
    /// account is still asked where its receipt stands, nor while the
    /// message the panel was opened for is looked for.
    pub(super) fn shows_newest(&self, panel: u64) -> bool {
        self.readers.panels.get(&panel).is_some_and(|reader| {
            reader.arriving.is_none()
                && reader.landing.is_none()
                && reader
                    .reading
                    .as_ref()
                    .is_some_and(|reading| reading.shows_newest(self.lists.at_tail(panel)))
        })
    }

    /// Before a frame's receipt goes out: finds the timeline panels that
    /// came before the reader since the latest frame, and asks their
    /// accounts where their receipts stand, once their rows are here.
    pub(super) fn follow_readers(&mut self, active: bool, cx: &mut Context<'_, Self>) {
        self.readers.active = active;
        let focused = self.layout.focused_panel();
        let shown: Vec<(PanelId, usize, RoomKey)> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| match self.panel_kind(p) {
                PanelKind::Timeline(account, room) => Some((p, account, room)),
                _ => None,
            })
            .collect();
        self.readers
            .panels
            .retain(|raw, _| shown.iter().any(|(p, ..)| p.raw() == *raw));
        let mut asks = Vec::new();
        for (panel, account, room) in shown {
            let p = panel.raw();
            let front = self.on_screen(panel);
            let now_focused = active && front && panel == focused;
            let at_newest = self.shows_newest(p);
            let revision = self.lists.revision(p);
            let has_rows = self.has_rows(account, room);
            let reader = self.readers.of(p, (account, room));
            if reader.front && !front {
                reader.left_at_newest = at_newest;
                reader.placed = false;
                reader.landing = None;
            }
            let from_behind = front && !reader.front;
            if from_behind || (now_focused && !reader.focused) {
                reader.arriving = Some(from_behind || reader.arriving == Some(true));
            }
            reader.front = front;
            reader.focused = now_focused;
            let asked = match reader.asked {
                Asked::No => false,
                Asked::Waits(_) => true,
                Asked::Unanswered(then) => then == revision,
            };
            if reader.arriving.is_some() && has_rows && !asked {
                asks.push(p);
            }
        }
        for panel in asks {
            self.ask_reader(panel, Why::Arrives, cx);
        }
    }

    /// Asks the account of `panel` where its receipt stands or, once the
    /// room does not look for it any more, where the event it stood on is.
    fn ask_reader(&mut self, panel: u64, why: Why, cx: &mut Context<'_, Self>) {
        let revision = self.lists.revision(panel);
        let Some(reader) = self.readers.panels.get_mut(&panel) else {
            return;
        };
        let (number, room) = (reader.number, reader.room);
        let held = match (why, &reader.reading) {
            (Why::Looks(_), Some(reading)) if !reading.searching() => match reading.held() {
                Some(event) => Some(event),
                // There was no receipt, so nothing is to be found.
                None => return,
            },
            _ => None,
        };
        if matches!(why, Why::Arrives) {
            reader.asked = Asked::Waits(revision);
        }
        let (asked, answer) = match held {
            None => {
                let (done, answer) = receipt_reply();
                (
                    UnreadCommand::Receipt { room, done },
                    Answer::Receipt(answer),
                )
            }
            Some(event) => {
                let (done, answer) = place_reply();
                let asked = UnreadCommand::Place { room, event, done };
                (asked, Answer::Place(event, answer))
            }
        };
        let account = reader.account;
        // An actor that is gone drops the question, which answers it.
        if let Some(model) = self.accounts.get(account) {
            let _sent = model.handle.command(Command::Unread(asked));
        }
        cx.spawn(async move |this, cx| {
            let read = answer.read().await;
            let _heard = this.update(cx, |this, cx| {
                this.reader_answered(panel, number, why, read, cx);
            });
        })
        .detach();
    }

    /// The account said where its receipt stands: the core takes it up, and
    /// the panel does what it answers.
    fn reader_answered(
        &mut self,
        panel: u64,
        number: u64,
        why: Why,
        read: Option<(ReadUpTo, Option<RowKey>)>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((account, room)) = self
            .readers
            .panels
            .get(&panel)
            .filter(|reader| reader.number == number)
            .map(|reader| (reader.account, reader.room))
        else {
            return;
        };
        let rows = self.read_rows(account, room, cx);
        let revision = self.lists.revision(panel);
        let Some(reader) = self.readers.panels.get_mut(&panel) else {
            return;
        };
        // What the account knew of and the panel does not hold may be new,
        // so an answer that is ahead of the rows says nothing yet.
        let has = |key: RowKey| rows.iter().rev().any(|row| row.key == key.0);
        let here = read.is_some_and(|(_, newest)| newest.is_none_or(has));
        let read = read.map(|(read, _)| read);
        let next = match (why, read) {
            (Why::Arrives, Some(read)) if !rows.is_empty() && here => {
                reader.asked = Asked::No;
                let Some(from_behind) = reader.arriving.take() else {
                    return;
                };
                let entry = entry(Arrival {
                    new: reader.reading.is_none(),
                    from_behind,
                    at_newest: reader.left_at_newest,
                    placed: reader.placed,
                });
                match (entry, &mut reader.reading) {
                    (Entry::ReadsAgain, Some(reading)) => reading.read_again(&rows, read),
                    (Entry::ReadsAgain, None) => return,
                    (Entry::Opens { lands }, _) => {
                        let (reading, next) = Reading::opened(&rows, read, lands);
                        reader.reading = Some(reading);
                        next
                    }
                }
            }
            (Why::Arrives, _) => {
                // Rows that came while it was asked are asked about at once.
                let asked_at = match reader.asked {
                    Asked::Waits(then) => then,
                    Asked::No | Asked::Unanswered(_) => revision,
                };
                reader.asked = Asked::Unanswered(asked_at);
                if asked_at != revision {
                    cx.notify();
                }
                return;
            }
            (Why::Looks(page), read) => match (&mut reader.reading, read, page) {
                (Some(reading), Some(read), page) => reading.look(&rows, read, page),
                // The page has nobody to say what it brought, so the search
                // would wait for it for good.
                (Some(reading), None, Some(_)) => {
                    reading.acted();
                    Next::Nothing
                }
                (Some(_), None, None) | (None, ..) => return,
            },
        };
        self.reader_changed(panel, cx);
        match next {
            Next::Land(at) => {
                if let Some(list) = self.lists.list(panel) {
                    list.scroll_to(top_of(at));
                }
            }
            Next::Older => self.ask_older(account, room, cx),
            Next::Wait | Next::Nothing => {}
        }
    }

    /// What `panel`'s reader holds has changed: the line is drawn where it
    /// is now, whose rows are measured again, and the next layout asks what
    /// the buttons show.
    fn reader_changed(&mut self, panel: u64, cx: &mut Context<'_, Self>) {
        let Some(reader) = self.readers.panels.get_mut(&panel) else {
            return;
        };
        reader.changes += 1;
        let line = reader.reading.as_ref().and_then(Reading::line);
        let before = std::mem::replace(&mut reader.line, line);
        if before != line {
            let (account, room) = (reader.account, reader.room);
            let moved = [before, line];
            if let (Some(list), Some(rows)) = (
                self.lists.list(panel),
                self.accounts
                    .get(account)
                    .and_then(|m| m.timelines.get(&room)),
            ) {
                for (at, row) in rows.iter().enumerate() {
                    if moved.contains(&Some(row.key.0)) {
                        list.remeasure_items(at..at + 1);
                    }
                }
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The panels of (`account`, `room`) that still look for the row their
    /// line is to stand after.
    fn awaiting(&self, account: usize, room: RoomKey, cx: &gpui::App) -> Vec<u64> {
        let of_room = || {
            let readers = self.readers.panels.iter();
            readers.filter(|(_, r)| (r.account, r.room) == (account, room))
        };
        if of_room().next().is_none() {
            return Vec::new();
        }
        let rows = self.read_rows(account, room, cx);
        of_room()
            .filter(|(_, r)| r.reading.as_ref().is_some_and(|g| g.awaits_mark(&rows)))
            .map(|(panel, _)| *panel)
            .collect()
    }

    /// A page of older rows of (`account`, `room`) was answered, whoever
    /// asked for it.
    pub(super) fn reader_page(
        &mut self,
        account: usize,
        room: RoomKey,
        outcome: PageOutcome,
        cx: &mut Context<'_, Self>,
    ) {
        for panel in self.awaiting(account, room, cx) {
            self.ask_reader(panel, Why::Looks(Some(outcome)), cx);
        }
    }

    /// `ask` ends unsent, as a failure, which a reader that looks for where
    /// it stopped hears too (D520).
    pub(super) fn reader_unasked(&mut self, ask: &Ask, cx: &mut Context<'_, Self>) {
        if let Ask::Timeline { account, room, .. } = ask {
            self.reader_page(*account, *room, PageOutcome::Failed, cx);
        }
    }

    /// A batch changed the rows of (`account`, `room`).
    pub(super) fn reader_batch(
        &mut self,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        for panel in self.awaiting(account, room, cx) {
            self.ask_reader(panel, Why::Looks(None), cx);
        }
    }

    /// The reader of timeline `panel` scrolled, selected, sent or went to a
    /// message: its view has its place, and nothing moves it by itself.
    pub(super) fn reader_acted(&mut self, panel: u64, cx: &mut Context<'_, Self>) {
        let Some(PanelKind::Timeline(account, room)) =
            self.panel_numbered(panel).map(|p| self.panel_kind(p))
        else {
            return;
        };
        let reader = self.readers.of(panel, (account, room));
        reader.placed = true;
        reader.landing = None;
        if let Some(reading) = &mut reader.reading
            && reading.searching()
        {
            reading.acted();
            self.reader_changed(panel, cx);
        }
    }

    /// The timelines of (`account`, `room`) were opened for a message that
    /// is still looked for: they go there and not to the first new one, and
    /// send no receipt until they have or [`Self::message_lost`] says that
    /// they will not.
    pub(super) fn seek_message(&mut self, account: usize, room: RoomKey) {
        for panel in self.panels_of(account, room) {
            let reader = self.readers.of(panel, (account, room));
            let before = Sought {
                new: reader.reading.is_none(),
                from_behind: !reader.front,
                placed: reader.placed,
            };
            reader.landing.get_or_insert(before);
            reader.placed = true;
        }
    }

    /// The message [`Self::seek_message`] spoke of will not be gone to: the
    /// timelines that still wait for it come before the reader as if they
    /// had been opened for none.
    pub(super) fn message_lost(
        &mut self,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        for reader in self.readers.panels.values_mut() {
            if (reader.account, reader.room) != (account, room) {
                continue;
            }
            let Some(before) = reader.landing.take() else {
                continue;
            };
            reader.placed = before.placed;
            if before.new {
                reader.reading = None;
            }
            reader.arriving = Some(before.from_behind || reader.arriving == Some(true));
        }
        cx.notify();
    }

    /// After a frame: tells the core which rows of `panel` its list drew on
    /// screen, in an active window, and asks what the buttons show now.
    pub(super) fn note_drawn(
        &mut self,
        panel: u64,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        if self
            .lists
            .list(panel)
            .is_some_and(gpui::ListState::is_scrollbar_dragging)
        {
            self.reader_acted(panel, cx);
        }
        let Some(OnScreen::Drawn(Some(screen))) = self.lists.on_screen(panel) else {
            return;
        };
        let Some(reader) = self.readers.panels.get(&panel) else {
            return;
        };
        let now = Noted {
            revision: self.lists.revision(panel),
            screen,
            active: self.readers.active,
            changes: reader.changes,
        };
        let mut changed = false;
        if reader.noted != Some(now) {
            let rows = self.read_rows(account, room, cx);
            if let Some(reader) = self.readers.panels.get_mut(&panel) {
                reader.noted = Some(now);
                if let Some(reading) = &mut reader.reading {
                    if now.active {
                        reading.drawn(&rows, screen);
                    }
                    let buttons = reading.buttons(&rows, screen);
                    changed = std::mem::replace(&mut reader.buttons, buttons) != buttons;
                }
            }
        }
        // The receipt reads this before the next layout.
        let at_newest = self.shows_newest(panel);
        if let Some(reader) = self.readers.panels.get_mut(&panel) {
            changed |= std::mem::replace(&mut reader.at_newest, at_newest) != at_newest;
        }
        if changed {
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// Selects `key` in timeline `panel`, as a jump there from row `from`,
    /// or from no row, which can be gone back. `by` says what made the jump.
    /// Says whether the row is there.
    pub(super) fn jump_to_row(
        &mut self,
        panel: PanelId,
        key: RowKey,
        from: Option<u64>,
        by: AskedBy,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return false;
        };
        let p = panel.raw();
        let rows = self.read_rows(account, room, cx);
        let screen = self.screen(p);
        if !self.select_key(panel, key, by, cx) {
            return false;
        }
        self.readers.point_out(p, true);
        if let Some(reading) = self.reading(p) {
            reading.jumped(&rows, screen, from, key.0);
            self.reader_changed(p, cx);
        }
        true
    }

    fn reading(&mut self, panel: u64) -> Option<&mut Reading> {
        self.readers.panels.get_mut(&panel)?.reading.as_mut()
    }

    /// Goes back to the message the latest jump in the focused timeline was
    /// made from, where the core says it leads back. Says whether it did.
    pub(super) fn back_to_message(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let panel = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return false;
        };
        let p = panel.raw();
        let rows = self.read_rows(account, room, cx);
        let screen = self.screen(p);
        let Some(reading) = self.reading(p) else {
            return false;
        };
        let Some((at, row)) = reading
            .back(&rows, screen)
            .and_then(|at| Some((at, rows.get(at)?)))
        else {
            return false;
        };
        self.status = None;
        if self.select_key(panel, RowKey(row.key), AskedBy::Press, cx) {
            self.readers.point_out(p, true);
        } else if let Some(list) = self.lists.list(p) {
            list.pause_following_tail();
            reveal_row(list, at);
        }
        self.reader_changed(p, cx);
        true
    }

    /// `timeline::GoToNextMention`: selects the next message that mentions
    /// the user and has not been on screen.
    pub(super) fn go_to_next_mention(&mut self, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return;
        };
        let rows = self.read_rows(account, room, cx);
        let screen = self.screen(panel.raw());
        let to = self
            .reading(panel.raw())
            .and_then(|reading| reading.next_mention(&rows, screen))
            .and_then(|at| rows.get(at));
        self.status = match to {
            None => Some("No unread mentions".into()),
            Some(row) if self.select_key(panel, RowKey(row.key), AskedBy::Press, cx) => {
                self.readers.point_out(panel.raw(), true);
                None
            }
            Some(_) => Some(GONE.into()),
        };
        cx.notify();
    }

    /// A message was sent from timeline `panel`: the view goes to the end,
    /// where the message appears, unless something new is below that was not
    /// on screen (D521).
    pub(super) fn sent_from(&mut self, panel: u64, cx: &mut Context<'_, Self>) {
        let Some(PanelKind::Timeline(account, room)) =
            self.panel_numbered(panel).map(|p| self.panel_kind(p))
        else {
            return;
        };
        let rows = self.read_rows(account, room, cx);
        let screen = self.screen(panel);
        self.reader_acted(panel, cx);
        self.readers.point_out(panel, false);
        let stays = self
            .reading(panel)
            .is_none_or(|reading| reading.stays_on_send(&rows, screen));
        if !stays && let Some(list) = self.lists.list(panel) {
            list.set_follow_mode(FollowMode::Tail);
        }
        cx.notify();
    }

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
            if self.jump_to_row(panel, RowKey(row.key), None, AskedBy::Press, cx) {
                self.status = None;
                if let Some(list) = self.lists.list(p) {
                    list.scroll_to(top_of(at));
                }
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

    /// The reader of `panel` went to the first new message.
    fn went_to_first(&mut self, panel: u64, cx: &mut Context<'_, Self>) {
        if let Some(reading) = self.reading(panel) {
            reading.went_to_first();
            self.reader_changed(panel, cx);
        }
    }

    /// `timeline::MarkRead`: marks the focused room read up to now (D431).
    /// The view stays where it is and is looked for no mark any more; the
    /// line stays too, as after reading.
    pub(super) fn mark_focused_read(&mut self, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return;
        };
        if self.inbox.is_marking((account, room)) {
            self.status = Some("Refused: the room is being marked read".into());
            cx.notify();
            return;
        }
        // Also where its receipt has not been asked about yet, the view
        // stays.
        self.reader_acted(panel.raw(), cx);
        self.status = None;
        if let Some(marking) = self.mark_rooms(account, vec![room], None, cx) {
            cx.spawn(async move |this, cx| {
                if marking.await > 0 {
                    return;
                }
                let _told = this.update(cx, |ws, cx| {
                    ws.status = Some("The room is marked read".into());
                    for panel in ws.panels_of(account, room) {
                        ws.went_to_first(panel, cx);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// `timeline::GoToReplied`: goes to the message that `row` of the
    /// focused timeline, or else the selected one, replies to. One the
    /// timeline has not loaded opens in an event panel (D68).
    pub(super) fn go_to_replied(
        &mut self,
        row: Option<u64>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return;
        };
        let selected = self.timeline_ui.get(&panel.raw()).and_then(|u| u.selected);
        let Some(row) = row.map(RowKey).or(selected) else {
            self.status = Some("Refused: no message selected".into());
            cx.notify();
            return;
        };
        let (done, answer) = place_reply();
        let asked = Command::Links(LinkCommand::Replied { room, row, done });
        let from = Some(row);
        self.go_where(panel, (account, room), from, (asked, answer), window, cx);
    }

    /// Asks the account of timeline `panel` where a message is, and goes
    /// there: to what the reply `from` answers or, without one, to the last
    /// message that was read.
    fn go_where(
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
            self.status = Some(STOPPED.into());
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
                        if !this.jump_to_row(panel, row, from.map(|k| k.0), AskedBy::Later, cx) {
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
                    Err(_gone) => this.status = Some(STOPPED.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The line over the first new message.
    pub(super) fn render_new_line(&self, panel: u64) -> AnyElement {
        let t = &self.tokens;
        let rule = || div().flex_1().h(px(1.)).bg(t.accent);
        div()
            .id(SharedString::from(format!("new-messages-{panel}")))
            .role(Role::Status)
            .aria_label(NEW_MESSAGES)
            .debug_selector(|| format!("new-messages-{panel}"))
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .px(scaled(14.))
            .py(scaled(5.))
            .text_size(scaled(11.))
            .text_color(t.accent)
            .child(rule())
            .child(NEW_MESSAGES)
            .child(rule())
            .into_any_element()
    }

    /// What lies over panel `p`'s messages (D265, D521): at the lower edge
    /// the ways back, to the next mention and to the newest message, each
    /// for as long as it leads somewhere; at the upper edge the way to a
    /// first new message the room did not open at, or that it is looked for.
    pub(super) fn reader_buttons(&self, p: u64) -> Vec<AnyElement> {
        let Some(list) = self.lists.list(p) else {
            return Vec::new();
        };
        let reader = self.readers.panels.get(&p);
        let reading = reader.and_then(|reader| reader.reading.as_ref());
        let shown = match (reader, reading) {
            (Some(reader), Some(_)) => reader.buttons,
            // Until the account has said where its receipt stands: by the
            // list, which says nothing before its first layout.
            _ => Buttons {
                newest: !list.is_following_tail() && list.is_scrolled_to_end() == Some(false),
                ..NO_BUTTONS
            },
        };
        let mut below = Vec::new();
        if shown.back {
            let label = "Back to where you were";
            let back = super::actions::JumpBack;
            below.push(self.over_button(p, "go_back", Icon::Reset, label.into(), 0, back));
        }
        if shown.mentions > 0 {
            let label = format!("Next mention, {} unread", shown.mentions);
            let next = accounts::GoToNextMention;
            let count = shown.mentions;
            below.push(self.over_button(p, "next_mention", Icon::Mention, label, count, next));
        }
        if shown.newest {
            let label = match shown.new {
                0 => "Newest message".to_owned(),
                new => format!("Newest message, {new} new"),
            };
            let newest = accounts::SelectNewestRow;
            below.push(self.over_button(p, "newest", Icon::Newest, label, shown.new, newest));
        }
        let mut above = Vec::new();
        if reading.is_some_and(Reading::searching) {
            let t = &self.tokens;
            above.push(
                self.over_messages()
                    .id(SharedString::from(format!("looking-{p}")))
                    .role(Role::Status)
                    .aria_label(LOOKING)
                    .px(scaled(12.))
                    .py(scaled(4.))
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child(LOOKING)
                    .into_any_element(),
            );
        } else if shown.first {
            let first = accounts::GoToUnread;
            let towards = if self.line_below(p) {
                Icon::Newest
            } else {
                Icon::Unread
            };
            above.push(self.worded_button(p, "first_unread", towards, FIRST_UNREAD, first));
            // At the newest message the room is read, or is as soon as its
            // panel has the focus, which the press of a button gives it.
            if shown.newest {
                let read = accounts::MarkRead;
                above.push(self.worded_button(p, "mark_read", Icon::Check, "Mark as read", read));
            }
        }
        let bar = |buttons: Vec<AnyElement>| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .flex()
                .flex_row()
                .justify_center()
                .gap(scaled(8.))
                .children(buttons)
        };
        // In the middle, clear of the messages' own buttons and readers,
        // which stand at the right.
        let mut bars = Vec::new();
        if !below.is_empty() {
            bars.push(bar(below).bottom(scaled(10.)).into_any_element());
        }
        if !above.is_empty() {
            bars.push(bar(above).top(scaled(8.)).into_any_element());
        }
        bars
    }

    /// Whether the line stands below what panel `p` shows, for the arrow
    /// that points to it. One that is not loaded is above.
    pub(super) fn line_below(&self, p: u64) -> bool {
        let Some(reader) = self.readers.panels.get(&p) else {
            return false;
        };
        let rows = self
            .accounts
            .get(reader.account)
            .and_then(|m| m.timelines.get(&reader.room));
        let at = rows.and_then(|rows| rows.iter().position(|row| Some(row.key.0) == reader.line));
        let screen = self.screen(p);
        screen.first < screen.end && at.is_some_and(|at| at >= screen.end)
    }

    /// The ground of what lies over the messages.
    fn over_messages(&self) -> gpui::Div {
        let t = &self.tokens;
        div()
            .relative()
            .occlude()
            .rounded_full()
            .border_1()
            .border_color(t.divider)
            .bg(t.overlay)
            .shadow_sm()
            .child(crate::paint::overlay_mark())
    }

    /// One button over panel `p`'s messages, with `count` beside its icon
    /// where that is not 0.
    fn over_button(
        &self,
        p: u64,
        name: &str,
        which: Icon,
        label: String,
        count: usize,
        action: impl gpui::Action,
    ) -> AnyElement {
        let words = (count > 0).then(|| count.to_string().into());
        self.button_with(p, name, which, label, words, action)
    }

    /// One button over panel `p`'s messages that shows its label.
    fn worded_button(
        &self,
        p: u64,
        name: &str,
        which: Icon,
        label: &'static str,
        action: impl gpui::Action,
    ) -> AnyElement {
        self.button_with(p, name, which, label.into(), Some(label.into()), action)
    }

    fn button_with(
        &self,
        p: u64,
        name: &str,
        which: Icon,
        label: String,
        words: Option<SharedString>,
        action: impl gpui::Action,
    ) -> AnyElement {
        let t = &self.tokens;
        let button = self
            .icon_button(
                format!("kyubi.panel.timeline.{p}.{name}"),
                which,
                label,
                false,
                // Bringing the panel forward gives its messages the keys, so
                // the panel that has them already is left alone.
                Some(p).filter(|p| self.layout.focused_panel().raw() != *p),
                Box::new(action),
            )
            .rounded_full();
        let button = if let Some(words) = words {
            button
                .w_auto()
                .px(scaled(8.))
                .gap(scaled(5.))
                .child(div().text_size(scaled(12.)).text_color(t.text).child(words))
        } else {
            button
        };
        self.over_messages()
            // Whoever is writing here goes on writing.
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                window.prevent_default();
            })
            .p(scaled(2.))
            .child(button)
            .into_any_element()
    }
}

/// The view's place with row `at` at its top.
fn top_of(at: usize) -> ListOffset {
    ListOffset {
        item_ix: at,
        offset_in_item: px(0.),
    }
}

#[cfg(test)]
impl ReadersUi {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("ReadersUi.panels", self.panels.keys().copied().collect())]
    }
}
