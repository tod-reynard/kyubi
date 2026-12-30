// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sharing a room's older messages with somebody who is already in it, and
//! taking those that somebody offers
//! ([D1100, D1101](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Sharing older messages](../../../../docs/ui-and-keyboard.md#sharing-older-messages)).
//!
//! `/sharehistory`, `share_history::Open` and the entries of a person's menu
//! and view all end in [`Workspace::ask_to_share`]. The account's actor asks
//! the core whether anything may go and what the user is told first; the
//! question here shows that, and `sharing_history::Confirm` (`y`,
//! `secondary-enter`) gives the yes back with exactly what it showed.
//! `sharing_history::Cancel` (`n`, `escape`) closes it, and `enter` alone
//! never shares. If something else is unusual by then, the question stays
//! and says so.
//!
//! What others offer stands over the composer of the room it is of
//! (`share_history_view.rs`), until the user takes it
//! (`share_history::GetMessages`) or not (`share_history::NotNow`). Nothing
//! is fetched before that. The actor keeps the offers; this holds what it
//! last told.
//!
//! Names are other people's text and are drawn as such. A user ID is drawn
//! only: it is in no label, snapshot, status line or log (D92).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{Context, InteractiveElement, Window};
use kyubi_core::history_share::{KnownAs, Mentions, OfferPhase, SameName, ShareRefusal, ShareYes};
use kyubi_feature_api::command_line::{Named, Parsed};
use kyubi_matrix::account::actor::{AccountHandle, Command};
use kyubi_matrix::account::history_share::offers::{OfferedHistory, TakeError, TakeOutcome, Taken};
use kyubi_matrix::account::history_share::{HistoryCommand, ShareEnd, ShareError, ShareOutcome};
use kyubi_matrix::account::members::Membership as MemberIs;
use kyubi_matrix::account::mentions::{DraftText, MentionTo};
use kyubi_matrix::account::rows::{Membership, RoomKey, UserKey};

use super::Workspace;
use super::acting::counted;
use super::command_table::YES;
use super::link_opener::LINK_WAITS;
use super::members::member_name;
use super::people_commands::{ask, everybody_in};
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::typed_in::{Stand, TypedIn};

mod lacking;

pub use lacking::LackingKeysSnap;

/// The actions about a room's older messages (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds an integer"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    gpui::actions!(
        share_history,
        [
            /// Share the room's older messages with the person selected or
            /// shown, after a question.
            Open,
            /// Share the room's older messages with the people you invited
            /// to its space who lack them.
            ShareMissing,
            /// Take the notice of people who lack older messages away
            /// without sharing any.
            KeepMissing,
        ]
    );

    /// Get the older messages that somebody in the room offers.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = share_history)]
    pub struct GetMessages {
        /// The offer's key, as in its `.offered_history.<k>` ID; the focused
        /// timeline's only offer when absent.
        #[serde(default)]
        pub offer: Option<u64>,
    }

    /// Take the notice of offered messages away without getting them.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = share_history)]
    pub struct NotNow {
        /// The offer's key, as in its `.offered_history.<k>` ID; the focused
        /// timeline's only offer when absent.
        #[serde(default)]
        pub offer: Option<u64>,
    }

    gpui::actions!(
        sharing_history,
        [
            /// Share the older messages with the person the question names.
            Confirm,
            /// Close the question. Nothing is shared, unless that is under
            /// way already.
            Cancel,
        ]
    );
}

/// Listens to the actions above on the workspace's root.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &mut Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, _: &actions::Open, w, cx| {
        this.share_with_the_person_in_focus(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::ShareMissing, w, cx| {
        this.share_missing(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::KeepMissing, _, cx| {
        this.keep_missing(cx);
    }))
    .on_action(cx.listener(|this, a: &actions::GetMessages, _, cx| {
        this.get_offered(a.offer, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::NotNow, _, cx| {
        this.decline_offered(a.offer, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Confirm, w, cx| {
        this.confirm_sharing(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Cancel, w, cx| {
        this.cancel_sharing(w, cx);
    }))
}

/// Whom a wish names.
enum Whom {
    User(UserKey),
    /// A whole user ID.
    Id(String),
}

/// Where a wish to share comes from, and what says why nothing goes.
enum From {
    /// Something pressed in a panel.
    Panel(Box<Stand>),
    /// A command, which stays in its composer until it was carried out.
    Command {
        typed: Box<TypedIn>,
        /// What it was called.
        name: String,
        /// Whether it came with `--yes`.
        yes: bool,
    },
}

impl From {
    /// `why` as the status line says it.
    fn told(&self, why: &str) -> String {
        match self {
            Self::Panel(_) => why.to_owned(),
            Self::Command { name, .. } => format!("/{name}: {why}"),
        }
    }
}

/// A person as the question draws them.
struct Person {
    user: UserKey,
    /// Their name in the room. Text they wrote.
    name: Option<String>,
    id: String,
}

/// The open question.
pub(super) struct Question {
    /// Which of the window's questions it is, so that an answer never
    /// reaches a later one.
    id: u64,
    /// The panel it is drawn in, by its `PanelId`.
    panel: u64,
    pub(super) account: usize,
    pub(super) room: RoomKey,
    user: UserKey,
    pub(super) name: Option<String>,
    pub(super) user_id: String,
    /// What it says, as the core gave it.
    pub(super) mentions: Mentions,
    /// Whether the keys are on their way.
    pub(super) sending: bool,
    /// Whether it came from a command, whose composer gets the keys back.
    command: bool,
}

/// What the window keeps of older messages shared and offered.
#[derive(Default)]
pub(super) struct ShareHistoryUi {
    question: Option<Question>,
    /// Counts wishes and questions, and never starts again: only the last
    /// one opens its question.
    count: u64,
    /// Commands without an answer yet, for the idle signal.
    pending: usize,
    /// What others offer in each room, as the account's actor last told it.
    offers: HashMap<(usize, RoomKey), Vec<OfferedHistory>>,
    /// The offers the user said yes to and that no answer came for yet, each
    /// with its account. The actor asks the homeserver about the person before
    /// it fetches anything, and only then says that it does.
    taking: HashSet<(usize, u64)>,
    /// Who lacks keys that Kyubi did not send them.
    lacking: lacking::Lacking,
}

impl ShareHistoryUi {
    pub(super) const fn pending(&self) -> usize {
        self.pending
    }

    /// The question drawn in panel `panel`.
    pub(super) fn question(&self, panel: u64) -> Option<&Question> {
        self.question.as_ref().filter(|q| q.panel == panel)
    }

    /// What is offered in a room, in the order to show it.
    pub(super) fn offers(&self, at: (usize, RoomKey)) -> &[OfferedHistory] {
        self.offers.get(&at).map_or(&[], Vec::as_slice)
    }

    /// How far the offer has come, as the notice shows it.
    pub(super) fn phase(&self, account: usize, offer: &OfferedHistory) -> OfferPhase {
        if self.taking.contains(&(account, offer.key)) {
            OfferPhase::Fetching
        } else {
            offer.phase
        }
    }

    /// Takes the offer `key` away. The actor may not know it any more: it
    /// then never says that it is gone.
    fn drop_offer(&mut self, account: usize, key: u64) {
        self.offers.retain(|(a, _), offers| {
            if *a == account {
                offers.retain(|offer| offer.key != key);
            }
            !offers.is_empty()
        });
    }

    /// Forgets the question of a panel that is gone. `live` lists the open
    /// panels' raw IDs.
    pub(super) fn keep(&mut self, live: &[u64]) {
        self.question.take_if(|q| !live.contains(&q.panel));
    }

    /// Forgets account `account`, which was removed or starts anew: its actor
    /// then tells all of it again, under new keys.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.question.take_if(|q| q.account == account);
        self.taking.retain(|(a, _)| *a != account);
        self.offers.retain(|(a, _), _| *a != account);
        self.lacking.forget_account(account);
    }

    /// The panels the state names, for the workspace walk's check.
    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![(
            "share_history.question",
            self.question.iter().map(|q| q.panel).collect(),
        )]
    }
}

/// The view model of the question before older messages are shared: nobody
/// by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharingSnap {
    /// The panel it stands in.
    pub panel: u64,
    /// The room's interned key.
    pub room: u64,
    /// The person's interned key.
    pub user: u64,
    /// Whether the keys are on their way.
    pub sending: bool,
    /// How many of the person's devices get nothing, for want of their
    /// signature, and because the user blocked them.
    pub not_signed: usize,
    pub blocked: usize,
    /// Whether somebody else there has their name: `nobody`, `not_read` or
    /// `somebody`.
    pub same_name: &'static str,
    /// How the user knows them: `verified`, `not_verified` or `replaced`.
    pub known_as: &'static str,
}

/// The view model of older messages that somebody offers: nobody by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferedHistorySnap {
    /// The offer's key, which the actions take.
    pub offer: u64,
    /// The person's interned key.
    pub user: u64,
    /// How the user knows them: `verified`, `not_verified` or `replaced`;
    /// none where they could not be approved any more.
    pub known_as: Option<&'static str>,
    /// `waiting`, `fetching`, `failed` or `dismissed`.
    pub phase: &'static str,
}

const fn known_name(known: KnownAs) -> &'static str {
    match known {
        KnownAs::Verified => "verified",
        KnownAs::NotVerified => "not_verified",
        KnownAs::Replaced => "replaced",
    }
}

/// How the question's person is known, as an offer says it.
const fn known_from(mentions: &Mentions) -> KnownAs {
    if mentions.replaced {
        KnownAs::Replaced
    } else if mentions.not_verified {
        KnownAs::NotVerified
    } else {
        KnownAs::Verified
    }
}

const fn phase_name(phase: OfferPhase) -> &'static str {
    match phase {
        OfferPhase::Waiting => "waiting",
        OfferPhase::Fetching => "fetching",
        OfferPhase::Failed => "failed",
        OfferPhase::Dismissed => "dismissed",
    }
}

const GONE: &str = "the account is not connected";

/// Why nothing is shared, in words that say what to do where there is
/// something.
const fn refusal_text(why: ShareRefusal) -> &'static str {
    match why {
        ShareRefusal::Yourself => "that is this account itself",
        ShareRefusal::AccountsNotRead => {
            "one of your accounts is locked, so Kyubi can't tell whether this person is that \
             account; unlock or remove it first"
        }
        ShareRefusal::OwnAccount => {
            "that is another account of yours, and Kyubi never moves keys between those"
        }
        ShareRefusal::NotJoined => "this account is not in the room",
        ShareRefusal::EncryptionUnknown => "it is not known yet whether the room is encrypted",
        ShareRefusal::NotEncrypted => "the room is not encrypted, so there is no key to share",
        ShareRefusal::HistoryUnknown => {
            "the homeserver did not say who may read the room's older messages"
        }
        ShareRefusal::HistoryClosed => {
            "the room does not let new members read what was written before they came"
        }
        ShareRefusal::OnlyInvited => "they are only invited; share once they have joined",
        ShareRefusal::PersonNotHere => "that person is not in this room",
        ShareRefusal::NoOwnIdentity => {
            "this account has no encryption identity yet; set up recovery first"
        }
        ShareRefusal::ThisDeviceNotSigned => {
            "verify this device first: nobody takes keys from one that is not verified"
        }
        ShareRefusal::NoIdentity => {
            "they have no encryption identity, so nobody can tell which devices are theirs"
        }
        ShareRefusal::IdentityChanged => {
            "their identity changed since you verified them; verify them again first"
        }
        ShareRefusal::VerifiedPeopleOnly => {
            "this account sends keys to verified people only; verify them first"
        }
        ShareRefusal::NoSignedDevice => "they have not verified any of their devices",
        ShareRefusal::DevicesBlocked => "you blocked their devices",
        ShareRefusal::BackupNotRead => {
            "this computer has no key for the older messages, and the key backup could not be read"
        }
        ShareRefusal::NoKeys => "this computer has no key for older messages that may be shared",
    }
}

/// What the status line says of a share that did not happen, or not to the
/// end.
fn error_line(from: &str, error: ShareError) -> StatusLine {
    match error {
        ShareError::Refused(why) => {
            StatusLine::refused(format!("Refused: {from}{}", refusal_text(why)))
        }
        ShareError::Unknown => {
            let why = refusal_text(ShareRefusal::PersonNotHere);
            StatusLine::refused(format!("Refused: {from}{why}"))
        }
        ShareError::HeldBack(why) => StatusLine::refused(format!("Refused: {from}{why}")),
        ShareError::Failed(_) => StatusLine::failed(format!(
            "{from}The older messages were not shared: the homeserver did not answer or refused"
        )),
        ShareError::TooMuch => StatusLine::refused(format!(
            "Refused: {from}the room has more older messages than can be shared at once"
        )),
        ShareError::NoDevice => StatusLine::failed(format!(
            "{from}The older messages were not shared: none of the person's devices could be \
             reached"
        )),
    }
}

/// The person `whom` names, from everybody the account knows of in `room`.
async fn person_in(
    handle: &Arc<dyn AccountHandle>,
    room: RoomKey,
    whom: &Whom,
) -> Result<Person, &'static str> {
    let members = everybody_in(handle, room)
        .await
        .ok_or("the members of this room could not be read")?;
    let member = members.iter().find(|member| match whom {
        Whom::User(user) => member.user == *user,
        Whom::Id(id) => member.user_id == *id,
    });
    let member = member.ok_or(refusal_text(ShareRefusal::PersonNotHere))?;
    Ok(Person {
        user: member.user,
        name: member_name(member),
        id: member.user_id.clone(),
    })
}

/// Asks the account to share; `None` where it stopped before it answered.
async fn share(
    handle: &Arc<dyn AccountHandle>,
    room: RoomKey,
    user: UserKey,
    yes: ShareYes,
) -> Option<ShareOutcome> {
    ask(handle, |done| {
        Command::ShareHistory(HistoryCommand::Share {
            room,
            user,
            yes,
            done,
        })
    })
    .await
}

impl Workspace {
    /// The actor of `account`, unless the account was removed.
    fn handle_of(&self, account: usize) -> Option<Arc<dyn AccountHandle>> {
        let model = self.accounts.get(account).filter(|model| !model.removed)?;
        Some(Arc::clone(&model.handle))
    }

    /// Whether `account` knows `room` as an encrypted one it is in, where
    /// there may be keys to share.
    pub(super) fn has_keys_to_share(&self, account: usize, room: RoomKey) -> bool {
        self.accounts
            .get(account)
            .and_then(|model| Self::timeline_entry(model, room))
            .is_some_and(|entry| entry.encrypted && entry.membership == Membership::Joined)
    }

    /// Whether `share_history::Open` has somebody to ask about now.
    pub(super) fn may_share_with_somebody(&self) -> bool {
        self.person_shown_or_chosen()
            .is_ok_and(|(account, person)| self.has_keys_to_share(account, person.room))
    }

    /// Whether the member selected in `panel` may be given older messages, as
    /// far as the window knows: the account asks the rest.
    pub(super) fn may_share_with_member(&self, panel: u64) -> bool {
        let at = self
            .panel_numbered(panel)
            .and_then(|id| self.members_of(id));
        at.is_some_and(|(account, room)| self.has_keys_to_share(account, room))
            && self
                .selected_member(panel)
                .is_some_and(|member| !member.own && member.membership == MemberIs::Joined)
    }

    /// Whether somebody offers older messages in the focused timeline.
    pub(super) fn has_offered_history(&self) -> bool {
        self.focused_timeline().is_some_and(|(_, account, room)| {
            !self.share_history.offers((account, room)).is_empty()
        })
    }

    /// Runs `/sharehistory`, called `name`, typed as `body` in the focused
    /// panel of (`account`, `room`). The draft goes once the question opens
    /// or the keys went.
    pub(super) fn share_history_command(
        &mut self,
        name: &str,
        at: (usize, RoomKey),
        given: &Parsed,
        body: &DraftText,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(typed) = self.typed_in(body, window, cx) else {
            return;
        };
        let whom = match given.named.first() {
            Some(Named::Mention(MentionTo::User(user))) => Whom::User(*user),
            Some(Named::Id(id)) => Whom::Id(id.clone()),
            _ => {
                let why = "write that person's whole user ID, such as @carol:example.org";
                return self.refuse(format!("Refused: /{name}: {why}"), cx);
            }
        };
        let from = From::Command {
            typed: Box::new(typed),
            name: name.to_owned(),
            yes: given.has(YES),
        };
        self.ask_to_share(at, whom, from, window, cx);
    }

    /// `share_history::Open`: with the person the focused panel shows, or
    /// the one selected in it.
    fn share_with_the_person_in_focus(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if self.holds_the_keys() || self.question_waits(panel.raw()) {
            return self.refuse(LINK_WAITS, cx);
        }
        let (account, person) = match self.person_shown_or_chosen() {
            Ok(whom) => whom,
            Err(why) => return self.refuse(why, cx),
        };
        let stand = Box::new(self.stand(panel, window, cx));
        self.ask_to_share(
            (account, person.room),
            Whom::User(person.user),
            From::Panel(stand),
            window,
            cx,
        );
    }

    /// Has the account look whether it may share the older messages of a
    /// room with somebody, and what to say first.
    fn ask_to_share(
        &mut self,
        (account, room): (usize, RoomKey),
        whom: Whom,
        from: From,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(handle) = self.handle_of(account) else {
            return self.refuse(format!("Refused: {}", from.told(GONE)), cx);
        };
        let panel = self.layout.focused_panel().raw();
        self.share_history.count += 1;
        let id = self.share_history.count;
        self.share_history.pending += 1;
        self.status = Some("Looking at who would get the keys…".into());
        self.data_revision += 1;
        cx.notify();
        let yes = match &from {
            From::Command { yes: true, .. } => ShareYes::Skipped,
            From::Command { .. } | From::Panel(_) => ShareYes::NotAsked,
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = match person_in(&handle, room, &whom).await {
                Ok(person) => {
                    let outcome = share(&handle, room, person.user, yes).await;
                    outcome.map(|outcome| (person, outcome)).ok_or(GONE)
                }
                Err(why) => Err(why),
            };
            let _updated = this.in_place(cx, |this, window, cx| {
                this.share_history.pending = this.share_history.pending.saturating_sub(1);
                this.status = None;
                this.data_revision += 1;
                cx.notify();
                match found {
                    Ok((person, Ok(ShareEnd::Ask(mentions)))) => {
                        let question = Question {
                            id,
                            panel,
                            account,
                            room,
                            user: person.user,
                            name: person.name,
                            user_id: person.id,
                            mentions,
                            sending: false,
                            command: matches!(from, From::Command { .. }),
                        };
                        this.open_sharing(question, from, window, cx);
                    }
                    Ok((_, Ok(ShareEnd::Sent { devices, .. }))) => {
                        if let From::Command { typed, .. } = from {
                            this.take_command(*typed, window, cx);
                        }
                        this.say_shared(devices);
                    }
                    Ok((_, Err(error))) => {
                        this.status = Some(error_line(&from.told(""), error));
                    }
                    Err(why) => {
                        let why = format!("Refused: {}", from.told(why));
                        this.status = Some(StatusLine::refused(why));
                    }
                }
            });
        })
        .detach();
    }

    /// Opens `question`, unless the user went on to something else since.
    fn open_sharing(
        &mut self,
        question: Question,
        from: From,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let last = self.share_history.count == question.id;
        let stays = last
            && match &from {
                From::Command { typed, .. } => self.goes_on(typed, window, cx),
                From::Panel(stand) => self.stands(stand, window, cx),
            };
        if !stays {
            let why = "you went on to something else before it was ready; run it again";
            self.status = Some(StatusLine::refused(format!("Refused: {}", from.told(why))));
            return;
        }
        if let From::Command { typed, .. } = from {
            self.take_command(*typed, window, cx);
        }
        let panel = question.panel;
        self.share_history.question = Some(question);
        // The question takes the keys from the composer or the member list.
        self.activate_sidebar(panel, false);
        self.sync_focus(window, cx);
    }

    fn say_shared(&mut self, devices: usize) {
        // A second `y` meanwhile was refused; that is over too.
        self.status = None;
        let devices = counted(devices, "device", "devices");
        self.notice = Some(format!("Older messages shared with {devices} of theirs").into());
    }

    /// Closes the question and gives the keys back to where they were.
    fn close_sharing(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.share_history.question.take() else {
            return;
        };
        self.data_revision += 1;
        if question.command {
            self.keys_to_composer(question.panel, window, cx);
        } else if self.layout.focused_panel().raw() == question.panel {
            self.sync_focus(window, cx);
        }
        cx.notify();
    }

    /// The question in the focused panel, or word that there is none.
    fn focused_sharing(&mut self, cx: &mut Context<'_, Self>) -> Option<&mut Question> {
        let panel = self.layout.focused_panel().raw();
        if self.share_history.question(panel).is_none() {
            self.refuse("Refused: no question about older messages is open", cx);
            return None;
        }
        self.share_history.question.as_mut()
    }

    /// `sharing_history::Cancel`. Keys on their way go on, and the status
    /// bar says how that went.
    fn cancel_sharing(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.focused_sharing(cx).is_some() {
            self.close_sharing(window, cx);
        }
    }

    /// `sharing_history::Confirm`: says yes to what the question shows.
    fn confirm_sharing(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.focused_sharing(cx) else {
            return;
        };
        if question.sending {
            return self.refuse("Refused: the older messages are being shared", cx);
        }
        let (id, account) = (question.id, question.account);
        let (room, user) = (question.room, question.user);
        let yes = ShareYes::Answered(question.mentions);
        let Some(handle) = self.handle_of(account) else {
            return self.refuse(format!("Refused: {GONE}"), cx);
        };
        if let Some(question) = self.share_history.question.as_mut() {
            question.sending = true;
        }
        self.status = None;
        self.notice = None;
        self.share_history.pending += 1;
        self.data_revision += 1;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let outcome = share(&handle, room, user, yes).await;
            let _updated = this.in_place(cx, |this, window, cx| {
                this.share_history.pending = this.share_history.pending.saturating_sub(1);
                this.data_revision += 1;
                cx.notify();
                this.sharing_over(id, outcome, window, cx);
            });
        })
        .detach();
    }

    /// What came of the yes to question `id`; `None` where the account
    /// stopped before it answered.
    fn sharing_over(
        &mut self,
        id: u64,
        outcome: Option<ShareOutcome>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let open = self.share_history.question.as_mut().filter(|q| q.id == id);
        let still_open = open.is_some();
        if let Some(question) = open {
            question.sending = false;
            if let Some(Ok(ShareEnd::Ask(mentions))) = outcome {
                question.mentions = mentions;
            }
        }
        match outcome {
            Some(Ok(ShareEnd::Sent { devices, .. })) => {
                if still_open {
                    self.close_sharing(window, cx);
                }
                self.say_shared(devices);
            }
            Some(Ok(ShareEnd::Ask(_))) => {
                self.status = Some(StatusLine::refused(
                    "Refused: something about the person changed; nothing was shared yet, look at \
                     the question again",
                ));
            }
            Some(Err(error)) => {
                // Another try helps only where the homeserver or a device
                // did not answer.
                let again = matches!(error, ShareError::Failed(_) | ShareError::NoDevice);
                if still_open && !again {
                    self.close_sharing(window, cx);
                }
                self.status = Some(error_line("", error));
            }
            None => self.status = Some(StatusLine::refused(format!("Refused: {GONE}"))),
        }
    }

    /// `AccountEvent::OfferedHistory` from account `account`'s actor: all
    /// that is offered in `room` now.
    pub(super) fn history_offered(
        &mut self,
        account: usize,
        room: RoomKey,
        offers: Vec<OfferedHistory>,
        cx: &mut Context<'_, Self>,
    ) {
        if offers.is_empty() {
            self.share_history.offers.remove(&(account, room));
        } else {
            self.share_history.offers.insert((account, room), offers);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The offer `named`, or the focused timeline's only one, with its
    /// account, where it waits for an answer.
    fn chosen_offer(
        &mut self,
        named: Option<u64>,
        cx: &mut Context<'_, Self>,
    ) -> Option<(usize, u64, KnownAs)> {
        let Some((_, account, room)) = self.focused_timeline() else {
            self.refuse("Refused: choose from the room's timeline", cx);
            return None;
        };
        let offers = self.share_history.offers((account, room));
        let mut here = offers
            .iter()
            .filter(|offer| named.is_none_or(|key| offer.key == key));
        let why = match (here.next(), here.next()) {
            (Some(offer), None) => match (self.share_history.phase(account, offer), offer.known_as)
            {
                (OfferPhase::Waiting | OfferPhase::Failed, Some(known)) => {
                    return Some((account, offer.key, known));
                }
                _ => "Refused: these messages are being fetched already",
            },
            (None, _) => "Refused: nobody offers older messages here",
            (Some(_), Some(_)) => {
                "Refused: several people offer older messages here; name one offer by its key"
            }
        };
        self.refuse(why, cx);
        None
    }

    /// `share_history::GetMessages`.
    fn get_offered(&mut self, named: Option<u64>, cx: &mut Context<'_, Self>) {
        let Some((account, key, shown_as)) = self.chosen_offer(named, cx) else {
            return;
        };
        let Some(handle) = self.handle_of(account) else {
            return self.refuse(format!("Refused: {GONE}"), cx);
        };
        self.status = None;
        self.notice = None;
        self.share_history.pending += 1;
        self.share_history.taking.insert((account, key));
        self.data_revision += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome = ask(&handle, |done| {
                Command::ShareHistory(HistoryCommand::Take {
                    key,
                    shown_as,
                    done,
                })
            })
            .await;
            let _updated = this.update(cx, |this, cx| {
                this.share_history.pending = this.share_history.pending.saturating_sub(1);
                this.share_history.taking.remove(&(account, key));
                this.data_revision += 1;
                cx.notify();
                if matches!(outcome, Some(Err(TakeError::Gone))) {
                    this.share_history.drop_offer(account, key);
                }
                this.offer_taken(outcome);
            });
        })
        .detach();
    }

    /// Says what came of getting offered messages; the notice itself follows
    /// what the actor tells.
    fn offer_taken(&mut self, outcome: Option<TakeOutcome>) {
        self.status = Some(match outcome {
            Some(Ok(Taken::Here { sessions })) => {
                self.notice = Some(if sessions == 0 {
                    "You could read all of the offered messages already".into()
                } else {
                    "You can read the older messages now".into()
                });
                // A refusal of a second press meanwhile is over too.
                self.status = None;
                return;
            }
            Some(Ok(Taken::ShowAgain(_))) => StatusLine::refused(
                "Refused: something about the person changed; nothing was fetched yet, look at \
                 the notice again",
            ),
            Some(Err(TakeError::Gone)) => {
                StatusLine::refused("Refused: that offer is gone, or a newer one took its place")
            }
            Some(Err(TakeError::UnderWay)) => {
                StatusLine::refused("Refused: these messages are being fetched already")
            }
            Some(Err(TakeError::Refused(_))) => {
                StatusLine::refused("Refused: this person's offer can't be trusted any more")
            }
            Some(Err(TakeError::ForNow)) => {
                StatusLine::failed("The older messages could not be fetched; you can try again")
            }
            Some(Err(TakeError::ForGood)) => {
                StatusLine::failed("The offer held nothing that could be used")
            }
            None => StatusLine::refused(format!("Refused: {GONE}")),
        });
    }

    /// `share_history::NotNow`.
    fn decline_offered(&mut self, named: Option<u64>, cx: &mut Context<'_, Self>) {
        let Some((account, key, _)) = self.chosen_offer(named, cx) else {
            return;
        };
        let sent = self.handle_of(account).is_some_and(|handle| {
            let command = Command::ShareHistory(HistoryCommand::NotNow { key });
            handle.command(command).is_ok()
        });
        if !sent {
            return self.refuse(format!("Refused: {GONE}"), cx);
        }
        self.share_history.drop_offer(account, key);
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// The open question, for the snapshot.
    pub(super) fn sharing_snap(&self) -> Option<SharingSnap> {
        let question = self.share_history.question.as_ref()?;
        let mentions = &question.mentions;
        Some(SharingSnap {
            panel: question.panel,
            room: question.room.0,
            user: question.user.0,
            sending: question.sending,
            not_signed: mentions.not_signed,
            blocked: mentions.blocked,
            same_name: match mentions.same_name {
                SameName::Nobody => "nobody",
                SameName::NotRead => "not_read",
                SameName::Somebody => "somebody",
            },
            known_as: known_name(known_from(mentions)),
        })
    }

    /// What is offered in a room, for its timeline's snapshot.
    pub(super) fn offered_history_snap(
        &self,
        account: usize,
        room: RoomKey,
    ) -> Vec<OfferedHistorySnap> {
        let offers = self.share_history.offers((account, room)).iter();
        offers
            .map(|offer| OfferedHistorySnap {
                offer: offer.key,
                user: offer.user.0,
                known_as: offer.known_as.map(known_name),
                phase: phase_name(self.share_history.phase(account, offer)),
            })
            .collect()
    }
}
