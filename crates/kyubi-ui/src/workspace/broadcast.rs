// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sending one message to several rooms
//! ([features-and-mscs.md](../../../../docs/features-and-mscs.md#sending-to-several-rooms);
//! D132).
//!
//! `broadcast::Open`, the broadcast module's action, asks the view host for
//! this. It goes through up to four steps:
//!
//! 1. Each account of the window's profile is asked for its rooms, from its
//!    local state alone (`BroadcastCommand::Rooms`).
//! 2. The user ticks rooms in the picker (`broadcast_tree.rs`,
//!    `broadcast_view.rs`). A flag of the command names them instead.
//! 3. The accounts that will send are asked again, since a room can change
//!    while the picker is open, and which of the rooms ask before a send
//!    (`BroadcastCommand::Quiet`). The core's `plan` then says whether the
//!    message goes, asks first or does not go.
//! 4. The core's `Run` names the rooms to send to: one at a time within an
//!    account, all accounts together. Each send is one
//!    `BroadcastCommand::Send`, through that account's own actor and its
//!    send-as check.
//!
//! A file goes the same way from its review dialog
//! (`attachment_review.rs`), with its caption as the message: it was
//! processed and shown there once, and each account uploads it for itself
//! (D232).
//!
//! A forwarded message goes this way too (D235): the list it is forwarded
//! from (`forward.rs`) has its rooms and their ticks from here, and the
//! steps from the third on are the same.
//!
//! Everything decided over plain data is the core's
//! (`kyubi_core::broadcast`, BR-1 to BR-20). Nothing of a run is written to
//! disk or logged but counts: which rooms one message reached links the
//! accounts it went through.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AppContext as _, Context, Entity, EntityId, FocusHandle, Focusable as _, Global, Role,
    ScrollStrategy, Subscription, UniformListScrollHandle, Window,
};
use gpui_base::input::{InputAccessibility, InputEvent, InputState};
use kyubi_core::account_state::AccountState;
use kyubi_core::broadcast::{
    self as rules, Barred, Calls, Checks, ConfirmAccounts, Heard, KeepsOut, Listed, Next, PanelAt,
    Plan, Planned, Question, Refusal, Relations, Run, Selection, Target, TargetFacts, Told,
};
use kyubi_core::layout::{AcctRef, Drawn, NodeId, NodeView, PanelId, Region};
use kyubi_core::navigator::Step;
use kyubi_core::send::PrivacyRead;
use kyubi_core::tasks::Item;
use kyubi_feature_api::ModuleId;
use kyubi_feature_api::host::{Broadcast, HostError};
use kyubi_matrix::account::actor::{AccountHandle, Command, SendError};
use kyubi_matrix::account::attachments::{NotSent, ReviewedFile};
use kyubi_matrix::account::broadcast::{
    BroadcastCommand, BroadcastError, BroadcastRoom, BroadcastSend, KeptOut, reply,
};
use kyubi_matrix::account::long_messages::fits_every;
use kyubi_matrix::account::mentions::DraftText;
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::send_as::SendAs;
use kyubi_matrix::account::threads::{ThreadError, ThreadKey};
use kyubi_matrix::log_events;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::{self, BroadcastAccounts, BroadcastPreselect};
use kyubi_settings::store::Context as SettingsContext;

use super::broadcast_tree::{
    AccountRooms, Entry, Kind, Leaf, Panels, Shown, TargetKey, Tree, acct_ref, index, key,
};
use super::forward::Picked;
use super::staged::InPlace as _;
use super::status::{Serial, StatusLine};
use super::tasks::{About, What};
use super::{PanelKind, Workspace, draft_text, move_in, nav_style, slash};
use crate::accounts::{Reader, Text};
use crate::palette::fold;
use crate::picture::Picture;
use crate::settings::SettingsGlobal;

/// The picker's, the question's and the run's actions.
pub mod actions {
    use schemars::JsonSchema;
    use serde::{Deserialize, Serialize};

    /// Which open panels `CheckRelation` ticks.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "kebab-case")]
    pub enum Relation {
        /// Those of the tab group you are writing in.
        Group,
        /// The one each tab group shows.
        Shown,
        /// Every one of the window.
        Open,
    }

    /// Tick the rooms and threads open in the window.
    #[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema, gpui::Action)]
    #[expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the arguments are plain values"
    )]
    #[action(namespace = broadcast)]
    #[serde(deny_unknown_fields)]
    pub struct CheckRelation {
        /// Which of them.
        pub relation: Relation,
    }

    /// Act on a row of the list of rooms by its place, as a click does.
    #[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema, gpui::Action)]
    #[expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the arguments are plain values"
    )]
    #[action(namespace = broadcast)]
    #[serde(deny_unknown_fields)]
    pub struct Press {
        /// The row's place in the list, from 0.
        pub row: usize,
        /// Fold or unfold it instead of ticking it.
        #[serde(default)]
        pub fold: bool,
    }

    gpui::actions!(
        broadcast,
        [
            /// Select the next row.
            SelectNext,
            /// Select the row before.
            SelectPrev,
            /// Tick or untick the row, and select the next.
            Toggle,
            /// Tick or untick the row, and select the one before.
            ToggleBack,
            /// Fold the row, or select the one it stands under.
            Fold,
            /// Unfold the row.
            Unfold,
            /// Tick every room the filter found, or untick them all.
            ToggleMatches,
            /// Untick every room.
            Clear,
            /// Send to the ticked rooms, or ask first.
            Send,
            /// Close without sending.
            Cancel,
            /// Send to the rooms the question names.
            Confirm,
            /// Go back from the question without sending.
            Decline,
            /// Stop sending: rooms not reached yet get nothing.
            Stop,
            /// Send again to the rooms the message did not reach.
            RetryFailed,
            /// Forget the rooms the message did not reach.
            DismissFailed,
        ]
    );
}

/// How long the accounts have to name their rooms. The answer is read from
/// the local store, so an account that has not given one by then is starting,
/// or busy with its homeserver, and the others do not wait for it.
const ANSWER_WAIT: Duration = Duration::from_secs(3);

/// The profiles with a run that has not ended, across every window.
#[derive(Default)]
struct Sending(HashMap<String, (EntityId, u64)>);

impl Global for Sending {}

impl Sending {
    /// The run `run` has ended. Another's stays: a window that closed may
    /// hear of its last sends long after.
    fn end(&mut self, profile: &str, run: (EntityId, u64)) {
        if self.0.get(profile) == Some(&run) {
            self.0.remove(profile);
        }
    }
}

/// A joined room of an account, with the window's number for it.
struct Known {
    /// The same for one room through every account.
    number: u64,
    key: RoomKey,
    name: String,
    direct: bool,
    space: bool,
    upgraded: bool,
    encrypted: bool,
    clear: bool,
    may_send_message: bool,
    may_send_encrypted: bool,
    may_notify: bool,
    /// Whether the account only reads there (D350), and so for the room's
    /// threads, whose settings may differ.
    read_only: bool,
    threads_read_only: bool,
    /// What the account read of `writing.several_rooms.keep_out` there (D237).
    keep_out: PrivacyRead,
    /// Whether it is a space the room is in that keeps it out.
    out_by_space: bool,
}

impl Known {
    /// Whether the account only reads where `target` is.
    fn reads_only(&self, target: Target) -> bool {
        if target.thread.is_some() {
            self.threads_read_only
        } else {
            self.read_only
        }
    }
}

/// What the accounts answered, by account and by the account's own key.
type Rooms = HashMap<usize, HashMap<u64, Known>>;

/// Where a broadcast's rooms come from.
enum Origin {
    /// The user ticks them.
    Picker,
    /// The command's flags named them.
    Flag(Relations),
    /// The user ticks them in the list a message is forwarded from
    /// (`forward.rs`, D235), which draws them; this one is only read.
    List {
        /// What was ticked before the accounts had told of their rooms.
        early: Vec<(usize, RoomKey)>,
    },
    /// They are those ticked there.
    Forward {
        targets: Vec<Target>,
        /// The message or messages, to choose the rooms again.
        message: Option<Picked>,
    },
    /// They are those a run did not reach.
    Again {
        targets: Vec<Target>,
        /// What the run was planned with.
        composer: Option<AcctRef>,
    },
}

/// A file on its way to several rooms, as its review dialog showed it
/// (D232).
#[derive(Clone)]
pub(super) struct SeveralFile {
    /// The file and what the user chose for it.
    pub(super) file: ReviewedFile,
    /// The item's number, by which its dialog knows it.
    pub(super) handle: u64,
    /// The name it is sent under.
    pub(super) name: String,
    /// Its type and size, in words.
    pub(super) is: String,
    /// What was found in it and is still there, in words.
    pub(super) holds: Vec<&'static str>,
    /// A small picture of what is uploaded, where there is one.
    pub(super) picture: Option<Rc<Picture>>,
}

/// A room ticked in the list a message is forwarded from.
#[derive(Clone)]
pub(super) struct ForwardRoom {
    pub(super) target: Target,
    pub(super) account: usize,
    pub(super) room: RoomKey,
    pub(super) name: String,
}

/// How far a broadcast is.
enum Stage {
    /// The accounts are asked for their rooms.
    Reading,
    /// The user ticks rooms.
    Picking,
    /// The rooms are read again before the plan.
    Checking,
    /// The user is asked.
    Asking(Question),
    /// The user said yes, and the rooms are read once more.
    Confirming(Question),
}

/// A broadcast that has not started to send.
pub(super) struct Flow {
    id: u64,
    profile: String,
    origin: Origin,
    composer: AcctRef,
    panel: PanelId,
    /// What is sent. It never holds a key of the composer's account, which
    /// would name somebody else to another one.
    text: DraftText,
    /// The message as the composer's account wrote it, until that account
    /// has said whom it mentions in a way all of them can send (D236).
    uncarried: Option<DraftText>,
    /// The account the message was written in, whose links it holds.
    author: AcctRef,
    /// Whom it notifies in each target, as the picker or the question last
    /// said. A target neither showed is not in it (BR-15).
    said: HashMap<TargetKey, Calls>,
    /// The file it sends, whose caption is the text.
    file: Option<SeveralFile>,
    /// What the composer held, to clear when the run starts.
    draft: Option<DraftText>,
    /// Whether the draft was a reply, which a broadcast is not.
    pub(super) was_reply: bool,
    stage: Stage,
    rooms: Rooms,
    /// What each account last read of `writing.several_rooms.keep_out`, by room. It is
    /// kept while the account is asked again.
    told: HashMap<usize, HashMap<u64, PrivacyRead>>,
    /// The accounts that were asked for that and have not answered (D237).
    /// They are asked again with every later asking.
    pub(super) silent: BTreeSet<usize>,
    /// The rooms that these keep out, for every account of the profile
    /// (D237).
    kept_out: HashMap<u64, KeepsOut>,
    /// Those that a tick on several rooms, a flag or a retry passed over.
    passed: BTreeSet<u64>,
    /// Which asking of the accounts is out, and how many answers it waits
    /// for.
    round: u64,
    pending: usize,
    /// The rooms known not to ask before a send, each for itself or (true)
    /// for its threads.
    quiet: HashSet<(usize, u64, bool)>,
    selection: Selection,
    /// The rooms a flag or a retry named that cannot receive.
    left_out: usize,
    /// The rooms the last tick left with the account they had.
    pub(super) left_first: usize,
    /// What the picker says of the last step.
    pub(super) note: Option<String>,
    pub(super) tree: Tree,
    pub(super) shown: Shown,
    folded: HashSet<u64>,
    query: Vec<u32>,
    /// The selected row, as a place in `shown`.
    pub(super) cursor: usize,
    pub(super) filter: Entity<InputState>,
    _changes: Subscription,
    pub(super) scroll: UniformListScrollHandle,
    /// The question's focus.
    pub(super) asking: FocusHandle,
    /// Where focus was.
    back: Option<FocusHandle>,
    /// Whether the picker or the question has had the keys, which then have
    /// to be given back.
    took_keys: bool,
    marks: RefCell<HashMap<usize, Mark>>,
}

/// What a row's checkbox shows.
#[derive(Clone, Copy)]
pub(super) struct Mark {
    pub(super) checks: Checks,
    /// How many of the rooms under it are ticked, and how many there are.
    pub(super) held: usize,
    pub(super) of: usize,
}

impl Flow {
    /// Whether the picker is drawn.
    pub(super) fn picks(&self) -> bool {
        matches!(self.origin, Origin::Picker) && self.question().is_none()
    }

    /// The question asked, if one is.
    pub(super) fn question(&self) -> Option<&Question> {
        match &self.stage {
            Stage::Asking(question) | Stage::Confirming(question) => Some(question),
            Stage::Reading | Stage::Picking | Stage::Checking => None,
        }
    }

    /// Whether it waits for the accounts.
    pub(super) fn waits(&self) -> bool {
        matches!(
            self.stage,
            Stage::Reading | Stage::Checking | Stage::Confirming(_)
        )
    }

    /// Whether the rooms are not here yet.
    pub(super) fn reads(&self) -> bool {
        matches!(self.stage, Stage::Reading)
    }

    /// Whether an answer the user gave no picker for is being prepared:
    /// nothing is drawn, and the keys stay where they are.
    fn hidden(&self) -> bool {
        !self.picks() && self.question().is_none()
    }

    /// How many rooms are ticked in the list a message is forwarded from.
    pub(super) fn ticks(&self) -> usize {
        match &self.origin {
            Origin::List { early } if self.reads() => early.len(),
            _ => self.targets().len(),
        }
    }

    /// The targets ticked.
    pub(super) fn targets(&self) -> &[Target] {
        self.selection.targets()
    }

    /// Whether the filter field is empty.
    pub(super) fn unfiltered(&self) -> bool {
        self.query.is_empty()
    }

    /// Whether the node at `at` is folded.
    pub(super) fn is_folded(&self, at: usize) -> bool {
        self.query.is_empty()
            && self
                .tree
                .nodes
                .get(at)
                .is_some_and(|n| self.folded.contains(&n.id))
    }

    /// What the checkbox of the node at `at` shows.
    pub(super) fn mark(&self, at: usize) -> Mark {
        if let Some(mark) = self.marks.borrow().get(&at) {
            return *mark;
        }
        let under = self.tree.under(at, &self.shown);
        let mark = Mark {
            checks: self.selection.checks(&under),
            held: under
                .iter()
                .filter(|l| self.selection.holds(l.target()))
                .count(),
            of: under.len(),
        };
        self.marks.borrow_mut().insert(at, mark);
        mark
    }

    /// The message, or the caption of the file.
    pub(super) fn message(&self) -> &str {
        &self.text.text
    }

    /// The file it sends, if it sends one.
    pub(super) fn file(&self) -> Option<&SeveralFile> {
        self.file.as_ref()
    }

    /// How many rooms a flag or a retry left out because they cannot
    /// receive.
    pub(super) fn left_out(&self) -> usize {
        self.left_out
    }

    /// That the rooms passed over are kept out, by their names, if there are
    /// any (D237).
    pub(super) fn passed_text(&self) -> Option<String> {
        passed_text(&self.passed_rooms())
    }

    /// The rooms passed over, each with the accounts that name it.
    fn passed_rooms(&self) -> Vec<Passed> {
        let mut passed: Vec<Passed> = Vec::new();
        for number in &self.passed {
            let mut accounts: Vec<(usize, &str)> = self
                .rooms
                .iter()
                .filter_map(|(at, rooms)| {
                    let room = rooms.values().find(|k| k.number == *number)?;
                    Some((*at, room.name.as_str()))
                })
                .collect();
            accounts.sort_unstable();
            passed.extend(accounts.first().map(|(_, name)| Passed {
                name: (*name).to_owned(),
                accounts: accounts.iter().map(|(at, _)| *at).collect(),
            }));
        }
        passed.sort_by(|a, b| a.name.cmp(&b.name));
        passed
    }

    /// Notes which of `listed` are kept out and so passed over.
    fn pass_over(&mut self, listed: &[Listed]) {
        self.passed.extend(kept_out(listed));
    }

    /// Ticks or unticks all of `listed`, by the core's rule, and notes the
    /// rooms that ticking them passed over.
    fn toggle_all(&mut self, listed: &[Listed], rail: &[AcctRef]) {
        let unticks = self.selection.checks(listed) == Checks::All;
        self.left_first = self.selection.toggle_all(listed, self.composer, rail);
        if unticks {
            for room in kept_out(listed) {
                self.passed.remove(&room);
            }
        } else {
            self.pass_over(listed);
        }
    }

    /// Ticks all of `listed` that can be.
    fn check_all(&mut self, listed: &[Listed], rail: &[AcctRef]) {
        self.left_first = self.selection.check_all(listed, self.composer, rail);
        self.pass_over(listed);
    }

    /// `account` told of its rooms.
    fn hear_rooms(&mut self, account: usize, rooms: HashMap<u64, Known>) {
        self.hear_reads(
            account,
            rooms.values().map(|k| (k.number, k.keep_out)).collect(),
        );
        self.rooms.insert(account, rooms);
    }

    /// `account` told what it read of `writing.several_rooms.keep_out`.
    fn hear_reads(&mut self, account: usize, read: HashMap<u64, PrivacyRead>) {
        self.silent.remove(&account);
        self.told.insert(account, read);
        self.find_kept_out();
    }

    /// Which rooms are kept out follows from what every account last said.
    fn find_kept_out(&mut self) {
        let mut told: HashMap<u64, Vec<Told>> = HashMap::new();
        for (room, read) in self.told.values().flatten() {
            let (room, read) = (*room, *read);
            told.entry(room).or_default().push(Told { room, read });
        }
        self.kept_out = told
            .iter()
            .filter_map(|(room, told)| Some((*room, rules::room_kept_out(told, *room)?)))
            .collect();
        let kept_out = &self.kept_out;
        self.passed.retain(|room| kept_out.contains_key(room));
    }

    /// The asking is over, and `account` has not answered. What it says of
    /// its rooms, those it told of and `joined`, could not be read, but for
    /// one it had said is kept out. Since others may be, every room asks
    /// before the send.
    fn stays_silent(&mut self, account: usize, joined: &[u64]) {
        let told = self.told.entry(account).or_default();
        for room in joined {
            told.entry(*room).or_insert(PrivacyRead::Failed);
        }
        for read in told.values_mut() {
            if *read != PrivacyRead::Value(true) {
                *read = PrivacyRead::Failed;
            }
        }
        self.quiet.clear();
        self.find_kept_out();
    }

    /// Whether saying no to the question leads back to where the rooms were
    /// ticked.
    pub(super) fn goes_back(&self) -> bool {
        match &self.origin {
            Origin::Picker => true,
            Origin::Forward { message, .. } => message.is_some(),
            Origin::Flag(_) | Origin::List { .. } | Origin::Again { .. } => false,
        }
    }

    /// The key and the name of the room a target names.
    pub(super) fn room(&self, target: Target) -> Option<(RoomKey, &str)> {
        self.known(target).map(|k| (k.key, k.name.as_str()))
    }

    /// The room a target names, as its account told of it.
    fn known(&self, target: Target) -> Option<&Known> {
        self.rooms
            .get(&index(target.account)?)?
            .values()
            .find(|k| k.number == target.room)
    }

    /// Why the row of `listed` cannot be ticked, as it says. An account
    /// that only reads in a room is to the core one that may not write.
    pub(super) fn barred_text(&self, listed: Listed) -> Option<&'static str> {
        let why = listed.barred()?;
        let target = listed.target();
        let known = self.known(target);
        let read_only = known.is_some_and(|k| k.reads_only(target));
        let by_space = known.is_some_and(|k| k.out_by_space);
        // Another account of the profile keeps it out for this one too.
        let by_another = known.is_some_and(|k| k.keep_out != PrivacyRead::Value(true));
        Some(match why {
            Barred::CannotSend if read_only => "read-only for this account",
            Barred::KeptOut(KeepsOut::Set) if by_another => {
                "kept out by another account's settings"
            }
            Barred::KeptOut(KeepsOut::Set) if by_space => "kept out by a space it is in",
            _ => barred_text(why),
        })
    }

    /// Whether the message notifies whole rooms (`@room`), where the account
    /// may. A file's caption mentions nobody.
    fn calls_room(&self) -> bool {
        self.file.is_none() && self.text.calls_room()
    }

    /// How many people the message mentions.
    pub(super) fn people(&self) -> usize {
        if self.file.is_some() {
            0
        } else {
            self.text.people()
        }
    }

    /// Whether `@room` stands in the message and will notify nobody in
    /// `target`'s room.
    pub(super) fn mutes_room(&self, target: Target) -> bool {
        self.calls_room() && self.known(target).is_some_and(|k| !k.may_notify)
    }

    /// How many ticked rooms `@room` notifies whole, if the message holds
    /// it.
    pub(super) fn notified(&self) -> Option<usize> {
        self.calls_room().then(|| {
            self.targets()
                .iter()
                .filter(|t| self.known(**t).is_some_and(|k| k.may_notify))
                .count()
        })
    }

    /// Whom the message notifies in `target`. A room whose level is not
    /// known counts as one `@room` notifies, so that a doubt asks.
    fn calls_in(&self, target: Target) -> Calls {
        Calls {
            people: self.people() > 0,
            everyone: self.calls_room() && self.known(target).is_none_or(|k| k.may_notify),
        }
    }

    /// The user sees whom the message notifies in the ticked rooms.
    fn say_calls(&mut self) {
        self.said = self
            .targets()
            .iter()
            .map(|t| (key(*t), self.calls_in(*t)))
            .collect();
    }

    /// Whether the message notifies somebody in `target` whom the user was
    /// not shown there.
    fn calls_unseen(&self, target: Target) -> bool {
        let said = self.said.get(&key(target)).copied();
        rules::calls_unseen(self.calls_in(target), said)
    }

    /// The same of any ticked room.
    fn any_unseen(&self) -> bool {
        self.targets().iter().any(|t| self.calls_unseen(*t))
    }

    /// Whether the list a message is forwarded from draws its rooms.
    pub(super) fn lists(&self) -> bool {
        matches!(self.origin, Origin::List { .. })
    }

    /// The forwarded message and the rooms it was to go to, for them to be
    /// chosen again.
    fn forwarded(&self) -> Option<(Picked, Vec<(usize, RoomKey)>)> {
        let Origin::Forward { targets, message } = &self.origin else {
            return None;
        };
        let rooms = targets
            .iter()
            .filter_map(|t| Some((index(t.account)?, self.room(*t)?.0)))
            .collect();
        Some((message.clone()?, rooms))
    }

    /// What changes with the ticks, the filter or the rooms.
    fn stale(&self) {
        self.marks.borrow_mut().clear();
    }

    /// Works out the rows again, and keeps the selected one selected where
    /// it is still listed.
    fn relist(&mut self) {
        let was = self
            .shown
            .rows
            .get(self.cursor)
            .and_then(|at| self.tree.nodes.get(*at))
            .map(|n| n.id);
        self.shown = self.tree.shown(&self.folded, &self.query);
        let nodes = &self.tree.nodes;
        self.cursor = self
            .shown
            .rows
            .iter()
            .position(|at| nodes.get(*at).map(|n| n.id) == was)
            .unwrap_or_else(|| self.cursor.min(self.shown.rows.len().saturating_sub(1)));
        self.stale();
    }

    /// The node the selected row draws.
    pub(super) fn selected(&self) -> Option<usize> {
        self.shown.rows.get(self.cursor).copied()
    }
}

/// A run and what its sends need. The accounts' handles are taken when it
/// starts, so that no later change of the window's accounts moves a send to
/// another.
struct Running {
    id: u64,
    profile: String,
    run: Run,
    text: DraftText,
    author: AcctRef,
    file: Option<SeveralFile>,
    composer: Option<AcctRef>,
    again: bool,
    accounts: HashMap<u32, (Arc<dyn AccountHandle>, AcctId)>,
    rooms: HashMap<TargetKey, RoomKey>,
    names: HashMap<TargetKey, String>,
    total: usize,
    /// Why each send that failed did.
    whys: HashMap<TargetKey, Why>,
    /// Rooms an earlier run did not reach and this one does not try.
    carried: Vec<Missed>,
    /// How many rooms a flag named that cannot receive.
    left_out: usize,
    /// That others were passed over, by their names (D237).
    passed: Vec<Passed>,
    /// Whether the message was written as a reply, which it is not sent as.
    was_reply: bool,
    /// The background task it is listed as, and which step each room is.
    task: u64,
    places: HashMap<TargetKey, usize>,
}

/// The rooms that did not get a run's message, until the user has it sent
/// again or dismisses it.
pub(super) struct Unsent {
    profile: String,
    composer: Option<AcctRef>,
    text: DraftText,
    /// The account the message was written in, whose links it holds.
    author: AcctRef,
    file: Option<SeveralFile>,
    pub(super) missed: Vec<Missed>,
    /// What the status bar said when the run ended. A failure stays there
    /// until it is dismissed, and goes with this.
    said: Option<Serial>,
    /// The background task of that run.
    task: u64,
}

/// A room or thread that did not get a run's message.
#[derive(Clone)]
pub(super) struct Missed {
    target: Target,
    name: String,
    why: Why,
}

/// Why a room did not get the message, as far as the user can do something
/// about it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Why {
    /// The server did not take it, or could not be reached.
    NotTaken,
    /// It could not receive when the others were sent to again.
    Barred,
    /// An earlier message of the room has not gone out and holds up the
    /// ones after it.
    HeldUp,
    /// The thread was read with another account's keys, and a reply to it
    /// asks first in its own composer (D46).
    AsksThere,
    /// The room's settings refuse a file with what was found in this one.
    RefusesFile,
    /// The system gave no random bytes to name the file of this room by.
    NoName,
    /// Its settings keep it out of messages to several rooms (D237).
    KeptOut,
    /// Whether they do could not be read.
    Unread,
    /// It was not sent, and waits in the room's queue or may, which may still
    /// send it. Sent again, the room would get it twice.
    MayStillGo,
}

impl Why {
    fn of(error: &BroadcastError) -> Self {
        match error {
            BroadcastError::HeldUp => Self::HeldUp,
            BroadcastError::StillQueued => Self::MayStillGo,
            BroadcastError::Thread(ThreadError::NeedsConfirmation) => Self::AsksThere,
            BroadcastError::Refused(SendError::NotSent(NotSent::NoName)) => Self::NoName,
            BroadcastError::Refused(SendError::NotSent(_)) => Self::RefusesFile,
            BroadcastError::KeptOut(KeptOut::Set) => Self::KeptOut,
            BroadcastError::KeptOut(KeptOut::Unread) => Self::Unread,
            _ => Self::NotTaken,
        }
    }

    /// What the status line adds, if more than that it was not sent.
    fn text(self) -> Option<&'static str> {
        match self {
            Self::NotTaken => None,
            Self::Barred => Some("cannot receive it now"),
            Self::HeldUp => Some("an earlier message there has not gone out"),
            Self::AsksThere => Some("reply there yourself"),
            Self::RefusesFile => Some("its settings refuse what was found in the file"),
            Self::NoName => Some("the system gave no random name"),
            Self::KeptOut => Some("kept out by its settings"),
            Self::Unread => Some("its settings could not be read"),
            Self::MayStillGo => Some("it may still go out"),
        }
    }

    /// Whether sending it again is offered.
    fn again(self) -> bool {
        !matches!(
            self,
            Self::MayStillGo | Self::AsksThere | Self::RefusesFile | Self::KeptOut
        )
    }
}

impl Unsent {
    /// Whether any of it can be sent again.
    pub(super) fn again(&self) -> bool {
        self.missed.iter().any(|m| m.why.again())
    }

    /// The rooms by name, at most `most` of them, each with why where that
    /// says more.
    pub(super) fn text(&self, most: usize) -> String {
        let named: Vec<String> = self
            .missed
            .iter()
            .take(most)
            .map(|m| match m.why.text() {
                Some(why) => format!("{} ({why})", m.name),
                None => m.name.clone(),
            })
            .collect();
        let more = self.missed.len().saturating_sub(most);
        if more > 0 {
            format!("Not sent to {} and {more} more", named.join(", "))
        } else {
            format!("Not sent to {}", named.join(", "))
        }
    }
}

/// What the window knows of its broadcasts.
#[derive(Default)]
pub(super) struct Broadcasts {
    pub(super) flow: Option<Box<Flow>>,
    run: Option<Running>,
    pub(super) unsent: Option<Unsent>,
    next: u64,
}

impl Broadcasts {
    /// Whether the picker or the question is over the window and has the
    /// keys.
    pub(super) fn takes_keys(&self) -> bool {
        self.flow.as_ref().is_some_and(|flow| !flow.hidden())
    }

    /// Drops a broadcast that has not started, since the panel it was begun
    /// in is going. Whether there was one, beyond a list of rooms with
    /// nothing ticked.
    pub(super) fn forget_panels(&mut self) -> bool {
        self.flow
            .take()
            .is_some_and(|flow| !flow.lists() || flow.ticks() > 0)
    }

    /// Whether `item`, the file of the review of panel `panel`, is on its way
    /// to the rooms it was forwarded to, and no room has it yet.
    pub(super) fn forwards_file(&self, panel: u64, item: u64) -> bool {
        self.flow.as_ref().is_some_and(|flow| {
            matches!(flow.origin, Origin::Forward { .. })
                && flow.panel.raw() == panel
                && flow.file.as_ref().is_some_and(|file| file.handle == item)
        })
    }

    /// Ends that, since its review was closed: what the user dropped there
    /// goes nowhere.
    pub(super) fn forget_file(&mut self, panel: u64, item: u64) {
        if self.forwards_file(panel, item) {
            self.flow = None;
        }
    }
}

/// A run's counts, for the status line and snapshots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BroadcastRunSnap {
    /// Rooms and threads that have the message.
    pub sent: usize,
    /// Those whose send failed.
    pub failed: usize,
    /// Those being sent to.
    pub sending: usize,
    /// Those not begun.
    pub waiting: usize,
}

/// A row of the picker, without its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BroadcastRowSnap {
    /// `window`, `relation`, `group`, `account`, `space`, `room` or
    /// `thread`.
    pub kind: &'static str,
    /// How deep it stands.
    pub depth: usize,
    /// `none`, `some` or `all`.
    pub checked: &'static str,
    /// Why it cannot receive, if it cannot.
    pub barred: Option<&'static str>,
    /// Whether it is folded.
    pub folded: bool,
}

/// The picker or the question of a broadcast, without a name or the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BroadcastFlowSnap {
    /// `reading`, `picking`, `checking`, `asking` or `confirming`.
    pub stage: &'static str,
    /// Whether the picker is drawn.
    pub picker: bool,
    /// Whether a file is sent.
    pub file: bool,
    /// The rows drawn.
    pub rows: Vec<BroadcastRowSnap>,
    /// The selected row's place.
    pub selected: usize,
    /// Each account that would send, by its position from 1, with how many
    /// rooms and threads it has.
    pub accounts: Vec<(usize, usize)>,
    /// How many rooms a flag or a retry left out.
    pub left_out: usize,
    /// How many were passed over because they are kept out.
    pub passed_over: usize,
    /// How many rooms the last tick left with their first account.
    pub left_first: usize,
}

/// The window's broadcasts, for its snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BroadcastSnap {
    /// The one being prepared.
    pub flow: Option<BroadcastFlowSnap>,
    /// The one being sent.
    pub run: Option<BroadcastRunSnap>,
    /// How many rooms the last one did not reach.
    pub unsent: usize,
}

/// Why a row cannot be ticked, as it says.
fn barred_text(why: Barred) -> &'static str {
    match why {
        Barred::NotJoined => "not a member any more",
        Barred::Space => "a space",
        Barred::Upgraded => "replaced by a newer room",
        Barred::CannotSend => "you may not write here",
        Barred::NoThreads => "threads are off here",
        Barred::KeptOut(KeepsOut::Set) => "kept out by its settings",
        Barred::KeptOut(KeepsOut::Unread) => "its settings could not be read",
        Barred::Offline => "not connected",
    }
}

fn barred_name(why: Barred) -> &'static str {
    match why {
        Barred::NotJoined => "not_joined",
        Barred::Space => "space",
        Barred::Upgraded => "upgraded",
        Barred::CannotSend => "cannot_send",
        Barred::NoThreads => "no_threads",
        Barred::KeptOut(KeepsOut::Set) => "kept_out",
        Barred::KeptOut(KeepsOut::Unread) => "keep_out_unread",
        Barred::Offline => "offline",
    }
}

/// Why a text that does not fit into one message goes to no room.
const TOO_LONG: &str = "the text is too long for one message. Attach it as a file, which can \
                        go to several rooms too";

/// The same of what is written beside a file.
const CAPTION_TOO_LONG: &str = "the text beside the file is too long for one message";

fn refusal_text(why: Refusal) -> &'static str {
    match why {
        Refusal::Running => "another message is still being sent to several rooms",
        Refusal::Empty => "no room is ticked",
        Refusal::OutsideProfile => "one of the rooms belongs to another profile",
        Refusal::Changed => "one of the rooms cannot receive any more",
    }
}

/// `n` rooms, in words.
pub(super) fn rooms_text(n: usize) -> String {
    if n == 1 {
        "1 room".to_owned()
    } else {
        format!("{n} rooms")
    }
}

/// The rooms of `listed` that are kept out of messages to several rooms.
fn kept_out(listed: &[Listed]) -> impl Iterator<Item = u64> {
    listed
        .iter()
        .filter(|l| matches!(l.barred(), Some(Barred::KeptOut(_))))
        .map(|l| l.target().room)
}

/// How many of `listed` cannot receive for another reason than that.
fn barred_else(listed: &[Listed]) -> usize {
    listed.iter().filter(|l| l.barred().is_some()).count() - kept_out(listed).count()
}

/// A room that was passed over, and the accounts that name it.
struct Passed {
    name: String,
    accounts: Vec<usize>,
}

/// That these rooms were passed over, if there are any.
fn passed_text(passed: &[Passed]) -> Option<String> {
    let names: Vec<&str> = passed.iter().map(|p| p.name.as_str()).collect();
    let (rooms, takes) = match names[..] {
        [] => return None,
        [one] => (one.to_owned(), "takes"),
        [one, two] => (format!("{one} and {two}"), "take"),
        [one, two, three] => (format!("{one}, {two} and {three}"), "take"),
        [one, two, ref rest @ ..] => (format!("{one}, {two} and {} more", rest.len()), "take"),
    };
    Some(format!("{rooms} {takes} no messages to several rooms"))
}

/// The core's form of the relation an action names.
fn relations(relation: actions::Relation) -> Relations {
    Relations {
        group: relation == actions::Relation::Group,
        shown: relation == actions::Relation::Shown,
        open: relation == actions::Relation::Open,
    }
}

/// What a room is to the core. `threads` says whether threads are active
/// there, which it reads for a thread alone. In a read-only room the account
/// may send nothing (D350).
fn listed(
    known: &Known,
    target: Target,
    threads: bool,
    kept_out: Option<KeepsOut>,
    online: bool,
) -> Listed {
    let writes = !known.reads_only(target);
    Listed::new(
        target,
        TargetFacts {
            joined: true,
            space: known.space,
            upgraded: known.upgraded,
            encrypted: known.encrypted,
            may_send_message: writes && known.may_send_message,
            may_send_encrypted: writes && known.may_send_encrypted,
            threads_active: threads,
            kept_out,
            online,
        },
    )
}

/// An open timeline or thread panel, as the relations read it.
struct OpenPanel {
    group: u64,
    at: PanelAt,
    /// The account, room and thread it shows, if any.
    shows: Option<(usize, RoomKey, Option<ThreadKey>)>,
}

impl Workspace {
    /// The accounts a broadcast may go through, in the rail's order.
    fn broadcast_rail(&self) -> Vec<AcctRef> {
        self.nav_accounts()
            .into_iter()
            .filter_map(acct_ref)
            .collect()
    }

    /// The two settings of a broadcast; none when they cannot be read.
    fn broadcast_settings(&self, cx: &gpui::App) -> Option<groups::Broadcast> {
        let settings = cx.try_global::<SettingsGlobal>()?;
        let context = SettingsContext::Window {
            profile: self.window_profile(),
        };
        settings
            .0
            .stack(&context)
            .and_then(|stack| stack.group::<groups::Broadcast>())
            .ok()
    }

    /// The account, room and thread whose composer `panel` holds.
    fn broadcast_place(&self, panel: PanelId) -> Option<(usize, RoomKey, Option<ThreadKey>)> {
        match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => Some((account, room, None)),
            PanelKind::Thread(account, room, thread) => Some((account, room, Some(thread))),
            _ => None,
        }
    }

    /// What the composer of `panel` holds.
    fn broadcast_draft(&self, panel: PanelId, cx: &gpui::App) -> Option<DraftText> {
        let (account, ..) = self.broadcast_place(panel)?;
        let composer = self
            .composers
            .get(&panel.raw())
            .cloned()
            .or_else(|| self.thread_composer(panel))?;
        Some(self.draft_in(&composer, account, cx))
    }

    /// Begins `asked` from the timeline or thread panel `panel`
    /// (`ViewHost::broadcast`).
    pub(super) fn open_broadcast(
        &mut self,
        panel: u64,
        asked: Broadcast,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let panel = self.panel_numbered(panel).ok_or(HostError::NotHere)?;
        let (account, room, _) = self.broadcast_place(panel).ok_or(HostError::NotHere)?;
        if self.broadcasts.flow.is_some() {
            return Ok(());
        }
        // The composer holds the edited message until the edit ends, not a
        // message to send.
        if self.is_editing(panel.raw()) {
            self.broadcast_says("Refused: finish the edit first", cx);
            return Ok(());
        }
        // Writing a file's caption, the message is the file.
        if asked.text.is_none() && asked.to.is_none() && self.in_caption(panel.raw(), window, cx) {
            self.review_to_rooms(panel, window, cx);
            return Ok(());
        }
        let held = self.broadcast_draft(panel, cx).unwrap_or_default();
        // The draft this message was read from; one given another way leaves
        // what the composer holds alone.
        let own_command = slash::split(&held).is_err_and(|typed| typed.name == "broadcast");
        let (text, draft) = match asked.text {
            // A command's message is the end of its draft, with whom it
            // mentions.
            Some(text) => match draft_text::ending(&held, &text).filter(|_| own_command) {
                Some(message) => (message, Some(held)),
                None => (text.into(), None),
            },
            None => match slash::split(&held) {
                Ok(message) => {
                    if let Some(why) = self.slipped(&held, account, room, cx) {
                        self.broadcast_says(why, cx);
                        return Ok(());
                    }
                    (message, Some(held))
                }
                Err(_) if own_command => {
                    let _ran = self.compose(account, room, &held, window, cx);
                    return Ok(());
                }
                Err(_) => {
                    self.broadcast_says("Refused: a command goes to no other room", cx);
                    return Ok(());
                }
            },
        };
        if text.text.trim().is_empty() {
            self.broadcast_says("Refused: write the message first", cx);
            return Ok(());
        }
        let answers = self
            .timeline_ui
            .get(&panel.raw())
            .is_some_and(|u| u.reply_to.is_some())
            || self
                .messages_at(panel)
                .is_some_and(|at| self.drafts.reply_waits(at));
        let was_reply = draft.is_some() && answers;
        let origin = asked.to.map_or(Origin::Picker, Origin::Flag);
        let Some(composer) = acct_ref(account) else {
            return Err(HostError::NotHere);
        };
        let mut flow = self.new_flow(origin, composer, panel, text, window, cx);
        flow.draft = draft;
        flow.was_reply = was_reply;
        self.status = None;
        self.begin_flow(flow, window, cx);
        Ok(())
    }

    /// Begins to send `file`, which the review dialog of the timeline panel
    /// `panel` showed, with `caption`: to `rooms`, or to those the user ticks
    /// next, who is told where the dialog called it a reply (`was_reply`),
    /// since it is none there. The composer's draft stays.
    pub(super) fn open_file_broadcast(
        &mut self,
        panel: PanelId,
        file: SeveralFile,
        (caption, was_reply): (String, bool),
        rooms: Option<Vec<Target>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let place = self.broadcast_place(panel);
        let Some(composer) = place.and_then(|(account, ..)| acct_ref(account)) else {
            return;
        };
        if self.broadcasts.flow.is_some() {
            return;
        }
        let origin = rooms.map_or(Origin::Picker, |targets| Origin::Forward {
            targets,
            message: None,
        });
        let mut flow = self.new_flow(origin, composer, panel, caption, window, cx);
        flow.file = Some(file);
        flow.was_reply = was_reply;
        self.status = None;
        self.begin_flow(flow, window, cx);
    }

    /// Says `text` in the status line.
    pub(super) fn broadcast_says(
        &mut self,
        text: impl Into<StatusLine>,
        cx: &mut Context<'_, Self>,
    ) {
        self.status = Some(text.into());
        self.data_revision += 1;
        cx.notify();
    }

    fn new_flow(
        &mut self,
        origin: Origin,
        composer: AcctRef,
        panel: PanelId,
        text: impl Into<DraftText>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Flow {
        let filter = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("Find a room");
            state.set_accessibility(
                InputAccessibility::new(Some(Role::SearchInput))
                    .with_label(Some("Find a room to send to".into()))
                    .with_placeholder(Some("Find a room".into()))
                    .with_accessibility_id(Some("kyubi.broadcast.filter".into())),
            );
            state
        });
        let changes = cx.subscribe_in(&filter, window, |this, input, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                let query = fold(&input.read(cx).value());
                this.filter_broadcast(query, cx);
            }
        });
        self.broadcasts.next += 1;
        let text: DraftText = text.into();
        Flow {
            id: self.broadcasts.next,
            profile: self.window_profile().to_owned(),
            origin,
            composer,
            panel,
            uncarried: text.has_keys().then(|| text.clone()),
            text: text.for_any_account(),
            author: composer,
            said: HashMap::new(),
            file: None,
            draft: None,
            was_reply: false,
            stage: Stage::Reading,
            rooms: Rooms::new(),
            round: 0,
            pending: 0,
            quiet: HashSet::new(),
            selection: Selection::empty(),
            told: HashMap::new(),
            silent: BTreeSet::new(),
            kept_out: HashMap::new(),
            passed: BTreeSet::new(),
            left_out: 0,
            left_first: 0,
            note: None,
            tree: Tree::default(),
            shown: Shown::default(),
            folded: HashSet::new(),
            query: Vec::new(),
            cursor: 0,
            filter,
            _changes: changes,
            scroll: UniformListScrollHandle::new(),
            asking: cx.focus_handle(),
            back: window.focused(cx),
            took_keys: false,
            marks: RefCell::default(),
        }
    }

    fn begin_flow(&mut self, flow: Flow, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.broadcasts.flow = Some(Box::new(flow));
        self.focus_broadcast(window, cx);
        self.ask_rooms(self.nav_accounts(), &HashMap::new(), window, cx);
    }

    /// Gives the keys to what the broadcast draws. False when it draws
    /// nothing, and the keys are a panel's.
    pub(super) fn focus_broadcast(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(flow) = self.broadcasts.flow.as_mut() else {
            return false;
        };
        if flow.hidden() {
            return false;
        }
        flow.took_keys = true;
        let handle = if flow.question().is_some() {
            flow.asking.clone()
        } else {
            flow.filter.read(cx).focus_handle(cx)
        };
        window.focus(&handle, cx);
        true
    }

    /// Asks `accounts` for their rooms, and which of `quiet`'s do not ask
    /// before a send. The next step follows when all have answered, or
    /// without those that have not in [`ANSWER_WAIT`].
    pub(super) fn ask_rooms(
        &mut self,
        accounts: Vec<usize>,
        quiet: &HashMap<usize, Vec<(RoomKey, LookupFor)>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(flow) = self.broadcasts.flow.as_mut() else {
            return;
        };
        flow.round += 1;
        flow.pending = 0;
        flow.quiet.clear();
        let (id, round) = (flow.id, flow.round);
        for account in accounts {
            // Whatever it said before does not count: an account that does
            // not answer now has no rooms.
            flow.rooms.remove(&account);
            flow.silent.remove(&account);
            let Some(model) = self.accounts.get(account).filter(|m| !m.removed) else {
                continue;
            };
            let (done, answer) = reply();
            let asked = Command::Broadcast(BroadcastCommand::Rooms { done });
            if model.handle.command(asked).is_ok() {
                flow.pending += 1;
                flow.silent.insert(account);
                cx.spawn_in(window, async move |this, cx| {
                    // None from an account that stopped first.
                    let rooms = answer.await.ok();
                    let _gone = this.in_place(cx, |this, window, cx| {
                        this.rooms_told(id, round, account, rooms, window, cx);
                    });
                })
                .detach();
            }
            let Some(places) = quiet.get(&account) else {
                continue;
            };
            let (done, answer) = reply();
            let asked = Command::Broadcast(BroadcastCommand::Quiet {
                places: places.clone(),
                done,
            });
            if model.handle.command(asked).is_ok() {
                flow.pending += 1;
                cx.spawn_in(window, async move |this, cx| {
                    let places = answer.await.unwrap_or_default();
                    let _gone = this.in_place(cx, |this, window, cx| {
                        this.quiet_told(id, round, account, &places, window, cx);
                    });
                })
                .detach();
            }
        }
        if let Some(draft) = flow.uncarried.clone()
            && let Some(model) = index(flow.composer).and_then(|at| self.accounts.get(at))
        {
            let (done, answer) = reply();
            let asked = Command::Broadcast(BroadcastCommand::Carry { draft, done });
            if !model.removed && model.handle.command(asked).is_ok() {
                flow.pending += 1;
                cx.spawn_in(window, async move |this, cx| {
                    let carried = answer.await.ok();
                    let _gone = this.in_place(cx, |this, window, cx| {
                        this.message_carried(id, round, carried, window, cx);
                    });
                })
                .detach();
            }
        }
        self.data_revision += 1;
        cx.notify();
        if flow.pending == 0 {
            self.broadcast_ready(window, cx);
            return;
        }
        let wait = cx.background_executor().timer(ANSWER_WAIT);
        cx.spawn_in(window, async move |this, cx| {
            wait.await;
            let _gone = this.in_place(cx, |this, window, cx| {
                if let Some(flow) = this.flow_in(id, round)
                    && flow.pending > 0
                {
                    flow.pending = 0;
                    this.broadcast_ready(window, cx);
                }
            });
        })
        .detach();
    }

    /// The open broadcast, if it is `id` and still waits for `round`.
    fn flow_in(&mut self, id: u64, round: u64) -> Option<&mut Flow> {
        self.broadcasts
            .flow
            .as_deref_mut()
            .filter(|f| f.id == id && f.round == round)
    }

    fn rooms_told(
        &mut self,
        id: u64,
        round: u64,
        account: usize,
        rooms: Option<Vec<BroadcastRoom>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(late) = self.flow_in(id, round).map(|f| f.pending == 0) else {
            return;
        };
        let Some(rooms) = rooms else {
            self.one_told(id, round, window, cx);
            return;
        };
        if late {
            // The others did not wait for it. What it says counts from now on,
            // and it is asked again before anything goes.
            let read = |r: BroadcastRoom| (self.joined.rooms.id(&r.handle), r.keep_out);
            let read = rooms.into_iter().map(read).collect();
            if let Some(flow) = self.flow_in(id, round) {
                flow.hear_reads(account, read);
                flow.silent.insert(account);
                self.data_revision += 1;
                cx.notify();
            }
            return;
        }
        let rooms: HashMap<u64, Known> = rooms
            .into_iter()
            .map(|r| {
                let known = Known {
                    number: self.joined.rooms.id(&r.handle),
                    key: r.room,
                    name: r.name,
                    direct: r.direct,
                    space: r.space,
                    upgraded: r.upgraded,
                    encrypted: r.encrypted,
                    clear: r.clear,
                    may_send_message: r.may_send_message,
                    may_send_encrypted: r.may_send_encrypted,
                    may_notify: r.may_notify,
                    read_only: r.read_only,
                    threads_read_only: self.features.read_only(account, r.room, LookupFor::Thread),
                    keep_out: r.keep_out,
                    out_by_space: r.out_by_space,
                };
                (r.room.0, known)
            })
            .collect();
        if let Some(flow) = self.flow_in(id, round) {
            flow.hear_rooms(account, rooms);
        }
        self.one_told(id, round, window, cx);
    }

    /// The composer's account said whom the message mentions, or stopped
    /// before it did.
    fn message_carried(
        &mut self,
        id: u64,
        round: u64,
        carried: Option<DraftText>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(flow) = self.flow_in(id, round).filter(|f| f.pending > 0)
            && let Some(carried) = carried
        {
            flow.text = carried.for_any_account();
            flow.uncarried = None;
        }
        self.one_told(id, round, window, cx);
    }

    fn quiet_told(
        &mut self,
        id: u64,
        round: u64,
        account: usize,
        places: &[(RoomKey, LookupFor)],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(flow) = self.flow_in(id, round).filter(|f| f.pending > 0) {
            let quiet = places
                .iter()
                .map(|(room, target)| (account, room.0, *target == LookupFor::Thread));
            flow.quiet.extend(quiet);
            self.one_told(id, round, window, cx);
        }
    }

    /// Counts one answer, and goes on after the last.
    fn one_told(&mut self, id: u64, round: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(flow) = self.flow_in(id, round) else {
            return;
        };
        flow.pending = flow.pending.saturating_sub(1);
        if flow.pending == 0 {
            self.broadcast_ready(window, cx);
        }
    }

    /// The window's panels, as the core reads the relations.
    fn open_panels(&self, flow: &Flow) -> Vec<OpenPanel> {
        let (em, lines) = self.window_units;
        let mut groups: Vec<NodeId> = Vec::new();
        let mut open = Vec::new();
        for panel in self.layout.panels() {
            let Some(node) = self.layout.group_of(panel) else {
                continue;
            };
            let group = groups.iter().position(|g| *g == node).unwrap_or_else(|| {
                groups.push(node);
                groups.len() - 1
            }) as u64;
            let active = matches!(
                self.layout.node(node),
                Some(NodeView::TabGroup { panels, active, .. }) if panels.get(active) == Some(&panel)
            );
            let shows = self.broadcast_place(panel);
            let target = shows.and_then(|(account, room, thread)| {
                Some(Target {
                    account: acct_ref(account)?,
                    room: flow.rooms.get(&account)?.get(&room.0)?.number,
                    thread: thread.map(|t| t.0),
                })
            });
            open.push(OpenPanel {
                group,
                at: PanelAt {
                    group,
                    active,
                    shown: self.layout.draw_state(node, em, lines) == Drawn::Full,
                    target,
                },
                shows,
            });
        }
        open
    }

    /// The number `open` gives the tab group of the broadcast's composer.
    /// A panel closed meanwhile is in none.
    fn composer_group(&self, flow: &Flow) -> u64 {
        let mut groups: Vec<NodeId> = Vec::new();
        let home = self.layout.group_of(flow.panel);
        for panel in self.layout.panels() {
            if let Some(node) = self.layout.group_of(panel)
                && !groups.contains(&node)
            {
                groups.push(node);
            }
        }
        home.and_then(|h| groups.iter().position(|g| *g == h))
            .map_or(u64::MAX, |at| at as u64)
    }

    /// What `target` is now; none where its account has no such room, or
    /// where no panel shows the thread any more, through which it is sent.
    fn listed_now(&self, flow: &Flow, target: Target) -> Option<Listed> {
        let account = index(target.account)?;
        let known = flow.known(target)?;
        if let Some(thread) = target.thread {
            let shown = self.layout.panels().into_iter().any(|p| {
                self.broadcast_place(p) == Some((account, known.key, Some(ThreadKey(thread))))
            });
            if !shown {
                return None;
            }
        }
        let threads = target.thread.is_none()
            || self
                .features
                .resolutions(account, Some(known.key))
                .iter()
                .any(|(id, r)| *id == ModuleId::new("threads") && r.active);
        let online = self
            .accounts
            .get(account)
            .is_some_and(|m| !m.removed && m.state == AccountState::Syncing);
        let kept_out = flow.kept_out.get(&target.room).copied();
        Some(listed(known, target, threads, kept_out, online))
    }

    /// The targets `wanted` names now, and how many panels it names whose
    /// room the account no longer has.
    fn related(&self, flow: &Flow, wanted: Relations) -> (Vec<Listed>, usize) {
        let open = self.open_panels(flow);
        let group = self.composer_group(flow);
        let panels: Vec<PanelAt> = open.iter().map(|p| p.at).collect();
        let found = rules::relation_targets(&panels, group, wanted)
            .into_iter()
            .filter_map(|t| self.listed_now(flow, t))
            .collect();
        // Whether the relation names a panel is the core's to say, also of
        // one with no target to give: ask it with a target of nobody's.
        let missing = open
            .iter()
            .filter(|p| p.shows.is_some() && p.at.target.is_none())
            .filter(|p| {
                let stand_in = Target {
                    account: flow.composer,
                    room: 0,
                    thread: None,
                };
                let alone = PanelAt {
                    target: Some(stand_in),
                    ..p.at
                };
                !rules::relation_targets(&[alone], group, wanted).is_empty()
            })
            .count();
        (found, missing)
    }

    /// Every target the broadcast may go to now: what the picker lists, or
    /// what the flag or the retry names.
    fn offered(&self, flow: &Flow) -> Vec<Listed> {
        match &flow.origin {
            Origin::Picker => flow.tree.nodes.iter().filter_map(|n| n.own).collect(),
            Origin::Flag(wanted) => self.related(flow, *wanted).0,
            Origin::List { .. } => Vec::new(),
            Origin::Forward { targets, .. } | Origin::Again { targets, .. } => targets
                .iter()
                .filter_map(|t| self.listed_now(flow, *t))
                .collect(),
        }
    }

    /// A row's words for a target.
    fn leaf(&self, flow: &Flow, listed: Listed, with_account: bool) -> Option<Leaf> {
        let target = listed.target();
        let known = flow.known(target)?;
        let model = self.accounts.get(index(target.account)?)?;
        let account = with_account.then(|| Text::new(|r| model.name(r).to_owned()));
        let (kind, name) = match target.thread {
            None => (Kind::Room, known.name.clone()),
            Some(_) => (Kind::Thread, format!("Thread in {}", known.name)),
        };
        Some(Leaf {
            listed,
            kind,
            name: name.into(),
            detail: account,
        })
    }

    /// Builds the picker's tree from what the accounts answered.
    fn broadcast_tree(&self, flow: &Flow) -> Tree {
        let accounts = self.nav_accounts();
        let several = accounts.len() > 1;
        let leaves = |wanted: Vec<Target>| -> Vec<Leaf> {
            wanted
                .into_iter()
                .filter_map(|t| self.listed_now(flow, t))
                .filter_map(|l| self.leaf(flow, l, several))
                .collect()
        };
        let open = self.open_panels(flow);
        let panels: Vec<PanelAt> = open.iter().map(|p| p.at).collect();
        let home = self.composer_group(flow);
        let relation = |name: &str, wanted: actions::Relation| Panels {
            kind: Kind::Relation,
            name: name.to_owned(),
            leaves: leaves(rules::relation_targets(&panels, home, relations(wanted))),
        };
        let mut numbers: Vec<u64> = open.iter().map(|p| p.group).collect();
        numbers.sort_unstable();
        numbers.dedup();
        let names = self.group_names();
        let groups = numbers
            .into_iter()
            .map(|group| Panels {
                kind: Kind::Group,
                name: usize::try_from(group)
                    .ok()
                    .and_then(|at| names.get(at).cloned())
                    .unwrap_or_default(),
                leaves: leaves(rules::relation_targets(
                    &panels,
                    group,
                    relations(actions::Relation::Group),
                )),
            })
            .collect();
        let threads: Vec<(usize, RoomKey, ThreadKey)> = open
            .iter()
            .filter_map(|p| p.shows)
            .filter_map(|(a, r, t)| Some((a, r, t?)))
            .collect();
        let accounts = accounts
            .into_iter()
            .filter_map(|a| self.account_rooms(flow, a, &threads))
            .collect();
        Tree::new(
            vec![
                relation("This tab group", actions::Relation::Group),
                relation("What each tab group shows", actions::Relation::Shown),
            ],
            groups,
            accounts,
        )
    }

    /// Each tab group's name, in the order [`Self::open_panels`] numbers
    /// them.
    fn group_names(&self) -> Vec<String> {
        let mut groups: Vec<NodeId> = Vec::new();
        for panel in self.layout.panels() {
            if let Some(node) = self.layout.group_of(panel)
                && !groups.contains(&node)
            {
                groups.push(node);
            }
        }
        groups
            .into_iter()
            .map(|node| {
                let region = self.layout.region_of(node).unwrap_or(Region::Centre);
                let name = match region {
                    Region::Centre => "Centre",
                    Region::Left => "Left dock",
                    Region::Right => "Right dock",
                    Region::Bottom => "Bottom dock",
                };
                let order = self.layout.reading_order(region);
                match order.iter().position(|n| *n == node) {
                    Some(at) if order.len() > 1 => format!("{name}, group {}", at + 1),
                    _ => name.to_owned(),
                }
            })
            .collect()
    }

    /// One account's rooms, in its room list's order.
    fn account_rooms<'a>(
        &'a self,
        flow: &Flow,
        account: usize,
        threads: &[(usize, RoomKey, ThreadKey)],
    ) -> Option<AccountRooms<'a>> {
        let model = self.accounts.get(account)?;
        let rooms = flow.rooms.get(&account)?;
        let acct = acct_ref(account)?;
        let mut entries: Vec<&Known> = Vec::with_capacity(rooms.len());
        let mut seen = HashSet::new();
        for entry in &model.rooms {
            if let Some(known) = rooms.get(&entry.room.0)
                && seen.insert(entry.room.0)
            {
                entries.push(known);
            }
        }
        // Those the room list has not loaded, by name.
        let mut rest: Vec<&Known> = rooms
            .values()
            .filter(|k| !seen.contains(&k.key.0))
            .collect();
        rest.sort_by(|a, b| (&a.name, a.number).cmp(&(&b.name, b.number)));
        entries.extend(rest);
        let entries = entries
            .into_iter()
            .map(|known| {
                let target = Target {
                    account: acct,
                    room: known.number,
                    thread: None,
                };
                let mut shown = HashSet::new();
                let threads = threads
                    .iter()
                    .filter(|(a, r, t)| *a == account && *r == known.key && shown.insert(t.0))
                    .filter_map(|(_, _, t)| {
                        let listed = self.listed_now(
                            flow,
                            Target {
                                thread: Some(t.0),
                                ..target
                            },
                        )?;
                        Some(Leaf {
                            listed,
                            kind: Kind::Thread,
                            name: format!("Thread in {}", known.name).into(),
                            detail: self.thread_start(account, known.key, *t).map(Text::from),
                        })
                    })
                    .collect();
                Entry {
                    room: known.key.0,
                    name: known.name.clone(),
                    space: known.space,
                    direct: known.direct,
                    leaf: if known.space {
                        None
                    } else {
                        self.listed_now(flow, target)
                    },
                    threads,
                }
            })
            .collect();
        Some(AccountRooms {
            index: account,
            name: Text::new(|r| model.name(r).to_owned()),
            strip: model
                .strip
                .iter()
                .map(|s| (s.space.0, s.name.clone()))
                .collect(),
            entries,
            children: &model.space_children,
            order: nav_style::room_order(model.navigator.sort),
        })
    }

    /// Goes on once the accounts have answered.
    fn broadcast_ready(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(mut flow) = self.broadcasts.flow.take() else {
            return;
        };
        for account in flow.silent.clone() {
            flow.stays_silent(account, self.joined.of(account));
        }
        if flow.profile != self.window_profile() {
            // The window shows another profile now, where these accounts
            // are not.
            self.review_stays(&flow, cx);
            return;
        }
        if flow.uncarried.is_some() {
            // Sent now, the mentions would be names and notify nobody.
            self.close_broadcast(*flow, window, cx);
            self.broadcast_says(
                "Refused: this account did not say whom the message mentions. Try again",
                cx,
            );
            return;
        }
        if flow.lists() {
            flow.stage = Stage::Picking;
            self.tick_early(&mut flow);
            self.broadcasts.flow = Some(flow);
            self.data_revision += 1;
            cx.notify();
            return;
        }
        let picker = matches!(flow.origin, Origin::Picker);
        if picker {
            let first = flow.tree.nodes.is_empty();
            flow.tree = self.broadcast_tree(&flow);
            if first {
                flow.folded = flow.tree.first_folds();
            }
            flow.relist();
        }
        let rail = self.broadcast_rail();
        let offered = self.offered(&flow);
        match std::mem::replace(&mut flow.stage, Stage::Picking) {
            Stage::Picking => {}
            Stage::Reading if picker => {
                let start = self.broadcast_start(&flow, cx);
                flow.check_all(&start, &rail);
                flow.stale();
                if let Some(at) = start.first().and_then(|l| {
                    // The room written in, where its account lists it.
                    flow.shown.rows.iter().rposition(|at| {
                        flow.tree.nodes[*at]
                            .own
                            .is_some_and(|own| own.target() == l.target())
                    })
                }) {
                    flow.cursor = at;
                    flow.scroll.scroll_to_item(at, ScrollStrategy::Center);
                }
            }
            Stage::Reading => {
                let missing = match &flow.origin {
                    Origin::Flag(wanted) => self.related(&flow, *wanted).1,
                    Origin::Forward { targets, .. } | Origin::Again { targets, .. } => {
                        targets.len().saturating_sub(offered.len())
                    }
                    Origin::Picker | Origin::List { .. } => 0,
                };
                flow.left_out = missing + barred_else(&offered);
                flow.check_all(&offered, &rail);
                flow.left_first = 0;
                if flow.selection.targets().is_empty() {
                    self.refuse_empty(*flow, window, cx);
                    return;
                }
                flow.stage = Stage::Checking;
                self.broadcasts.flow = Some(flow);
                self.check_broadcast(window, cx);
                return;
            }
            Stage::Checking => {
                let (dropped, others) = keep_offered(&mut flow, &offered);
                if picker && dropped > 0 {
                    flow.note = Some(dropped_text(dropped));
                } else {
                    flow.left_out += others;
                    self.plan_broadcast(flow, &rail, window, cx);
                    return;
                }
            }
            // The user went back, or was never asked.
            Stage::Asking(question) => flow.stage = Stage::Asking(question),
            // It notifies somebody the question did not name: it is asked
            // anew.
            Stage::Confirming(_) if flow.any_unseen() => {
                let (dropped, others) = keep_offered(&mut flow, &offered);
                if picker && dropped > 0 {
                    flow.note = Some(dropped_text(dropped));
                } else {
                    flow.left_out += others;
                    self.plan_broadcast(flow, &rail, window, cx);
                    return;
                }
            }
            Stage::Confirming(question) => {
                let running = is_running(&flow.profile, cx);
                match question.confirm(running, &offered) {
                    Ok(plan) => {
                        self.start_broadcast(*flow, plan, window, cx);
                        return;
                    }
                    Err(why) => {
                        let (dropped, others) = keep_offered(&mut flow, &offered);
                        if picker {
                            flow.note = Some(if dropped > 0 {
                                dropped_text(dropped)
                            } else {
                                format!("Not sent: {}", refusal_text(why))
                            });
                        } else {
                            // What is left is asked about anew.
                            flow.left_out += others;
                            self.plan_broadcast(flow, &rail, window, cx);
                            return;
                        }
                    }
                }
            }
        }
        self.broadcasts.flow = Some(flow);
        self.focus_broadcast(window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// What starts ticked: the composer's room or thread, or the panels
    /// `writing.several_rooms.preselect` names. The first is where the list opens.
    fn broadcast_start(&self, flow: &Flow, cx: &gpui::App) -> Vec<Listed> {
        let preselect = self
            .broadcast_settings(cx)
            .map_or(BroadcastPreselect::Room, |s| s.preselect);
        let relation = match preselect {
            BroadcastPreselect::Room => None,
            BroadcastPreselect::Group => Some(actions::Relation::Group),
            BroadcastPreselect::Shown => Some(actions::Relation::Shown),
            BroadcastPreselect::Open => Some(actions::Relation::Open),
        };
        if let Some(relation) = relation {
            return self.related(flow, relations(relation)).0;
        }
        self.broadcast_place(flow.panel)
            .and_then(|(account, room, thread)| {
                let target = Target {
                    account: acct_ref(account)?,
                    room: flow.rooms.get(&account)?.get(&room.0)?.number,
                    thread: thread.map(|t| t.0),
                };
                self.listed_now(flow, target)
            })
            .into_iter()
            .collect()
    }

    /// Reads the ticked rooms' accounts again, and asks which rooms ask
    /// before a send, for the plan.
    fn check_broadcast(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(flow) = &self.broadcasts.flow else {
            return;
        };
        let mut places: HashMap<usize, Vec<(RoomKey, LookupFor)>> = HashMap::new();
        for target in flow.targets() {
            if let (Some(account), Some(known)) = (index(target.account), flow.known(*target)) {
                let place = (known.key, LookupFor::of(target.thread.as_ref()));
                places.entry(account).or_default().push(place);
            }
        }
        // Every account that has one of the rooms may keep it out, and one
        // that has not answered may have any (D237).
        let mut accounts: Vec<usize> = flow
            .told
            .iter()
            .filter(|(_, told)| flow.targets().iter().any(|t| told.contains_key(&t.room)))
            .map(|(account, _)| *account)
            .chain(places.keys().copied())
            .chain(flow.silent.iter().copied())
            .collect();
        accounts.sort_unstable();
        accounts.dedup();
        self.ask_rooms(accounts, &places, window, cx);
    }

    /// None of the rooms that a flag, a forward or a retry named is left:
    /// says why, without the picker to say it in.
    fn refuse_empty(&mut self, flow: Flow, window: &mut Window, cx: &mut Context<'_, Self>) {
        let why = flow.passed_text().filter(|_| flow.left_out == 0);
        let why = why.unwrap_or_else(|| "none of the rooms can receive the message".to_owned());
        self.close_broadcast(flow, window, cx);
        self.broadcast_says(format!("Refused: {why}"), cx);
    }

    /// Asks the core whether the ticked rooms may be sent to.
    fn plan_broadcast(
        &mut self,
        mut flow: Box<Flow>,
        rail: &[AcctRef],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let picker = matches!(flow.origin, Origin::Picker);
        if !picker && flow.selection.targets().is_empty() {
            self.refuse_empty(*flow, window, cx);
            return;
        }
        // Before the first room, so that none gets what another cannot
        // (D670).
        let clear = |target: &Target| flow.known(*target).is_some_and(|room| room.clear);
        let file = flow.file.as_ref().map(|file| file.name.as_str());
        if !fits_every(&flow.text, file, flow.targets().iter().all(clear)) {
            let why = file.map_or(TOO_LONG, |_| CAPTION_TOO_LONG);
            return self.refuse_plan(flow, why, window, cx);
        }
        // An unread setting asks.
        let confirm = self
            .broadcast_settings(cx)
            .map(|s| match s.confirm_accounts {
                BroadcastAccounts::Ask => ConfirmAccounts::Ask,
                BroadcastAccounts::Allow => ConfirmAccounts::Allow,
            });
        let composer = match &flow.origin {
            Origin::Picker | Origin::List { .. } | Origin::Forward { .. } => None,
            Origin::Flag(_) => Some(flow.composer),
            Origin::Again { composer, .. } => *composer,
        };
        // A target where the message notifies somebody the user was not
        // shown asks, whatever its settings say (BR-15).
        let quiet: Vec<Target> = flow
            .targets()
            .iter()
            .copied()
            .filter(|t| !flow.calls_unseen(*t))
            .filter(|t| {
                index(t.account)
                    .zip(flow.known(*t))
                    .is_some_and(|(account, known)| {
                        let place = (account, known.key.0, t.thread.is_some());
                        flow.quiet.contains(&place)
                    })
            })
            .collect();
        let running = is_running(&flow.profile, cx);
        match rules::plan(&flow.selection, rail, composer, confirm, &quiet, running) {
            Planned::Ready(plan) => self.start_broadcast(*flow, plan, window, cx),
            Planned::Ask(question) => {
                flow.stage = Stage::Asking(question);
                flow.note = (!flow.said.is_empty() && flow.any_unseen())
                    .then(|| "@room notifies more rooms than was said before.".to_owned());
                flow.say_calls();
                self.broadcasts.flow = Some(flow);
                self.focus_broadcast(window, cx);
                self.data_revision += 1;
                cx.notify();
            }
            Planned::Refused(why) => self.refuse_plan(flow, refusal_text(why), window, cx),
        }
    }

    /// Says why the ticked rooms are not sent to: in the picker, which stays
    /// open, or in the status line.
    fn refuse_plan(
        &mut self,
        mut flow: Box<Flow>,
        why: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !matches!(flow.origin, Origin::Picker) {
            self.close_broadcast(*flow, window, cx);
            return self.broadcast_says(format!("Refused: {why}"), cx);
        }
        flow.stage = Stage::Picking;
        flow.note = Some(format!("Not sent: {why}"));
        self.broadcasts.flow = Some(flow);
        self.focus_broadcast(window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// The file of `flow` did not go: its review, if it is still open, can be
    /// changed again.
    fn review_stays(&mut self, flow: &Flow, cx: &mut Context<'_, Self>) {
        if let Some(file) = &flow.file {
            self.review_sent(flow.panel.raw(), file.handle, false, cx);
        }
    }

    /// Gives the keys back after `flow`.
    fn close_broadcast(&mut self, flow: Flow, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.review_stays(&flow, cx);
        self.data_revision += 1;
        cx.notify();
        // Not whether it is drawn now: a question answered with yes has left
        // the flow, and the keys are still its own.
        if !flow.took_keys {
            return;
        }
        match flow.back {
            Some(back) if self.layout.focused_panel() == flow.panel => window.focus(&back, cx),
            _ => self.sync_focus(window, cx),
        }
    }

    /// Reads the rooms for the list that the message in `panel`, of account
    /// `account`, is forwarded from, with `early` ticked (D235).
    pub(super) fn list_rooms(
        &mut self,
        panel: PanelId,
        account: usize,
        early: Vec<(usize, RoomKey)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(composer) = acct_ref(account).filter(|_| self.broadcasts.flow.is_none()) else {
            return;
        };
        let origin = Origin::List { early };
        let flow = self.new_flow(origin, composer, panel, DraftText::default(), window, cx);
        self.begin_flow(flow, window, cx);
    }

    /// The rooms a message is being forwarded from a list of, if they are
    /// read for ticking.
    pub(super) fn listed_rooms(&self) -> Option<&Flow> {
        self.broadcasts.flow.as_deref().filter(|flow| flow.lists())
    }

    /// Ends the list, with whatever is ticked in it.
    pub(super) fn end_list(&mut self) -> Option<Box<Flow>> {
        self.broadcasts.flow.take_if(|flow| flow.lists())
    }

    /// Ticks what was ticked before the rooms were read.
    fn tick_early(&self, flow: &mut Flow) {
        if let Origin::List { early } = &mut flow.origin {
            for (account, room) in std::mem::take(early) {
                if let Ok((listed, None)) = self.room_in_list(flow, account, room) {
                    flow.selection.toggle_one(listed);
                }
            }
        }
    }

    /// The room `room` of `account` as `flow`'s accounts told of it, with why
    /// it cannot receive the message now, if so; or why it is not known.
    fn room_in_list(
        &self,
        flow: &Flow,
        account: usize,
        room: RoomKey,
    ) -> Result<(Listed, Option<&'static str>), &'static str> {
        // An account that did not answer has stopped or is stuck.
        let rooms = flow.rooms.get(&account);
        let rooms = rooms.ok_or(barred_text(Barred::Offline))?;
        let known = rooms.get(&room.0);
        let known = known.ok_or(barred_text(Barred::NotJoined))?;
        let target = acct_ref(account).map(|account| Target {
            account,
            room: known.number,
            thread: None,
        });
        let listed = target.and_then(|target| self.listed_now(flow, target));
        let listed = listed.ok_or(barred_text(Barred::NotJoined))?;
        Ok((listed, flow.barred_text(listed)))
    }

    /// Whether the room `room` of `account` is ticked in the list, and why it
    /// cannot receive the message now, if so. A room that was ticked and
    /// whose account then lost its connection keeps its tick: it may have it
    /// back when the message goes, and the box has to say where that goes.
    pub(super) fn ticked_in(
        &self,
        flow: &Flow,
        account: usize,
        room: RoomKey,
    ) -> (bool, Option<&'static str>) {
        if let Origin::List { early } = &flow.origin
            && flow.reads()
        {
            return (early.contains(&(account, room)), None);
        }
        match self.room_in_list(flow, account, room) {
            Ok((listed, why)) => (flow.selection.holds(listed.target()), why),
            Err(why) => (false, Some(why)),
        }
    }

    /// Ticks or unticks the room `room` of `account` in the list.
    pub(super) fn tick_in_list(
        &mut self,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(mut flow) = self.end_list() else {
            return;
        };
        flow.note = None;
        match (&flow.stage, &mut flow.origin) {
            (Stage::Reading, Origin::List { early }) => {
                let place = (account, room);
                if let Some(at) = early.iter().position(|e| *e == place) {
                    early.remove(at);
                } else {
                    early.push(place);
                }
            }
            _ => {
                // The core unticks a room that cannot receive, and ticks none.
                if let Ok((listed, _)) = self.room_in_list(&flow, account, room) {
                    flow.selection.toggle_one(listed);
                }
            }
        }
        self.broadcasts.flow = Some(flow);
        self.data_revision += 1;
        cx.notify();
    }

    /// Unticks every room of the list.
    pub(crate) fn clear_list(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(flow) = self.broadcasts.flow.as_mut().filter(|f| f.lists()) {
            flow.selection = Selection::empty();
            flow.note = None;
            if let Origin::List { early } = &mut flow.origin {
                early.clear();
            }
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// The rooms ticked in the list, in the order they were; none while the
    /// accounts are asked, or where a message to several rooms is still
    /// being sent, which the list then says.
    pub(super) fn ticked_rooms(&mut self, cx: &mut Context<'_, Self>) -> Option<Vec<ForwardRoom>> {
        let flow = self.broadcasts.flow.as_deref_mut();
        let flow = flow.filter(|flow| flow.lists() && !flow.waits())?;
        if is_running(&flow.profile, cx) {
            flow.note = Some(format!("Not sent: {}", refusal_text(Refusal::Running)));
            self.data_revision += 1;
            cx.notify();
            return None;
        }
        let rooms = flow.targets().iter().filter_map(|target| {
            let (room, name) = flow.room(*target)?;
            Some(ForwardRoom {
                target: *target,
                account: index(target.account)?,
                room,
                name: name.to_owned(),
            })
        });
        Some(rooms.collect::<Vec<_>>()).filter(|rooms| !rooms.is_empty())
    }

    /// Sends `text`, of the messages `message` of the panel `panel`, to `targets`
    /// by the rules of any message to several rooms.
    pub(super) fn forward_text(
        &mut self,
        panel: PanelId,
        message: Picked,
        text: DraftText,
        targets: Vec<Target>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(composer) = acct_ref(message.at.account) else {
            return;
        };
        let origin = Origin::Forward {
            targets,
            message: Some(message),
        };
        let flow = self.new_flow(origin, composer, panel, text, window, cx);
        self.begin_flow(flow, window, cx);
    }

    /// Carries out one of the picker's or the question's actions.
    pub(super) fn broadcast_step(
        &mut self,
        step: BroadcastStep,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let rail = self.broadcast_rail();
        let Some(flow) = self.broadcasts.flow.as_mut() else {
            return;
        };
        match (step, &flow.stage) {
            (BroadcastStep::Cancel, _) => {
                if let Some(flow) = self.broadcasts.flow.take() {
                    self.close_broadcast(*flow, window, cx);
                }
                return;
            }
            (BroadcastStep::Decline, Stage::Asking(_) | Stage::Confirming(_)) => {
                if matches!(flow.origin, Origin::Picker) {
                    // An answer still out belongs to the question.
                    flow.round += 1;
                    flow.pending = 0;
                    flow.stage = Stage::Picking;
                    flow.note = None;
                    self.focus_broadcast(window, cx);
                } else if let Some(flow) = self.broadcasts.flow.take() {
                    let again = flow.forwarded();
                    self.close_broadcast(*flow, window, cx);
                    if let Some((message, rooms)) = again {
                        self.choose_rooms(message, rooms, window, cx);
                    }
                }
            }
            (BroadcastStep::Confirm, Stage::Asking(_)) => {
                let stage = std::mem::replace(&mut flow.stage, Stage::Picking);
                if let Stage::Asking(question) = stage {
                    flow.stage = Stage::Confirming(question);
                }
                self.check_broadcast(window, cx);
                return;
            }
            (_, Stage::Picking) => {
                flow.note = None;
                if step == BroadcastStep::Send {
                    if flow.targets().is_empty() {
                        flow.note = Some("Tick at least one room.".to_owned());
                    } else {
                        flow.say_calls();
                        flow.stage = Stage::Checking;
                        self.check_broadcast(window, cx);
                        return;
                    }
                } else {
                    pick(flow, step, &rail);
                }
            }
            _ => return,
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `broadcast::CheckRelation`: ticks the panels a relation names, in the
    /// picker.
    pub(super) fn check_relation(
        &mut self,
        relation: actions::Relation,
        cx: &mut Context<'_, Self>,
    ) {
        let rail = self.broadcast_rail();
        let Some(mut flow) = self.broadcasts.flow.take() else {
            return;
        };
        if matches!(flow.stage, Stage::Picking) {
            let (related, _) = self.related(&flow, relations(relation));
            flow.note = None;
            flow.check_all(&related, &rail);
            flow.stale();
            self.data_revision += 1;
            cx.notify();
        }
        self.broadcasts.flow = Some(flow);
    }

    /// The filter field changed: lists what matches and selects the best.
    fn filter_broadcast(&mut self, query: Vec<u32>, cx: &mut Context<'_, Self>) {
        let Some(flow) = self.broadcasts.flow.as_mut() else {
            return;
        };
        flow.query = query;
        flow.relist();
        if let Some(best) = flow.shown.best
            && let Some(at) = flow.shown.rows.iter().position(|row| *row == best)
        {
            flow.cursor = at;
        }
        flow.scroll
            .scroll_to_item(flow.cursor, ScrollStrategy::Nearest);
        self.data_revision += 1;
        cx.notify();
    }

    /// Starts to send: the draft has left the composer from here on. A
    /// message that is forwarded is looked at once more, since the question
    /// may have stood for long.
    fn start_broadcast(
        &mut self,
        mut flow: Flow,
        plan: Plan,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Origin::Forward {
            message: Some(message),
            ..
        } = &flow.origin
            && let Some(why) = self.no_longer_says(message, &flow.text)
        {
            self.close_broadcast(flow, window, cx);
            return self.broadcast_says(why, cx);
        }
        let targets: Vec<Target> = plan.targets().to_vec();
        let accounts: HashMap<u32, _> = plan
            .shares()
            .into_iter()
            .filter_map(|share| {
                let model = self.accounts.get(index(share.account)?)?;
                Some((share.account.raw(), (Arc::clone(&model.handle), model.acct)))
            })
            .collect();
        let known = |of: &dyn Fn(&Known) -> String| -> HashMap<TargetKey, String> {
            targets
                .iter()
                .filter_map(|t| Some((key(*t), of(flow.known(*t)?))))
                .collect()
        };
        let names = known(&|k| k.name.clone());
        let rooms: HashMap<TargetKey, RoomKey> = targets
            .iter()
            .filter_map(|t| Some((key(*t), flow.known(*t)?.key)))
            .collect();
        let steps = targets
            .iter()
            .map(
                |t| match (index(t.account), rooms.get(&key(*t)), names.get(&key(*t))) {
                    (Some(account), Some(room), Some(name)) => About::Sent {
                        account,
                        room: *room,
                        name: name.clone(),
                    },
                    _ => About::Unnamed,
                },
            )
            .collect();
        let places = targets.iter().enumerate().map(|(at, t)| (key(*t), at));
        let places = places.collect();
        tracing::info!(
            name: log_events::BROADCAST_PLANNED,
            rooms = targets.len(),
            accounts = accounts.len(),
        );
        if let Some(file) = &flow.file {
            // The keys were in the dialog that closes here.
            self.review_left(flow.panel.raw(), file.handle);
            flow.back = None;
        }
        self.clear_sent_draft(&flow, window, cx);
        let (run, first) = Run::start(plan);
        self.broadcasts.next += 1;
        let this = (cx.entity_id(), self.broadcasts.next);
        cx.default_global::<Sending>()
            .0
            .insert(flow.profile.clone(), this);
        // What is sent to again leaves the list, and comes back if it fails;
        // the rest stays on it.
        let again = matches!(flow.origin, Origin::Again { .. });
        // The run that is sent again is this task's from here on.
        if let Some(before) = self.broadcasts.unsent.as_ref().filter(|_| again) {
            self.drop_task(before.task, cx);
        }
        let what = What::Broadcast {
            file: flow.file.is_some(),
        };
        let task = self.begin_task(None, what, steps, None, cx);
        let carried: Vec<Missed> = self
            .broadcasts
            .unsent
            .take()
            .filter(|_| again)
            .map_or_else(Vec::new, |u| u.missed)
            .into_iter()
            .filter(|m| !targets.contains(&m.target))
            .map(|m| Missed {
                why: match flow.kept_out.get(&m.target.room) {
                    _ if !m.why.again() => m.why,
                    Some(KeepsOut::Set) => Why::KeptOut,
                    Some(KeepsOut::Unread) => Why::Unread,
                    None => Why::Barred,
                },
                ..m
            })
            .collect();
        self.broadcasts.run = Some(Running {
            id: self.broadcasts.next,
            profile: flow.profile.clone(),
            run,
            text: flow.text.clone(),
            author: flow.author,
            file: flow.file.clone(),
            composer: match &flow.origin {
                Origin::Picker | Origin::List { .. } | Origin::Forward { .. } => None,
                Origin::Flag(_) => Some(flow.composer),
                Origin::Again { composer, .. } => *composer,
            },
            again,
            accounts,
            rooms,
            names,
            total: targets.len(),
            whys: HashMap::new(),
            carried,
            left_out: if again { 0 } else { flow.left_out },
            passed: if again {
                Vec::new()
            } else {
                flow.passed_rooms()
            },
            was_reply: flow.was_reply,
            task,
            places,
        });
        self.status = None;
        self.close_broadcast(flow, window, cx);
        self.send_to(first, cx);
    }

    /// Clears the composer the message was read from, if it still holds it.
    fn clear_sent_draft(&mut self, flow: &Flow, window: &mut Window, cx: &mut Context<'_, Self>) {
        let raw = flow.panel.raw();
        if flow.draft.is_none() || self.broadcast_draft(flow.panel, cx) != flow.draft {
            return;
        }
        // Sending from a preview keeps it (D99).
        self.keep_used(raw, cx);
        let composer = self
            .composers
            .get(&raw)
            .cloned()
            .or_else(|| self.thread_composer(flow.panel));
        if let Some(composer) = composer {
            composer.update(cx, |state, cx| state.set_value("", window, cx));
            self.vim.refilled(composer.entity_id());
        }
        if let Some(ui) = self.timeline_ui.get_mut(&raw) {
            ui.reply_to = None;
        }
        // The stored draft may answer a message that is not loaded yet.
        if let Some(at) = self.messages_at(flow.panel) {
            self.drop_waiting_reply(at, cx);
        }
    }

    /// Sends to each of `next`. One whose account is gone has failed at
    /// once, and the next of that account follows.
    fn send_to(&mut self, mut next: Vec<Target>, cx: &mut Context<'_, Self>) {
        while let Some(target) = next.pop() {
            if self.send_one(target, cx) {
                self.broadcast_step_is(target, Item::Out, None, cx);
                continue;
            }
            step_logged(false);
            let why = Some("Not sent: the account has stopped");
            self.broadcast_step_is(target, Item::Failed, why, cx);
            let Some(running) = self.broadcasts.run.as_mut() else {
                return;
            };
            match running.run.step(Heard::Failed(target)) {
                Next::Send(target) => next.push(target),
                Next::Wait => {}
                Next::Done => self.end_run(cx),
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Hands one send to its account's actor. False when none took it.
    fn send_one(&mut self, target: Target, cx: &mut Context<'_, Self>) -> bool {
        let Some(running) = &self.broadcasts.run else {
            return false;
        };
        let (Some((handle, acct)), Some(room)) = (
            running.accounts.get(&target.account.raw()),
            running.rooms.get(&key(target)),
        ) else {
            return false;
        };
        let (done, answer) = reply();
        let send = BroadcastSend {
            send_as: SendAs {
                acct: *acct,
                confirmed_for: running.run.confirmed().then_some(*acct),
            },
            room: *room,
            thread: target.thread.map(ThreadKey),
            body: running.text.clone(),
            file: running.file.as_ref().map(|f| f.file.clone()),
            again: running.again,
            done,
        };
        let sent = Command::Broadcast(BroadcastCommand::Send(send));
        if handle.command(sent).is_err() {
            return false;
        }
        let (id, profile, window) = (running.id, running.profile.clone(), cx.entity_id());
        cx.spawn(async move |this, cx| {
            let why = match answer.await {
                Ok(Ok(())) => None,
                Ok(Err(error)) => Some(Why::of(&error)),
                // The account stopped with the send in hand. If the message
                // was queued, the queue keeps it for the next start.
                Err(_stopped) => Some(Why::MayStillGo),
            };
            step_logged(why.is_none());
            let gone = this
                .update(cx, |this, cx| {
                    let running = this.broadcasts.run.as_mut().filter(|r| r.id == id);
                    let Some(running) = running else {
                        return;
                    };
                    let heard = match why {
                        None => {
                            this.broadcast_step_is(target, Item::Done, None, cx);
                            Heard::Sent(target)
                        }
                        Some(why) => {
                            running.whys.insert(key(target), why);
                            let item = match why {
                                Why::MayStillGo => Item::Unclear,
                                _ => Item::Failed,
                            };
                            this.broadcast_step_is(target, item, why.text(), cx);
                            Heard::Failed(target)
                        }
                    };
                    this.broadcast_heard(id, heard, cx);
                })
                .is_err();
            if gone {
                // The window closed: nothing more is sent, and the profile's
                // other windows may begin again.
                cx.update(|cx| {
                    cx.default_global::<Sending>().end(&profile, (window, id));
                });
            }
        })
        .detach();
        true
    }

    /// How the send to `target` stands, for the run's background task.
    fn broadcast_step_is(
        &mut self,
        target: Target,
        item: Item,
        why: Option<&str>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(running) = self.broadcasts.run.as_ref() else {
            return;
        };
        if let Some(at) = running.places.get(&key(target)) {
            let (task, at) = (running.task, *at);
            self.task_heard(task, at, item, why.map(super::command_line::sentence), cx);
        }
    }

    /// The run of background task `task`, while it goes on.
    fn run_of(&self, task: u64) -> Option<u64> {
        let running = self.broadcasts.run.as_ref()?;
        (running.task == task).then_some(running.id)
    }

    /// Whether what background task `task` did not send can be sent again.
    pub(super) fn broadcast_goes_again(&self, task: u64) -> bool {
        let unsent = self.broadcasts.unsent.as_ref();
        unsent.is_some_and(|u| u.task == task && u.again())
    }

    /// Whether the user paused the run.
    pub(super) fn broadcast_is_held(&self) -> bool {
        let running = self.broadcasts.run.as_ref();
        running.is_some_and(|running| running.run.held())
    }

    /// Begins no other send of `task`'s run until the user goes on with it.
    /// What an account has in hand still goes out.
    pub(super) fn hold_broadcast(&mut self, task: u64, cx: &mut Context<'_, Self>) {
        if let Some(id) = self.run_of(task) {
            self.broadcast_heard(id, Heard::Hold, cx);
        }
    }

    /// Goes on with the held run of `task`.
    pub(super) fn go_on_with_broadcast(&mut self, task: u64, cx: &mut Context<'_, Self>) {
        if self.run_of(task).is_some()
            && let Some(running) = self.broadcasts.run.as_mut()
        {
            let next = running.run.go_on();
            self.send_to(next, cx);
        }
    }

    /// Sends nothing more for the run of `task`.
    pub(super) fn end_broadcast(&mut self, task: u64, cx: &mut Context<'_, Self>) {
        if let Some(id) = self.run_of(task) {
            self.broadcast_heard(id, Heard::Stop, cx);
        }
    }

    /// Tells the run `id` what happened, and does what follows.
    fn broadcast_heard(&mut self, id: u64, heard: Heard, cx: &mut Context<'_, Self>) {
        let Some(running) = self.broadcasts.run.as_mut().filter(|r| r.id == id) else {
            return;
        };
        match running.run.step(heard) {
            Next::Send(target) => self.send_to(vec![target], cx),
            Next::Wait => {}
            Next::Done => self.end_run(cx),
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `broadcast::Stop`.
    pub(super) fn stop_broadcast(&mut self, cx: &mut Context<'_, Self>) {
        match self.broadcasts.run.as_ref().map(|r| r.task) {
            Some(task) => self.end_task(task, cx),
            None => self.broadcast_says("Refused: nothing is being sent to several rooms", cx),
        }
    }

    /// The run has ended: says how it went, and keeps what failed.
    fn end_run(&mut self, cx: &mut Context<'_, Self>) {
        let Some(running) = self.broadcasts.run.take() else {
            return;
        };
        self.task_let_rest_go(running.task, cx);
        let ended = (cx.entity_id(), running.id);
        cx.default_global::<Sending>().end(&running.profile, ended);
        let tally = running.run.tally();
        log_events::ended!(
            tally.failed == 0, info | warn,
            name: log_events::BROADCAST_DONE,
            sent = tally.sent,
            failed = tally.failed,
            not_reached = tally.waiting
        );
        let said = if tally.waiting > 0 {
            format!("Stopped: sent to {} of {}", tally.sent, running.total)
        } else if tally.failed > 0 {
            format!("Sent to {} of {}", tally.sent, rooms_text(running.total))
        } else {
            format!("Sent to {}", rooms_text(tally.sent))
        };
        let left_out = match running.left_out {
            0 => String::new(),
            n => format!(", left out {} that cannot receive it", rooms_text(n)),
        };
        let reply = if running.was_reply {
            ", not as a reply"
        } else {
            ""
        };
        let passed = passed_text(&running.passed);
        let passed = passed.map_or_else(String::new, |text| format!(". {text}"));
        let said = format!("{said}{left_out}{reply}{passed}");
        self.status = Some(if tally.failed > 0 {
            StatusLine::failed(said)
        } else {
            said.into()
        });
        let failed = running.run.failed().into_iter().map(|target| Missed {
            target,
            name: running.names.get(&key(target)).cloned().unwrap_or_default(),
            why: running
                .whys
                .get(&key(target))
                .copied()
                .unwrap_or(Why::NotTaken),
        });
        // An account removed meanwhile leaves no name behind.
        let missed: Vec<Missed> = failed
            .chain(running.carried)
            .filter(|m| {
                index(m.target.account)
                    .and_then(|at| self.accounts.get(at))
                    .is_some_and(|model| !model.removed)
            })
            .collect();
        if !missed.is_empty() {
            let gone = index(running.author)
                .and_then(|at| self.accounts.get(at))
                .is_none_or(|model| model.removed);
            self.broadcasts.unsent = Some(Unsent {
                profile: running.profile,
                composer: running.composer,
                text: if gone {
                    running.text.names_only()
                } else {
                    running.text
                },
                author: running.author,
                file: running.file,
                missed,
                said: self.status.as_ref().map(StatusLine::serial),
                task: running.task,
            });
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `broadcast::RetryFailed`: begins again with the rooms the last run
    /// did not reach, by the same rules.
    pub(super) fn retry_broadcast(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.broadcasts.flow.is_some() {
            return;
        }
        let profile = self.window_profile().to_owned();
        let Some(unsent) = self
            .broadcasts
            .unsent
            .as_ref()
            .filter(|u| u.profile == profile && u.again())
        else {
            self.broadcast_says("Refused: no message waits to be sent again", cx);
            return;
        };
        let targets: Vec<Target> = unsent
            .missed
            .iter()
            .filter(|m| m.why.again())
            .map(|m| m.target)
            .collect();
        let first = targets.first().map(|t| t.account);
        let origin = Origin::Again {
            targets,
            composer: unsent.composer,
        };
        let (text, file) = (unsent.text.clone(), unsent.file.clone());
        let author = unsent.author;
        let Some(composer) = unsent.composer.or(first) else {
            return;
        };
        let panel = self.layout.focused_panel();
        self.status = None;
        let mut flow = self.new_flow(origin, composer, panel, text, window, cx);
        flow.file = file;
        flow.author = author;
        self.begin_flow(flow, window, cx);
    }

    /// `broadcast::DismissFailed`.
    pub(super) fn dismiss_unsent(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(unsent) = self.broadcasts.unsent.take() {
            if let Some(said) = unsent.said {
                self.drop_message(said, cx);
            }
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// The account at `account` was removed: nothing of its rooms is kept,
    /// and a message written in it that has not gone out keeps the names it
    /// mentions, without the links (D236). A run goes on, and its sends
    /// through the account fail. No room is kept out by it any more (D237).
    pub(super) fn forget_broadcast_account(&mut self, account: usize) {
        let of = |m: &Missed| index(m.target.account) != Some(account);
        if let Some(flow) = self.broadcasts.flow.as_deref_mut() {
            flow.rooms.remove(&account);
            flow.told.remove(&account);
            flow.silent.remove(&account);
            flow.find_kept_out();
        }
        if let Some(running) = self.broadcasts.run.as_mut() {
            for passed in &mut running.passed {
                passed.accounts.retain(|at| *at != account);
            }
            running.passed.retain(|p| !p.accounts.is_empty());
        }
        let flow = self.broadcasts.flow.as_deref_mut();
        let unsent = self.broadcasts.unsent.as_mut();
        let texts = [
            flow.map(|f| (f.author, &mut f.text)),
            unsent.map(|u| (u.author, &mut u.text)),
        ];
        for (author, text) in texts.into_iter().flatten() {
            if index(author) == Some(account) {
                *text = std::mem::take(text).names_only();
            }
        }
        if let Some(unsent) = self.broadcasts.unsent.as_mut() {
            unsent.missed.retain(of);
            if unsent.missed.is_empty() {
                self.broadcasts.unsent = None;
            }
        }
    }

    /// The run's counts, while one goes on.
    pub(super) fn broadcast_run(&self) -> Option<BroadcastRunSnap> {
        self.broadcasts.run.as_ref().map(|r| {
            let tally = r.run.tally();
            BroadcastRunSnap {
                sent: tally.sent,
                failed: tally.failed,
                sending: tally.sending,
                waiting: tally.waiting,
            }
        })
    }

    /// Whether rooms the last run did not reach wait for the user.
    pub(super) fn broadcast_unsent(&self) -> bool {
        self.broadcasts.unsent.is_some()
    }

    /// How many answers and sends of broadcasts are out, for the idle
    /// signal.
    pub(super) fn broadcast_busy(&self) -> usize {
        let asked = self.broadcasts.flow.as_ref().map_or(0, |f| f.pending);
        asked + self.broadcast_run().map_or(0, |r| r.sending)
    }

    /// The accounts ticked rooms go through, by index, with their counts.
    pub(super) fn broadcast_shares(&self, flow: &Flow) -> Vec<(usize, usize)> {
        let shares = match flow.question() {
            Some(question) => question.shares(),
            None => flow.selection.shares(&self.broadcast_rail()),
        };
        shares
            .into_iter()
            .filter_map(|s| Some((index(s.account)?, s.targets)))
            .collect()
    }

    /// An account's name for `reader`.
    pub(super) fn account_name(&self, account: usize, reader: Reader) -> String {
        self.accounts
            .get(account)
            .map_or_else(String::new, |m| m.name(reader).to_owned())
    }

    /// The window's broadcasts, for its snapshot.
    pub(super) fn broadcast_snap(&self) -> Option<BroadcastSnap> {
        let state = &self.broadcasts;
        if state.flow.is_none() && state.run.is_none() && state.unsent.is_none() {
            return None;
        }
        Some(BroadcastSnap {
            flow: state.flow.as_ref().map(|flow| self.flow_snap(flow)),
            run: self.broadcast_run(),
            unsent: state.unsent.as_ref().map_or(0, |u| u.missed.len()),
        })
    }

    fn flow_snap(&self, flow: &Flow) -> BroadcastFlowSnap {
        let rows = flow
            .shown
            .rows
            .iter()
            .filter_map(|at| {
                let node = flow.tree.nodes.get(*at)?;
                Some(BroadcastRowSnap {
                    kind: node.kind.name(),
                    depth: node.depth,
                    checked: match flow.mark(*at).checks {
                        Checks::None => "none",
                        Checks::Some => "some",
                        Checks::All => "all",
                    },
                    barred: node.own.and_then(|l| l.barred()).map(barred_name),
                    folded: flow.is_folded(*at),
                })
            })
            .collect();
        BroadcastFlowSnap {
            stage: match flow.stage {
                Stage::Reading => "reading",
                Stage::Picking => "picking",
                Stage::Checking => "checking",
                Stage::Asking(_) => "asking",
                Stage::Confirming(_) => "confirming",
            },
            picker: flow.picks(),
            file: flow.file.is_some(),
            rows,
            selected: flow.cursor,
            accounts: self
                .broadcast_shares(flow)
                .into_iter()
                .map(|(account, n)| (account + 1, n))
                .collect(),
            left_out: flow.left_out,
            passed_over: flow.passed.len(),
            left_first: flow.left_first,
        }
    }
}

/// One of the picker's or the question's actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BroadcastStep {
    Move(Step),
    Toggle,
    ToggleBack,
    Fold,
    Unfold,
    /// A press on the row at this place; with `true`, on its fold.
    Press(usize, bool),
    ToggleMatches,
    Clear,
    Send,
    Cancel,
    Confirm,
    Decline,
}

/// Carries out a step on the rows.
fn pick(flow: &mut Flow, step: BroadcastStep, rail: &[AcctRef]) {
    match step {
        BroadcastStep::Move(to) => go(flow, to),
        BroadcastStep::Toggle => {
            toggle(flow, rail);
            go(flow, Step::Next);
        }
        BroadcastStep::ToggleBack => {
            toggle(flow, rail);
            go(flow, Step::Prev);
        }
        BroadcastStep::Press(row, fold_it) => {
            if row >= flow.shown.rows.len() {
                return;
            }
            flow.cursor = row;
            if fold_it {
                let folded = flow.selected().is_some_and(|at| flow.is_folded(at));
                set_fold(flow, !folded);
            } else {
                toggle(flow, rail);
            }
        }
        BroadcastStep::Fold => {
            let Some(at) = flow.selected() else {
                return;
            };
            let open = flow.tree.nodes[at].folds(at) && !flow.is_folded(at);
            if open {
                set_fold(flow, true);
            } else if let Some(parent) = flow.tree.parent(at)
                && let Some(row) = flow.shown.rows.iter().position(|r| *r == parent)
            {
                flow.cursor = row;
                flow.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
            }
        }
        BroadcastStep::Unfold => set_fold(flow, false),
        BroadcastStep::ToggleMatches => {
            if flow.shown.filtered() {
                let found = flow.tree.matches(&flow.shown);
                flow.toggle_all(&found, rail);
                flow.stale();
            } else {
                flow.note = Some("Type part of a room's name first.".to_owned());
            }
        }
        BroadcastStep::Clear => {
            flow.selection = Selection::empty();
            flow.passed.clear();
            flow.left_first = 0;
            flow.stale();
        }
        BroadcastStep::Send
        | BroadcastStep::Cancel
        | BroadcastStep::Confirm
        | BroadcastStep::Decline => {}
    }
}

/// Selects another row, where the core says (NV-2).
fn go(flow: &mut Flow, to: Step) {
    let count = flow.shown.rows.len();
    flow.cursor = move_in(Some(flow.cursor), count, to).unwrap_or(0);
    flow.scroll
        .scroll_to_item(flow.cursor, ScrollStrategy::Nearest);
}

/// Ticks or unticks the selected row.
fn toggle(flow: &mut Flow, rail: &[AcctRef]) {
    let Some(at) = flow.selected() else {
        return;
    };
    flow.left_first = 0;
    if let Some(own) = flow.tree.nodes[at].own {
        flow.selection.toggle_one(own);
    } else {
        let under = flow.tree.under(at, &flow.shown);
        flow.toggle_all(&under, rail);
    }
    flow.stale();
}

/// Folds or unfolds the selected row. A filter shows what it found, folded
/// or not.
fn set_fold(flow: &mut Flow, folded: bool) {
    let Some(at) = flow.selected() else {
        return;
    };
    let node = &flow.tree.nodes[at];
    if !node.folds(at) || !flow.query.is_empty() {
        return;
    }
    if folded {
        flow.folded.insert(node.id);
    } else {
        flow.folded.remove(&node.id);
    }
    flow.relist();
}

/// Unticks what cannot receive any more. Says how many that were, and how
/// many of them for another reason than being kept out: those that are kept
/// out are noted as passed over.
fn keep_offered(flow: &mut Flow, offered: &[Listed]) -> (usize, usize) {
    let before = flow.selection.targets().to_vec();
    flow.selection.keep_offered(offered);
    // By target: a room has a row in each place of the list it stands in.
    let dropped: Vec<Listed> = before
        .iter()
        .filter(|t| !flow.selection.holds(**t))
        .filter_map(|t| offered.iter().find(|l| l.target() == *t).copied())
        .collect();
    flow.pass_over(&dropped);
    flow.stale();
    let all = before.len() - flow.selection.targets().len();
    (all, all - kept_out(&dropped).count())
}

fn dropped_text(n: usize) -> String {
    format!(
        "Not sent yet: {} cannot receive any more and {} unticked. Look over the rest, then send again.",
        rooms_text(n),
        if n == 1 { "was" } else { "were" },
    )
}

/// Whether a run of `profile` has not ended, in any window.
fn is_running(profile: &str, cx: &gpui::App) -> bool {
    cx.try_global::<Sending>()
        .is_some_and(|s| s.0.contains_key(profile))
}

/// Logs the end of one send. It names neither the room nor the account: two
/// accounts named by one broadcast's lines would be linked.
fn step_logged(sent: bool) {
    log_events::ended!(
        sent, debug | warn,
        name: log_events::BROADCAST_STEP,
        outcome = if sent { "sent" } else { "failed" }
    );
}
