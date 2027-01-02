// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Deleting several messages at once
//! ([D467, D468](../../../../docs/architecture.md#decision-records)).
//!
//! Whatever deletes more than one message hands it to
//! [`Workspace::delete_messages`]: `/delete`, which describes the messages,
//! or a view in which they were ticked. Those a command describes are looked
//! for first (`kyubi_matrix::account::deleting::run_search`), while the
//! question counts what was read, and the reading can be ended early. Then
//! the question says how many messages of whom go, from when to when, and
//! how many the account may not delete. The list is fixed from there on:
//! `delete_messages::Confirm` (`y`, `secondary-enter`) has exactly that
//! deleted, `delete_messages::Cancel` (`n`, `escape`) closes the question,
//! and while requests go out it stops the rest. `enter` alone deletes
//! nothing. With `--yes` nothing is asked.
//!
//! There is one question in a window. What was agreed to is a background
//! task (`tasks.rs`, D680), one step for each message.
//!
//! Names are other people's text and are drawn as such. A user ID is drawn
//! and is in no label, snapshot or log (D92). No message is shown here, and
//! no event ID reaches the UI.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::rc::Rc;

use gpui::{Context, Entity, InteractiveElement, UniformListScrollHandle, Window};
use gpui_base::input::InputState;
use kyubi_core::key_pool::{RowAction, needs_confirmation};
use kyubi_core::sweep::DeleteRefusal;
use kyubi_core::tasks::Item;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::deleting::{Answer, Batch, Found, Outcome, Search, Sender, Told, Which};
use kyubi_matrix::account::moderation::{self, Failure, ModerationCommand, Stopper, stopper};
use kyubi_matrix::account::rows::{RoomKey, RowKey, TimelineRow};
use kyubi_matrix::reason::Reason;
use kyubi_matrix::storage::AcctId;

use super::Workspace;
use super::acting::{Target, answer_text, counted};
use super::cleaning::CleanUp;
use super::reason_field::{chars, reason_field, typed};
use super::row_actions::provenance;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::tasks::{About, MessagesAct, What, failed_item, with_ways};
use super::typed_in::TypedIn;

/// The question's actions (D25).
pub mod actions {
    gpui::actions!(
        delete_messages,
        [
            /// Delete the messages the open question is about; once it is
            /// over, try the ones that failed again.
            Confirm,
            /// Close the question and delete nothing; while requests go
            /// out, stop the rest.
            Cancel,
            /// End the search for messages, and ask about those found so
            /// far.
            StopReading,
        ]
    );
}

/// Listens to the actions above on the workspace's root.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &mut Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, _: &actions::Confirm, w, cx| {
        this.confirm_deleting(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Cancel, w, cx| {
        this.cancel_deleting(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::StopReading, _, cx| {
        this.stop_reading(cx);
    }))
}

/// A message to delete.
#[derive(Clone)]
pub(super) struct Message {
    pub(super) which: Which,
    /// Who sent it, in its room.
    pub(super) by: Target,
    /// When, in milliseconds since 1970.
    pub(super) at_ms: u64,
    /// Whether it is an earlier or later version of a message, not one
    /// itself.
    pub(super) edit: bool,
    /// Why the account may not delete it, where that is known.
    pub(super) refused: Option<DeleteRefusal>,
    /// The other account whose keys decrypted it when it was chosen, where
    /// the account has none for it (D46).
    pub(super) keys_of: Option<AcctId>,
}

/// The other account whose keys decrypted `row`, where a deletion has to
/// tell the user so (KS-24).
pub(super) fn decrypted_for(row: &TimelineRow) -> Option<AcctId> {
    let (whose, by) = provenance(row);
    let (acct, _) = by.filter(|_| needs_confirmation(RowAction::Delete, whose))?;
    Some(acct)
}

/// Which messages are deleted.
pub(super) enum Of {
    /// Those a command describes, which are looked for first.
    Described(Search),
    /// Those in these rooms of people who were removed or banned, which a
    /// search after that did not find (D1261).
    After(Rc<CleanUp>, Vec<RoomKey>),
    /// These, in this order.
    Listed(Vec<Message>),
}

/// What a view or a command asks for.
pub(super) struct Wanted {
    /// The account that deletes, by its index.
    pub(super) account: usize,
    pub(super) of: Of,
    /// The reason to start with; the question lets the user change it.
    pub(super) reason: String,
    /// Whether a command came with `--yes`.
    pub(super) yes: bool,
    /// Whether to show only what would happen.
    pub(super) dry: bool,
    /// The composer it was typed in, where it is a command. The command
    /// leaves it once there is something to delete.
    pub(super) typed: Option<TypedIn>,
}

/// A list on its way to the account.
struct Sending {
    account: usize,
    batch: Batch,
    /// What the batch lists, in its order.
    messages: Vec<Message>,
    events: bool,
    /// The task that asked again about what it left, which goes.
    before: Option<u64>,
    /// The question it comes from, its run, and the places of the messages
    /// in its list; none where no question is open about it.
    asked: Option<(u64, u64, Vec<usize>)>,
    left: Left,
}

/// What a list leaves out of what was to be deleted.
#[derive(Clone, Copy, Default)]
pub(super) struct Left {
    /// Messages the account may not delete.
    pub(super) refused: usize,
    /// Rooms that could not be read to their end.
    pub(super) unread: usize,
}

/// How far a question has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    /// The rooms are read.
    Reading,
    /// It waits for the user.
    Asked,
    /// Requests go out.
    Acting,
    /// Every request has its answer, and not all were done.
    Finished,
}

impl Stage {
    const fn name(self) -> &'static str {
        match self {
            Self::Reading => "reading",
            Self::Asked => "asked",
            Self::Acting => "acting",
            Self::Finished => "finished",
        }
    }
}

/// How far the reading is.
#[derive(Clone, Copy, Default)]
pub(super) struct Read {
    pub(super) events: usize,
    pub(super) messages: usize,
    pub(super) back_to_ms: Option<u64>,
}

struct Listed {
    message: Message,
    answer: Option<Answer>,
}

impl Listed {
    /// Whether agreeing deletes this one.
    const fn goes(&self) -> bool {
        match self.answer {
            None => self.message.refused.is_none(),
            Some(answer) => answer_retries(answer),
        }
    }
}

/// Whether another try could do it.
const fn answer_retries(answer: Answer) -> bool {
    matches!(
        answer,
        Answer::EditsLeft(_) | Answer::Failed(_) | Answer::Asks
    )
}

/// How many messages, and versions of messages, something is about.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) struct Amount {
    pub(super) messages: usize,
    pub(super) edits: usize,
}

impl Amount {
    const fn add(&mut self, edit: bool) {
        if edit {
            self.edits += 1;
        } else {
            self.messages += 1;
        }
    }

    pub(super) const fn all(self) -> usize {
        self.messages + self.edits
    }

    /// In words: `events` where types were named, which may be of anything.
    pub(super) fn words(self, events: bool) -> String {
        let (one, many) = if events {
            ("event", "events")
        } else {
            ("message", "messages")
        };
        match (self.messages, self.edits) {
            (messages, 0) => counted(messages, one, many),
            (0, edits) => counted(edits, "edit", "edits"),
            (messages, edits) => format!(
                "{} and {}",
                counted(messages, one, many),
                counted(edits, "edit", "edits")
            ),
        }
    }
}

/// What the question's list says of one person in one room.
#[derive(Clone)]
pub(super) struct Group {
    pub(super) by: Target,
    /// How many of theirs are on the list.
    pub(super) all: Amount,
    /// How many of them the account may not delete, or found gone.
    pub(super) refused: usize,
    pub(super) done: usize,
    pub(super) failed: usize,
    /// Why the first that failed did.
    pub(super) why: Option<String>,
}

/// The open question.
pub(super) struct Deleting {
    /// Which of the window's questions it is, so that an answer never
    /// reaches a later one.
    id: u64,
    /// The panel it is drawn in, by its `PanelId`.
    panel: u64,
    /// Whether the panel's sidebar had the keys, to get them back.
    sidebar: bool,
    pub(super) account: usize,
    pub(super) stage: Stage,
    /// The rooms it is about.
    pub(super) rooms: Vec<RoomKey>,
    /// Whether types of events were named.
    pub(super) events: bool,
    pub(super) read: Read,
    listed: Vec<Listed>,
    /// The list by person and room, in the order they come in it.
    pub(super) groups: Vec<Group>,
    /// The rooms that could not be read to their end, and why.
    pub(super) missed: Vec<(RoomKey, Failure)>,
    /// The act on people whose messages these are, where it asks after one.
    after: Option<Rc<CleanUp>>,
    yes: bool,
    pub(super) dry: bool,
    typed: Option<TypedIn>,
    /// The run whose answers count.
    run: u64,
    /// Ends the reading.
    stopper: Option<Stopper>,
    /// The background task it became, or the one it asks about again.
    task: Option<u64>,
    pub(super) reason: Entity<InputState>,
    pub(super) scroll: UniformListScrollHandle,
}

impl Deleting {
    /// The background task its requests go out as, while they do.
    pub(super) fn running(&self) -> Option<u64> {
        self.task.filter(|_| self.stage == Stage::Acting)
    }

    /// What agreeing deletes.
    pub(super) fn going(&self) -> Amount {
        let mut going = Amount::default();
        for listed in self.listed.iter().filter(|l| l.goes()) {
            going.add(listed.message.edit);
        }
        going
    }

    /// Everything on the list.
    pub(super) fn all(&self) -> Amount {
        let mut all = Amount::default();
        for listed in &self.listed {
            all.add(listed.message.edit);
        }
        all
    }

    /// What it is about: what goes, or everything on the list where none of
    /// it may.
    pub(super) fn amount(&self) -> Amount {
        let mut goes = Amount::default();
        for listed in &self.listed {
            if listed.message.refused.is_none() {
                goes.add(listed.message.edit);
            }
        }
        if goes.all() > 0 { goes } else { self.all() }
    }

    /// How many the account may not delete.
    pub(super) fn refused(&self) -> usize {
        self.groups.iter().map(|group| group.refused).sum()
    }

    /// When the first and the last of them were sent.
    pub(super) fn span(&self) -> Option<(u64, u64)> {
        let times = || self.listed.iter().map(|l| l.message.at_ms);
        Some((times().min()?, times().max()?))
    }

    /// The messages that go.
    pub(super) fn goes(&self) -> impl Iterator<Item = &Message> {
        self.listed.iter().filter(|l| l.goes()).map(|l| &l.message)
    }

    /// Whether the user can agree, or have the rest tried again.
    pub(super) fn offers(&self) -> bool {
        match self.stage {
            Stage::Asked => !self.dry && self.going().all() > 0,
            Stage::Finished => self.going().all() > 0,
            Stage::Reading | Stage::Acting => false,
        }
    }

    /// Whether its field for a reason is shown.
    pub(super) fn takes_reason(&self) -> bool {
        self.offers()
    }

    /// How many have their answer, and how many were sent for.
    pub(super) fn told(&self) -> (usize, usize) {
        let went = |l: &&Listed| l.message.refused.is_none();
        let told = self.listed.iter().filter(went);
        (
            told.clone().filter(|l| l.answer.is_some()).count(),
            told.count(),
        )
    }

    /// Counts the list by person and room again.
    fn regroup(&mut self) {
        let mut at: HashMap<(u64, u64), usize> = HashMap::new();
        let mut groups: Vec<Group> = Vec::new();
        for listed in &self.listed {
            let by = &listed.message.by;
            let place = *at.entry((by.room.0, by.user.0)).or_insert_with(|| {
                groups.push(Group {
                    by: by.clone(),
                    all: Amount::default(),
                    refused: 0,
                    done: 0,
                    failed: 0,
                    why: None,
                });
                groups.len() - 1
            });
            let Some(group) = groups.get_mut(place) else {
                continue;
            };
            group.all.add(listed.message.edit);
            match listed.answer {
                None => group.refused += usize::from(listed.message.refused.is_some()),
                Some(Answer::Done) => group.done += 1,
                Some(Answer::Refused(_)) => group.refused += 1,
                Some(answer) => {
                    group.failed += 1;
                    group.why = group.why.take().or_else(|| step_of(answer).1);
                }
            }
        }
        self.groups = groups;
    }

    /// Ends the reading, which nobody waits for any more. Deletions under
    /// way go on.
    fn drop_reading(&self) {
        if self.stage == Stage::Reading
            && let Some(stopper) = &self.stopper
        {
            stopper.stop();
        }
    }
}

/// Why a message is not deleted, in a few words.
pub(super) const fn refusal_text(refusal: DeleteRefusal) -> &'static str {
    match refusal {
        DeleteRefusal::Gone => "Not here any more",
        DeleteRefusal::NotAllowed => "You may not delete it",
    }
}

/// How an answer leaves its step of the background task, and why where it
/// was not done, or not all of it.
fn step_of(answer: Answer) -> (Item, Option<String>) {
    let failure = |failure| answer_text(moderation::Answer::Failed(failure));
    match answer {
        Answer::Done => (Item::Done, None),
        Answer::EditsLeft(why) => (
            Item::Failed,
            Some(format!("Deleted, but not its edits: {}", failure(why))),
        ),
        Answer::Asks => (Item::Failed, Some("It has a question for you".to_owned())),
        Answer::Refused(refusal) => (Item::Refused, Some(refusal_text(refusal).to_owned())),
        Answer::Failed(why) => (failed_item(why), Some(failure(why))),
    }
}

/// The view model of the open question: nobody by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletingSnap {
    /// The panel it stands in.
    pub panel: u64,
    /// `reading`, `asked`, `acting` or `finished`.
    pub stage: &'static str,
    /// How many events were read.
    pub read: usize,
    /// How many messages were found so far, or are on the list.
    pub messages: usize,
    /// How many edits go with them.
    pub edits: usize,
    /// How many of all these agreeing would delete.
    pub going: usize,
    /// Of each person in each room, by the interned keys.
    pub people: Vec<DeletedSnap>,
    /// How many rooms could not be read to their end.
    pub missed_rooms: usize,
    /// Whether it only shows what would happen.
    pub dry_run: bool,
    /// How many characters the reason has.
    pub reason_chars: usize,
}

/// What the question says of one person in one room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletedSnap {
    /// The room's interned key.
    pub room: u64,
    /// The person's interned key.
    pub user: u64,
    /// How many messages and edits of theirs are on the list.
    pub listed: usize,
    /// How many of these cannot be deleted, are deleted, and failed.
    pub refused: usize,
    pub done: usize,
    pub failed: usize,
}

/// What the window keeps of the question.
#[derive(Default)]
pub(super) struct DeletingUi {
    question: Option<Deleting>,
    /// Counts questions and runs, and never starts again.
    count: u64,
    /// Runs whose answers are not all in, for the idle signal.
    pending: usize,
}

impl DeletingUi {
    pub(super) const fn pending(&self) -> usize {
        self.pending
    }

    /// A search without a question of its own begins, or is over.
    pub(super) const fn raise(&mut self) {
        self.pending += 1;
    }

    pub(super) const fn lower(&mut self) {
        self.pending = self.pending.saturating_sub(1);
    }

    /// The question drawn in panel `panel`.
    pub(super) fn question(&self, panel: u64) -> Option<&Deleting> {
        self.question.as_ref().filter(|q| q.panel == panel)
    }

    /// The field for a reason of the question in `panel`, while it is shown.
    pub(super) fn reason(&self, panel: u64) -> Option<&Entity<InputState>> {
        self.question(panel)
            .filter(|q| q.takes_reason())
            .map(|q| &q.reason)
    }

    /// Forgets the question of a panel that is gone; what was agreed to
    /// goes on. `live` lists the open panels' raw IDs.
    pub(super) fn keep(&mut self, live: &[u64]) {
        if self
            .question
            .as_ref()
            .is_some_and(|q| !live.contains(&q.panel))
        {
            self.forget();
        }
    }

    /// Moves the messages of (`account`, `room`) the question is about to the
    /// rows that now stand for them, where `carried` names one (by the old
    /// key, the new).
    pub(super) fn carry(&mut self, account: usize, room: RoomKey, carried: &HashMap<u64, u64>) {
        let to = |row: RowKey| carried.get(&row.0).copied().map(RowKey);
        let question = self.question.as_mut().filter(|q| q.account == account);
        for listed in question.into_iter().flat_map(|q| &mut q.listed) {
            listed.message.which.carry(room, to);
        }
    }

    /// Forgets the question of the removed account `account`.
    pub(super) fn forget_account(&mut self, account: usize) {
        if self.question.as_ref().is_some_and(|q| q.account == account) {
            self.forget();
        }
    }

    fn forget(&mut self) {
        if let Some(question) = self.question.take() {
            question.drop_reading();
        }
    }

    fn next(&mut self) -> u64 {
        self.count += 1;
        self.count
    }

    fn of_run(&mut self, id: u64, run: u64) -> Option<&mut Deleting> {
        self.question
            .as_mut()
            .filter(|q| q.id == id && q.run == run)
    }

    /// The panels the state names, for the workspace walk's check.
    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![(
            "deleting.question",
            self.question.iter().map(|q| q.panel).collect(),
        )]
    }
}

impl Workspace {
    /// Deletes messages, asking first unless `--yes` was given. The question
    /// opens in the focused panel. For screens and commands alike.
    pub(super) fn delete_messages(
        &mut self,
        wanted: Wanted,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.notify();
        // One that is under way goes on in the background tasks.
        self.deleting.forget();
        let panel = self.layout.focused_panel().raw();
        let base = format!("kyubi.panel.{}.{panel}.deleting", self.focused_view());
        let reason = reason_field(&base, &wanted.reason, window, cx);
        let id = self.deleting.next();
        let (search, listed, after) = match wanted.of {
            Of::Described(search) => (Some(search), Vec::new(), None),
            Of::After(act, rooms) => (Some(act.search(rooms)), Vec::new(), Some(act)),
            Of::Listed(messages) => (None, messages, None),
        };
        if search.is_none() && listed.is_empty() {
            return self.refuse("Refused: no message is chosen", cx);
        }
        let mut rooms: Vec<RoomKey> = search.as_ref().map_or_else(
            || listed.iter().map(|m| m.by.room).collect(),
            |search| search.rooms.clone(),
        );
        let mut seen = std::collections::HashSet::new();
        rooms.retain(|room| seen.insert(room.0));
        let mut question = Deleting {
            id,
            panel,
            sidebar: self.active_sidebar(panel).is_some(),
            account: wanted.account,
            stage: Stage::Asked,
            rooms,
            events: search.as_ref().is_some_and(|s| !s.types.is_empty()),
            read: Read::default(),
            listed: unanswered(listed),
            groups: Vec::new(),
            missed: Vec::new(),
            after,
            yes: wanted.yes,
            dry: wanted.dry,
            typed: wanted.typed,
            run: 0,
            stopper: None,
            task: None,
            reason,
            scroll: UniformListScrollHandle::new(),
        };
        question.regroup();
        self.deleting.question = Some(question);
        self.status = None;
        self.notice = None;
        self.data_revision += 1;
        self.activate_sidebar(panel, false);
        self.sync_focus(window, cx);
        match search {
            Some(search) => self.read_messages(search, window, cx),
            None => self.ask_or_delete(window, cx),
        }
    }

    /// Asks again about what the background task `task` did not delete,
    /// which leaves the list once the user agrees.
    pub(super) fn delete_the_rest(
        &mut self,
        task: u64,
        wanted: Wanted,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.delete_messages(wanted, window, cx);
        if let Some(question) = self.deleting.question.as_mut() {
            question.task = Some(task);
        }
    }

    /// Has the account look for the messages of `search`, and counts along.
    fn read_messages(&mut self, search: Search, window: &mut Window, cx: &mut Context<'_, Self>) {
        let run = self.deleting.next();
        let (stopper, stop) = stopper();
        let (told, mut come) = tokio::sync::mpsc::unbounded_channel();
        let command = Command::Moderation(ModerationCommand::FindMessages { search, stop, told });
        let Some(question) = self.deleting.question.as_mut() else {
            return;
        };
        question.run = run;
        question.stage = Stage::Reading;
        question.stopper = Some(stopper);
        let (id, account) = (question.id, question.account);
        if !self.sent_to(account, command) {
            self.close_deleting(window, cx);
            return self.refuse("Refused: the account is not connected", cx);
        }
        self.deleting.pending += 1;
        cx.spawn_in(window, async move |this, cx| {
            let mut outcome = None;
            while let Some(told) = come.recv().await {
                match told {
                    Told::Read {
                        events,
                        messages,
                        back_to_ms,
                    } => {
                        let _updated = this.update(cx, |this, cx| {
                            if let Some(question) = this.deleting.of_run(id, run) {
                                question.read = Read {
                                    events,
                                    messages,
                                    back_to_ms: Some(back_to_ms),
                                };
                                this.data_revision += 1;
                                cx.notify();
                            }
                        });
                    }
                    Told::Over(found) => outcome = Some(found),
                }
            }
            let _updated = this.in_place(cx, |this, window, cx| {
                this.deleting.pending = this.deleting.pending.saturating_sub(1);
                this.data_revision += 1;
                cx.notify();
                if this.deleting.of_run(id, run).is_some() {
                    this.reading_over(outcome, window, cx);
                }
            });
        })
        .detach();
    }

    /// Whether `command` reached the account `account`.
    pub(super) fn sent_to(&self, account: usize, command: Command) -> bool {
        self.accounts
            .get(account)
            .filter(|m| !m.removed)
            .is_some_and(|m| m.handle.command(command).is_ok())
    }

    /// The reading is over: what it found is asked about, or deleted where
    /// `--yes` was given. `None` is an account that stopped meanwhile.
    fn reading_over(
        &mut self,
        outcome: Option<Outcome>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(mut outcome) = outcome else {
            self.close_deleting(window, cx);
            self.status = Some(StatusLine::failed(
                "Not deleted: the account stopped while the messages were read",
            ));
            return;
        };
        let Some(question) = self.deleting.question.as_mut() else {
            return;
        };
        question.stopper = None;
        question.missed = outcome.missed;
        if let Some(act) = &question.after {
            outcome.found = act.takes(&outcome.found);
        }
        if outcome.found.is_empty() {
            let missed = question
                .missed
                .first()
                .map(|(_, failure)| answer_text(moderation::Answer::Failed(*failure)));
            // All was read that the task before did not: nothing is left of it.
            let after = question.after.is_some();
            let before = question.task.filter(|_| after && missed.is_none());
            // The command stays in its composer, to be put right.
            self.close_deleting(window, cx);
            if let Some(before) = before {
                self.drop_task(before, cx);
            }
            self.status = Some(match missed {
                Some(why) => StatusLine::failed(format!("No message found: {why}")),
                None if after => "They wrote nothing there in that time".into(),
                None => StatusLine::refused("Refused: no message there is one you described"),
            });
            return;
        }
        question.listed = unanswered(messages_of(outcome.found, outcome.senders));
        question.regroup();
        self.ask_or_delete(window, cx);
    }

    /// The list is there: it waits for the user, or goes where nothing is to
    /// be asked.
    fn ask_or_delete(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.deleting.question.as_mut() else {
            return;
        };
        question.stage = Stage::Asked;
        let goes = question.yes && question.offers();
        self.status = None;
        // A dry run stays in its composer, to be run without the flag.
        if !question.dry
            && let Some(typed) = question.typed.take()
        {
            let typed = self.take_command(typed, window, cx);
            if let Some(question) = self.deleting.question.as_mut() {
                question.typed = Some(typed);
            }
        }
        self.data_revision += 1;
        cx.notify();
        if goes {
            self.run_deleting(false, window, cx);
        }
    }

    /// The rows of the rooms of `question` that another account's keys
    /// decrypted, by room and row, and which account: the pool may have
    /// shown one only after it was chosen.
    fn pooled_of(&self, question: &Deleting) -> HashMap<(u64, u64), AcctId> {
        let Some(model) = self.accounts.get(question.account) else {
            return HashMap::new();
        };
        let rows = question.rooms.iter().flat_map(|room| {
            let own = model.timelines.get(room).into_iter();
            let all = own.chain(self.threads.rows_in(question.account, *room));
            all.flatten().map(move |row| (room.0, row))
        });
        rows.filter_map(|(room, row)| Some(((room, row.key.0), decrypted_for(row)?)))
            .collect()
    }

    /// The other accounts whose keys decrypted any of what `question` has
    /// deleted, each once.
    pub(super) fn keys_used(&self, question: &Deleting) -> Vec<AcctId> {
        let pooled = self.pooled_of(question);
        let mut all = Vec::new();
        for message in question.goes() {
            let now = match &message.which {
                Which::Row { room, row, .. } => pooled.get(&(room.0, row.0)).copied(),
                Which::Found(_) => None,
            };
            if let Some(acct) = now.or(message.keys_of)
                && !all.contains(&acct)
            {
                all.push(acct);
            }
        }
        all
    }

    /// Has what is left on the list deleted. `agreed` says that the user saw
    /// the list and agreed to it.
    fn run_deleting(&mut self, agreed: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        let run = self.deleting.next();
        // As the question names them now, which the user agreed to.
        let pooled = self
            .deleting
            .question
            .as_ref()
            .map_or_else(HashMap::new, |question| self.pooled_of(question));
        let Some(question) = self.deleting.question.as_mut() else {
            return;
        };
        for listed in &mut question.listed {
            let message = &mut listed.message;
            if let Which::Row {
                room,
                row,
                pooled: told,
                ..
            } = &mut message.which
            {
                message.keys_of = pooled.get(&(room.0, row.0)).copied().or(message.keys_of);
                *told = message.keys_of.is_some();
            }
        }
        let places: Vec<usize> = question
            .listed
            .iter()
            .enumerate()
            .filter(|(_, l)| l.goes())
            .map(|(at, _)| at)
            .collect();
        let messages: Vec<Message> = places
            .iter()
            .filter_map(|at| question.listed.get(*at).map(|l| l.message.clone()))
            .collect();
        let sending = Sending {
            account: question.account,
            batch: Batch {
                list: messages.iter().map(|m| m.which.clone()).collect(),
                reason: typed(&question.reason, cx),
                agreed: agreed.then_some(messages.len()),
                yes: question.yes,
                unasked: Vec::new(),
            },
            messages,
            events: question.events,
            before: question.task.take(),
            asked: Some((question.id, run, places.clone())),
            left: Left::default(),
        };
        question.run = run;
        question.stage = Stage::Acting;
        for at in &places {
            if let Some(listed) = question.listed.get_mut(*at) {
                listed.answer = None;
            }
        }
        question.regroup();
        self.status = None;
        self.data_revision += 1;
        cx.notify();
        let Some(task) = self.send_deletions(sending, window, cx) else {
            self.close_deleting(window, cx);
            return self.refuse("Refused: the account is not connected", cx);
        };
        if let Some(question) = self.deleting.question.as_mut() {
            question.task = Some(task);
        }
    }

    /// Deletes `messages` as `account`, which the user agreed to in another
    /// question: that about the act on who wrote them (D1261). Nothing is
    /// asked and nothing takes the keys. `left` is what stays of what they
    /// wrote. Whether it reached the account.
    pub(super) fn delete_agreed(
        &mut self,
        account: usize,
        (messages, left): (Vec<Message>, Left),
        reason: Option<Reason>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let sending = Sending {
            account,
            batch: Batch {
                list: messages.iter().map(|m| m.which.clone()).collect(),
                reason,
                agreed: None,
                yes: true,
                unasked: Vec::new(),
            },
            messages,
            events: false,
            before: None,
            asked: None,
            left,
        };
        self.send_deletions(sending, window, cx).is_some()
    }

    /// Hands a list to the account, as a background task, whose number it
    /// answers; none where the account is not connected.
    fn send_deletions(
        &mut self,
        sending: Sending,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<u64> {
        let Sending {
            account,
            batch,
            messages,
            events,
            before,
            asked,
            left,
        } = sending;
        let reason = batch.reason.clone();
        let (mut stopper, stop) = stopper();
        let (answers, mut come) = tokio::sync::mpsc::unbounded_channel();
        let command = Command::Moderation(ModerationCommand::DeleteMessages {
            batch,
            stop,
            answers,
        });
        let mut ways = stopper.ways();
        if !self.sent_to(account, command) {
            return None;
        }
        if let Some(before) = before {
            self.drop_task(before, cx);
        }
        let what = What::Messages {
            act: MessagesAct::Delete { reason },
            events,
        };
        let count = messages.len();
        let steps = messages.into_iter().map(About::Message).collect();
        let task = self.begin_task(Some(account), what, steps, Some(stopper), cx);
        self.deleting.pending += 1;
        cx.spawn_in(window, async move |this, cx| {
            let mut told: Vec<Option<Answer>> = vec![None; count];
            loop {
                let next = match &mut ways {
                    Some(ways) => {
                        with_ways(ways, come.recv(), |new| {
                            let _updated =
                                this.update(cx, |this, cx| this.task_ways(task, &new, cx));
                        })
                        .await
                    }
                    None => come.recv().await,
                };
                let Some(first) = next else {
                    break;
                };
                let mut new = vec![first];
                while let Ok(more) = come.try_recv() {
                    new.push(more);
                }
                // What was reported of these came before them.
                let mut late = Vec::new();
                if let Some(ways) = &mut ways {
                    while let Ok(way) = ways.try_recv() {
                        late.push(way);
                    }
                }
                for (at, answer) in &new {
                    if let Some(slot) = told.get_mut(*at) {
                        *slot = Some(*answer);
                    }
                }
                let _updated = this.update(cx, |this, cx| {
                    this.task_ways(task, &late, cx);
                    for (at, answer) in &new {
                        let (item, why) = step_of(*answer);
                        this.task_heard(task, *at, item, why, cx);
                    }
                    if let Some((id, run, places)) = &asked
                        && let Some(question) = this.deleting.of_run(*id, *run)
                    {
                        for (at, answer) in &new {
                            let listed = places.get(*at);
                            if let Some(listed) = listed.and_then(|at| question.listed.get_mut(*at))
                            {
                                listed.answer = Some(*answer);
                            }
                        }
                        question.regroup();
                        this.data_revision += 1;
                    }
                    cx.notify();
                });
            }
            let _updated = this.in_place(cx, |this, window, cx| {
                this.deleting.pending = this.deleting.pending.saturating_sub(1);
                this.task_gone(task, cx);
                match &asked {
                    Some((id, run, places)) if this.deleting.of_run(*id, *run).is_some() => {
                        this.deleting_over(places, window, cx);
                    }
                    _ => this.say_deleted(&told, events, left),
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        Some(task)
    }

    /// The run over those at `went` is over: the question closes where all
    /// that could be deleted is, and otherwise says what was not.
    fn deleting_over(&mut self, went: &[usize], window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.deleting.question.as_mut() else {
            return;
        };
        let task = question.task.and_then(|task| self.tasks.task(task));
        for (at, place) in went.iter().enumerate() {
            // The account stopped before it answered for this one.
            let unsent = task.and_then(|t| t.step(at)) == Some(Item::NotSent);
            if let Some(listed) = question.listed.get_mut(*place) {
                listed.answer.get_or_insert(Answer::Failed(if unsent {
                    Failure::Stopped
                } else {
                    Failure::Unclear
                }));
            }
        }
        question.stage = Stage::Finished;
        question.regroup();
        if question.going().all() > 0 {
            return;
        }
        let mut done = Amount::default();
        let mut refused = 0;
        for listed in &question.listed {
            match listed.answer {
                Some(Answer::Done) => done.add(listed.message.edit),
                Some(Answer::Refused(_)) => refused += 1,
                None => refused += usize::from(listed.message.refused.is_some()),
                Some(_) => {}
            }
        }
        let mut text = format!("Deleted {}", done.words(question.events));
        if refused > 0 {
            let _ok = write!(text, "; {refused} could not be deleted");
            self.status = Some(StatusLine::failed(text));
        } else {
            self.notice = Some(text.into());
        }
        self.close_deleting(window, cx);
    }

    /// What the status bar says of a run whose question is gone.
    fn say_deleted(&mut self, told: &[Option<Answer>], events: bool, left: Left) {
        let count = |of: fn(&Answer) -> bool| {
            let answers = told.iter().flatten();
            answers.filter(|answer| of(answer)).count()
        };
        let done = count(|answer| matches!(answer, Answer::Done));
        // What a cancel left out is not a failure of its own.
        let unsent = count(|answer| *answer == Answer::Failed(Failure::Stopped));
        let missed = told.len() - done - unsent + left.refused;
        let (one, many) = if events {
            ("event", "events")
        } else {
            ("message", "messages")
        };
        let mut text = format!("Deleted {}", counted(done, one, many));
        if missed > 0 {
            let _ok = write!(text, "; {missed} not deleted");
        }
        if unsent > 0 {
            let _ok = write!(text, "; {unsent} not sent");
        }
        if left.unread > 0 {
            let rooms = counted(left.unread, "room", "rooms");
            let _ok = write!(text, "; {rooms} could not be read, see Tasks");
        }
        if missed + unsent + left.unread == 0 {
            self.notice = Some(text.into());
        } else {
            self.status = Some(StatusLine::failed(text));
        }
    }

    /// Closes the question and gives the keys back to where they were.
    fn close_deleting(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.deleting.question.take() else {
            return;
        };
        question.drop_reading();
        self.data_revision += 1;
        if question.typed.is_some() {
            self.keys_to_composer(question.panel, window, cx);
        } else if self.layout.focused_panel().raw() == question.panel {
            self.activate_sidebar(question.panel, question.sidebar);
            self.sync_focus(window, cx);
        }
        cx.notify();
    }

    /// Closes the question of panel `panel` while its requests go out, which
    /// they do from the background tasks then.
    pub(super) fn leave_deleting(
        &mut self,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let question = self.deleting.question(panel);
        if question.is_some_and(|q| q.running().is_some()) {
            self.close_deleting(window, cx);
        }
    }

    /// The question of the focused panel, or the status line says there is
    /// none.
    fn focused_deleting(&mut self, cx: &mut Context<'_, Self>) -> Option<&Deleting> {
        let panel = self.layout.focused_panel().raw();
        if self.deleting.question(panel).is_none() {
            self.refuse("Refused: no question is waiting", cx);
        }
        self.deleting.question(panel)
    }

    /// `delete_messages::Confirm`.
    fn confirm_deleting(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.focused_deleting(cx) else {
            return;
        };
        match question.stage {
            Stage::Asked if question.dry => self.close_deleting(window, cx),
            Stage::Asked | Stage::Finished if question.offers() => {
                self.keys_from_reason(window, cx);
                self.run_deleting(true, window, cx);
            }
            Stage::Reading => self.refuse("Refused: the messages are still being read", cx),
            Stage::Acting => self.refuse("Refused: the homeserver has not answered yet", cx),
            Stage::Asked | Stage::Finished => {
                self.refuse("Refused: there is nothing to delete here", cx);
            }
        }
    }

    /// `delete_messages::Cancel`.
    fn cancel_deleting(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let Some(question) = self.deleting.question(panel) else {
            return;
        };
        if let Some(task) = question.running() {
            self.end_task(task, cx);
        } else {
            self.close_deleting(window, cx);
        }
    }

    /// `delete_messages::StopReading`.
    fn stop_reading(&mut self, cx: &mut Context<'_, Self>) {
        let Some(question) = self.focused_deleting(cx) else {
            return;
        };
        if question.stage == Stage::Reading {
            question.drop_reading();
            // Whoever ends it early wants to see what was found, also after
            // `--yes`.
            if let Some(question) = self.deleting.question.as_mut() {
                question.yes = false;
            }
        } else {
            self.refuse("Refused: no messages are being read", cx);
        }
    }

    /// The open question, for the snapshot.
    pub(super) fn deleting_snap(&self, cx: &gpui::App) -> Option<DeletingSnap> {
        let q = self.deleting.question.as_ref()?;
        let all = q.all();
        let reads = q.stage == Stage::Reading;
        Some(DeletingSnap {
            panel: q.panel,
            stage: q.stage.name(),
            read: q.read.events,
            messages: if reads { q.read.messages } else { all.messages },
            edits: all.edits,
            going: q.going().all(),
            people: q
                .groups
                .iter()
                .map(|group| DeletedSnap {
                    room: group.by.room.0,
                    user: group.by.user.0,
                    listed: group.all.all(),
                    refused: group.refused,
                    done: group.done,
                    failed: group.failed,
                })
                .collect(),
            missed_rooms: q.missed.len(),
            dry_run: q.dry,
            reason_chars: chars(&q.reason, cx),
        })
    }
}

/// What a search found, each message with who sent it.
pub(super) fn messages_of(found: Vec<Found>, senders: Vec<Sender>) -> Vec<Message> {
    let senders: HashMap<u64, _> = senders
        .into_iter()
        .map(|sender| (sender.user.0, (sender.name, sender.id)))
        .collect();
    let messages = found.into_iter().map(|found| {
        let (name, id) = senders
            .get(&found.by.0)
            .map_or((None, None), |(name, id)| (name.clone(), Some(id.clone())));
        Message {
            by: Target {
                room: found.room,
                user: found.by,
                name,
                id,
            },
            at_ms: found.at_ms,
            edit: found.edit,
            refused: found.refused,
            // It was read by the account itself.
            keys_of: None,
            which: Which::Found(found),
        }
    });
    messages.collect()
}

/// A list nobody has answered for yet.
fn unanswered(messages: Vec<Message>) -> Vec<Listed> {
    let listed = |message| Listed {
        message,
        answer: None,
    };
    messages.into_iter().map(listed).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_counts_messages_and_edits_apart() {
        let words = |messages, edits, events| Amount { messages, edits }.words(events);
        assert_eq!(words(1, 0, false), "1 message");
        assert_eq!(words(2, 1, false), "2 messages and 1 edit");
        assert_eq!(words(0, 3, false), "3 edits");
        assert_eq!(words(2, 0, true), "2 events");
    }

    /// An edit that was left keeps the text, so the step is not done.
    #[test]
    fn a_message_whose_edits_are_left_is_tried_again() {
        let left = Answer::EditsLeft(Failure::Refused);
        assert_eq!(step_of(left).0, Item::Failed);
        assert!(answer_retries(left));
        assert!(!answer_retries(Answer::Refused(DeleteRefusal::Gone)));
        assert!(!answer_retries(Answer::Done));
    }
}
