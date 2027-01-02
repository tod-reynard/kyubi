// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The gate of a read-only room or account (`writing.composer.read_only`,
//! [D350](../../../docs/architecture.md#decision-records);
//! [verification.md §102](../../../docs/verification.md#102-wrong-account-guards)).
//!
//! The actor puts every command to [`ReadOnly::admit`] before it carries
//! the command out. `asks` says what the command is about to do and
//! where, in a `match` that names every command, so a new command does not
//! compile until it is named there. What the act may do is the core's
//! `act_check` (WA-1 to WA-4), asked with what reading the setting gave.
//! A refused command is answered here, with the reason, and goes no
//! further; the send-as check (`super::send_as`) is asked after this gate
//! and is not changed by it.
//!
//! Two acts are named elsewhere, because the command does not tell them:
//! what a link turns out to start (`super::links`), and the automatic read
//! receipts and typing notices (`super::receipts`), which are held back or
//! made private and never refused.
//!
//! What the setting lets go into a room is then put to
//! `Identities::check`: a member's changed identity may hold it back
//! (D871, `super::identities`).

use std::collections::HashMap;

use kyubi_core::identity_change::Outgoing;
use kyubi_core::notify::RoomEncryption;
use kyubi_core::send::PrivacyRead;
use kyubi_core::wrong_account::{Act, ActAnswer, ActRefusal, act_check};
use matrix_sdk::ruma::RoomId;
use matrix_sdk::{Client, Room};

use super::actor::{Command, SendError};
use super::broadcast::{
    BroadcastCommand, BroadcastError, BroadcastRoom, BroadcastSend, KEEP_OUT, KeptOut, lets_in,
};
use super::crypto::CryptoError;
use super::drafts::DraftCommand;
use super::edits::{Change, ChangeMessage};
use super::history::HistoryCommand;
use super::history_share::{HistoryCommand as ShareCommand, ShareError};
use super::identities::Identities;
use super::keep_out::{Keeping, Unheard, unsure};
use super::knocking::{KnockCommand, KnockError};
use super::links::LinkCommand;
use super::members::{ChatError, MembersCommand};
use super::membership::MembershipAsk;
use super::message_acts::{MessagesAct, MessagesCommand};
use super::moderation::ModerationCommand;
use super::new_room::CreateError;
use super::person::PersonCommand;
use super::pins::{PinCommand, PinError};
use super::polls::PollCommand;
use super::quiet::QuietCommand;
use super::room_info::RoomInfoCommand;
use super::room_preview::PreviewCommand;
use super::room_settings::{self, LookupFor, ManyInputs, RoomSettingsLookups};
use super::rows::{Keys, RoomKey, RowKey};
use super::search::SearchCommand;
use super::space_edits::SpaceEditError;
use super::spaces::SpaceRef;
use super::threads::ThreadCommand;
use super::unread::UnreadCommand;
use crate::log_events;
use crate::storage::AcctId;

/// The setting that makes a room, or an account's rooms, read-only (D350).
pub const READ_ONLY: &str = "writing.composer.read_only";

/// Why a read-only room or account refused a command. The messages name no
/// identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum HeldBack {
    /// The setting is on.
    #[error("this account only reads here (writing.composer.read_only)")]
    ReadOnly,
    /// The setting could not be read; nothing was sent.
    #[error("writing.composer.read_only could not be read")]
    Unread,
    /// The verified identity of somebody in the room changed (D871).
    #[error("the verified identity of a member of this room has changed")]
    IdentityBroken,
    /// The account's verification of somebody in the room no longer counts,
    /// and `security.encryption.send_to` refuses to send to them (D871).
    #[error("the verification of a member of this room no longer counts")]
    VerificationLapsed,
    /// Whether the identity of a member changed, or who the members are,
    /// could not be read; nothing was sent.
    #[error("whether a member's identity has changed could not be checked")]
    IdentityUnread,
    /// The identity the user answered about, or how the person stands, is
    /// another one by now; nothing was done.
    #[error("their identity has changed again since: look at what is said of it now")]
    IdentityMoved,
}

impl HeldBack {
    /// The reason as a written-out word, for the log outline.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::ReadOnly => "read_only",
            Self::Unread => "setting_unread",
            Self::IdentityBroken => "identity_broken",
            Self::VerificationLapsed => "verification_lapsed",
            Self::IdentityUnread => "identity_unread",
            Self::IdentityMoved => "identity_moved",
        }
    }
}

impl From<ActRefusal> for HeldBack {
    fn from(refusal: ActRefusal) -> Self {
        match refusal {
            ActRefusal::ReadOnly => Self::ReadOnly,
            ActRefusal::Unread => Self::Unread,
        }
    }
}

/// The act's name, for the log outline.
const fn name(act: Act) -> &'static str {
    match act {
        Act::Message => "message",
        Act::Reaction => "reaction",
        Act::Poll => "poll",
        Act::Pin => "pin",
        Act::Invite => "invite",
        Act::SpaceEdit => "space_edit",
        Act::NewRoom => "new_room",
        Act::Join => "join",
        Act::Leave => "leave",
        Act::Report => "report",
        Act::Verify => "verify",
        Act::ReadReceipt => "read_receipt",
        Act::Typing => "typing",
    }
}

/// What a command is about to do, and where the setting is read for it.
enum Asks<'c> {
    /// Nothing leaves for a room, or `super::links` or `super::receipts`
    /// asks once it knows what does.
    Nothing,
    /// An act in a room, or in a thread of it, where a `[thread]` block of
    /// the settings holds. What it sends there is also what a member's
    /// changed identity may hold back (D871).
    Room(Act, Outgoing, RoomKey, LookupFor),
    /// The same on several messages, which stand in one timeline: the first
    /// says whether that is the room's or a thread's.
    Messages(Act, Outgoing, RoomKey, Option<RowKey>),
    /// An act that writes in two rooms: a space, and the child whose
    /// `m.space.parent` the SDK sets with the space's `m.space.child`.
    Both(Act, &'c SpaceRef, &'c SpaceRef),
    /// An act that has no room yet, or none the setting could be read for.
    Account(Act),
    /// A choice about a failed invitation, whose room the core keeps.
    Invite(u64),
    /// Older messages for somebody in a room, asked for as an invitation is.
    Share(RoomKey),
}

/// What `command` asks. Every command is named: one that is missing here
/// does not compile.
fn asks(command: &Command) -> Asks<'_> {
    match command {
        Command::SendText { room, .. } => {
            Asks::Room(Act::Message, Outgoing::Message, *room, LookupFor::Room)
        }
        Command::SendReply { room, thread, .. } => {
            let target = LookupFor::of(thread.as_ref());
            Asks::Room(Act::Message, Outgoing::Message, *room, target)
        }
        Command::SendAttachment { room, thread, .. } => {
            Asks::Room(Act::Message, Outgoing::File, *room, LookupFor::of(thread.as_ref()))
        }
        Command::SendSticker(send) => {
            Asks::Room(Act::Message, Outgoing::Sticker, send.room, LookupFor::of(send.thread.as_ref()))
        }
        Command::SendToBot(send) => {
            let target = LookupFor::of(send.thread.as_ref());
            Asks::Room(Act::Message, Outgoing::Message, send.room, target)
        }
        Command::Threads(ThreadCommand::Send { room, .. }) => {
            Asks::Room(Act::Message, Outgoing::Message, *room, LookupFor::Thread)
        }
        Command::Broadcast(BroadcastCommand::Send(BroadcastSend { room, thread, .. })) => {
            Asks::Room(Act::Message, Outgoing::Message, *room, LookupFor::of(thread.as_ref()))
        }
        Command::ChangeMessage(ChangeMessage { place, change, .. }) => {
            let what = match change {
                Change::Edit { .. } => Outgoing::Edit,
                Change::Delete { unsent: false, .. } => Outgoing::Deletion,
                Change::SendAgain { .. } => Outgoing::SendAgain,
                // What was never sent is dropped here, and nobody is told.
                Change::Delete { unsent: true, .. } | Change::GiveUp { .. } => {
                    return Asks::Nothing;
                }
            };
            let target = LookupFor::of(place.thread.as_ref());
            Asks::Room(Act::Message, what, place.room, target)
        }
        Command::React { room, thread, .. } => {
            Asks::Room(Act::Reaction, Outgoing::Reaction, *room, LookupFor::of(thread.as_ref()))
        }
        Command::Polls(
            poll @ (PollCommand::Create { room, .. } | PollCommand::End { room, .. }),
        ) => {
            let target = LookupFor::of(poll.thread().as_ref());
            Asks::Room(Act::Poll, Outgoing::Poll, *room, target)
        }
        Command::Polls(poll @ PollCommand::Respond { room, .. }) => {
            let target = LookupFor::of(poll.thread().as_ref());
            Asks::Room(Act::Poll, Outgoing::Vote, *room, target)
        }
        Command::Pins(PinCommand::Pin { room, .. } | PinCommand::Unpin { room, .. }) => {
            Asks::Room(Act::Pin, Outgoing::Pin, *room, LookupFor::Room)
        }
        Command::Invite { room, .. } => Asks::Room(Act::Invite, Outgoing::Invite, *room, LookupFor::Room),
        Command::RetryInvite { invite, .. } | Command::InviteWithoutHistory { invite, .. } => {
            Asks::Invite(invite.0)
        }
        // It gives a person of the room something, as an invitation does.
        Command::ShareHistory(ShareCommand::Share { room, .. }) => {
            Asks::Share(*room)
        }
        Command::EditSpaceChild { space, child, .. } => Asks::Both(Act::SpaceEdit, space, child),
        Command::CreateRoom(_) | Command::Members(MembersCommand::StartChat { .. }) => {
            Asks::Account(Act::NewRoom)
        }
        Command::Join { .. }
        | Command::JoinChild { .. }
        | Command::Rejoin { .. }
        | Command::Knock(KnockCommand::Ask { .. })
        | Command::RoomPreview(PreviewCommand::Join { .. }) => Asks::Account(Act::Join),
        Command::ChangeMembership(change) => Asks::Account(match change.ask {
            MembershipAsk::Accept => Act::Join,
            MembershipAsk::Decline | MembershipAsk::Leave | MembershipAsk::Withdraw => Act::Leave,
        }),
        // A report goes to the homeserver, so no member's identity holds it back.
        Command::Report(_) => Asks::Account(Act::Report), // not into the room
        // Asked again before each request: the user can pause them.
        Command::Messages(MessagesCommand { room, rows, act, .. }) => match act {
            MessagesAct::React { .. } => {
                Asks::Messages(Act::Reaction, Outgoing::Reaction, *room, rows.first().copied())
            }
            MessagesAct::Report { .. } => Asks::Account(Act::Report),
        },
        Command::RequestVerification { .. }
        | Command::RequestOwnVerification { .. }
        | Command::RequestMemberVerification { .. }
        | Command::AcceptVerification { .. }
        | Command::StartSas { .. }
        | Command::AcceptSas { .. }
        | Command::ConfirmSas { .. }
        | Command::CancelVerification { .. } => Asks::Account(Act::Verify),
        // `super::links` and `super::receipts` ask, the latter also for a
        // thread and for rooms that are marked read. Where a message is,
        // and what a link names, is read from the account's own store.
        Command::Links(
            LinkCommand::Open { .. }
            | LinkCommand::Join { .. }
            | LinkCommand::Permalink { .. }
            | LinkCommand::Locate { .. }
            | LinkCommand::Replied { .. }
            | LinkCommand::Answered { .. }
            | LinkCommand::Look { .. }
            | LinkCommand::Person { .. },
        )
        | Command::Receipts(_)
        | Command::MarkRead(_)
        | Command::ReadElsewhere(_)
        // Reads older events and sends nothing.
        | Command::LookFurther(_)
        | Command::Reach(_)
        // The account's own data, keys and session: nothing in a room.
        // Others can look up a device's name and keys, and D350 leaves
        // both to the user.
        | Command::EnableRecovery { .. }
        | Command::RenewRecoveryKey { .. }
        | Command::ResetIdentity { .. }
        | Command::Recover { .. }
        | Command::RenameDevice(_)
        | Command::RemoveDeviceName(_)
        | Command::Exposure(_)
        // Asks kyubi's own Tor on this computer, and nobody else.
        | Command::TorCircuits { .. }
        | Command::Devices(_)
        | Command::Deed(_)
        | Command::SignOut { .. }
        // Opening, reading and loading, and the actor's own housekeeping.
        | Command::OpenTimeline { .. }
        | Command::CloseTimeline { .. }
        | Command::FetchTimelines
        | Command::Paginate { .. }
        | Command::FetchSentEvent { .. }
        | Command::LookForKey { .. }
        | Command::PrepareAttachment { .. }
        | Command::SameFile(_)
        | Command::DiscardAttachment { .. }
        | Command::PlayAttachment { .. }
        | Command::LoadAvatars { .. }
        | Command::LoadPreviews { .. }
        | Command::PlayImage { .. }
        | Command::DrawCode { .. }
        | Command::ViewDrawing { .. }
        | Command::PreviewTexts { .. }
        | Command::ViewText { .. }
        | Command::LookAtFiles { .. }
        | Command::Quotes(_)
        | Command::OlderPhotos(_)
        // What is not sent yet asks nobody. Should its message be on its
        // way already, what is deleted is the account's own.
        | Command::CancelUpload { .. }
        | Command::LocateFile { .. }
        | Command::LoadImagePacks { .. }
        | Command::LoadBotCommands { .. }
        | Command::HeldImagePacks { .. }
        | Command::FetchFile { .. }
        | Command::ViewImage { .. }
        | Command::PlayFile { .. }
        | Command::BrowseTab { .. }
        | Command::IdentityStatus { .. }
        | Command::RefreshServerFacts { .. }
        | Command::CountWaiting { .. }
        | Command::WatchRoomFacts { .. }
        | Command::RefreshRoomSettings
        | Command::WatchSpaceSetting { .. }
        // The rail is the user's own; no one else sees its order.
        | Command::ArrangeSpace { .. }
        | Command::PinSpace { .. }
        // The room's own settings, this one among them, are kept here.
        | Command::ChangeRoomSettings { .. }
        | Command::DiscardRoomSettings { .. }
        | Command::ResetRoomSettings { .. }
        | Command::RestoreRoomSetting { .. }
        | Command::ReportRoomSettings { .. }
        | Command::TypeRoomSettings { .. }
        | Command::ReloadRoomSettings
        | Command::UnwatchRoomFacts { .. }
        | Command::StartServices { .. }
        | Command::StopServices { .. }
        | Command::OpenHierarchy { .. }
        | Command::PageHierarchy { .. }
        | Command::PreviewChild { .. }
        | Command::PrepareLeave { .. }
        | Command::CloseHierarchy { .. }
        | Command::JoinedRooms { .. }
        | Command::SpaceEditor { .. }
        | Command::SpaceParentEditor { .. }
        | Command::ReadInvitation { .. }
        | Command::Knock(KnockCommand::Look { .. })
        // Taking an offer brings keys and sends nothing to the room.
        | Command::ShareHistory(
            ShareCommand::Take { .. }
            | ShareCommand::NotNow { .. }
            | ShareCommand::Visited { .. }
            | ShareCommand::Left { .. }
            | ShareCommand::AheadRooms { .. }
            | ShareCommand::KeepMissing { .. },
        )
        | Command::Polls(PollCommand::Room { .. })
        | Command::Threads(
            ThreadCommand::Find { .. }
            | ThreadCommand::MarkRead { .. }
            | ThreadCommand::SetSubscription { .. }
            | ThreadCommand::HideThreaded { .. }
            | ThreadCommand::RoomActive { .. }
            | ThreadCommand::Open { .. }
            | ThreadCommand::Close { .. }
            | ThreadCommand::Page { .. }
            | ThreadCommand::OpenList { .. }
            | ThreadCommand::Paginate { .. }
            | ThreadCommand::CloseList { .. }
            | ThreadCommand::Resolve { .. },
        )
        | Command::Pins(
            PinCommand::OpenList { .. } | PinCommand::CloseList { .. } | PinCommand::Locate { .. },
        )
        | Command::RoomInfo(RoomInfoCommand::Open { .. } | RoomInfoCommand::Close { .. })
        | Command::Person(
            PersonCommand::Open { .. }
            | PersonCommand::Ask { .. }
            | PersonCommand::Close { .. }
            | PersonCommand::Look { .. }
            | PersonCommand::LookAsk { .. }
            | PersonCommand::EndLook { .. }
            // The user's own trust, on this computer alone.
            | PersonCommand::Block { .. }
            | PersonCommand::BlockTurn { .. }
            | PersonCommand::EndBlock { .. },
        )
        | Command::History(
            HistoryCommand::Pause | HistoryCommand::GoOn | HistoryCommand::Cancel,
        )
        | Command::RoomPreview(
            PreviewCommand::Open { .. }
            | PreviewCommand::Show { .. }
            | PreviewCommand::Ask { .. }
            | PreviewCommand::Close { .. },
        )
        | Command::Search(
            SearchCommand::Open { .. }
            | SearchCommand::Query { .. }
            | SearchCommand::Older { .. }
            | SearchCommand::Locate { .. }
            | SearchCommand::Close { .. },
        )
        | Command::Unread(UnreadCommand::Receipt { .. } | UnreadCommand::Place { .. })
        // A batch may be about many rooms: `super::moderation` and
        // `super::room_admin` ask for each before they act in it, so that
        // one read-only room does not hold back the others. The rest reads.
        | Command::Moderation(
            ModerationCommand::Act { .. }
            | ModerationCommand::Plan { .. }
            | ModerationCommand::CleanPicture { .. }
            | ModerationCommand::Edit { .. }
            | ModerationCommand::LookUpgrade { .. }
            | ModerationCommand::Upgrade { .. }
            | ModerationCommand::ResendState { .. }
            | ModerationCommand::FindMessages { .. }
            | ModerationCommand::FindArrivals { .. }
            | ModerationCommand::ReadHistory { .. }
            | ModerationCommand::DeleteMessages { .. }
            | ModerationCommand::Own { .. }
            | ModerationCommand::EditSeveral { .. }
            | ModerationCommand::FollowSeveral { .. }
            | ModerationCommand::Person { .. }
            | ModerationCommand::Rights { .. }
            | ModerationCommand::Follow { .. }
            | ModerationCommand::Unfollow { .. },
        )
        // What the user has seen of them is kept on this machine.
        | Command::PutOutSeen(_)
        | Command::DeletionsSeen(_)
        // A mute is kept on this machine; the others only read.
        | Command::Quiet(
            QuietCommand::Mute { .. }
            | QuietCommand::Message { .. }
            | QuietCommand::Room { .. }
            | QuietCommand::Level { .. },
        )
        // The rooms a message could go to, which of them ask first, and
        // whom it mentions.
        | Command::Broadcast(
            BroadcastCommand::Rooms { .. }
            | BroadcastCommand::Quiet { .. }
            | BroadcastCommand::Carry { .. },
        )
        | Command::Focus(_)
        // What the account keeps of others' identities is its own.
        | Command::Identities(_)
        | Command::Members(
            MembersCommand::Open { .. }
            | MembersCommand::Refresh { .. }
            | MembersCommand::Close { .. }
            | MembersCommand::Mentionable { .. }
            | MembersCommand::Everybody { .. }
            | MembersCommand::OpenChat { .. },
        )
        // A draft is sealed in the account's own store.
        | Command::Drafts(
            DraftCommand::Load { .. }
            | DraftCommand::Store { .. }
            | DraftCommand::Settle { .. }
            | DraftCommand::FindReply { .. },
        )
        // How often each reaction was sent is kept here too (D516).
        | Command::LookAtReactionUses
        | Command::Saved(_)
        | Command::ReadKeyLoss { .. }
        | Command::CollectNetworkMap { .. }
        | Command::LeaveNetworkMap
        | Command::WatchNetworkPulses { .. }
        | Command::WatchNetworkChanges { .. }
        | Command::FetchMembers(_)
        | Command::Shutdown
        | Command::Stop { .. }
        | Command::Wake => Asks::Nothing,
    }
}

/// Whether `command` is one the gate asks about, so that the actor counts
/// as busy while it does.
pub(super) fn is_asked(command: &Command) -> bool {
    !matches!(asks(command), Asks::Nothing)
}

/// The gate of one account's actor.
#[derive(Clone)]
pub struct ReadOnly {
    client: Client,
    keys: Keys,
    /// The account's `acct-id` and its room-scope settings route; `None`
    /// for an actor started without settings, whose rooms are not
    /// read-only: the setting's registered default is off.
    settings: Option<(String, RoomSettingsLookups)>,
    /// What the account knows of its members' identities, which is asked
    /// after the setting (D871); `None` in a test without them.
    identities: Option<Identities>,
}

impl ReadOnly {
    /// The gate of the account `acct`, whose client is `client`, with its
    /// room-scope settings route.
    #[must_use]
    pub fn new(
        client: Client,
        keys: Keys,
        acct: AcctId,
        lookups: Option<RoomSettingsLookups>,
    ) -> Self {
        Self {
            client,
            keys,
            settings: lookups.map(|route| (acct.to_string(), route)),
            identities: None,
        }
    }

    /// The gate with the check of the members' identities.
    #[must_use]
    pub(super) fn with_identities(mut self, identities: Identities) -> Self {
        self.identities = Some(identities);
        self
    }

    /// The core's answer for `act` in `room`, as [`in_room`] gives it.
    async fn in_room(&self, act: Act, room: &Room, target: LookupFor) -> ActAnswer {
        in_room(&self.client, self.settings.as_ref(), act, room, target).await
    }

    /// The core's answer for `act` where it has no room: a room about to be
    /// made, or an act the setting never refuses.
    pub(super) async fn in_account(&self, act: Act) -> ActAnswer {
        let Some((account, lookups)) = &self.settings else {
            return act_check(act, PrivacyRead::Absent);
        };
        let values = lookups.ask_account(account, &[READ_ONLY.to_owned()]).await;
        act_check(act, read(values.as_deref()))
    }

    /// Notes on each of `rooms` whether a message is refused there now, and
    /// whether one to several rooms is kept out (D237), so that a list of
    /// rooms to send to can say so. The guards are [`Self::admit`] and
    /// [`Self::lets_broadcast_in`], which ask again for each message. A space
    /// is passed over: no message goes to one.
    pub(super) async fn note(&self, rooms: &mut [BroadcastRoom]) {
        let Some((account, lookups)) = &self.settings else {
            return;
        };
        let space_inputs = room_settings::read_space_inputs(&self.client).await;
        let spaces = room_settings::Spaces::from(&space_inputs);
        let keys = [READ_ONLY.to_owned(), KEEP_OUT.to_owned()];
        let mut own = Vec::new();
        let mut ordinary = HashMap::new();
        for listed in rooms.iter_mut().filter(|r| !r.space) {
            let Some(room) = self.known(listed.room) else {
                continue;
            };
            let inputs =
                room_settings::read_inputs_beside(&self.client, &room, LookupFor::Room, &spaces)
                    .await;
            let values = lookups.ask(account, &inputs, &keys).await;
            let [reads, out] = [0, 1].map(|at| read_at(values.as_deref(), at));
            listed.read_only = act_check(Act::Message, reads) != ActAnswer::Allowed;
            listed.keep_out = out;
            ordinary.insert(room.room_id().to_owned(), out);
            own.push(inputs.into_own());
        }
        let keeping = match Keeping::ask(lookups, account, &space_inputs).await {
            Ok(None) => return,
            Ok(Some(keeping)) => Some(keeping),
            Err(Unheard) => None,
        };
        let with_spaces = match keeping {
            Some(keeping) => {
                let inputs = ManyInputs::of(own, spaces);
                let read = |room: &RoomId| {
                    let read = ordinary.get(room).copied();
                    read.unwrap_or(PrivacyRead::Failed)
                };
                keeping.count(lookups, account, &inputs, read).await
            }
            None => HashMap::new(),
        };
        for listed in rooms.iter_mut().filter(|r| !r.space) {
            let id = self.keys.room_id(listed.room);
            // One the client did not know is not in the answer.
            let found = id.and_then(|id| with_spaces.get(&id));
            listed.keep_out = found.map_or_else(|| unsure(listed.keep_out), |found| found.read);
            listed.out_by_space = found.is_some_and(|found| found.by_space);
        }
    }

    /// Whether the user keeps `room` read-only, so that nobody's request to
    /// join can be answered there. A setting that could not be read counts
    /// as the core answers it.
    pub(super) async fn holds(&self, room: &Room) -> bool {
        self.in_room(Act::Invite, room, LookupFor::Room).await != ActAnswer::Allowed
    }

    /// Whether a message to several rooms may go to `room` now, or to a
    /// thread of it: the setting is the room's own whichever is meant (D237).
    /// Read again before each such message, since it may have changed after
    /// the user chose the rooms. A room the client does not know is not asked
    /// about, as in [`Self::admit`].
    ///
    /// # Errors
    ///
    /// Why the room is kept out.
    pub(super) async fn lets_broadcast_in(&self, room: RoomKey) -> Result<(), KeptOut> {
        let (Some((account, lookups)), Some(room)) = (&self.settings, self.known(room)) else {
            return lets_in(PrivacyRead::Absent);
        };
        let space_inputs = room_settings::read_space_inputs(&self.client).await;
        let spaces = room_settings::Spaces::from(&space_inputs);
        let inputs =
            room_settings::read_inputs_beside(&self.client, &room, LookupFor::Room, &spaces).await;
        let values = lookups.ask(account, &inputs, &[KEEP_OUT.to_owned()]).await;
        let ordinary = read(values.as_deref());
        let with_spaces = match Keeping::ask(lookups, account, &space_inputs).await {
            Ok(None) => return lets_in(ordinary),
            Ok(Some(keeping)) => {
                keeping
                    .count(lookups, account, &inputs.into(), |_| ordinary)
                    .await
            }
            Err(Unheard) => HashMap::new(),
        };
        let found = with_spaces.get(room.room_id());
        lets_in(found.map_or_else(|| unsure(ordinary), |found| found.read))
    }

    /// Refuses `act` where it has no room, as the core answers.
    ///
    /// # Errors
    ///
    /// Why the core refuses it.
    pub(super) async fn check_account(&self, act: Act) -> Result<(), HeldBack> {
        logged(act, permitted(self.in_account(act).await))
    }

    /// Refuses `act` in `room`, as the core answers. A room the client does
    /// not know is not asked about, as in [`Self::admit`].
    ///
    /// # Errors
    ///
    /// Why the core refuses it.
    pub(super) async fn check_room(&self, act: Act, room: RoomKey) -> Result<(), HeldBack> {
        self.check_in(act, room, LookupFor::Room).await
    }

    /// [`Self::check_room`], in the room or in a thread of it as `target`
    /// says.
    ///
    /// # Errors
    ///
    /// Why the core refuses it.
    pub(super) async fn check_in(
        &self,
        act: Act,
        room: RoomKey,
        target: LookupFor,
    ) -> Result<(), HeldBack> {
        match self.known(room) {
            Some(room) => {
                let answer = self.in_room(act, &room, target).await;
                logged(act, permitted(answer))
            }
            None => Ok(()),
        }
    }

    /// Refuses a state of `room` that is about to leave encrypted, while a
    /// member's changed identity holds it back (D1097). It is asked too before
    /// the room's state gets encrypted at all, when the room may not have
    /// encrypted anything yet (D1144).
    ///
    /// # Errors
    ///
    /// Why the core holds it back, or that a member's identity could not be
    /// read.
    pub(super) async fn check_sealed_state(&self, room: &Room) -> Result<(), HeldBack> {
        match &self.identities {
            Some(identities) => {
                let (what, there) = (Outgoing::SealedState, RoomEncryption::Encrypted);
                identities.check_where(what, room, there).await
            }
            None => Ok(()),
        }
    }

    /// Puts `command` to the core before the actor carries it out, and
    /// hands it back if it may go on. A refused one is answered here.
    ///
    /// `room_of_invite` gives the room of a failed invitation by its key.
    /// A room the client does not know is not asked about: nothing can be
    /// sent there, and the command answers that itself.
    pub async fn admit(
        &self,
        command: Command,
        room_of_invite: impl Fn(u64) -> Option<RoomKey>,
    ) -> Option<Command> {
        let mut sends = None;
        let (act, answers) = match asks(&command) {
            Asks::Nothing => return Some(command),
            Asks::Account(act) => (act, vec![self.in_account(act).await]),
            Asks::Room(act, what, room, target) => {
                sends = Some((what, room));
                (act, self.in_rooms(act, [self.known(room)], target).await)
            }
            Asks::Messages(act, what, room, row) => {
                sends = Some((what, room));
                let target = row.map_or(LookupFor::Room, |row| self.keys.lookup_of(room, row));
                (act, self.in_rooms(act, [self.known(room)], target).await)
            }
            Asks::Share(room) => {
                let rooms = [self.known(room)];
                (
                    Act::Invite,
                    self.in_rooms(Act::Invite, rooms, LookupFor::Room).await,
                )
            }
            Asks::Invite(key) => {
                let room = room_of_invite(key).and_then(|room| self.known(room));
                (
                    Act::Invite,
                    self.in_rooms(Act::Invite, [room], LookupFor::Room).await,
                )
            }
            Asks::Both(act, space, child) => {
                let rooms = [space, child].map(|room| self.client.get_room(room.room_id()));
                (act, self.in_rooms(act, rooms, LookupFor::Room).await)
            }
        };
        let mut refused = answers.into_iter().find_map(|a| permitted(a).err());
        if refused.is_none()
            && let (Some((what, room)), Some(identities)) = (sends, &self.identities)
            && let Some(room) = self.known(room)
        {
            refused = identities.check(what, &room).await.err();
        }
        match refused {
            None => Some(command),
            Some(why) => {
                let _refused = logged(act, Err(why));
                refuse(command, why);
                None
            }
        }
    }

    /// The core's answers for `act` in each of `rooms` the client knows.
    async fn in_rooms<const N: usize>(
        &self,
        act: Act,
        rooms: [Option<Room>; N],
        target: LookupFor,
    ) -> Vec<ActAnswer> {
        let mut answers = Vec::with_capacity(N);
        for room in rooms.into_iter().flatten() {
            answers.push(self.in_room(act, &room, target).await);
        }
        answers
    }

    fn known(&self, room: RoomKey) -> Option<Room> {
        self.keys
            .room_id(room)
            .and_then(|id| self.client.get_room(&id))
    }
}

/// The core's answer for `act` in `room`, or in a thread of it, through an
/// account's `acct-id` and room-scope settings route. A space is asked about twice, as a room and as
/// a space, since the user may have set it in either table: the first answer
/// that is not `Allowed` stands.
pub(super) async fn in_room(
    client: &Client,
    settings: Option<&(String, RoomSettingsLookups)>,
    act: Act,
    room: &Room,
    target: LookupFor,
) -> ActAnswer {
    let Some((account, lookups)) = settings else {
        return act_check(act, PrivacyRead::Absent);
    };
    let inputs = room_settings::read_inputs_for(client, room, target).await;
    let keys = [READ_ONLY.to_owned()];
    let as_room = act_check(
        act,
        read(lookups.ask(account, &inputs, &keys).await.as_deref()),
    );
    if !room.is_space() || !matches!(as_room, ActAnswer::Allowed) {
        return as_room;
    }
    act_check(
        act,
        read(lookups.ask_space(account, &inputs, &keys).await.as_deref()),
    )
}

/// What a lookup of the one setting gave: its value, or a read that failed
/// when nothing answers or the value is no boolean.
fn read(values: Option<&[Option<serde_json::Value>]>) -> PrivacyRead {
    read_at(values, 0)
}

/// The same of the setting at `at` in a lookup of several.
fn read_at(values: Option<&[Option<serde_json::Value>]>, at: usize) -> PrivacyRead {
    values
        .and_then(|values| values.get(at)?.as_ref()?.as_bool())
        .map_or(PrivacyRead::Failed, PrivacyRead::Value)
}

/// The core's answer as a command takes it. `Private` and `Withheld` are
/// answers for a receipt and a typing notice (WA-2), which are not asked
/// about here; anything but `Allowed` lets no command through.
fn permitted(answer: ActAnswer) -> Result<(), HeldBack> {
    match answer {
        ActAnswer::Allowed => Ok(()),
        ActAnswer::Refused(refusal) => Err(refusal.into()),
        ActAnswer::Private | ActAnswer::Withheld => Err(HeldBack::ReadOnly),
    }
}

/// Logs a refusal of `act` by its name and reason.
fn logged(act: Act, result: Result<(), HeldBack>) -> Result<(), HeldBack> {
    if let Err(why) = result {
        tracing::info!(
            name: log_events::ACCOUNT_ACT_HELD_BACK,
            act = name(act),
            reason = why.name()
        );
    }
    result
}

/// Answers a refused command with `why`.
fn refuse(command: Command, why: HeldBack) {
    // A caller that has gone meanwhile is told nothing.
    let _gone = match command {
        Command::SendText { done, .. }
        | Command::SendAttachment { done, .. }
        | Command::SendReply { done, .. }
        | Command::React { done, .. } => done.send(Err(SendError::HeldBack(why))).is_ok(),
        Command::SendSticker(command) => command.done.send(Err(SendError::HeldBack(why))).is_ok(),
        Command::SendToBot(command) => command.done.send(Err(SendError::HeldBack(why))).is_ok(),
        Command::ChangeMessage(command) => command.done.send(Err(SendError::HeldBack(why))).is_ok(),
        Command::Messages(command) => command.done.send(Err(SendError::HeldBack(why))).is_ok(),
        Command::Polls(command) => {
            command.refuse(SendError::HeldBack(why));
            true
        }
        Command::Threads(command) => {
            command.refuse(SendError::HeldBack(why));
            true
        }
        Command::Broadcast(BroadcastCommand::Send(send)) => {
            let refused = BroadcastError::Refused(SendError::HeldBack(why));
            send.done.send(Err(refused)).is_ok()
        }
        Command::Pins(PinCommand::Pin { done, .. } | PinCommand::Unpin { done, .. }) => {
            done.send(Err(PinError::HeldBack(why))).is_ok()
        }
        Command::Invite { done, .. }
        | Command::RetryInvite { done, .. }
        | Command::InviteWithoutHistory { done, .. } => {
            done.send(Err(CryptoError::HeldBack(why))).is_ok()
        }
        Command::EditSpaceChild { done, .. } => {
            done.send(Err(SpaceEditError::HeldBack(why))).is_ok()
        }
        Command::CreateRoom(command) => command.done.send(Err(CreateError::HeldBack(why))).is_ok(),
        Command::ShareHistory(ShareCommand::Share { done, .. }) => {
            done.send(Err(ShareError::HeldBack(why))).is_ok()
        }
        Command::Knock(KnockCommand::Ask { done, .. }) => {
            done.send(Err(KnockError::HeldBack(why))).is_ok()
        }
        Command::Members(MembersCommand::StartChat { done, .. }) => {
            done.send(Err(ChatError::HeldBack(why))).is_ok()
        }
        // The core refuses no other act (WA-1). Dropping a command drops
        // its answer's sender, which its caller reads as "not done".
        _ => false,
    };
}
