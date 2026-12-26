// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Forwarding a message to another room (D252;
//! [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#forwarding-a-message)).
//!
//! `timeline::Forward` asks for a room of any account in the palette
//! (`Listing::Forward`), opens it, and puts the message there for the user
//! to send: a text into the composer, a file into the attachment review.
//! Nothing is sent by this, and nothing in what is put there names the room
//! or the sender it came from.
//!
//! The list also ticks rooms, for a message that goes to several (D235). It
//! is then sent as any message to several rooms is (`broadcast.rs`), from
//! where it stands: a text at once, a file once it was reviewed in the
//! first of the rooms.
//!
//! What of a message is forwarded, and whether the chosen panel can take it,
//! is the core's to say (`forwarded_as` and `place_forward`, ME-11 and
//! ME-12); so is which text a draft of it is (`edit_source.rs`, ME-4) and
//! whether that text would be read as a command (`split_draft`, SL-1). Which
//! text depends on whether the chosen room's composer reads Markdown, so a
//! text waits until that room's settings are read, which a room that was
//! not open yet asks for when it opens. The row is read when the room is
//! chosen, not when it was asked for, so that a message deleted meanwhile
//! is not forwarded. A file is fetched by the account it is shown to, and
//! sent by the account of the chosen room.

use gpui::{Context, SharedString, Task, Window};
use kyubi_core::composer::{Draft, split_draft};
use kyubi_core::message_edit::{Forwarded, Placed, forwarded_as, place_forward};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::downloads::{NotFetched, ReceivedFile};
use kyubi_matrix::account::mentions::{DraftText, ReadAs};
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowPool, TimelineRow, may_hold_spoiler};
use tokio::sync::oneshot;

use super::Workspace;
use super::broadcast::ForwardRoom;
use super::focused_row::{MessagePanel, PanelRow};
use super::media::file_of;
use super::send_as::PendingSend;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::switcher::{Destination, How};
use crate::edit_source::{hides_behind, nameless_draft, unnamed_draft};

/// The action that forwards.
pub mod actions {
    gpui::actions!(
        timeline,
        [
            /// Put the selected message into another room's composer, or its
            /// file into the attachment review there, to be sent by the user.
            Forward,
        ]
    );
    gpui::actions!(
        forward,
        [
            /// Tick or untick the selected room, for a message that goes to
            /// several, and select the next.
            Tick,
            /// Tick or untick the selected room, and select the one before.
            TickBack,
            /// Untick every room.
            Clear,
            /// Send the message to the ticked rooms, or review its file
            /// first.
            Send,
        ]
    );
}

/// Said where the message shows nothing that can be forwarded.
const NOTHING: &str = "Refused: this message cannot be forwarded";

/// Said where no draft gives the message without showing what it hides.
const HIDES: &str = "Refused: this message hides text in a way that would show in the other room";

/// Said where the text hides something and the draft it would go behind
/// undoes that.
const HIDES_BEHIND: &str = "Refused: behind the draft in that room, this message would show the \
                            text it hides. Send or clear the draft, then forward again";

/// Said where the message went while a room was being chosen.
const GONE: &str = "Refused: the message to forward is gone";

/// Said where the message was edited while the user was asked about it.
const CHANGED: &str =
    "Refused: the message was changed meanwhile. Look at it, then forward it again";

/// A file being fetched, to be put into another room's review.
struct Fetching {
    /// The index of the account that fetches it.
    from: usize,
    /// The rooms it goes to; none for its review's own.
    rooms: Vec<ForwardRoom>,
    _task: Task<()>,
}

/// A text that waits for the settings of the room it goes to.
struct Waiting {
    /// The index of the account the message is from.
    from: usize,
    account: usize,
    room: RoomKey,
    /// Tells the task that they are there; none once it was told.
    read: Option<oneshot::Sender<()>>,
    _task: Task<()>,
}

/// The window's forward.
#[derive(Default)]
pub(super) struct ForwardUi {
    /// The message a room is being asked for.
    picked: Option<PanelRow>,
    /// The file on its way. A second one takes its place.
    fetching: Option<Fetching>,
    /// The text on its way. A second one takes its place.
    waiting: Option<Waiting>,
}

impl ForwardUi {
    /// Whether a file is being fetched, and whether a text waits.
    #[cfg(test)]
    pub(super) fn on_its_way(&self) -> (bool, bool) {
        (self.fetching.is_some(), self.waiting.is_some())
    }

    /// Forgets the message a room was being asked for.
    pub(super) fn unpick(&mut self) {
        self.picked = None;
    }

    /// Gives up the file a removed account was fetching, and the text that
    /// was going to a room of it or came from one.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.waiting
            .take_if(|waiting| waiting.account == account || waiting.from == account);
        self.fetching.take_if(|fetching| fetching.from == account);
        if let Some(fetching) = &mut self.fetching {
            fetching.rooms.retain(|room| room.account != account);
            if fetching.rooms.len() < 2 {
                fetching.rooms.clear();
            }
        }
    }
}

/// What of `row`'s message is forwarded (ME-11). A row of the account's own
/// without a source says nothing of a file, so its text may be a file's
/// name.
fn forwarded(row: &TimelineRow) -> Forwarded {
    let pooled = matches!(row.pool, Some(RowPool::Shown { .. }));
    let known = pooled || row.source.is_some();
    let file = file_of(row);
    forwarded_as(
        known && matches!(row.content, RowContent::Message { .. }),
        file.is_some(),
        file.is_some_and(|file| file.captioned),
        pooled,
    )
}

/// Whether `row`'s message may hide something its row does not show.
fn hides(row: &TimelineRow) -> bool {
    let html = row.rich_html();
    html.is_some_and(|html| may_hold_spoiler(html))
}

/// Whether `row`'s message can be forwarded.
pub(super) fn forwardable(row: &TimelineRow) -> bool {
    matches!(forwarded(row), Forwarded::File { .. } | Forwarded::Text)
}

/// Why a message is not forwarded. The status line is read by scripts and
/// screen readers too, so it names no account: the row's badge does.
fn refusal(what: Forwarded) -> Option<&'static str> {
    match what {
        Forwarded::File { .. } | Forwarded::Text => None,
        Forwarded::Elsewhere => Some(
            "Refused: another of your accounts read this message for this one, as its badge \
             says. Forward it from that account's panel of the room",
        ),
        Forwarded::Nothing => Some(NOTHING),
    }
}

/// The draft that gives `row`'s text again, with nothing in it a mention, in a composer that reads
/// Markdown or not; `None` where it would show what the message hides
/// (ME-4).
fn draft_of(row: &TimelineRow, markdown: bool) -> Option<String> {
    let RowContent::Message { body, .. } = &row.content else {
        return None;
    };
    let html = row.rich_html();
    unnamed_draft(body, html.map(|html| &**html), hides(row), markdown)
}

/// The composer's text once `text` is put behind `draft`. A text that begins
/// the draft is escaped where the composer would take it for a command
/// (SL-2).
pub(super) fn behind(draft: &str, text: &str) -> String {
    if !draft.trim().is_empty() {
        return format!("{}\n\n{text}", draft.trim_end());
    }
    if matches!(split_draft(text.as_bytes()), Draft::Message) {
        text.to_owned()
    } else {
        format!("/{text}")
    }
}

/// `row`'s text as it goes to several rooms: one that has no formatting as
/// it is, and any other as the Markdown that gives it again, whatever a
/// room's own `composer.markdown` says of what is typed there (D235). Whom
/// it mentions is only a name (D410). `None` where it would show what the
/// message hides.
fn text_for_several(row: &TimelineRow) -> Option<DraftText> {
    let RowContent::Message { body, .. } = &row.content else {
        return None;
    };
    let html = row.rich_html().map(|html| &**html);
    let (text, read_as) = if html.is_none() && !hides(row) {
        (body.clone(), ReadAs::Typed)
    } else {
        (nameless_draft(body, html, hides(row))?, ReadAs::Markdown)
    };
    Some(DraftText {
        read_as,
        ..DraftText::from(text)
    })
}

/// The list's room, where it can be ticked or says why not.
pub(crate) struct Tick {
    pub(crate) ticked: bool,
    pub(crate) barred: Option<&'static str>,
}

impl Tick {
    /// What the room's row says of it to a screen reader.
    pub(crate) fn text(&self) -> Option<SharedString> {
        match (self.ticked, self.barred) {
            (true, None) => Some("ticked".into()),
            (true, Some(why)) => Some(format!("ticked, {why}").into()),
            (false, why) => why.map(Into::into),
        }
    }
}

impl Workspace {
    /// Whether the selected message can be forwarded.
    pub(super) fn offers_forward(&self) -> bool {
        self.message_row(None, None)
            .ok()
            .and_then(|found| self.row_at(found))
            .is_some_and(forwardable)
    }

    /// `timeline::Forward`: asks which room the selected message goes to.
    pub(super) fn forward_selected(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let found = match self.message_row(None, None) {
            Ok(found) => found,
            Err(why) => return self.say(why, cx),
        };
        self.choose_rooms(found, Vec::new(), window, cx);
    }

    /// Asks which rooms the message `found` goes to, with `ticked` ticked.
    pub(super) fn choose_rooms(
        &mut self,
        found: PanelRow,
        ticked: Vec<(usize, RoomKey)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Rows may have come before it since it was picked.
        let Some((found, row)) = self.picked_row(Some(found)) else {
            return self.say(GONE, cx);
        };
        let what = forwarded(&row);
        if let Some(why) = refusal(what) {
            return self.say(why, cx);
        }
        self.status = None;
        self.open_palette_with(None, crate::palette::Listing::Forward, window, cx);
        self.forwards.picked = Some(found);
        if let Some(panel) = self.panel_numbered(found.at.panel)
            && self.sends_to_rooms(found.at.account, found.at.room)
        {
            self.list_rooms(panel, found.at.account, ticked, window, cx);
        }
    }

    /// The message a room is being asked for, as it is now. Its panel may
    /// show another room by now, and the row stand in another place or be
    /// gone.
    fn picked_row(&self, picked: Option<PanelRow>) -> Option<(PanelRow, TimelineRow)> {
        let picked = picked?;
        let now = self
            .message_row(Some(picked.at.panel), Some(picked.row.0))
            .ok()?;
        let row = self.row_at(now).filter(|_| now.at == picked.at)?;
        Some((now, row.clone()))
    }

    /// How many rooms are ticked in the list; none where it ticks none.
    pub(crate) fn forward_ticks(&self) -> Option<usize> {
        self.listed_rooms().map(super::broadcast::Flow::ticks)
    }

    /// Whether the place `to` is ticked in the list, where it ticks rooms.
    pub(crate) fn forward_tick(&self, to: Destination) -> Option<Tick> {
        let (flow, Destination::Room(account, room)) = (self.listed_rooms()?, to) else {
            return None;
        };
        let (ticked, barred) = self.ticked_in(flow, account, room);
        Some(Tick { ticked, barred })
    }

    /// Ticks or unticks the place `to` in the list.
    pub(crate) fn tick_forward(&mut self, to: Destination, cx: &mut Context<'_, Self>) {
        if let Destination::Room(account, room) = to {
            self.tick_in_list(account, room, cx);
        }
    }

    /// Why the text `text` of the message `picked` is not sent any more, if
    /// the message was deleted or changed since.
    pub(super) fn no_longer_says(
        &self,
        picked: PanelRow,
        text: &DraftText,
    ) -> Option<&'static str> {
        match self.picked_row(Some(picked)) {
            None => Some(GONE),
            Some((_, row)) if refusal(forwarded(&row)).is_some() => Some(GONE),
            Some((_, row)) => (text_for_several(&row).as_ref() != Some(text)).then_some(CHANGED),
        }
    }

    /// `forward::Send`: the message goes to the ticked rooms. A file is
    /// reviewed first, in the first of them.
    pub(crate) fn forward_to_ticked(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(rooms) = self.ticked_rooms(cx) else {
            return;
        };
        // Where a file is reviewed: a room that can still receive it.
        let receives = |room: &&ForwardRoom| {
            let tick = self.forward_tick(Destination::Room(room.account, room.room));
            tick.is_some_and(|tick| tick.barred.is_none())
        };
        let first = rooms.iter().find(receives).or(rooms.first());
        let first = first.map(|room| (room.account, room.room));
        let picked = self.picked_row(self.forwards.picked);
        self.close_palette(window, cx);
        self.status = None;
        let Some((found, row)) = picked else {
            return self.say(GONE, cx);
        };
        let what = forwarded(&row);
        if let Some(why) = refusal(what) {
            return self.say(why, cx);
        }
        if what != Forwarded::Text {
            let Some(first) = first else {
                return;
            };
            // One room's review sends to that room by itself.
            let rooms = if rooms.len() > 1 { rooms } else { Vec::new() };
            let here = How::Here;
            return self.put_into((found.at, &row), first, here, rooms, window, cx);
        }
        let Some(text) = text_for_several(&row) else {
            return self.say(HIDES, cx);
        };
        if text.text.trim().is_empty() {
            return self.say(NOTHING, cx);
        }
        if let Some(panel) = self.panel_numbered(found.at.panel) {
            let targets = rooms.iter().map(|room| room.target).collect();
            self.forward_text(panel, found, text, targets, window, cx);
        }
    }

    /// What the message being forwarded is, in one line, and whether it is
    /// a file. What it hides stays hidden.
    pub(super) fn forwarding(&self) -> Option<(String, bool)> {
        let (_, row) = self.picked_row(self.forwards.picked)?;
        let file = file_of(&row);
        let RowContent::Message { body, .. } = &row.content else {
            return None;
        };
        let text = if hides(&row) {
            "[Spoiler]"
        } else {
            let mut lines = body.lines();
            lines
                .find(|line| !line.trim().is_empty())
                .unwrap_or_default()
        };
        Some((text.to_owned(), file.is_some()))
    }

    /// Forwards the message a room was asked for to the room `to`, which is
    /// opened as `how` says.
    pub(crate) fn forward_to(
        &mut self,
        to: Destination,
        how: How,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let picked = self.forwards.picked.take();
        self.close_palette(window, cx);
        self.status = None;
        let Destination::Room(account, room) = to else {
            return;
        };
        let Some((found, row)) = self.picked_row(picked) else {
            return self.say(GONE, cx);
        };
        let what = forwarded(&row);
        if let Some(why) = refusal(what) {
            return self.say(why, cx);
        }
        // One room, which nothing is sent to before its composer or its
        // review sends it.
        let to = (account, room);
        self.put_into((found.at, &row), to, how, Vec::new(), window, cx);
    }

    /// Opens the room `to`, and puts `row` of `from` there: a text into its
    /// composer, and a file into its review, which sends it to `rooms` where
    /// there are any.
    fn put_into(
        &mut self,
        (from, row): (MessagePanel, &TimelineRow),
        (account, room): (usize, RoomKey),
        how: How,
        rooms: Vec<ForwardRoom>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let what = forwarded(row);
        // A caption is sent as it stands, whatever the room's composer reads.
        let caption = if what == (Forwarded::File { caption: true }) {
            let Some(caption) = draft_of(row, false) else {
                return self.say(HIDES, cx);
            };
            Some(caption)
        } else {
            None
        };
        self.go_to(Destination::Room(account, room), how, window, cx);
        let Some(at) = self
            .message_panel(self.layout.focused_panel())
            .filter(|at| self.takes_forward(*at) && (at.account, at.room) == (account, room))
        else {
            if self.status.is_none() {
                self.say("Refused: that room did not open", cx);
            }
            return;
        };
        if self.only_reads(at, cx) {
            return;
        }
        match self.place(what, at) {
            Placed::Draft if self.may_place(account, room) => {
                self.place_text(at, row, window, cx);
            }
            Placed::Draft => self.wait_to_forward(from.account, at, row.clone(), window, cx),
            Placed::Review => {
                self.fetch_to_forward((from, row), at, caption, rooms, window, cx);
            }
            refused => self.say_not_placed(refused, cx),
        }
    }

    /// Keeps the text of `row`, a message of account `from`, until the settings of the room `at` shows are read.
    fn wait_to_forward(
        &mut self,
        from: usize,
        at: MessagePanel,
        row: TimelineRow,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (read, settled) = oneshot::channel();
        let task = cx.spawn_in(window, async move |this, cx| {
            if settled.await.is_err() {
                return;
            }
            let _closed = this.in_place(cx, |this, window, cx| {
                // The task this runs in: it is over when this returns.
                let _done = this.forwards.waiting.take();
                this.status = None;
                if !this.still_at(at) {
                    let text = "The message was not forwarded: its room is no longer open";
                    return this.say(StatusLine::failed(text), cx);
                }
                if this.only_reads(at, cx) {
                    return;
                }
                match this.place(Forwarded::Text, at) {
                    Placed::Draft => this.place_text(at, &row, window, cx),
                    refused => this.say_not_placed(refused, cx),
                }
            });
        });
        self.forwards.waiting = Some(Waiting {
            from,
            account: at.account,
            room: at.room,
            read: Some(read),
            _task: task,
        });
        self.say(
            "Reading the room's settings before the message goes there",
            cx,
        );
    }

    /// Lets a text that waits for the settings of a room of account
    /// `account` go on, once they are read.
    pub(super) fn settle_forward(&mut self, account: usize) {
        if let Some(waiting) = &mut self.forwards.waiting
            && waiting.account == account
            && self.features.knows_room_settings(account, waiting.room)
            && self.drafts.answered(account)
            && let Some(read) = waiting.read.take()
        {
            let _heard = read.send(());
        }
    }

    /// Whether a text can go behind the draft of `room` now: the room's
    /// settings are read, and so is the draft the account's store has for it
    /// (D412), which the text would take the place of.
    pub(super) fn may_place(&self, account: usize, room: RoomKey) -> bool {
        self.features.knows_room_settings(account, room) && self.drafts.answered(account)
    }

    /// Whether the panel of `at` still shows the same.
    pub(super) fn still_at(&self, at: MessagePanel) -> bool {
        let panel = self.panel_numbered(at.panel);
        panel.and_then(|panel| self.message_panel(panel)) == Some(at)
    }

    /// Says that the account only reads the room of `at`, if so (D350): there
    /// is no composer to put a forward into.
    fn only_reads(&mut self, at: MessagePanel, cx: &mut Context<'_, Self>) -> bool {
        self.panel_numbered(at.panel)
            .is_some_and(|panel| self.refuse_read_only(panel, cx))
    }

    /// Whether `at` is a room's timeline, which has the composer and the
    /// review a forward goes to.
    fn takes_forward(&self, at: MessagePanel) -> bool {
        self.composers.contains_key(&at.panel)
    }

    /// Whether the panel `at` can take `what` now (ME-12).
    pub(super) fn place(&self, what: Forwarded, at: MessagePanel) -> Placed {
        // What waits for an answer besides a text leaves the composer alone.
        // The room's draft is every panel's (D412), and so is its send.
        let asks = self
            .timeline_ui
            .get(&at.panel)
            .is_some_and(|ui| matches!(ui.send_confirm, Some(PendingSend::Text { .. })));
        let waits = asks
            || self
                .panel_numbered(at.panel)
                .and_then(|panel| self.messages_at(panel))
                .is_some_and(|at| self.sending_at(at) || self.asks_elsewhere(at).is_some());
        let reviewing = self.review_dialogs.dialogs.contains_key(&at.panel);
        place_forward(what, self.is_editing(at.panel), waits, reviewing)
    }

    /// Says why a forward was not put into the chosen room's panel.
    fn say_not_placed(&mut self, why: Placed, cx: &mut Context<'_, Self>) {
        let text = match why {
            Placed::Editing => {
                "Refused: you are editing a message in that room. Finish the edit, then forward \
                 again"
            }
            Placed::Waits => {
                "Refused: a message in that room is still being sent. Forward again once it is"
            }
            Placed::Reviewing => {
                "Refused: another attachment is under review in that room. Send or drop it, then \
                 forward again"
            }
            Placed::Draft | Placed::Review | Placed::Nothing => NOTHING,
        };
        self.say(text, cx);
    }

    /// Puts `row`'s text into the composer of `at`, behind the draft there,
    /// unless that would show what the message hides.
    fn place_text(
        &mut self,
        at: MessagePanel,
        row: &TimelineRow,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(composer) = self.composers.get(&at.panel).cloned() else {
            return;
        };
        let markdown = self
            .features
            .composer_markdown(at.account, at.room, LookupFor::Room);
        let Some(text) = draft_of(row, markdown) else {
            return self.say(HIDES, cx);
        };
        // A panel opened just now shows the room's draft first.
        self.mirror_drafts(window, cx);
        let before = self.draft_in(&composer, at.account, cx);
        let mut draft = DraftText::from(behind(&before.text, &text).as_str());
        let kept = before.text.trim_end().len();
        let mentions = before.mentions.iter();
        let mentions = mentions.filter(|mention| mention.range.end <= kept);
        draft.mentions = mentions.cloned().collect();
        if hides(row) && !hides_behind(&before, &text, &draft, markdown) {
            return self.say(HIDES_BEHIND, cx);
        }
        self.put_draft(&composer, at.account, &draft, window, cx);
        // A draft keeps the panel (D99).
        self.keep_preview(at.panel, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Has the account of `from` fetch `row`'s file, to be reviewed in `to`
    /// with `caption`, for `rooms` or, with none, for the review's own.
    fn fetch_to_forward(
        &mut self,
        (from, row): (MessagePanel, &TimelineRow),
        to: MessagePanel,
        caption: Option<String>,
        rooms: Vec<ForwardRoom>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(file) = file_of(row).map(|file| file.file) else {
            return self.say(NOTHING, cx);
        };
        let (done, answer) = oneshot::channel();
        let room = from.room;
        let asked = self
            .accounts
            .get(from.account)
            .filter(|model| !model.removed)
            .is_some_and(|model| {
                let fetch = Command::FetchFile { file, room, done };
                model.handle.command(fetch).is_ok()
            });
        if !asked {
            return self.say("Refused: the account is not connected", cx);
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _closed = this.in_place(cx, |this, window, cx| {
                this.fetched_to_forward(to, caption, answer, window, cx);
            });
        });
        self.forwards.fetching = Some(Fetching {
            from: from.account,
            rooms,
            _task: task,
        });
        // Another room must not take the panel's place before the file is
        // there.
        self.keep_preview(to.panel, cx);
        self.say("Fetching the file to forward", cx);
    }

    /// Opens the review of a fetched file in `to`, if that panel is still
    /// there and has no other review open.
    fn fetched_to_forward(
        &mut self,
        to: MessagePanel,
        caption: Option<String>,
        answer: Result<Result<ReceivedFile, NotFetched>, oneshot::error::RecvError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // The task this runs in: it is over when this returns.
        let done = self.forwards.fetching.take();
        let rooms = done.map_or_else(Vec::new, |fetched| fetched.rooms);
        let failed = |why: &dyn std::fmt::Display| {
            StatusLine::failed(format!("The file was not forwarded: {why}"))
        };
        let file = match answer {
            Ok(Ok(file)) => file,
            Ok(Err(why)) => return self.say(failed(&why), cx),
            Err(_stopped) => return self.say(failed(&"the account is not connected"), cx),
        };
        if !self.still_at(to) {
            return self.say(failed(&"its room is no longer open"), cx);
        }
        if self.only_reads(to, cx) {
            return;
        }
        let what = Forwarded::File {
            caption: caption.is_some(),
        };
        match self.place(what, to) {
            Placed::Review => {}
            refused => return self.say_not_placed(refused, cx),
        }
        let (bytes, name) = match file.into_parts() {
            Ok(parts) => parts,
            Err(why) => return self.say(failed(&why), cx),
        };
        self.open_review(to.panel, bytes, name, window, cx);
        let review = self.review_dialogs.dialogs.get_mut(&to.panel);
        if let Some(review) = review {
            review.rooms = rooms;
        }
        if let Some(caption) = caption
            && let Some(review) = self.review_dialogs.dialogs.get(&to.panel)
        {
            review.caption.clone().update(cx, |field, cx| {
                let end = caption.len();
                field.set_value(caption, window, cx);
                field.set_selected_range(end..end, cx);
            });
        }
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::behind;

    /// A text begins an empty draft, escaped where it would be a command,
    /// and follows one that is there after a blank line, as it is.
    #[test]
    fn a_text_goes_behind_the_draft() {
        assert_eq!(behind("", "hello"), "hello");
        assert_eq!(behind(" \n", "hello"), "hello");
        assert_eq!(behind("", "/shrug"), "//shrug");
        assert_eq!(behind("", "//x"), "///x");
        assert_eq!(behind("look:", "/shrug"), "look:\n\n/shrug");
        assert_eq!(behind("look:\n\n", "hello"), "look:\n\nhello");
    }
}
