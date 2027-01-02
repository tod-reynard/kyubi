// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One draft per room or thread, in every panel that shows it and across
//! restarts ([D412](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#the-composer)).
//!
//! The window keeps each context's draft: its text, its mentions and the
//! message it answers. Every frame looks at what the composers hold
//! ([`Workspace::absorb_drafts`]): what changed in one is the context's
//! draft now, and the others take it ([`Workspace::mirror_drafts`]). A
//! composer that holds an edit is left alone, and the draft that waits
//! behind the edit (`message_edit.rs`) takes its place in all of this.
//! What a stored draft does to one that was typed meanwhile, what is
//! written to the store and when, and what a changed draft does to another
//! composer is the core's (`kyubi_core::completion`, CM-10 to CM-12). The
//! account's actor seals and stores it (`kyubi_matrix::account::drafts`).

use std::collections::HashMap;
use std::time::Duration;

use gpui::{App, Context, Task, Window};
use kyubi_core::completion::{LoadStep, MirrorStep, StoreStep, load_step, mirror_step, store_step};
use kyubi_core::key_pool::ConfirmRead;
use kyubi_core::replied::{DraftStep, draft_step};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::drafts::{
    Answers, Draft, DraftCommand, DraftPlace, Drafts, FoundReply, StoredReply,
};
use kyubi_matrix::account::mentions::DraftText;
use kyubi_matrix::account::quotes::DraftQuote;
use kyubi_matrix::account::rows::{QuoteShown, RoomKey, RowKey};
use kyubi_matrix::account::send_as::Target;
use tokio::sync::oneshot;

use super::Workspace;
use super::messages_at::MessagesAt;
use super::quotes::refusal;

/// How long a draft rests before it is stored.
const REST: Duration = Duration::from_millis(500);

/// How long after a write that failed the draft is written again.
const RETRY: Duration = Duration::from_secs(5);

/// The message a composer's draft answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ReplyTo {
    pub(super) row: RowKey,
    /// Whether the user confirmed acting on it.
    pub(super) confirmed: bool,
    /// The context it was selected in.
    pub(super) target: Target,
    /// The bell's choice for this reply: whether it notifies the person it
    /// answers (D695).
    pub(super) notify: bool,
}

impl ReplyTo {
    /// A reply to row `row`, as choosing *Reply* makes it.
    #[cfg(test)]
    pub(super) const fn of(row: u64, target: Target) -> Self {
        Self {
            row: RowKey(row),
            confirmed: false,
            target,
            notify: true,
        }
    }
}

/// A room or a thread of an account's, by the account's index.
type Place = (usize, DraftPlace);

/// The context of `at`.
fn place_of(at: MessagesAt) -> Place {
    (at.account, at.place())
}

/// The message a context's draft answers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Reply {
    #[default]
    None,
    Row(ReplyTo),
    /// One that a stored draft answers and the timeline has not loaded, and
    /// the bell's choice.
    Waits(StoredReply, bool),
}

impl Reply {
    fn row(&self) -> Option<ReplyTo> {
        match self {
            Self::Row(reply) => Some(*reply),
            Self::None | Self::Waits(..) => None,
        }
    }

    /// Whether it notifies the person it answers, by the bell's choice.
    const fn notify(&mut self) -> Option<&mut bool> {
        match self {
            Self::None => None,
            Self::Row(reply) => Some(&mut reply.notify),
            Self::Waits(_, notify) => Some(notify),
        }
    }
}

/// A draft: what is typed, and what it answers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Written {
    text: DraftText,
    reply: Reply,
}

impl Written {
    fn is_empty(&self) -> bool {
        self.text.text.is_empty() && self.reply == Reply::None
    }
}

/// What the account's store holds for a context, as far as it is known.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Stored {
    Unknown,
    Is(Written),
}

/// A context's draft.
struct Kept {
    draft: Written,
    stored: Stored,
    /// Whether the draft was changed here, so that a stored one that is read
    /// after that is dropped.
    typed: bool,
    /// Writes the draft once it has rested.
    rest: Option<Task<()>>,
    /// The loaded rows the message it answers was last looked for in: how
    /// many, and the first and the last.
    looked: Option<(usize, RowKey, RowKey)>,
    /// What the account has found of a message that no row stands for
    /// (`Reply::Waits`, D692). Kept once a row does: a send may be out that
    /// names the message by this.
    quote: Option<DraftQuote>,
    /// Whether the user confirmed acting on it as `quote` shows it.
    confirmed: bool,
}

impl Kept {
    /// The message it answers is another, or none.
    fn answers_anew(&mut self) {
        self.looked = None;
        self.quote = None;
        self.confirmed = false;
    }
}

/// What a composer held when it was last looked at.
struct Seen {
    place: Place,
    text: DraftText,
    reply: Option<ReplyTo>,
    /// Whether it takes the context's draft once its composition ends.
    waits: bool,
}

/// Whether an account's stored drafts were read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    Asked,
    Read,
    Failed,
}

/// The window's drafts.
#[derive(Default)]
pub(super) struct DraftsUi {
    places: HashMap<Place, Kept>,
    /// By `PanelId`.
    seen: HashMap<u64, Seen>,
    /// By the account's index.
    reading: HashMap<usize, Reading>,
    /// The drafts sent and waiting for the actor's answer, with the row each
    /// answers. The draft stays until its message is queued, and no panel
    /// sends it a second time meanwhile.
    sending: HashMap<Place, Option<RowKey>>,
}

impl DraftsUi {
    /// The draft of `place` is sent, as an answer to `reply`.
    pub(super) fn begin_send(&mut self, account: usize, place: DraftPlace, reply: Option<ReplyTo>) {
        self.sending
            .insert((account, place), reply.map(|reply| reply.row));
    }

    /// The actor has answered for the draft of `place`: the row it was sent
    /// to answer.
    pub(super) fn end_send(&mut self, account: usize, place: DraftPlace) -> Option<RowKey> {
        self.sending.remove(&(account, place)).flatten()
    }

    /// Whether the draft of `place` is sent and not answered for yet.
    pub(super) fn sending(&self, account: usize, place: DraftPlace) -> bool {
        self.sending.contains_key(&(account, place))
    }

    /// Forgets that the user confirmed acting on a message for the drafts no
    /// panel shows: opened again, such a reply asks again (D46), as a thread
    /// does.
    fn unconfirm(&mut self, shown: &[Place]) {
        for (_, kept) in self.places.iter_mut().filter(|(p, _)| !shown.contains(p)) {
            kept.confirmed = false;
            let stored = match &mut kept.stored {
                Stored::Is(stored) => Some(&mut stored.reply),
                Stored::Unknown => None,
            };
            for reply in [Some(&mut kept.draft.reply), stored].into_iter().flatten() {
                if let Reply::Row(reply) = reply {
                    reply.confirmed = false;
                }
            }
        }
    }

    /// What `place` keeps, made on first use.
    fn kept(&mut self, place: Place) -> &mut Kept {
        let read = self.reading.get(&place.0) == Some(&Reading::Read);
        self.places.entry(place).or_insert_with(|| Kept {
            draft: Written::default(),
            stored: if read {
                Stored::Is(Written::default())
            } else {
                Stored::Unknown
            },
            typed: false,
            rest: None,
            looked: None,
            quote: None,
            confirmed: false,
        })
    }

    /// Whether the account's store was asked and has answered.
    pub(super) fn answered(&self, account: usize) -> bool {
        matches!(
            self.reading.get(&account),
            Some(Reading::Read | Reading::Failed)
        )
    }

    /// Forgets what the composers held, for a loaded layout, whose panels
    /// are numbered afresh.
    pub(super) fn forget_panels(&mut self) {
        self.seen.clear();
    }

    /// Forgets a removed account's drafts, which went with its store.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.places.retain(|(a, _), _| *a != account);
        self.seen.retain(|_, seen| seen.place.0 != account);
        self.sending.retain(|(a, _), _| *a != account);
        self.reading.remove(&account);
    }

    /// Moves the rows of (`account`, `room`) the drafts answer to the rows
    /// that now stand for their events.
    pub(super) fn carry(&mut self, account: usize, room: RoomKey, carried: &HashMap<u64, u64>) {
        let moved = |key: &mut RowKey| {
            if let Some(to) = carried.get(&key.0) {
                *key = RowKey(*to);
            }
        };
        for (_, kept) in self
            .places
            .iter_mut()
            .filter(|((a, place), _)| (*a, place.room) == (account, room))
        {
            if let Reply::Row(reply) = &mut kept.draft.reply {
                moved(&mut reply.row);
            }
            if let Stored::Is(Written {
                reply: Reply::Row(reply),
                ..
            }) = &mut kept.stored
            {
                moved(&mut reply.row);
            }
        }
        for ((a, place), sent) in &mut self.sending {
            if (*a, place.room) == (account, room)
                && let Some(key) = sent
            {
                moved(key);
            }
        }
        for seen in self.seen.values_mut() {
            if (seen.place.0, seen.place.1.room) == (account, room)
                && let Some(reply) = &mut seen.reply
            {
                moved(&mut reply.row);
            }
        }
    }

    /// Whether the draft of `at` answers a message its timeline has not
    /// loaded.
    pub(super) fn reply_waits(&self, at: MessagesAt) -> bool {
        self.places
            .get(&place_of(at))
            .is_some_and(|kept| matches!(kept.draft.reply, Reply::Waits(..)))
    }

    /// What was found of the message the draft of `at` answers, while its
    /// timeline has not loaded it.
    pub(super) fn waiting_quote(&self, at: MessagesAt) -> Option<&DraftQuote> {
        let kept = self.places.get(&place_of(at))?;
        let waits = matches!(kept.draft.reply, Reply::Waits(..));
        kept.quote.as_ref().filter(|_| waits)
    }

    /// Notes that the user confirmed acting on `row`, if it is the message
    /// that the draft of `place` answers and no timeline row stands for.
    /// Whether it is.
    pub(super) fn confirm_quote(&mut self, account: usize, place: DraftPlace, row: RowKey) -> bool {
        let Some(kept) = self.places.get_mut(&(account, place)) else {
            return false;
        };
        let waits = matches!(kept.draft.reply, Reply::Waits(..));
        let same = waits && kept.quote.as_ref().is_some_and(|quote| quote.row == row);
        kept.confirmed |= same;
        same
    }

    /// Has the messages that the drafts of (`account`, `room`) answer be
    /// looked for again: what was found of one has changed.
    pub(super) fn quotes_changed(&mut self, account: usize, room: RoomKey) {
        for (_, kept) in self
            .places
            .iter_mut()
            .filter(|((a, place), _)| (*a, place.room) == (account, room))
        {
            kept.looked = None;
        }
    }

    /// The panels this keeps state for, by what it keeps, for the workspace
    /// walk's check that each names a live panel.
    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("DraftsUi.seen", self.seen.keys().copied().collect())]
    }
}

impl Workspace {
    /// The draft of panel `panel` of `place`: what waits behind its edit, or
    /// else what its composer holds, with the message it answers; and
    /// whether an IME composition is open in the composer.
    fn panel_draft(
        &self,
        panel: u64,
        (account, place): Place,
        cx: &App,
    ) -> Option<(DraftText, Option<ReplyTo>, bool)> {
        if let Some((text, reply)) = self.edits.held(panel) {
            return Some((text.clone(), reply, false));
        }
        let composer = match place.thread {
            None => self.composers.get(&panel)?,
            Some(_) => self.threads.composer(panel)?,
        };
        let reply = self.timeline_ui.get(&panel).and_then(|ui| ui.reply_to);
        Some((
            self.draft_in(composer, account, cx),
            reply,
            composer.read(cx).is_composing(),
        ))
    }

    /// Takes over what changed in the composers since they were last looked
    /// at. It runs before the state of closed panels is dropped, so that
    /// their last words are kept.
    pub(super) fn absorb_drafts(&mut self, cx: &mut Context<'_, Self>) {
        let focused = self.layout.focused_panel().raw();
        let mut panels: Vec<u64> = self.drafts.seen.keys().copied().collect();
        // Of two that changed in one frame, the focused one is the user's.
        panels.sort_unstable_by_key(|panel| (*panel == focused, *panel));
        let mut changed = Vec::new();
        for panel in panels {
            let Some(place) = self.drafts.seen.get(&panel).map(|seen| seen.place) else {
                continue;
            };
            let Some((text, reply, _)) = self.panel_draft(panel, place, cx) else {
                continue;
            };
            let Some(seen) = self.drafts.seen.get_mut(&panel) else {
                continue;
            };
            // What a composition leaves in a composer that waits for the
            // context's draft makes way for it.
            if seen.waits || (seen.text == text && seen.reply == reply) {
                continue;
            }
            let texts = (seen.text != text).then(|| text.clone());
            let replies = (seen.reply != reply).then_some(reply);
            seen.text = text;
            seen.reply = reply;
            let kept = self.drafts.kept(place);
            if let Some(text) = texts {
                kept.draft.text = text;
            }
            if let Some(reply) = replies {
                // Turning the bell leaves the message it answers.
                let same = kept.draft.reply.row().map(|to| to.row) == reply.map(|to| to.row);
                kept.draft.reply = reply.map_or(Reply::None, Reply::Row);
                if !same {
                    kept.answers_anew();
                }
            }
            kept.typed = true;
            changed.push(place);
        }
        for place in changed {
            self.store_draft(place, false, cx);
        }
    }

    /// Has every composer show its context's draft, as the core's
    /// `mirror_step` says, asks for the stored drafts of accounts whose
    /// composers are shown for the first time, and looks for the messages
    /// that stored drafts answer.
    pub(super) fn mirror_drafts(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.absorb_drafts(cx);
        let shown: Vec<MessagesAt> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|panel| self.messages_at(panel))
            .collect();
        let live: Vec<u64> = shown.iter().map(|at| at.panel.raw()).collect();
        self.drafts.seen.retain(|panel, _| live.contains(panel));
        self.quotes.answered.retain(|panel, _| live.contains(panel));
        let places: Vec<Place> = shown.iter().map(|at| place_of(*at)).collect();
        self.drafts.unconfirm(&places);
        for at in shown {
            let (panel, place) = (at.panel.raw(), place_of(at));
            self.read_drafts(at.account, cx);
            let Some((text, mut reply, composing)) = self.panel_draft(panel, place, cx) else {
                continue;
            };
            let draft = self
                .drafts
                .places
                .get(&place)
                .map_or_default(|kept| (kept.draft.text.clone(), kept.draft.reply.row()));
            // The message it answers stands beside the text, so an open
            // composition does not keep it from the composer, and is not
            // overwritten for it when it ends.
            if composing && text == draft.0 && reply != draft.1 {
                self.timeline_ui.entry(panel).or_default().reply_to = draft.1;
                self.data_revision += 1;
                reply = draft.1;
            }
            let same = (&text, &reply) == (&draft.0, &draft.1);
            let mut waits = false;
            match mirror_step(self.is_editing(panel), composing, same) {
                MirrorStep::Leave => {}
                MirrorStep::Held => self.edits.hold(panel, &draft.0, draft.1),
                MirrorStep::Wait => waits = true,
                MirrorStep::Write => {
                    if text != draft.0
                        && let Some(composer) = self.composer_at(at)
                    {
                        self.put_draft(&composer, at.account, &draft.0, window, cx);
                    }
                    if at.thread.is_none() {
                        self.timeline_ui.entry(panel).or_default().reply_to = draft.1;
                    }
                    self.data_revision += 1;
                }
            }
            // The field may have taken a mention as text.
            let now = self.panel_draft(panel, place, cx);
            if let Some((text, reply, _)) = now {
                let seen = Seen {
                    place,
                    text,
                    reply,
                    waits,
                };
                self.drafts.seen.insert(panel, seen);
            }
            self.find_answered(at, cx);
            self.read_answered(at, cx);
        }
    }

    /// Asks for account `account`'s stored drafts, once.
    fn read_drafts(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        if self.drafts.reading.contains_key(&account) {
            return;
        }
        let Some(model) = self.accounts.get(account).filter(|model| !model.removed) else {
            return;
        };
        let (done, answer) = oneshot::channel();
        let command = Command::Drafts(DraftCommand::Load { done });
        if model.handle.command(command).is_err() {
            return;
        }
        self.drafts.reading.insert(account, Reading::Asked);
        cx.spawn(async move |this, cx| {
            let found = answer.await.ok().flatten();
            let _updated = this.update(cx, |this, cx| this.drafts_read(account, found, cx));
        })
        .detach();
    }

    /// Takes what the store held for account `account`, or `None` where it
    /// could not be read.
    fn drafts_read(&mut self, account: usize, found: Option<Drafts>, cx: &mut Context<'_, Self>) {
        // What was typed up to now counts as typed before the answer.
        self.absorb_drafts(cx);
        if self.drafts.reading.get(&account) != Some(&Reading::Asked) {
            return;
        }
        let mut held: HashMap<DraftPlace, Written> = HashMap::new();
        if let Some(found) = found {
            self.drafts.reading.insert(account, Reading::Read);
            held.extend(found.into_iter().map(|(place, draft)| {
                let reply = match draft.answers {
                    Some(Answers::Stored(reply)) => Reply::Waits(reply, draft.notify),
                    Some(Answers::Row(_)) | None => Reply::None,
                };
                let text = draft.text;
                (place, Written { text, reply })
            }));
            // A write or a removal that was begun before the answer counts
            // over it.
            for ((a, place), kept) in &mut self.drafts.places {
                if *a == account && kept.stored == Stored::Unknown {
                    kept.stored = Stored::Is(held.get(place).cloned().unwrap_or_default());
                }
            }
        } else {
            self.drafts.reading.insert(account, Reading::Failed);
        }
        for (place, written) in held {
            let known = self.drafts.places.contains_key(&(account, place));
            let kept = self.drafts.kept((account, place));
            if !known {
                kept.stored = Stored::Is(written.clone());
            }
            match load_step(kept.typed, true) {
                LoadStep::Show => {
                    kept.draft = written;
                    kept.answers_anew();
                }
                LoadStep::Keep => {}
            }
        }
        let places: Vec<Place> = self.drafts.places.keys().copied().collect();
        for place in places.into_iter().filter(|(a, _)| *a == account) {
            self.store_draft(place, false, cx);
        }
        self.settle_forward(account);
        self.data_revision += 1;
        cx.notify();
    }

    /// Does to the stored draft of `place` what the core says: nothing, a
    /// write once the draft has rested, or a write or a removal now.
    /// `urgent` says that it has rested, or that the window closes.
    fn store_draft(&mut self, place: Place, urgent: bool, cx: &mut Context<'_, Self>) {
        let Some(written) = self.hand_draft(place, urgent, cx) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            if written.await != Ok(true) {
                // What the store holds is not known: the next change writes
                // again, and without one it is tried again.
                let _updated = this.update(cx, |this, cx| {
                    if let Some(kept) = this.drafts.places.get_mut(&place) {
                        kept.stored = Stored::Unknown;
                        if kept.rest.is_none() {
                            kept.rest = Some(rest(place, RETRY, cx));
                        }
                    }
                });
            }
        })
        .detach();
    }

    /// [`Self::store_draft`], with the actor's answer where it wrote.
    fn hand_draft(
        &mut self,
        place: Place,
        urgent: bool,
        cx: &mut Context<'_, Self>,
    ) -> Option<oneshot::Receiver<bool>> {
        let answered = self.drafts.answered(place.0);
        let model = self.accounts.get(place.0).filter(|model| !model.removed)?;
        let kept = self.drafts.places.get_mut(&place)?;
        let known = match &kept.stored {
            Stored::Unknown => None,
            Stored::Is(written) => Some(written),
        };
        let step = store_step(
            answered || kept.typed,
            kept.draft.is_empty(),
            known == Some(&kept.draft),
            known.is_none_or(|written| !written.is_empty()),
            urgent,
        );
        kept.rest = None;
        let draft = match step {
            StoreStep::Nothing => return None,
            StoreStep::Later => {
                kept.rest = Some(rest(place, REST, cx));
                return None;
            }
            StoreStep::ClearNow => None,
            StoreStep::WriteNow => Some(Draft {
                text: kept.draft.text.clone(),
                answers: match &kept.draft.reply {
                    Reply::None => None,
                    Reply::Row(reply) => Some(Answers::Row(reply.row)),
                    Reply::Waits(reply, _) => Some(Answers::Stored(reply.clone())),
                },
                notify: match &kept.draft.reply {
                    Reply::None => true,
                    Reply::Row(ReplyTo { notify, .. }) | Reply::Waits(_, notify) => *notify,
                },
            }),
        };
        let (done, written) = oneshot::channel();
        let command = Command::Drafts(DraftCommand::Store {
            place: place.1,
            draft,
            done,
        });
        if model.handle.command(command).is_err() {
            return None;
        }
        kept.stored = Stored::Is(kept.draft.clone());
        Some(written)
    }

    /// Stores every draft that is not stored yet, for a window that closes
    /// or accounts about to be stopped, which write what they were given
    /// before the stop, and gives the actors' answers: for these, and for the writes and
    /// removals they were given before.
    pub(crate) fn save_drafts_now(
        &mut self,
        cx: &mut Context<'_, Self>,
    ) -> Vec<oneshot::Receiver<bool>> {
        self.absorb_drafts(cx);
        let places: Vec<Place> = self.drafts.places.keys().copied().collect();
        let mut answers: Vec<_> = places
            .into_iter()
            .filter_map(|place| self.hand_draft(place, true, cx))
            .collect();
        for model in self
            .drafts
            .reading
            .keys()
            .filter_map(|account| self.accounts.get(*account))
        {
            let (done, settled) = oneshot::channel();
            let command = Command::Drafts(DraftCommand::Settle { done });
            if model.handle.command(command).is_ok() {
                answers.push(settled);
            }
        }
        answers
    }

    /// Empties the draft of `place` once a message made from it is queued,
    /// unless it was changed meanwhile, whether or not the panel that sent
    /// it is still open. The message it answered, `reply`, is answered. A
    /// sticker was not made from the draft: it has no text of it, `None`.
    pub(super) fn draft_sent(
        &mut self,
        account: usize,
        place: DraftPlace,
        sent: Option<&DraftText>,
        reply: Option<RowKey>,
        cx: &mut Context<'_, Self>,
    ) {
        self.absorb_drafts(cx);
        let place = (account, place);
        let kept = self.drafts.kept(place);
        // The message has a row of its own once its timeline loads it, which
        // may be after the send.
        let quote = kept.quote.as_ref().map(|quote| quote.row);
        let row = kept.draft.reply.row().map(|reply| reply.row);
        let answered =
            reply.is_some() && kept.draft.reply != Reply::None && (row == reply || quote == reply);
        let whole = sent.is_some_and(|sent| super::slash::sent_from(&kept.draft.text, sent));
        if !answered && !whole {
            return;
        }
        if answered {
            kept.draft.reply = Reply::None;
            kept.answers_anew();
        }
        if whole {
            kept.draft.text = DraftText::default();
        }
        kept.typed = true;
        self.store_draft(place, false, cx);
        cx.notify();
    }

    /// Empties the draft of `place` once the command to a bot that it held,
    /// `sent`, is queued, unless it was changed meanwhile.
    pub(super) fn command_sent(
        &mut self,
        account: usize,
        place: DraftPlace,
        sent: &DraftText,
        cx: &mut Context<'_, Self>,
    ) {
        self.absorb_drafts(cx);
        let place = (account, place);
        let kept = self.drafts.kept(place);
        if kept.draft.text != *sent {
            return;
        }
        kept.draft.text = DraftText::default();
        kept.typed = true;
        self.store_draft(place, false, cx);
        cx.notify();
    }

    /// The bell's choice for the message the draft of `at` answers, while its
    /// timeline has not loaded it.
    pub(super) fn waiting_notify(&self, at: MessagesAt) -> Option<bool> {
        match self.drafts.places.get(&place_of(at))?.draft.reply {
            Reply::Waits(_, notify) => Some(notify),
            Reply::None | Reply::Row(_) => None,
        }
    }

    /// Turns the bell of the reply the draft of `at` is, in every panel that
    /// shows it (D695).
    pub(super) fn turn_bell(&mut self, at: MessagesAt, cx: &mut Context<'_, Self>) {
        self.absorb_drafts(cx);
        let place = place_of(at);
        let shown = self.timeline_ui.get_mut(&at.panel.raw());
        let shown = shown.and_then(|ui| ui.reply_to.as_mut());
        let kept = self.drafts.kept(place);
        // A panel whose composer holds a composition may answer another
        // message than the draft it has not taken yet: the bell is its own.
        if let Some(shown) = shown
            && kept.draft.reply.row().map(|reply| reply.row) != Some(shown.row)
        {
            shown.notify = !shown.notify;
            self.data_revision += 1;
            return cx.notify();
        }
        let Some(notify) = kept.draft.reply.notify() else {
            return;
        };
        *notify = !*notify;
        kept.typed = true;
        // At once here, so that a send in the same frame has it; in the other
        // panels with the next frame.
        let reply = kept.draft.reply.row();
        if let Some(ui) = self.timeline_ui.get_mut(&at.panel.raw())
            && ui.reply_to.is_some()
        {
            ui.reply_to = reply;
        }
        self.store_draft(place, false, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Has the draft of `at` answer no message any more. Whether it did.
    pub(super) fn drop_waiting_reply(
        &mut self,
        at: MessagesAt,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if !self.drafts.reply_waits(at) {
            return false;
        }
        let place = place_of(at);
        let kept = self.drafts.kept(place);
        kept.draft.reply = Reply::None;
        kept.answers_anew();
        kept.typed = true;
        self.store_draft(place, false, cx);
        self.data_revision += 1;
        cx.notify();
        true
    }

    /// The message that a send of the draft of `at` answers, if any, or why
    /// the draft is not sent. One that its timeline has not loaded can be
    /// answered once the account has found it (D692, RP-11): the actor asks
    /// the user first where another account's keys decrypted it (D46).
    pub(super) fn answered_by_draft(
        &self,
        at: MessagesAt,
    ) -> Result<Option<ReplyTo>, &'static str> {
        if !self.drafts.reply_waits(at) {
            let ui = self.timeline_ui.get(&at.panel.raw());
            return Ok(ui.and_then(|ui| ui.reply_to));
        }
        let kept = self.drafts.places.get(&place_of(at));
        let found = kept.and_then(|kept| match &kept.draft.reply {
            Reply::Waits(_, notify) => Some((kept.quote.as_ref()?, kept.confirmed, *notify)),
            Reply::None | Reply::Row(_) => None,
        });
        let Some(((quote, confirmed, notify), model)) = found.zip(self.accounts.get(at.account))
        else {
            return Err(refusal(QuoteShown::Loading));
        };
        let shown = quote.preview.shown;
        match draft_step(shown, ConfirmRead::Unresolved, confirmed) {
            DraftStep::Send | DraftStep::AskFirst => {
                let target = Target {
                    acct: model.acct,
                    room: at.room,
                };
                Ok(Some(ReplyTo {
                    row: quote.row,
                    confirmed,
                    target,
                    notify,
                }))
            }
            DraftStep::Wait | DraftStep::Refuse => Err(refusal(shown)),
        }
    }

    /// Looks for the message the draft of `at` answers among the rows its
    /// timeline has loaded since it was last looked for, and beyond them
    /// (D692).
    fn find_answered(&mut self, at: MessagesAt, cx: &mut Context<'_, Self>) {
        let place = place_of(at);
        let Some(Kept {
            draft:
                Written {
                    reply: Reply::Waits(reply, _),
                    ..
                },
            looked,
            ..
        }) = self.drafts.places.get(&place)
        else {
            return;
        };
        let (Some(rows), Some(model)) = (self.rows_at(at), self.accounts.get(at.account)) else {
            return;
        };
        let (Some(first), Some(last)) = (rows.front(), rows.back()) else {
            return;
        };
        let now = Some((rows.len(), first.key, last.key));
        if *looked == now {
            return;
        }
        let (done, answer) = oneshot::channel();
        let reply = reply.clone();
        let command = Command::Drafts(DraftCommand::FindReply {
            room: at.room,
            reply: reply.clone(),
            done,
        });
        let target = Target {
            acct: model.acct,
            room: at.room,
        };
        if model.handle.command(command).is_err() {
            return;
        }
        self.drafts.kept(place).looked = now;
        cx.spawn(async move |this, cx| {
            let Ok(Some(found)) = answer.await else {
                return;
            };
            let _updated = this.update(cx, |this, cx| {
                let kept = this.drafts.kept(place);
                // Whichever way the bell was turned meanwhile.
                let waits =
                    |of: &Reply| matches!(of, Reply::Waits(waiting, _) if *waiting == reply);
                let row = match found {
                    FoundReply::Row(row) => row,
                    FoundReply::Quote(quote) => {
                        if waits(&kept.draft.reply) {
                            kept.quote = Some(quote);
                            this.data_revision += 1;
                            cx.notify();
                        }
                        return;
                    }
                };
                // The same message, so what is stored is still the draft.
                // One that nobody has confirmed acting on asks when the
                // reply is sent (KS-24, `send_as.rs`).
                let found = |reply: &Reply| match reply {
                    Reply::Waits(_, notify) if waits(reply) => Some(Reply::Row(ReplyTo {
                        row,
                        confirmed: kept.confirmed,
                        target,
                        notify: *notify,
                    })),
                    _ => None,
                };
                if let Stored::Is(stored) = &mut kept.stored
                    && let Some(found) = found(&stored.reply)
                {
                    stored.reply = found;
                }
                if let Some(found) = found(&kept.draft.reply) {
                    kept.draft.reply = found;
                    this.data_revision += 1;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

/// Writes the draft of `place` once `pause` has passed.
fn rest(place: Place, pause: Duration, cx: &Context<'_, Workspace>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(pause).await;
        let _updated = this.update(cx, |this, cx| this.store_draft(place, true, cx));
    })
}

/// Waits until the accounts have answered for the drafts they were given.
pub(super) async fn all_written(answers: Option<Vec<oneshot::Receiver<bool>>>) {
    for answer in answers.into_iter().flatten() {
        let _written = answer.await;
    }
}
