// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Blocking one device of a person, from the person view
//! ([D444](../../../../docs/architecture.md#decision-records);
//! [verification.md §111](../../../../docs/verification.md#111-person-panel),
//! PV-30 to PV-38).
//!
//! `person::BlockDevice` on a device asks first: whether to block it, or to
//! lift its block, for the view's own account; for every account of the
//! profile it could be done for; or to do the reverse for the others alone.
//! Which way it goes and which accounts an answer covers is the core's answer
//! (`kyubi_core::person::block_button`, `block_covers`), taken when the
//! question is asked: the accounts it names are those that act.
//!
//! An answer starts one act, which each of those accounts carries out in its
//! actor (`PersonCommand::Block`), whatever happens to the view. An account
//! that does not know the device needs a turn in the workspace's queue before
//! it asks its homeserver (`page_turns.rs`, D332). A later act on the same
//! device ends an earlier one. What could not be done stands under the device
//! until then, or until nobody is shown the person any more.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::{Rc, Weak};

use gpui::{AnyElement, Context};
use kyubi_core::account_state::AccountState;
use kyubi_core::person::{BlockAct, BlockFailure, PersonDevice, Trust, block_button, block_covers};
use kyubi_core::person_block::person_button;
use kyubi_matrix::account::device_blocks::{BlockOf, BlockSaid, act_name, failure_name};
use kyubi_matrix::account::identities::IdentityCommand;
use kyubi_matrix::account::person::{DeviceOf, PersonCommand, PersonDetails, PersonRef};
use tokio::sync::oneshot;

use super::Workspace;
use super::people::{listed, plain_name};
use super::person::{Followed, PERSON_VIEW, Whom, actions};
use super::questions::Answer;
use super::status::StatusLine;
use super::timeline_list::Ask;
use crate::accounts::{Reader, Text};
use crate::snapshot::{BlockAskSnap, BlockFailedSnap};

/// What blocking a person with all their devices does, after the question
/// whether to (D1301). In two questions: the person view's and a room's.
pub(super) const BLOCK_ALL: &str = "From your next message on, none of them gets a key to what \
     you send, and neither does a device they add later. They keep what they could already read, \
     and each device is told that you blocked it. Anybody else in the room can still pass on \
     what they read, and some apps do so by themselves. You still see what is sent from them. \
     To verify somebody later, first unblock the device you compare with.";

/// How far one account got with an act.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    /// Its actor was told.
    Told,
    /// It does not know the device, and waits for its turn to ask for it, or
    /// for the answer.
    Asks,
    /// It could not do it.
    Failed(Why),
}

/// Why an account could not do it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Why {
    /// What its actor said.
    Said(BlockFailure),
    /// It has stopped.
    Stopped,
    /// It could take no turn.
    NoTurn,
}

impl Why {
    /// In words, after the account's name.
    const fn text(self) -> &'static str {
        match self {
            Self::Said(BlockFailure::Offline) => "it is offline and does not know the device yet",
            Self::Said(BlockFailure::RequestFailed) => "its homeserver did not answer",
            Self::Said(BlockFailure::NotListed) => "its homeserver does not list the device",
            Self::Said(BlockFailure::Store) => "its own data could not be read or written",
            Self::Stopped => "it has stopped",
            Self::NoTurn => "it could not ask its homeserver",
        }
    }

    /// For a snapshot.
    const fn name(self) -> &'static str {
        match self {
            Self::Said(failure) => failure_name(failure),
            Self::Stopped => "stopped",
            Self::NoTurn => "no_turn",
        }
    }
}

/// The accounts that are not done with an act, by their place.
pub(super) type Parts = RefCell<BTreeMap<usize, Part>>;

/// The latest act on a device that is not done.
struct Run {
    id: u64,
    act: BlockAct,
    /// Held weakly by the turns it waits for, which end with it.
    parts: Rc<Parts>,
}

/// The acts on people's devices, and the window's numbers for those devices.
#[derive(Default)]
pub(super) struct DeviceBlocks {
    runs: HashMap<BlockOf, Run>,
    /// The number of the last act.
    last: u64,
    numbers: HashMap<BlockOf, u64>,
}

/// A question about one device.
pub(super) struct BlockAsk {
    of: BlockOf,
    /// What the view's account knew of the device then.
    facts: PersonDevice,
    act: BlockAct,
    /// The accounts of the profile the act could be done for, the view's own
    /// first of all among them.
    all: Vec<usize>,
    /// The others for which the reverse could be done.
    others: Vec<usize>,
}

impl BlockAsk {
    /// What an answer does.
    const fn does(&self, answer: BlockAnswer) -> BlockAct {
        match answer {
            BlockAnswer::Here | BlockAnswer::All => self.act,
            BlockAnswer::Others => reverse(self.act),
        }
    }
}

/// An answer to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BlockAnswer {
    /// The act, for the view's own account.
    Here,
    /// The act, for all of them.
    All,
    /// The reverse, for the others alone.
    Others,
}

const fn reverse(act: BlockAct) -> BlockAct {
    match act {
        BlockAct::Set => BlockAct::Lift,
        BlockAct::Lift => BlockAct::Set,
    }
}

const fn verb(act: BlockAct) -> &'static str {
    match act {
        BlockAct::Set => "Block",
        BlockAct::Lift => "Unblock",
    }
}

/// What the status line says once an act is done.
const fn ended(act: BlockAct) -> &'static str {
    match act {
        BlockAct::Set => "The block is set",
        BlockAct::Lift => "The block is lifted",
    }
}

/// The device as every account of the profile is asked about it.
fn block_of(details: &PersonDetails, device: &DeviceOf) -> BlockOf {
    BlockOf {
        who: details.who.clone(),
        device: device.handle(),
    }
}

impl DeviceBlocks {
    /// Gives each of a person's devices its number.
    pub(super) fn number(&mut self, details: &PersonDetails) {
        for device in &details.devices {
            let next = u64::try_from(self.numbers.len()).unwrap_or(u64::MAX) + 1;
            let of = block_of(details, device);
            self.numbers.entry(of).or_insert(next);
        }
    }

    /// The window's number for a device.
    pub(super) fn number_of(&self, details: &PersonDetails, device: &DeviceOf) -> u64 {
        let number = self.numbers.get(&block_of(details, device));
        number.copied().unwrap_or(0)
    }

    /// Forgets what account `index` had not done, as it left the window.
    fn forget_account(&mut self, index: usize) {
        for run in self.runs.values() {
            run.parts.borrow_mut().remove(&index);
        }
        self.runs.retain(|_, run| !run.parts.borrow().is_empty());
    }

    /// Whether anything is left to do or to say.
    #[cfg(test)]
    pub(super) fn holds_anything(&self) -> bool {
        !self.runs.is_empty()
    }
}

impl Workspace {
    /// Forgets the acts of people nobody is shown any more that only have
    /// failures left to say.
    pub(super) fn reconcile_blocks(&mut self) {
        let shown: Vec<_> = self
            .person
            .people
            .values()
            .filter_map(|held| match held {
                Followed::Read(details) => Some(details.who.clone()),
                Followed::Asked(_) | Followed::Unknown => None,
            })
            .collect();
        self.blocks.runs.retain(|of, run| {
            let parts = run.parts.borrow();
            shown.contains(&of.who) || parts.values().any(|part| !matches!(part, Part::Failed(_)))
        });
        if self.person.people.is_empty() && self.blocks.runs.is_empty() {
            self.blocks.numbers.clear();
        }
    }

    /// Forgets what account `index` had not done.
    pub(super) fn forget_blocks_of(&mut self, index: usize) {
        self.blocks.forget_account(index);
    }

    /// Whether each account of the window blocks a device, as far as is known.
    fn blocked_by(&self, whom: Whom, details: &PersonDetails, device: &DeviceOf) -> Vec<bool> {
        (0..self.accounts.len())
            .map(|account| {
                if account == whom.0 {
                    device.facts.trust == Trust::Blocked
                } else {
                    self.through
                        .seen(account, &details.who)
                        .is_some_and(|seen| seen.names.blocked.contains(&device.id))
                }
            })
            .collect()
    }

    /// What a press on a device's button does; none where it has no button.
    pub(super) fn block_act(&self, details: &PersonDetails, device: &DeviceOf) -> Option<BlockAct> {
        block_button(&self.locals(&details.who), device.facts)
    }

    /// What the button for all devices of a person does; none where they have
    /// no such button, or whether they are blocked is not known.
    pub(super) fn block_all_act(&self, details: &PersonDetails) -> Option<BlockAct> {
        person_button(details.own, &self.locals(&details.who), details.blocked?)
    }

    /// Blocks the person of view `whom` with all their devices, or lifts the
    /// block, for the view's own account.
    pub(super) fn block_all(&mut self, whom: Whom, act: BlockAct, cx: &mut Context<'_, Self>) {
        let (done, stored) = oneshot::channel();
        let command = IdentityCommand::BlockPerson {
            who: whom.1.user,
            act,
            done,
        };
        self.settle_identity(whom.0, command, stored, Some(ended(act)), cx);
    }

    /// The account a question is about, where there are several.
    pub(super) fn through_account(&self, reader: Reader, account: usize) -> String {
        if self.several_accounts() {
            format!(" for {}", self.names_of_accounts(reader, &[account]))
        } else {
            String::new()
        }
    }

    /// The words of the question about all devices of a person.
    pub(super) fn block_all_words(
        &self,
        whom: Whom,
        details: &PersonDetails,
        act: BlockAct,
    ) -> Text {
        let own = details.name.as_deref().map(plain_name);
        let person = own.unwrap_or_else(|| "this person".to_owned());
        Text::new(|reader| {
            let through = self.through_account(reader, whom.0);
            let does = match act {
                BlockAct::Set => BLOCK_ALL,
                BlockAct::Lift => {
                    "From your next message on, they get the keys to what you send as before. \
                     This also lifts each block you set on one of their devices alone."
                }
            };
            format!("{} all devices of {person}{through}? {does}", verb(act))
        })
    }

    /// Draws that question in panel `p`.
    pub(super) fn draw_block_all(
        &self,
        p: u64,
        whom: Whom,
        details: &PersonDetails,
        act: BlockAct,
    ) -> AnyElement {
        let answers = vec![
            Answer::strong("here", verb(act).to_owned(), actions::BlockHere),
            Answer::cancel(actions::CancelBlock),
        ];
        self.ask(
            p,
            &format!("kyubi.panel.{PERSON_VIEW}.{p}.block"),
            self.block_all_words(whom, details, act),
            answers,
            &self.drawn_ids([whom.0]),
        )
    }

    /// Whether a block can be set on a device at all, as the profile's
    /// accounts stand now: not on one of the user's own.
    fn may_block(&self, who: &PersonRef, facts: PersonDevice) -> bool {
        let unblocked = PersonDevice {
            trust: Trust::Unset,
            ..facts
        };
        block_button(&self.locals(who), unblocked) == Some(BlockAct::Set)
    }

    /// Whether an answer would block a device that has turned out to be the
    /// user's own since the question was asked: an account of the profile
    /// said who it is, or one joined.
    pub(super) fn block_is_on_own(&self, ask: &BlockAsk, answer: BlockAnswer) -> bool {
        ask.does(answer) == BlockAct::Set && !self.may_block(&ask.of.who, ask.facts)
    }

    /// The question for a device of `whom`, where it has a button.
    pub(super) fn block_ask(
        &self,
        whom: Whom,
        details: &PersonDetails,
        device: &DeviceOf,
    ) -> Option<BlockAsk> {
        let act = self.block_act(details, device)?;
        let accounts = self.locals(&details.who);
        let seen = self.shared_with(whom).map_or(&[][..], |with| &with.entries);
        let blocks = self.blocked_by(whom, details, device);
        let covers = |act| block_covers(act, whom.0, &accounts, seen, &blocks);
        let back = reverse(act);
        let mut others = covers(back);
        others.retain(|account| *account != whom.0);
        if back == BlockAct::Set && !self.may_block(&details.who, device.facts) {
            others.clear();
        }
        Some(BlockAsk {
            of: block_of(details, device),
            facts: device.facts,
            act,
            all: covers(act),
            others,
        })
    }

    /// The accounts an answer covers, without one that left since the question
    /// was asked.
    fn covered(&self, account: usize, ask: &BlockAsk, answer: BlockAnswer) -> Vec<usize> {
        let mut covered = match answer {
            BlockAnswer::Here => vec![account],
            BlockAnswer::All => ask.all.clone(),
            BlockAnswer::Others => ask.others.clone(),
        };
        covered.retain(|at| self.accounts.get(*at).is_some_and(|model| !model.removed));
        covered
    }

    /// Whether the question has the answer `answer`: the last two only where
    /// they cover another account.
    pub(super) fn block_offers(&self, account: usize, ask: &BlockAsk, answer: BlockAnswer) -> bool {
        let covered = self.covered(account, ask, answer).len();
        match answer {
            BlockAnswer::Here => true,
            BlockAnswer::All => covered > 1,
            BlockAnswer::Others => covered > 0,
        }
    }

    /// Carries out an answer to a question that account `account`'s view
    /// asked.
    pub(super) fn block_answered(
        &mut self,
        account: usize,
        ask: &BlockAsk,
        answer: BlockAnswer,
        cx: &mut Context<'_, Self>,
    ) {
        let act = ask.does(answer);
        let accounts = self.covered(account, ask, answer);
        if accounts.is_empty() {
            return;
        }
        let of = &ask.of;
        if let Some(earlier) = self.blocks.runs.remove(of) {
            let waiting = earlier.parts.borrow();
            for at in waiting.keys().filter(|at| !accounts.contains(at)) {
                // A stopped actor does nothing more anyway.
                let _stopped = self.tell_person(*at, PersonCommand::EndBlock { of: of.clone() });
            }
        }
        self.blocks.last += 1;
        let id = self.blocks.last;
        let told = accounts.into_iter().map(|at| {
            let command = PersonCommand::Block {
                of: of.clone(),
                act,
                id,
                online: self.is_syncing(at),
            };
            let part = if self.tell_person(at, command) {
                Part::Told
            } else {
                Part::Failed(Why::Stopped)
            };
            (at, part)
        });
        let parts = Rc::new(RefCell::new(told.collect()));
        self.blocks.runs.insert(of.clone(), Run { id, act, parts });
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    fn is_syncing(&self, account: usize) -> bool {
        let model = self.accounts.get(account);
        model.is_some_and(|model| model.state == AccountState::Syncing)
    }

    /// Takes what `account` said of its part in act `id`.
    pub(super) fn block_said(
        &mut self,
        account: usize,
        (of, id, said): (BlockOf, u64, BlockSaid),
        cx: &mut Context<'_, Self>,
    ) {
        let Some(run) = self.blocks.runs.get(&of).filter(|run| run.id == id) else {
            return;
        };
        let act = run.act;
        let parts = Rc::clone(&run.parts);
        if !parts.borrow().contains_key(&account) {
            return;
        }
        match said {
            BlockSaid::Done => {
                parts.borrow_mut().remove(&account);
            }
            BlockSaid::NeedsTurn => {
                parts.borrow_mut().insert(account, Part::Asks);
                let ask = Ask::Block {
                    account,
                    of: Box::new(of.clone()),
                    id,
                    parts: Rc::downgrade(&parts),
                };
                self.ask_in_turn(vec![ask], cx);
            }
            BlockSaid::Failed(failure) => {
                let why = Part::Failed(Why::Said(failure));
                parts.borrow_mut().insert(account, why);
            }
        }
        self.block_ended(&of, act, &parts);
        self.data_revision += 1;
        cx.notify();
    }

    /// Says in the status line how an act ended, once every account is done
    /// with it. Failures are said under the device, and in the status line
    /// where no view shows it.
    fn block_ended(&mut self, of: &BlockOf, act: BlockAct, parts: &Parts) {
        let parts = parts.borrow();
        if parts.is_empty() {
            self.blocks.runs.remove(of);
            self.status = Some(ended(act).into());
        } else if parts.values().all(|part| matches!(part, Part::Failed(_))) {
            let what = match (act, parts.len()) {
                (BlockAct::Set, 1) => "One of your accounts could not block the device",
                (BlockAct::Set, _) => "Some of your accounts could not block the device",
                (BlockAct::Lift, 1) => "One of your accounts could not unblock the device",
                (BlockAct::Lift, _) => "Some of your accounts could not unblock the device",
            };
            self.status = Some(StatusLine::failed(what));
            self.reconcile_blocks();
        }
    }

    /// `account`'s turn to ask for the device has come.
    pub(super) fn block_turn(
        &mut self,
        account: usize,
        (of, id): (BlockOf, u64),
        parts: &Weak<Parts>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(parts) = parts.upgrade() else {
            return;
        };
        if !parts.borrow().contains_key(&account) {
            return;
        }
        let command = PersonCommand::BlockTurn {
            of: of.clone(),
            id,
            online: self.is_syncing(account),
        };
        if !self.tell_person(account, command) {
            let stopped = Part::Failed(Why::Stopped);
            parts.borrow_mut().insert(account, stopped);
            let act = self.blocks.runs.get(&of).map(|run| run.act);
            if let Some(act) = act {
                self.block_ended(&of, act, &parts);
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The names of `accounts` for `reader`.
    fn names_of_accounts(&self, reader: Reader, accounts: &[usize]) -> String {
        let models = accounts.iter().filter_map(|at| self.accounts.get(*at));
        let names: Vec<String> = models.map(|model| model.name(reader).to_owned()).collect();
        listed(&names)
    }

    /// The identifiers that text naming `accounts` draws (D123).
    pub(super) fn drawn_ids(&self, accounts: impl IntoIterator<Item = usize>) -> Vec<&str> {
        accounts
            .into_iter()
            .filter_map(|at| self.accounts.get(at)?.drawn_id())
            .collect()
    }

    /// Which other accounts block a device of `whom`, and how far an act on it
    /// got, a line each, with the accounts it names.
    pub(super) fn block_notes(
        &self,
        whom: Whom,
        details: &PersonDetails,
        device: &DeviceOf,
    ) -> Vec<(Text, Vec<usize>)> {
        let mut notes = Vec::new();
        let blocks = self.blocked_by(whom, details, device);
        let by: Vec<usize> = (0..blocks.len())
            .filter(|at| *at != whom.0 && blocks.get(*at) == Some(&true))
            .filter(|at| self.accounts.get(*at).is_some_and(|model| !model.removed))
            .collect();
        if !by.is_empty() {
            let also = if blocks.get(whom.0) == Some(&true) {
                "Also blocked by"
            } else {
                "Blocked by"
            };
            let text =
                Text::new(|reader| format!("{also} {}", self.names_of_accounts(reader, &by)));
            notes.push((text, by));
        }
        let Some(run) = self.blocks.runs.get(&block_of(details, device)) else {
            return notes;
        };
        let parts = run.parts.borrow();
        let asks: Vec<usize> = parts
            .iter()
            .filter(|(_, part)| **part == Part::Asks)
            .map(|(at, _)| *at)
            .collect();
        if !asks.is_empty() {
            let text = Text::new(|reader| {
                let names = self.names_of_accounts(reader, &asks);
                format!("Asking for the device before it can be blocked: {names}")
            });
            notes.push((text, asks));
        }
        for (at, part) in parts.iter() {
            let Part::Failed(why) = part else {
                continue;
            };
            let what = match run.act {
                BlockAct::Set => "Not blocked by",
                BlockAct::Lift => "Not unblocked by",
            };
            let text = Text::new(|reader| {
                let name = self.names_of_accounts(reader, &[*at]);
                format!("{what} {name}: {}", why.text())
            });
            notes.push((text, vec![*at]));
        }
        notes
    }

    /// The accounts that wait to ask for a device, and those that failed, for
    /// a snapshot.
    pub(super) fn block_parts(
        &self,
        details: &PersonDetails,
        device: &DeviceOf,
    ) -> (Vec<usize>, Vec<BlockFailedSnap>) {
        let (mut asks, mut failed) = (Vec::new(), Vec::new());
        if let Some(run) = self.blocks.runs.get(&block_of(details, device)) {
            for (at, part) in run.parts.borrow().iter() {
                match part {
                    Part::Told | Part::Asks => asks.push(at + 1),
                    Part::Failed(why) => failed.push(BlockFailedSnap {
                        account: at + 1,
                        why: why.name(),
                    }),
                }
            }
        }
        (asks, failed)
    }

    /// The accounts that block a device, as snapshots name them.
    pub(super) fn blockers(
        &self,
        whom: Whom,
        details: &PersonDetails,
        device: &DeviceOf,
    ) -> Vec<usize> {
        let blocks = self.blocked_by(whom, details, device);
        let by = blocks.iter().enumerate().filter(|(_, blocks)| **blocks);
        by.map(|(at, _)| at + 1).collect()
    }

    /// The question's words. They say what a block does and what it does not.
    fn block_words(&self, whom: Whom, details: &PersonDetails, ask: &BlockAsk) -> Text {
        let own = details.name.as_deref().map(plain_name);
        let person = own.unwrap_or_else(|| "this person".to_owned());
        let mut devices = details.devices.iter();
        let device = devices
            .find(|device| block_of(details, device) == ask.of)
            .and_then(|device| self.device_name(whom, device))
            .map_or_else(|| "this device".to_owned(), |(name, _)| format!("“{name}”"));
        let all = self.covered(whom.0, ask, BlockAnswer::All);
        let others = self.covered(whom.0, ask, BlockAnswer::Others);
        Text::new(|reader| {
            let act = verb(ask.act);
            let through = self.through_account(reader, whom.0);
            let mut words = vec![format!("{act} {device} of {person}{through}?")];
            words.push(
                match ask.act {
                    BlockAct::Set => {
                        "From your next message on, it gets no key to what you send. It keeps \
                         what it could already read, and it is told that you blocked it. The \
                         person's other devices, or anybody else in the room, can still pass on \
                         what they read, and some apps do so by themselves."
                    }
                    BlockAct::Lift => {
                        "From your next message on, it gets the keys to what you send as before."
                    }
                }
                .to_owned(),
            );
            if all.len() > 1 {
                let names = self.names_of_accounts(reader, &all);
                words.push(match ask.act {
                    BlockAct::Set => format!(
                        "All of your accounts means {names}: {person} can see that each of \
                         them blocked it, and may take them to be one person's."
                    ),
                    BlockAct::Lift => format!("It is blocked by {names}."),
                });
            }
            if !others.is_empty() {
                let names = self.names_of_accounts(reader, &others);
                words.push(match (ask.act, others.len()) {
                    (BlockAct::Set, 1) => format!("{names} already does."),
                    (BlockAct::Set, _) => format!("{names} already do."),
                    (BlockAct::Lift, 1) => format!("{names} does not block it."),
                    (BlockAct::Lift, _) => format!("{names} do not block it."),
                });
            }
            words.join(" ")
        })
    }

    /// Draws the question of panel `p`.
    pub(super) fn draw_block_ask(
        &self,
        p: u64,
        whom: Whom,
        details: &PersonDetails,
        ask: &BlockAsk,
    ) -> AnyElement {
        let all = self.covered(whom.0, ask, BlockAnswer::All);
        let others = self.covered(whom.0, ask, BlockAnswer::Others);
        let here = if self.several_accounts() {
            Text::new(|reader| {
                let name = self.names_of_accounts(reader, &[whom.0]);
                format!("{} for {name}", verb(ask.act))
            })
        } else {
            verb(ask.act).to_owned().into()
        };
        let mut answers = vec![Answer::strong("here", here, actions::BlockHere)];
        if self.block_offers(whom.0, ask, BlockAnswer::All) {
            let text = format!("{} for all {} accounts", verb(ask.act), all.len());
            answers.push(Answer::plain("all", text, actions::BlockForAll));
        }
        if self.block_offers(whom.0, ask, BlockAnswer::Others) {
            let does = verb(reverse(ask.act));
            let text = Text::new(|reader| match others.as_slice() {
                [other] => format!("{does} for {}", self.names_of_accounts(reader, &[*other])),
                others => format!("{does} for the {} others", others.len()),
            });
            answers.push(Answer::plain("others", text, actions::BlockForOthers));
        }
        answers.push(Answer::cancel(actions::CancelBlock));
        let named = [whom.0].into_iter().chain(all).chain(others);
        self.ask(
            p,
            &format!("kyubi.panel.{PERSON_VIEW}.{p}.block"),
            self.block_words(whom, details, ask),
            answers,
            &self.drawn_ids(named),
        )
    }

    /// The question of person view `whom`, for a snapshot.
    pub(super) fn block_ask_snap(
        &self,
        whom: Whom,
        details: &PersonDetails,
        ask: &BlockAsk,
    ) -> BlockAskSnap {
        let places = |answer| {
            let covered = self.covered(whom.0, ask, answer);
            covered.into_iter().map(|at| at + 1).collect()
        };
        BlockAskSnap {
            device: Some(self.blocks.numbers.get(&ask.of).copied().unwrap_or(0)),
            act: act_name(ask.act),
            all: places(BlockAnswer::All),
            others: places(BlockAnswer::Others),
            text: self.block_words(whom, details, ask).label,
        }
    }
}

impl BlockAsk {
    /// Whether it is about `device`.
    pub(super) fn is_about(&self, details: &PersonDetails, device: &DeviceOf) -> bool {
        self.of == block_of(details, device)
    }
}
